//! The keybinding/action + popup-menu ("transient") engine: Magit's
//! prefix-command popups, generalised over what they act on.
//!
//! This is session state, not presentation. A `Transient` owns which
//! switches are toggled, what has been typed, and which candidate is
//! highlighted, and `handle_key` *runs* the selected command - which is why
//! it lives in `wagit-app` rather than `wagit-render`. The renderer only ever
//! sees the result, as a `wagit_view::ModalView`.
//!
//! It stays free of git concepts (its `Env`/`Ctx` type parameters are what
//! a consumer plugs its own types into) and does no drawing. It also stays
//! free of any terminal backend: [`Key`] is defined here, and the binary
//! converts `crossterm::event::KeyEvent` into one at the event loop, so
//! nothing in this crate can name a crossterm type. Consumers define their own
//! `KeymapAction<S, E>` table and `Transient<Env, Ctx, E>`-wrapping enum
//! (see wagit-app's `keymap_actions.rs`/`modal.rs` for a reference
//! implementation) and get keybinding dispatch, switch-toggling,
//! grouped-action layout, and a shared line-editor sub-step - one question
//! or several - for free.
//! Rendering is entirely the consumer's job: read `switches`, `options`,
//! `grouped_actions`, and `input_lines` and lay them out however you like
//! (wagit-render draws them as a multi-column grid).
//!
//! `S` is a top-level action's mutable app-state type; `Env` is what a
//! transient/popup action needs read-only access to (wagit-app uses
//! `dyn GitService` behind a `&dyn GitService` reference); `Ctx` is a
//! transient's target data (e.g.
//! `Option<String>` for a commit sha); `E` is the shared command error type.
//! `Env` is a separate type parameter from `S` on purpose: a `Transient`
//! normally lives inside the same state (`App`) that owns the popup, so its
//! command closures can't borrow all of `S` without conflicting with the
//! `&mut self.modal` borrow that reached them - taking a narrower `&Env`
//! (a single field) avoids that self-borrow conflict entirely.
//!
//! `Env` is bounded `?Sized` (rather than the implicit default `Sized`)
//! specifically so a consumer can instantiate it with an unsized trait
//! object type like `dyn GitService` - every place `Env` appears is already
//! behind a reference (`&Env`, `fn(&Env, ...)`), so relaxing the bound costs
//! nothing for `Sized` instantiations.

use std::collections::{HashMap, HashSet};

/// A keypress, independent of any terminal backend.
///
/// This exists so consuming layers can stay free of the terminal library:
/// the whole point of the boundary is that an application's controller
/// takes *a key*, not *crossterm's key*. The composition root converts
/// once (see the `crossterm` feature) and nothing above it names crossterm.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub code: KeyCode,
    pub alt: bool,
}

impl Key {
    pub fn new(code: KeyCode) -> Self {
        Key { code, alt: false }
    }

    pub fn alt(code: KeyCode) -> Self {
        Key { code, alt: true }
    }

    /// A bare character keypress - by far the most common case.
    pub fn char(c: char) -> Self {
        Key::new(KeyCode::Char(c))
    }
}

/// The keys wagit's keymap and transients actually distinguish. Deliberately
/// not exhaustive over a terminal library's full set: an unlisted key simply
/// resolves to no action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyCode {
    Char(char),
    Enter,
    Esc,
    Backspace,
    Tab,
    BackTab,
    Up,
    Down,
    PageUp,
    PageDown,
    /// Any key this framework doesn't model. Never matches a binding.
    Other,
}

/// What a top-level keypress should do to the event loop after running.
pub enum Flow {
    Continue,
    Quit,
}

/// A top-level keybinding: `name` doubles as the keymap config key. `help`
/// is `None` for actions intentionally left out of the Help modal (e.g.
/// plain line/page scrolling, assumed obvious). Rendering of the Help modal
/// itself is now handled entirely on the consumer side (wagit-app builds a
/// dispatch-style `Transient` from its own table) - this struct only feeds
/// the top-level `event_loop` dispatch.
pub struct KeymapAction<S, E> {
    pub name: &'static str,
    pub help: Option<&'static str>,
    pub handler: fn(&mut S) -> Result<Flow, E>,
}

/// Toggleable switches and value-carrying options inside a transient, e.g.
/// commit's `--all`/`--no-verify` and the log's `-n256`/`--grep=`. A
/// command closure reads what it cares about out of this by char - each
/// switch's `key`'s own last character (see `toggle_switch`).
///
/// Two kinds of argument in one bag, because transient has two kinds:
/// a plain `--all` is on or off, while `-n256` and `--grep=x` carry a
/// value. Both are keyed by the chord's own last character, so a caller
/// that only wants "was this given" keeps asking [`contains`] whichever
/// kind it is.
///
/// [`contains`]: Options::contains
#[derive(Debug, Clone, Default, PartialEq, Eq)]
/// Keyed by the switch's **whole chord**, not by its last character.
///
/// It used to be the last character, which made two chords differing only
/// in their prefix the same argument - `-S` and `=S` in the log popup,
/// harmless only while `=S` stayed dim, and `C-m d r` against `C-m r` in
/// `magit-patch-create`, which is not harmless at all. Keying by the chord
/// is what magit does, its arguments being distinguished by the argument
/// rather than by the key.
pub struct Options {
    flags: HashSet<&'static str>,
    values: HashMap<&'static str, String>,
}

impl Options {
    pub fn new() -> Self {
        Options::default()
    }

    /// Whether the switch or option with this chord is set.
    pub fn contains(&self, chord: &str) -> bool {
        self.flags.contains(chord)
    }

    /// The value of a value-carrying option, or `None` when it is unset -
    /// which is also what a plain flag reads as, since a flag has no value
    /// to give.
    pub fn value(&self, chord: &str) -> Option<&str> {
        self.values.get(chord).map(String::as_str)
    }

    fn insert(&mut self, chord: &'static str) {
        self.flags.insert(chord);
    }

    /// Turns a plain flag on. The public counterpart of [`set`], for
    /// rebuilding an `Options` from arguments that were already resolved -
    /// which is what seeding `L` from the buffer's own state needs.
    ///
    /// [`set`]: Options::set
    pub fn enable(&mut self, chord: &'static str) {
        self.flags.insert(chord);
    }

    fn remove(&mut self, chord: &str) {
        self.flags.remove(chord);
        self.values.remove(chord);
    }

    /// Sets a value-carrying option. An empty value *unsets* it, which is
    /// how transient turns an option off - you answer its prompt with
    /// nothing rather than pressing its key a second time.
    pub fn set(&mut self, chord: &'static str, value: &str) {
        if value.is_empty() {
            self.remove(chord);
            return;
        }
        self.flags.insert(chord);
        self.values.insert(chord, value.to_string());
    }
}

/// One toggleable switch inside a transient. `key` is the exact keystroke
/// sequence Magit itself uses - usually a prefix char (`-`/`=`) and one
/// more (`"-a"`, `"=S"`, `"--"`), but `magit-patch-create` binds longer
/// ones through `C-m`, so it is a sequence rather than a pair. `RET` is
/// written `C-m`, as magit writes it. `enabled`
/// is false for switches real Magit has that the consuming app can't
/// actually apply yet (rendered dimmed, inert on keypress) - see
/// `TransientAction::enabled` for the same distinction on actions.
#[derive(Clone, Copy)]
pub struct Switch {
    pub key: &'static str,
    pub label: &'static str,
    pub enabled: bool,
    /// Column heading, as Magit groups them - "Arguments" for most popups,
    /// but the log popup splits its eighteen switches across four.
    pub group: &'static str,
}

/// Toggles `switches`' entry whose `key` equals `chord` in `options`, keyed
/// by the whole chord - callers read flags back out by the same chord.
/// Returns whether `chord` matched an *enabled* switch at all, so callers
/// fall through to their own key handling (or silently drop the chord for a
/// disabled switch) when it didn't.
/// The keystrokes a binding actually requires, with the spaces stripped.
///
/// Magit writes multi-key bindings in Emacs' `kbd` notation, where a space
/// *separates* keys rather than being one: `magit-remote`'s `"d u"` is `d`
/// then `u`, not `d`, space, `u`. The space is display, so it stays in the
/// row's label and comes out here.
fn chord_of(key: &str) -> String {
    key.chars().filter(|c| !c.is_whitespace()).collect()
}

fn toggle_switch(options: &mut Options, switches: &[Switch], chord: &str) -> bool {
    let Some(switch) = switches.iter().find(|s| s.key == chord && s.enabled) else {
        return false;
    };
    if options.contains(switch.key) {
        options.remove(switch.key);
    } else {
        options.insert(switch.key);
    }
    true
}

/// An input step that starts blank - the common case.
pub fn no_prefill<Env: ?Sized, Ctx>(_env: &Env, _ctx: &Ctx) -> String {
    String::new()
}

/// Single-line text input shared by every transient's message/target
/// sub-step. Esc/Enter are left to the caller since what they do varies.
#[derive(Default, Clone)]
pub struct LineEditor {
    pub text: String,
}

impl LineEditor {
    /// Opens holding `text` - magit's prompts are routinely prefilled, and
    /// a bare `Modal::Prompt` outside a transient needs the same.
    pub fn with(text: String) -> Self {
        LineEditor { text }
    }

    /// Handles Backspace/Char, returning `true` if the key was consumed.
    pub(crate) fn handle_key(&mut self, key: Key) -> bool {
        match key.code {
            KeyCode::Backspace => {
                self.text.pop();
                true
            }
            KeyCode::Char(c) => {
                self.text.push(c);
                true
            }
            _ => false,
        }
    }
}

/// What a transient action does once selected: run immediately, first
/// collect free text via a `LineEditor` sub-step, offer a filterable list to
/// pick from (falling back to whatever was typed if nothing matches), ask
/// several such questions in a row, or (for nested-dispatch popups like
/// magit-dispatch) run nothing at all and hand an opaque tag back to the
/// caller.
pub enum Command<Env: ?Sized + 'static, Ctx, E> {
    Immediate(fn(&Env, &Ctx, &Options) -> Result<(), E>),
    /// `initial` seeds the editor when the step opens - Magit's amend and
    /// reword present HEAD's existing message for editing rather than a
    /// blank field. Use [`no_prefill`] for a step that starts empty.
    NeedsInput {
        prompt: &'static str,
        initial: fn(&Env, &Ctx) -> String,
        on_submit: fn(&Env, &Ctx, &Options, &str) -> Result<(), E>,
    },
    /// Like `NeedsInput`, but for a row that has to stay open after it
    /// runs - a `magit--git-variable` infix, which transient.el keeps open
    /// (`transient--make-predicate-map` sends every infix that leaves its
    /// `:transient` slot unbound, which `magit--git-variable` does, to
    /// `transient--do-stay`). `initial` still needs `Ctx`, the same reason
    /// `NeedsInput`'s does - the
    /// variable a row edits can be scoped to something the popup opened on
    /// (`M C`'s chosen remote) rather than derivable from `Env` alone -
    /// which is what `Steps`/`DispatchSteps` can't offer: a `Step::initial`
    /// sees only the answers so far, never `Ctx`.
    DispatchInput {
        tag: u8,
        prompt: &'static str,
        initial: fn(&Env, &Ctx) -> String,
    },
    /// The one primitive every ref/branch/remote-picking Magit command
    /// shares (`magit-completing-read`): a candidate list, live-filtered by
    /// typed text, that still accepts arbitrary typed text if nothing in
    /// `items` matches (Magit's own `REQUIRE-MATCH` nil behavior - you can
    /// always type a revision the list doesn't happen to contain). `items`
    /// is called fresh each time the step opens, e.g. to list branches by
    /// recency at that moment.
    NeedsSelection {
        prompt: &'static str,
        items: fn(&Env) -> Vec<String>,
        on_submit: fn(&Env, &Ctx, &Options, &str) -> Result<(), E>,
    },
    /// More than one answer before the row can run - Magit reads a tag and
    /// then a remote for `magit-push-tag`, a branch and then the ref to
    /// move it to for `magit-branch-reset`. Each step is the same editor
    /// (and optional picker) the one-answer variants open, asked in turn;
    /// `on_submit` gets the answers in the order the steps declared them.
    Steps {
        steps: &'static [Step<Env>],
        on_submit: fn(&Env, &Ctx, &Options, &[String]) -> Result<(), E>,
    },
    /// Like `Dispatch`, but asks its questions first: the answers come back
    /// with the tag. What a *read* produces is a buffer, and building one
    /// is the session's business, not a worker's - so these rows hand the
    /// session everything it needs and let it do the work itself.
    DispatchSteps {
        tag: u8,
        steps: &'static [Step<Env>],
    },
    /// Runs no command at all - the caller (outside `transient`,
    /// which doesn't know what a "modal" is) reads the tag back off
    /// `Outcome::Dispatch` and decides what it means, e.g. "open the commit
    /// transient". Used by nested-dispatch popups like magit-dispatch.
    Dispatch(u8),
}

/// One answer a multi-step row collects. `items` is what separates the two
/// one-answer variants - `None` is `NeedsInput`'s free text, `Some` is
/// `NeedsSelection`'s filtered picker - and it takes the answers given so
/// far, so a later step can offer candidates the earlier one chose among
/// (the remotes for a tag, the refs for a branch).
/// Candidates for a picker step, computed from the answers given so far -
/// which is what lets a later step narrow to what an earlier one chose.
// No `?Sized` bound: a type alias does not enforce its bounds (rustc warns
// if you write one), and the alias is transparent, so `ItemsFn<dyn GitService>`
// expands to the unsized form regardless.
pub type ItemsFn<Env> = fn(&Env, &[String]) -> Vec<String>;

pub struct Step<Env: ?Sized> {
    pub prompt: &'static str,
    /// Replaces `prompt` once earlier steps are answered.
    ///
    /// Magit's `magit-clone-read-repository` needs it: having asked *how*
    /// to read the repository, it asks for the repository itself with a
    /// different question per kind - "Clone from url or name" against
    /// "Clone repository: file://". The wording is the only thing that
    /// varies, so this returns a `&'static str` rather than building one.
    pub prompt_for: Option<fn(&[String]) -> &'static str>,
    /// An option that answers this step outright when it is *set*, so no
    /// question is asked at all.
    ///
    /// Magit's `magit-subtree-prefix` is the case: every subtree row needs
    /// a prefix, and each prompts for one - with its own wording - only
    /// when `--prefix=` is unset. So the switch is not merely a default
    /// for the prompt; it replaces it.
    pub answered_by: Option<&'static str>,
    /// Keys that answer this step, when it is answered by a single
    /// keystroke rather than typed text - magit's `magit-read-char-case`,
    /// which `magit-clone-read-repository` opens with.
    ///
    /// The offered answers are spelled out in `prompt`, exactly as magit
    /// spells them (`[u]rl or name`), so this is only the set that is
    /// accepted. The answer recorded is the character itself.
    pub choices: Option<&'static [char]>,
    pub items: Option<ItemsFn<Env>>,
    /// Text the editor opens with, computed from the answers so far.
    ///
    /// Magit's worktree rows need this: the directory to create a worktree
    /// in defaults to a sibling named after the branch just chosen
    /// (`magit-read-worktree-directory-sibling`), so the prefill is a
    /// function of an earlier step's answer rather than a constant.
    pub initial: Option<fn(&Env, &[String]) -> String>,
}

/// A bare sequence of prompts - magit's plain commands, which read their
/// arguments and get on with it rather than opening a transient.
///
/// The steps are the same `Step`s a transient's rows declare, and are run
/// the same way: a picker filters live, a prefill opens the editor
/// holding something, and a char step takes one keystroke. What differs is
/// that there is no popup to return to, so the answers go straight to the
/// caller once the last step is given.
pub struct Prompt<Env: ?Sized + 'static> {
    steps: &'static [Step<Env>],
    tag: u8,
    editor: LineEditor,
    picker: Option<PickerState>,
    answers: Vec<String>,
    index: usize,
    /// Overrides the current step's `prompt`/`prompt_for`, for a caller
    /// that resolved something outside `Env` before opening the prompt.
    /// `Step`'s own functions only ever see `&Env` (the service) - never
    /// `Ctx` - which is fine for every existing bare command, but
    /// `magit-file-rename`'s wording embeds the source filename
    /// (`"Move %s to destination: "`), and that's Outline/App state a
    /// `Step` genuinely cannot see. This is the equivalent of
    /// `Command::DispatchInput` crossing the same wall for *transient*
    /// rows, but for `Modal::Prompt`'s bare-command shape instead.
    prompt_override: Option<String>,
}

impl<Env: ?Sized + 'static> Prompt<Env> {
    pub fn open(service: &Env, steps: &'static [Step<Env>], tag: u8) -> Self {
        Self::open_with_prompt(service, steps, tag, None)
    }

    pub fn open_with_prompt(
        service: &Env,
        steps: &'static [Step<Env>],
        tag: u8,
        prompt_override: Option<String>,
    ) -> Self {
        let mut prompt = Prompt {
            steps,
            tag,
            editor: LineEditor::default(),
            picker: None,
            answers: Vec::new(),
            index: 0,
            prompt_override,
        };
        prompt.enter(service);
        prompt
    }

    /// Opens the step at `index`, seeding its editor and picker from the
    /// answers so far.
    fn enter(&mut self, service: &Env) {
        let Some(step) = self.steps.get(self.index) else {
            return;
        };
        self.editor = LineEditor::with(
            step.initial
                .map(|f| f(service, &self.answers))
                .unwrap_or_default(),
        );
        self.picker = step.items.map(|f| PickerState {
            items: f(service, &self.answers),
            selected: 0,
        });
    }

    fn step(&self) -> Option<&'static Step<Env>> {
        self.steps.get(self.index)
    }

    pub fn view(&self) -> InputView<'_> {
        let step = self.step();
        InputView {
            prompt: self.prompt_override.as_deref().unwrap_or_else(|| {
                step.and_then(|s| s.prompt_for)
                    .map(|f| f(&self.answers))
                    .unwrap_or_else(|| step.map(|s| s.prompt).unwrap_or_default())
            }),
            typed: &self.editor.text,
            candidates: self.picker.as_ref().map(|picker| Candidates {
                matches: picker.matches(&self.editor.text),
                selected: picker.selected,
            }),
            chars_only: step.is_some_and(|s| s.choices.is_some()),
        }
    }

    pub fn handle_key<E>(&mut self, service: &Env, key: Key) -> Outcome<Env, E> {
        if let Some(choices) = self.step().and_then(|s| s.choices) {
            return match key.code {
                KeyCode::Esc => Outcome::Close,
                KeyCode::Char(c) if choices.contains(&c) => {
                    self.editor.text = c.to_string();
                    self.submit(service)
                }
                _ => Outcome::None,
            };
        }
        match key.code {
            KeyCode::Esc => Outcome::Close,
            KeyCode::Enter => self.submit(service),
            KeyCode::Up => {
                if let Some(picker) = &mut self.picker {
                    picker.selected = picker.selected.saturating_sub(1);
                }
                Outcome::None
            }
            KeyCode::Down => {
                if let Some(picker) = &mut self.picker {
                    let len = picker.matches(&self.editor.text).len();
                    if picker.selected + 1 < len {
                        picker.selected += 1;
                    }
                }
                Outcome::None
            }
            _ => {
                if self.editor.handle_key(key) {
                    if let Some(picker) = &mut self.picker {
                        picker.selected = 0;
                    }
                }
                Outcome::None
            }
        }
    }

    fn submit<E>(&mut self, service: &Env) -> Outcome<Env, E> {
        // A picker takes its highlighted candidate, falling back to the
        // raw text - magit's `magit-completing-read` with REQUIRE-MATCH
        // nil, which every ref prompt uses.
        let answer = self
            .picker
            .as_ref()
            .and_then(|picker| {
                picker
                    .matches(&self.editor.text)
                    .get(picker.selected)
                    .map(|m| m.to_string())
            })
            .unwrap_or_else(|| self.editor.text.clone());
        self.answers.push(answer);
        self.index += 1;
        // `prompt_override` names a value the *step it was opened with*
        // resolved before this `Prompt` existed - it says nothing about
        // any later step, so it must not survive into one. No current
        // caller opens a multi-step prompt with an override set (only
        // `R`'s single-step `RENAME_STEPS` does), but leaving this
        // unscoped would silently repeat step 0's wording on every step
        // after it the day one does.
        self.prompt_override = None;
        if self.index < self.steps.len() {
            self.enter(service);
            return Outcome::None;
        }
        Outcome::Dispatch {
            tag: self.tag,
            answers: std::mem::take(&mut self.answers),
        }
    }
}

/// Advances past every step from `index` that an already-set option
/// answers, recording each answer, and returns the index of the first
/// step that still has to be asked.
///
/// Magit's subtree rows are why: each needs a prefix and prompts for one -
/// with its own wording - only when `--prefix=` is unset, so the switch
/// replaces the question rather than seeding it.
fn skip_answered<Env: ?Sized>(
    steps: &'static [Step<Env>],
    mut index: usize,
    options: &Options,
    answers: &mut Vec<String>,
) -> usize {
    while let Some(step) = steps.get(index) {
        let Some(value) = step.answered_by.and_then(|chord| options.value(chord)) else {
            break;
        };
        answers.push(value.to_string());
        index += 1;
    }
    index
}

/// One selectable action inside a transient/popup. `available` gates
/// *visibility* - actions that need a target (e.g. commit's Fixup only
/// applies with a commit under point) disappear entirely when false, both
/// from dispatch and from rendering. `enabled` gates only *dispatch* for a
/// row that IS visible but the app can't run yet (e.g. a real-Magit action
/// wagit hasn't implemented) - such rows stay in `grouped_actions()`'s
/// output (so they can be rendered dimmed) but never fire on keypress.
pub struct TransientAction<Env: ?Sized + 'static, Ctx, E> {
    /// The keystroke sequence that selects this row, as Magit writes it.
    ///
    /// More than one character for some rows - `magit-status-jump` binds
    /// `fu`/`fp`/`pu`/`pp`, `magit-remote` binds `d u` - so this is a string
    /// rather than a `char`, and `handle_key` holds a half-typed sequence
    /// the way Emacs holds a prefix key.
    pub key: &'static str,
    /// Column heading. May contain `{}`, replaced at render time by the
    /// transient's subject (see `Transient::with_subject`).
    pub group: &'static str,
    pub help: &'static str,
    pub available: fn(&Ctx) -> bool,
    pub enabled: fn(&Ctx) -> bool,
    pub command: Command<Env, Ctx, E>,
}

/// What happened after a keypress reached a `Transient` - the owner (e.g.
/// `App`) uses this to decide whether to close the popup, propagate a
/// command error, or (for `Dispatch`) swap in a different popup entirely.
pub enum Outcome<Env: ?Sized, E> {
    None,
    Close,
    /// The chosen row, as a *value* rather than a call: everything needed
    /// to run it, boxed and `Send`, for the owner to dispatch where it
    /// likes - the main thread, or a worker so the buffer keeps painting
    /// while a fetch is in flight.
    ///
    /// A row is a `fn` pointer, its `Ctx` clones, and `Options` is a set of
    /// chars, so nothing here borrows the transient.
    Run(Job<Env, E>),
    /// Work already finished. A confirmation's action is chosen and run in
    /// the same breath because it is local - a discard, a stash drop, a
    /// conflict resolved - and handing those to a worker would buy a thread
    /// and a reopened repository for something that takes milliseconds.
    /// Only a popup row can be slow enough to be worth deferring.
    Done(Result<(), E>),
    /// A row the owner must interpret itself, with whatever answers it
    /// collected (empty for a plain `Dispatch`).
    Dispatch {
        tag: u8,
        answers: Vec<String>,
    },
}

/// A row's work, deferred. Takes whatever `Env` the owner has at the moment
/// it runs, which is what lets a worker thread supply its own.
pub type Job<Env, E> = Box<dyn for<'a> FnOnce(&'a Env) -> Result<(), E> + Send>;

/// An open input sub-step, as data for a renderer.
pub struct InputView<'a> {
    pub prompt: &'a str,
    pub typed: &'a str,
    /// Present only for a picker (`NeedsSelection`) step.
    pub candidates: Option<Candidates<'a>>,
    /// A step answered by one keystroke rather than typed text - magit's
    /// `magit-read-char-case`. Nothing is editable, so it is drawn as the
    /// one-line question it is rather than as an editor.
    pub chars_only: bool,
}

/// A picker's live-filtered candidates and which one is highlighted.
pub struct Candidates<'a> {
    pub matches: Vec<&'a str>,
    pub selected: usize,
}

/// A candidate list attached to an open `NeedsSelection` step: the items
/// fetched when the step opened, and which filtered match is highlighted.
/// Filtering itself is recomputed from `editor.text` on demand (`matches`)
/// rather than stored, so there's only one source of truth for the query.
struct PickerState {
    items: Vec<String>,
    selected: usize,
}

impl PickerState {
    /// Items whose text contains `query`, case-insensitively, in `items`'
    /// order (already sorted by whatever `items` fn provided, e.g. branch
    /// recency).
    fn matches(&self, query: &str) -> Vec<&str> {
        let query = query.to_lowercase();
        self.items
            .iter()
            .filter(|item| item.to_lowercase().contains(&query))
            .map(String::as_str)
            .collect()
    }
}

/// The active line-editor sub-step: always has typed text, and - for a
/// picker step - a live-filtered candidate list underneath it.
///
/// It holds its own `prompt` rather than reading one back off the action's
/// command, because a multi-step row's prompt changes as it advances; that
/// is also what lets Enter and Esc have one implementation each instead of
/// one per `Command` variant.
struct InputStep<Env: ?Sized + 'static, Ctx: 'static, E: 'static> {
    editor: LineEditor,
    action: &'static TransientAction<Env, Ctx, E>,
    picker: Option<PickerState>,
    prompt: &'static str,
    /// Steps already answered, oldest first.
    answers: Vec<String>,
    /// Which of a `Steps` row's steps is open. Always 0 for a one-answer
    /// row.
    index: usize,
}

/// A value-carrying option's open editor: which option is being answered,
/// and what has been typed so far.
///
/// Separate from [`InputStep`] because it runs no command - submitting sets
/// an argument and returns to the popup, where a `Steps` row's answers go
/// on to `on_submit`. It also has no `&'static TransientAction` to hang
/// off, a switch not being an action.
struct ValueInput {
    /// The option's chord, the same key `Options` is keyed by.
    chord: &'static str,
    prompt: &'static str,
    editor: LineEditor,
}

/// A generic transient/popup: a target context, its toggleable switches,
/// its selectable actions, and (while active) the line-editor sub-step for
/// whichever action needs free text.
pub struct Transient<Env: ?Sized + 'static, Ctx: Clone + Send + 'static, E: 'static> {
    pub ctx: Ctx,
    options: Options,
    switches: &'static [Switch],
    actions: &'static [TransientAction<Env, Ctx, E>],
    input: Option<InputStep<Env, Ctx, E>>,
    /// Chords that read a value instead of toggling - magit's `-n`,
    /// `--grep=`, `--author=`. A builder method rather than a `Switch`
    /// field, following `with_defaults`/`with_incompatible`: a field would
    /// have meant editing all seventy-nine switch literals in the popup
    /// tables to say "not this kind".
    value_options: &'static [&'static str],
    /// Chords that *cycle* a fixed list of values - transient's
    /// `transient-switches`, e.g. magit's `-o` walking `--topo-order`,
    /// `--author-date-order`, `--date-order` and back to unset.
    choice_options: &'static [(&'static str, &'static [&'static str])],
    /// The open editor for one of those, if a chord has been typed.
    value_input: Option<ValueInput>,
    /// A half-typed *switch* chord: the keystrokes pressed so far when
    /// they begin some switch's key without completing one. Usually just
    /// `-` or `=` waiting for one more, but `magit-patch-create` binds
    /// three-keystroke chords through `C-m`, so this is a sequence.
    pending_chord: String,
    /// A half-typed *action* key: what has been pressed so far when it
    /// begins some row's key without completing one (`f` on the way to
    /// `fu`). Emacs holds a prefix key the same way, and Esc drops it.
    pending_key: String,
    /// What this whole transient is about, substituted into any group label
    /// containing `{}` - see `with_subject`.
    subject: Option<String>,
    /// Chord groups at most one of which may be on at a time - magit's
    /// `:incompatible`. `magit-cherry-pick` declares `("--ff" "-x")`,
    /// since referencing the cherry in the message requires rewriting it
    /// and a fast-forward rewrites nothing.
    incompatible: &'static [&'static [&'static str]],
}

impl<Env: ?Sized + 'static, Ctx: Clone + Send + 'static, E: 'static> Transient<Env, Ctx, E> {
    pub fn new(
        ctx: Ctx,
        switches: &'static [Switch],
        actions: &'static [TransientAction<Env, Ctx, E>],
    ) -> Self {
        Transient {
            ctx,
            options: Options::new(),
            switches,
            actions,
            input: None,
            value_options: &[],
            choice_options: &[],
            value_input: None,
            pending_chord: String::new(),
            pending_key: String::new(),
            subject: None,
            incompatible: &[],
        }
    }

    /// Switches that start toggled on - magit's prefix `:value`, e.g.
    /// `magit-cherry-pick`'s `\'("--ff")` and `magit-remote`'s `\'("-f")`.
    /// Given as chords, so a table and its defaults read in the same
    /// vocabulary.
    pub fn with_defaults(mut self, chords: &[&'static str]) -> Self {
        for chord in chords {
            self.options.insert(chord);
        }
        self
    }

    /// Chords that read a value rather than toggling - transient's
    /// `transient-option` beside its `transient-switch`. Magit's log popup
    /// has five (`-n`, `-A --author=`, `-F --grep=`, `-G`, `-S`); typing
    /// one opens the same editor a `NeedsInput` row does, and an empty
    /// answer unsets it.
    pub fn with_value_options(mut self, chords: &'static [&'static str]) -> Self {
        self.value_options = chords;
        self
    }

    /// Chords that cycle a fixed list of values rather than toggling -
    /// transient's `transient-switches`. Pressing one advances to the next
    /// value and, past the last, back to unset, which is how magit's `-o`
    /// lets you get back to git's own default ordering.
    pub fn with_choice_options(
        mut self,
        choices: &'static [(&'static str, &'static [&'static str])],
    ) -> Self {
        self.choice_options = choices;
        self
    }

    /// Value-carrying options that start set - the value half of
    /// `with_defaults`. Magit's log prefix opens with `-n256`, which is a
    /// default *value* rather than a default toggle, so the two builders
    /// exist side by side.
    pub fn with_default_values(mut self, values: &[(&'static str, &'static str)]) -> Self {
        for (chord, value) in values {
            self.options.set(chord, value);
        }
        self
    }

    /// Opens holding `options` rather than the table's defaults - magit's
    /// `magit-log-refresh`, which edits the arguments the *showing buffer*
    /// was read with.
    pub fn with_options(mut self, options: Options) -> Self {
        self.options = options;
        self
    }

    /// Magit's `:incompatible`: turning one chord of a group on turns the
    /// rest off.
    pub fn with_incompatible(mut self, groups: &'static [&'static [&'static str]]) -> Self {
        self.incompatible = groups;
        self
    }

    /// Like `new`, but names what the transient acts on. Any `{}` in a
    /// `TransientAction::group` label is replaced by `subject`, so a table
    /// can declare `"Push {} to"` once and render as `"Push main to"` on
    /// one branch and `"Push feature to"` on the next. Magit heads its
    /// push popup this way, and the branch is only known at open time -
    /// which is why the label can't just be a `&'static str` in the table.
    pub fn with_subject(
        ctx: Ctx,
        switches: &'static [Switch],
        actions: &'static [TransientAction<Env, Ctx, E>],
        subject: impl Into<String>,
    ) -> Self {
        Transient {
            subject: Some(subject.into()),
            ..Self::new(ctx, switches, actions)
        }
    }

    /// Turns off every chord declared incompatible with `chord`, if `chord`
    /// is now on. Magit clears the others when the argument is *set*, so
    /// turning one off frees the rest rather than forcing a choice.
    fn clear_incompatible(&mut self, chord: &str) {
        if !self.options.contains(chord) {
            return;
        }
        for group in self.incompatible {
            if !group.contains(&chord) {
                continue;
            }
            for other in *group {
                if *other != chord {
                    self.options.remove(other);
                }
            }
        }
    }

    /// Whether any switch's chord begins with this keystroke - which is
    /// what makes `-`, `=` or `RET` a chord prefix in one popup and an
    /// ordinary key in another.
    fn starts_a_chord(&self, fragment: &str) -> bool {
        self.switches
            .iter()
            .any(|s| chord_of(s.key).starts_with(fragment))
    }

    /// Substitutes `{}` with the transient's subject, or strips the
    /// placeholder (and any doubled space it leaves) when there isn't one,
    /// so a subject-less transient never renders a stray `{}`.
    ///
    /// Applied to a group title *and* to a row's help. Group titles needed
    /// it first (magit heads the push popup "Push main to"), but so do
    /// rows: magit's `magit--git-variable` infixes are labelled by their
    /// variable name with the scope filled in - `remote.origin.url` - and
    /// which remote that is isn't known until the popup opens.
    fn substitute(&self, template: &'static str) -> String {
        match &self.subject {
            Some(subject) => template.replace("{}", subject),
            None => template.replace("{} ", "").replace("{}", ""),
        }
    }

    pub fn handle_key(&mut self, env: &Env, key: Key) -> Outcome<Env, E> {
        if let Some(value) = &mut self.value_input {
            match key.code {
                // Esc abandons the answer and leaves the option as it was,
                // the same unwind a `Steps` row does.
                KeyCode::Esc => {
                    self.value_input = None;
                }
                KeyCode::Enter => {
                    let value = self.value_input.take().expect("checked above");
                    self.options.set(value.chord, &value.editor.text);
                }
                _ => {
                    value.editor.handle_key(key);
                }
            }
            return Outcome::None;
        }
        // A `magit-read-char-case` step: one keystroke from a named set
        // answers it, and anything else is ignored rather than typed.
        if let Some(choices) = self.open_step().and_then(|step| step.choices) {
            return match key.code {
                KeyCode::Esc => {
                    self.input = None;
                    Outcome::None
                }
                KeyCode::Char(c) if choices.contains(&c) => {
                    if let Some(step) = &mut self.input {
                        step.editor.text = c.to_string();
                    }
                    self.submit_step(env)
                }
                _ => Outcome::None,
            };
        }
        if let Some(step) = &mut self.input {
            return match key.code {
                KeyCode::Esc => {
                    // Abandons the row outright, answers and all - not just
                    // the step point is in. Magit's own multi-prompt
                    // commands unwind the same way.
                    self.input = None;
                    Outcome::None
                }
                KeyCode::Enter => self.submit_step(env),
                KeyCode::Up => {
                    if let Some(picker) = &mut step.picker {
                        picker.selected = picker.selected.saturating_sub(1);
                    }
                    Outcome::None
                }
                KeyCode::Down => {
                    if let Some(picker) = &mut step.picker {
                        let len = picker.matches(&step.editor.text).len();
                        if picker.selected + 1 < len {
                            picker.selected += 1;
                        }
                    }
                    Outcome::None
                }
                _ => {
                    if step.editor.handle_key(key) {
                        if let Some(picker) = &mut step.picker {
                            picker.selected = 0;
                        }
                    }
                    Outcome::None
                }
            };
        }

        if key.code == KeyCode::Esc {
            // Esc abandons a half-typed sequence before it closes the
            // popup, for an action prefix exactly as for a switch chord.
            if !std::mem::take(&mut self.pending_chord).is_empty()
                || !std::mem::take(&mut self.pending_key).is_empty()
            {
                return Outcome::None;
            }
            return Outcome::Close;
        }

        // Switch chords are resolved before action keys, and may begin
        // with `RET` as well as `-`/`=` - magit writes that `C-m`, and
        // `magit-patch-create` binds seven of its arguments behind it.
        let fragment = match key.code {
            KeyCode::Enter => Some("C-m".to_string()),
            KeyCode::Char(c) => Some(c.to_string()),
            _ => None,
        };
        if let Some(fragment) = fragment
            && (!self.pending_chord.is_empty() || self.starts_a_chord(&fragment))
        {
            let typed = format!("{}{fragment}", self.pending_chord);
            let matched = self
                .switches
                .iter()
                .find(|s| chord_of(s.key) == typed)
                .map(|s| s.key);
            // A chord that is only a *prefix* so far waits for the rest,
            // exactly as a half-typed action key does. `C-m d` is on the
            // way to `C-m d r`; `C-m r` is already whole.
            if matched.is_none()
                && self
                    .switches
                    .iter()
                    .any(|s| chord_of(s.key).starts_with(&typed))
            {
                self.pending_chord = typed;
                return Outcome::None;
            }
            self.pending_chord.clear();
            let Some(chord) = matched else {
                return Outcome::None;
            };
            if !self.switches.iter().any(|s| s.key == chord && s.enabled) {
                return Outcome::None;
            }
            if let Some((_, values)) = self.choice_options.iter().find(|(key, _)| *key == chord) {
                let next = match self.options.value(chord) {
                    None => values.first().copied(),
                    Some(current) => values
                        .iter()
                        .position(|v| *v == current)
                        .and_then(|i| values.get(i + 1))
                        .copied(),
                };
                self.options.set(chord, next.unwrap_or_default());
                return Outcome::None;
            }
            if self.value_options.contains(&chord) {
                let label = self
                    .switches
                    .iter()
                    .find(|s| s.key == chord)
                    .map(|s| s.label)
                    .unwrap_or_default();
                // Prefilled with the current value, as transient reopens an
                // option showing what it already holds.
                self.value_input = Some(ValueInput {
                    chord,
                    prompt: label,
                    editor: LineEditor {
                        text: self.options.value(chord).unwrap_or_default().to_string(),
                    },
                });
                return Outcome::None;
            }
            if toggle_switch(&mut self.options, self.switches, chord) {
                self.clear_incompatible(chord);
            }
            return Outcome::None;
        }

        let KeyCode::Char(c) = key.code else {
            return Outcome::None;
        };

        // Copied out so the iterator yields `&'static TransientAction`
        // rather than something borrowed from `self` - `pending_key` is
        // assigned below while the match is still in hand.
        let actions = self.actions;
        let typed = format!("{}{c}", self.pending_key);
        let exact = actions
            .iter()
            .find(|a| chord_of(a.key) == typed && (a.available)(&self.ctx));
        // A visible row whose key merely *starts* with what has been typed
        // means the sequence isn't finished. Exact matches win outright, so
        // a key can't be both a command and a prefix - as in an Emacs
        // keymap, where binding both is impossible in the first place.
        let incomplete = exact.is_none()
            && actions
                .iter()
                .any(|a| chord_of(a.key).starts_with(&typed) && (a.available)(&self.ctx));
        if incomplete {
            self.pending_key = typed;
            return Outcome::None;
        }
        self.pending_key.clear();
        // `enabled` is checked only after the key resolved: an inapt row
        // still *owns* its key, so pressing it does nothing rather than
        // falling through to something else.
        let Some(action) = exact.filter(|a| (a.enabled)(&self.ctx)) else {
            return Outcome::None;
        };
        match &action.command {
            Command::Immediate(run) => {
                let run = *run;
                let (ctx, options) = (self.ctx.clone(), self.options.clone());
                Outcome::Run(Box::new(move |env: &Env| run(env, &ctx, &options)))
            }
            Command::NeedsInput {
                prompt, initial, ..
            }
            | Command::DispatchInput {
                prompt, initial, ..
            } => {
                let editor = LineEditor {
                    text: initial(env, &self.ctx),
                };
                self.input = Some(InputStep::opening(editor, action, prompt, None));
                Outcome::None
            }
            Command::NeedsSelection { prompt, items, .. } => {
                let picker = PickerState {
                    items: items(env),
                    selected: 0,
                };
                self.input = Some(InputStep::opening(
                    LineEditor::default(),
                    action,
                    prompt,
                    Some(picker),
                ));
                Outcome::None
            }
            Command::Steps { steps, .. } | Command::DispatchSteps { steps, .. } => {
                // A step an option already answers asks nothing, so the
                // row may open on a later step - or on none at all, if
                // every question is answered.
                let mut answers = Vec::new();
                let index = skip_answered(steps, 0, &self.options, &mut answers);
                let Some(first) = steps.get(index) else {
                    return self.run_steps(env, action, answers);
                };
                let picker = first.items.map(|items| PickerState {
                    items: items(env, &answers),
                    selected: 0,
                });
                let editor = LineEditor {
                    text: first.initial.map(|f| f(env, &answers)).unwrap_or_default(),
                };
                let mut step = InputStep::opening(editor, action, first.prompt, picker);
                step.answers = answers;
                step.index = index;
                self.input = Some(step);
                Outcome::None
            }
            Command::Dispatch(tag) => Outcome::Dispatch {
                tag: *tag,
                answers: Vec::new(),
            },
        }
    }

    /// Enter, in whichever sub-step is open: the highlighted candidate -
    /// or the typed text, when a picker matches nothing - becomes this
    /// step's answer, and then either the next step opens in its place or
    /// the row runs with everything it asked for.
    fn submit_step(&mut self, env: &Env) -> Outcome<Env, E> {
        let options = self.options.clone();
        let step = self
            .input
            .as_mut()
            .expect("only called while a sub-step is open");
        let typed = step.editor.text.clone();
        let answer = match &step.picker {
            Some(picker) => picker
                .matches(&typed)
                .get(picker.selected)
                .map(|m| m.to_string())
                .unwrap_or(typed),
            None => typed,
        };
        step.answers.push(answer);

        if let Command::Steps { steps, .. } | Command::DispatchSteps { steps, .. } =
            &step.action.command
        {
            let index = skip_answered(steps, step.index + 1, &options, &mut step.answers);
            if let Some(next) = steps.get(index) {
                let picker = next.items.map(|items| PickerState {
                    items: items(env, &step.answers),
                    selected: 0,
                });
                step.index = index;
                step.editor = LineEditor {
                    text: next
                        .initial
                        .map(|f| f(env, &step.answers))
                        .unwrap_or_default(),
                };
                step.prompt = next.prompt;
                step.picker = picker;
                return Outcome::None;
            }
        }

        let step = self.input.take().expect("still open");
        let (ctx, options) = (self.ctx.clone(), self.options.clone());
        let answers = step.answers;
        match &step.action.command {
            Command::NeedsInput { on_submit, .. } | Command::NeedsSelection { on_submit, .. } => {
                let on_submit = *on_submit;
                let text = answers
                    .into_iter()
                    .next()
                    .expect("the one step just answered");
                Outcome::Run(Box::new(move |env: &Env| {
                    on_submit(env, &ctx, &options, &text)
                }))
            }
            Command::DispatchSteps { tag, .. } | Command::DispatchInput { tag, .. } => {
                Outcome::Dispatch { tag: *tag, answers }
            }
            Command::Steps { on_submit, .. } => {
                let on_submit = *on_submit;
                Outcome::Run(Box::new(move |env: &Env| {
                    on_submit(env, &ctx, &options, &answers)
                }))
            }
            // A row with no sub-step can't have opened one.
            Command::Immediate(_) | Command::Dispatch(_) => Outcome::None,
        }
    }

    /// Runs a stepped row whose questions were all answered by options,
    /// so no sub-step ever opened.
    fn run_steps(
        &self,
        _env: &Env,
        action: &'static TransientAction<Env, Ctx, E>,
        answers: Vec<String>,
    ) -> Outcome<Env, E> {
        let (ctx, options) = (self.ctx.clone(), self.options.clone());
        match &action.command {
            Command::DispatchSteps { tag, .. } => Outcome::Dispatch { tag: *tag, answers },
            Command::Steps { on_submit, .. } => {
                let on_submit = *on_submit;
                Outcome::Run(Box::new(move |env: &Env| {
                    on_submit(env, &ctx, &options, &answers)
                }))
            }
            _ => Outcome::None,
        }
    }

    /// The active line-editor sub-step's typed text, if one is open - for
    /// positioning the terminal cursor over it.
    pub fn input_text(&self) -> Option<&str> {
        self.input.as_ref().map(|step| step.editor.text.as_str())
    }

    /// This transient's own switch table - the static definitions, not
    /// their current on/off state (see `options`).
    pub fn switches(&self) -> &'static [Switch] {
        self.switches
    }

    /// Which switches are currently toggled on, for rendering checkbox
    /// state (`[x]` vs `[ ]`).
    pub fn options(&self) -> &Options {
        &self.options
    }

    /// Available actions bucketed by `TransientAction::group`, in the
    /// group's first-appearance order within `actions` - which is also
    /// each table's intended display order (e.g. commit_actions.rs's
    /// Create/Edit HEAD/Edit/Edit-and-rebase columns), so no separate
    /// ordering table is needed. The trailing `bool` is each row's
    /// `enabled` flag, for the renderer to dim disabled-but-visible rows.
    pub fn grouped_actions(&self) -> Vec<wagit_view::ActionGroup> {
        let mut groups: Vec<wagit_view::ActionGroup> = Vec::new();
        for action in self.actions.iter().filter(|a| (a.available)(&self.ctx)) {
            let enabled = (action.enabled)(&self.ctx);
            let label = self.substitute(action.group);
            let row = (action.key, self.substitute(action.help), enabled);
            match groups.iter_mut().find(|(g, _)| *g == label) {
                Some((_, rows)) => rows.push(row),
                None => groups.push((label, vec![row])),
            }
        }
        groups
    }

    /// The open input sub-step as *data*: the prompt, what has been typed,
    /// and - for a picker step - the live-filtered candidates with the
    /// highlighted index. `None` when no sub-step is open.
    ///
    /// Deliberately not pre-formatted text. This crate does no drawing, so
    /// deciding that a highlighted candidate is prefixed with "> " belongs
    /// to whoever renders it.
    pub fn input_view(&self) -> Option<InputView<'_>> {
        if let Some(value) = &self.value_input {
            return Some(InputView {
                prompt: value.prompt,
                typed: &value.editor.text,
                candidates: None,
                chars_only: false,
            });
        }
        let step = self.input.as_ref()?;
        let definition = self.open_step();
        Some(InputView {
            // A later step may ask a different question depending on what
            // the earlier ones answered.
            prompt: definition
                .and_then(|d| d.prompt_for)
                .map(|f| f(&step.answers))
                .unwrap_or(step.prompt),
            typed: &step.editor.text,
            candidates: step.picker.as_ref().map(|picker| Candidates {
                matches: picker.matches(&step.editor.text),
                selected: picker.selected,
            }),
            chars_only: definition.is_some_and(|d| d.choices.is_some()),
        })
    }

    /// The *definition* of the step currently open, as its row declared it -
    /// `InputStep` carries the answers and the editor, not the schema.
    fn open_step(&self) -> Option<&'static Step<Env>> {
        let step = self.input.as_ref()?;
        match &step.action.command {
            Command::Steps { steps, .. } | Command::DispatchSteps { steps, .. } => {
                steps.get(step.index)
            }
            _ => None,
        }
    }
}

impl<Env: ?Sized + 'static, Ctx: 'static, E: 'static> InputStep<Env, Ctx, E> {
    /// The first step of any row: nothing answered yet.
    fn opening(
        editor: LineEditor,
        action: &'static TransientAction<Env, Ctx, E>,
        prompt: &'static str,
        picker: Option<PickerState>,
    ) -> Self {
        InputStep {
            editor,
            action,
            picker,
            prompt,
            answers: Vec::new(),
            index: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Magit's log popup carries `-n256` and `--grep=`: arguments that hold
    /// a *value*, not just an on/off state. A set option reads as on, so a
    /// caller that only cares whether it was given can still ask
    /// `contains`.
    #[test]
    fn an_option_remembers_the_value_it_was_set_to() {
        let mut options = Options::new();

        options.set("-n", "50");

        assert_eq!(options.value("-n"), Some("50"));
        assert!(options.contains("-n"));
    }

    /// Transient unsets an option by answering its prompt with nothing, so
    /// an empty value is an absent one rather than a present empty string.
    #[test]
    fn setting_an_option_to_nothing_unsets_it() {
        let mut options = Options::new();
        options.set("-n", "50");

        options.set("-n", "");

        assert_eq!(options.value("-n"), None);
        assert!(!options.contains("-n"));
    }

    #[derive(Default)]
    struct FakeEnv;
    #[derive(Debug, PartialEq)]
    struct FakeErr;

    fn run_immediate(_env: &FakeEnv, target: &Option<u32>, opts: &Options) -> Result<(), FakeErr> {
        if opts.contains("-1") && target.is_none() {
            return Err(FakeErr);
        }
        Ok(())
    }
    fn submit_input(
        _env: &FakeEnv,
        _target: &Option<u32>,
        _opts: &Options,
        text: &str,
    ) -> Result<(), FakeErr> {
        if text.is_empty() {
            Err(FakeErr)
        } else {
            Ok(())
        }
    }
    fn picker_items(_env: &FakeEnv) -> Vec<String> {
        vec![
            "apple".to_string(),
            "apricot".to_string(),
            "banana".to_string(),
        ]
    }
    fn submit_pick(
        _env: &FakeEnv,
        _target: &Option<u32>,
        _opts: &Options,
        text: &str,
    ) -> Result<(), FakeErr> {
        if text.is_empty() {
            Err(FakeErr)
        } else {
            Ok(())
        }
    }

    const SWITCHES: &[Switch] = &[Switch {
        key: "-1",
        label: "flag one",
        enabled: true,
        group: "Arguments",
    }];
    const ACTIONS: &[TransientAction<FakeEnv, Option<u32>, FakeErr>] = &[
        TransientAction {
            key: "r",
            group: "Test",
            help: "Run",
            available: |_| true,
            enabled: |_| true,
            command: Command::Immediate(run_immediate),
        },
        TransientAction {
            key: "t",
            group: "Test",
            help: "Needs target",
            available: |t| t.is_some(),
            enabled: |_| true,
            command: Command::Immediate(run_immediate),
        },
        TransientAction {
            key: "i",
            group: "Test",
            help: "Input",
            available: |_| true,
            enabled: |_| true,
            command: Command::NeedsInput {
                prompt: "type it:",
                initial: no_prefill,
                on_submit: submit_input,
            },
        },
        TransientAction {
            key: "p",
            group: "Test",
            help: "Pick",
            available: |_| true,
            enabled: |_| true,
            command: Command::NeedsSelection {
                prompt: "pick it:",
                items: picker_items,
                on_submit: submit_pick,
            },
        },
        // Two-keystroke rows sharing a first character, as
        // `magit-status-jump`'s `fu`/`fp` do.
        TransientAction {
            key: "fu",
            group: "Test",
            help: "Two keystrokes",
            available: |_| true,
            enabled: |_| true,
            command: Command::Dispatch(7),
        },
        TransientAction {
            key: "fp",
            group: "Test",
            help: "Two keystrokes, inapt",
            available: |_| true,
            enabled: |_| false,
            command: Command::Dispatch(8),
        },
    ];

    fn key(c: char) -> Key {
        Key::char(c)
    }
    fn key_code(code: KeyCode) -> Key {
        Key::new(code)
    }

    /// A row whose key is more than one keystroke fires only once the whole
    /// sequence has been typed - `magit-status-jump`'s `fu`, `pp` and
    /// `magit-remote`'s `d u` all need this.
    #[test]
    fn a_two_keystroke_row_fires_only_on_its_second_key() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert!(
            matches!(t.handle_key(&FakeEnv, key('f')), Outcome::None),
            "`f` alone completes nothing"
        );
        assert!(matches!(
            t.handle_key(&FakeEnv, key('u')),
            Outcome::Dispatch { tag: 7, .. }
        ));
    }

    /// The half-typed sequence is dropped rather than left to swallow the
    /// next keypress: after Esc, `r` is `r` again and not `fr`.
    #[test]
    fn escape_abandons_a_half_typed_key_before_it_closes_the_popup() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        t.handle_key(&FakeEnv, key('f'));
        assert!(
            matches!(
                t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
                Outcome::None
            ),
            "the first Esc drops the prefix, it does not close"
        );
        assert!(matches!(t.handle_key(&FakeEnv, key('r')), Outcome::Run(_)));
    }

    /// An inapt row still owns its key: `fp` resolves and then does nothing,
    /// rather than falling through to some other row.
    #[test]
    fn a_disabled_two_keystroke_row_consumes_its_key_without_running() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        t.handle_key(&FakeEnv, key('f'));
        assert!(matches!(t.handle_key(&FakeEnv, key('p')), Outcome::None));
        assert!(
            matches!(t.handle_key(&FakeEnv, key('r')), Outcome::Run(_)),
            "and the sequence is over, so the next key starts fresh"
        );
    }

    #[test]
    fn toggling_a_switch_does_not_run_an_action() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert!(matches!(t.handle_key(&FakeEnv, key('-')), Outcome::None));
        assert!(matches!(t.handle_key(&FakeEnv, key('1')), Outcome::None));
        assert!(t.options().contains("-1"));
    }

    #[test]
    fn an_action_gated_on_target_is_unavailable_without_one() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert!(matches!(t.handle_key(&FakeEnv, key('t')), Outcome::None));
        assert!(
            !t.grouped_actions()[0]
                .1
                .iter()
                .any(|(key, _, _)| *key == "t")
        );
    }

    /// A row now comes back as work to do rather than work done, so a test
    /// that used to assert `Done(Ok(()))` runs the job and asserts on that -
    /// which also checks the job carries the right `Ctx` and switches.
    fn run(outcome: Outcome<FakeEnv, FakeErr>, env: &FakeEnv) -> Result<(), FakeErr> {
        match outcome {
            Outcome::Run(job) => job(env),
            _ => panic!("expected a job to run"),
        }
    }

    #[test]
    fn an_immediate_action_runs_and_reports_its_result() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(Some(5), SWITCHES, ACTIONS);
        assert_eq!(run(t.handle_key(&FakeEnv, key('r')), &FakeEnv), Ok(()));
    }

    #[test]
    fn needs_input_action_opens_editor_then_submits_on_enter() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert!(matches!(t.handle_key(&FakeEnv, key('i')), Outcome::None));
        assert_eq!(
            t.input_view().expect("input step is open").prompt,
            "type it:"
        );
        t.handle_key(&FakeEnv, key('h'));
        t.handle_key(&FakeEnv, key('i'));
        assert_eq!(
            run(t.handle_key(&FakeEnv, key_code(KeyCode::Enter)), &FakeEnv),
            Ok(())
        );
    }

    #[test]
    fn escape_closes_a_transient_with_no_pending_input() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::Close
        ));
    }

    #[test]
    fn escape_cancels_pending_input_instead_of_closing() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        t.handle_key(&FakeEnv, key('i'));
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::None
        ));
        assert!(t.input_view().is_none());
    }

    const ORDER_SWITCHES: &[Switch] = &[Switch {
        key: "-o",
        label: "Order commits by",
        enabled: true,
        group: "Commit ordering",
    }];

    const VALUE_SWITCHES: &[Switch] = &[
        Switch {
            key: "-1",
            label: "flag one",
            enabled: true,
            group: "Arguments",
        },
        Switch {
            key: "-n",
            label: "Limit number of commits",
            enabled: true,
            group: "Arguments",
        },
    ];

    /// Magit's `-n` and `--grep=` do not toggle - they read a value. So the
    /// chord opens the same editor a `NeedsInput` row does, and the answer
    /// becomes the argument rather than a bare on/off.
    #[test]
    fn a_value_options_chord_prompts_and_its_answer_becomes_the_value() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, VALUE_SWITCHES, ACTIONS).with_value_options(&["-n"]);

        t.handle_key(&FakeEnv, key('-'));
        t.handle_key(&FakeEnv, key('n'));
        assert!(t.input_view().is_some(), "the chord opened an editor");

        t.handle_key(&FakeEnv, key('5'));
        t.handle_key(&FakeEnv, key('0'));
        t.handle_key(&FakeEnv, key_code(KeyCode::Enter));

        assert_eq!(t.options().value("-n"), Some("50"));
        assert!(t.input_view().is_none(), "the editor closed on submit");
    }

    /// Magit's `-o` is a `transient-switches` infix: pressing it walks the
    /// choices and then back to unset, rather than toggling one argument.
    #[test]
    fn a_choice_option_cycles_through_its_values_and_back_to_unset() {
        const ORDERS: &[&str] = &["--topo-order", "--author-date-order", "--date-order"];
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, ORDER_SWITCHES, ACTIONS).with_choice_options(&[("-o", ORDERS)]);

        let mut seen = Vec::new();
        for _ in 0..4 {
            t.handle_key(&FakeEnv, key('-'));
            t.handle_key(&FakeEnv, key('o'));
            seen.push(t.options().value("-o").map(str::to_string));
        }

        assert_eq!(
            seen,
            vec![
                Some("--topo-order".to_string()),
                Some("--author-date-order".to_string()),
                Some("--date-order".to_string()),
                None,
            ]
        );
    }

    /// A plain switch in the same table still toggles rather than
    /// prompting - only the chords named as value options change behaviour.
    #[test]
    fn a_plain_switch_beside_a_value_option_still_toggles() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, VALUE_SWITCHES, ACTIONS).with_value_options(&["-n"]);

        t.handle_key(&FakeEnv, key('-'));
        t.handle_key(&FakeEnv, key('1'));

        assert!(t.input_view().is_none(), "no editor for a plain switch");
        assert!(t.options().contains("-1"));
    }

    #[test]
    fn grouped_actions_buckets_by_group_in_first_appearance_order() {
        let t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(Some(5), SWITCHES, ACTIONS);
        let groups = t.grouped_actions();
        let titles: Vec<&str> = groups.iter().map(|(title, _)| title.as_str()).collect();
        assert_eq!(titles, vec!["Test"]);
        assert_eq!(groups[0].1.len(), 6); // r, t, i, p, fu, fp all available with a target
    }

    const SUBJECT_ACTIONS: &[TransientAction<FakeEnv, Option<u32>, FakeErr>] = &[TransientAction {
        key: "r",
        group: "Push {} to",
        help: "somewhere",
        available: |_| true,
        enabled: |_| true,
        command: Command::Immediate(run_immediate),
    }];

    #[test]
    fn a_subject_is_substituted_into_group_labels() {
        let t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::with_subject(None, SWITCHES, SUBJECT_ACTIONS, "feature-x");
        assert_eq!(t.grouped_actions()[0].0, "Push feature-x to");
    }

    /// A table can carry a placeholder even when a given transient has no
    /// subject - it must not render a literal `{}`, or a stray double space.
    #[test]
    fn a_placeholder_is_stripped_when_there_is_no_subject() {
        let t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, SUBJECT_ACTIONS);
        assert_eq!(t.grouped_actions()[0].0, "Push to");
    }

    #[test]
    fn grouped_actions_omits_unavailable_actions() {
        let t: Transient<FakeEnv, Option<u32>, FakeErr> = Transient::new(None, SWITCHES, ACTIONS);
        let groups = t.grouped_actions();
        assert!(!groups[0].1.iter().any(|(key, _, _)| *key == "t")); // "Needs target" filtered out
    }

    #[test]
    fn switches_and_options_are_readable_for_rendering() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert_eq!(t.switches()[0].key, "-1");
        assert!(!t.options().contains("-1"));
        t.handle_key(&FakeEnv, key('-'));
        t.handle_key(&FakeEnv, key('1'));
        assert!(t.options().contains("-1"));
    }

    #[test]
    fn esc_while_a_chord_prefix_is_pending_cancels_only_the_chord() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert!(matches!(t.handle_key(&FakeEnv, key('-')), Outcome::None));
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::None
        ));
        // A second Esc (no pending chord left) closes as normal.
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::Close
        ));
    }

    #[test]
    fn a_disabled_switch_does_not_toggle() {
        const DISABLED: &[Switch] = &[Switch {
            key: "-2",
            label: "flag two",
            enabled: false,
            group: "Arguments",
        }];
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, DISABLED, ACTIONS);
        t.handle_key(&FakeEnv, key('-'));
        t.handle_key(&FakeEnv, key('2'));
        assert!(!t.options().contains("-2"));
    }

    /// A row that *reads* - the diff popup's range/commit/stash rows -
    /// collects its answers like any other, then hands them back with its
    /// tag instead of running a job: what comes out is a buffer, which is
    /// the session's business rather than a worker's.
    #[test]
    fn a_dispatch_row_can_collect_answers_before_handing_its_tag_back() {
        const STEPS: &[Step<FakeEnv>] = &[Step {
            prompt: "range:",
            items: None,
            initial: None,
            prompt_for: None,
            answered_by: None,
            choices: None,
        }];
        const DISPATCH_STEPS: &[TransientAction<FakeEnv, Option<u32>, FakeErr>] =
            &[TransientAction {
                key: "g",
                group: "Test",
                help: "Dispatch with an answer",
                available: |_| true,
                enabled: |_| true,
                command: Command::DispatchSteps {
                    tag: 9,
                    steps: STEPS,
                },
            }];
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, &[], DISPATCH_STEPS);

        assert!(
            matches!(t.handle_key(&FakeEnv, key('g')), Outcome::None),
            "it asks first"
        );
        assert_eq!(t.input_view().expect("a step is open").prompt, "range:");
        for c in "HEAD~2".chars() {
            t.handle_key(&FakeEnv, key(c));
        }
        match t.handle_key(&FakeEnv, key_code(KeyCode::Enter)) {
            Outcome::Dispatch { tag, answers } => {
                assert_eq!(tag, 9);
                assert_eq!(answers, vec!["HEAD~2".to_string()]);
            }
            _ => panic!("expected the tag back, with what was typed"),
        }
    }

    #[test]
    fn a_dispatch_action_returns_its_tag_without_running_anything() {
        const DISPATCH_ACTIONS: &[TransientAction<FakeEnv, Option<u32>, FakeErr>] =
            &[TransientAction {
                key: "d",
                group: "Test",
                help: "Dispatch",
                available: |_| true,
                enabled: |_| true,
                command: Command::Dispatch(7),
            }];
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, &[], DISPATCH_ACTIONS);
        assert!(matches!(
            t.handle_key(&FakeEnv, key('d')),
            Outcome::Dispatch { tag: 7, .. }
        ));
    }

    #[test]
    fn needs_selection_opens_with_every_item_listed_and_none_yet_typed() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        assert!(matches!(t.handle_key(&FakeEnv, key('p')), Outcome::None));
        let view = t.input_view().expect("picker step is open");
        assert_eq!(view.prompt, "pick it:");
        let candidates = view.candidates.expect("a picker step lists candidates");
        assert_eq!(candidates.matches, vec!["apple", "apricot", "banana"]);
        assert_eq!(candidates.selected, 0, "the first match starts highlighted");
    }

    #[test]
    fn typing_narrows_the_picker_and_resets_the_selection() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        t.handle_key(&FakeEnv, key('p'));
        t.handle_key(&FakeEnv, key('a'));
        t.handle_key(&FakeEnv, key('p'));
        let view = t.input_view().expect("picker step is open");
        let candidates = view.candidates.expect("a picker step lists candidates");
        assert_eq!(
            candidates.matches,
            vec!["apple", "apricot"],
            "typing narrows the list"
        );
        assert_eq!(candidates.selected, 0, "and resets the highlight");
    }

    #[test]
    fn down_moves_the_picker_selection_and_enter_submits_the_highlighted_item() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        t.handle_key(&FakeEnv, key('p'));
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Down)),
            Outcome::None
        ));
        assert_eq!(
            run(t.handle_key(&FakeEnv, key_code(KeyCode::Enter)), &FakeEnv),
            Ok(())
        );
    }

    #[test]
    fn enter_with_no_matches_falls_back_to_the_typed_text() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        t.handle_key(&FakeEnv, key('p'));
        for c in "zzz".chars() {
            t.handle_key(&FakeEnv, key(c));
        }
        let view = t.input_view().expect("picker step is open");
        assert!(
            view.candidates.expect("picker").matches.is_empty(),
            "nothing matches the typed text"
        );
        match run(t.handle_key(&FakeEnv, key_code(KeyCode::Enter)), &FakeEnv) {
            Ok(()) => {}
            other => panic!("expected fallback submit to succeed, got {other:?}"),
        }
    }

    #[test]
    fn escape_cancels_a_picker_without_submitting() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, ACTIONS);
        t.handle_key(&FakeEnv, key('p'));
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::None
        ));
        assert!(t.input_view().is_none());
    }

    #[test]
    fn a_disabled_action_does_not_dispatch() {
        const DISABLED_ACTIONS: &[TransientAction<FakeEnv, Option<u32>, FakeErr>] =
            &[TransientAction {
                key: "d",
                group: "Test",
                help: "Dispatch",
                available: |_| true,
                enabled: |_| false,
                command: Command::Dispatch(7),
            }];
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, &[], DISABLED_ACTIONS);
        assert!(matches!(t.handle_key(&FakeEnv, key('d')), Outcome::None));
    }

    fn submit_steps(
        _env: &FakeEnv,
        _target: &Option<u32>,
        _opts: &Options,
        answers: &[String],
    ) -> Result<(), FakeErr> {
        if answers == ["apricot", "hello"] {
            Ok(())
        } else {
            Err(FakeErr)
        }
    }
    fn first_items(_env: &FakeEnv, _answers: &[String]) -> Vec<String> {
        vec!["apple".to_string(), "apricot".to_string()]
    }
    /// A later step's candidates derived from the answer already given -
    /// what push's tag row needs (a tag, then where to send it).
    fn derived_items(_env: &FakeEnv, answers: &[String]) -> Vec<String> {
        vec![format!("{}-remote", answers[0])]
    }
    fn submit_derived(
        _env: &FakeEnv,
        _target: &Option<u32>,
        _opts: &Options,
        answers: &[String],
    ) -> Result<(), FakeErr> {
        if answers == ["apple", "apple-remote"] {
            Ok(())
        } else {
            Err(FakeErr)
        }
    }

    const TWO_STEPS: &[Step<FakeEnv>] = &[
        Step {
            prompt: "first:",
            items: Some(first_items),
            initial: None,
            prompt_for: None,
            answered_by: None,
            choices: None,
        },
        Step {
            prompt: "second:",
            items: None,
            initial: None,
            prompt_for: None,
            answered_by: None,
            choices: None,
        },
    ];
    const DERIVED_STEPS: &[Step<FakeEnv>] = &[
        Step {
            prompt: "first:",
            items: Some(first_items),
            initial: None,
            prompt_for: None,
            answered_by: None,
            choices: None,
        },
        Step {
            prompt: "second:",
            items: Some(derived_items),
            initial: None,
            prompt_for: None,
            answered_by: None,
            choices: None,
        },
    ];

    const STEP_ACTIONS: &[TransientAction<FakeEnv, Option<u32>, FakeErr>] = &[
        TransientAction {
            key: "m",
            group: "Test",
            help: "Two steps",
            available: |_| true,
            enabled: |_| true,
            command: Command::Steps {
                steps: TWO_STEPS,
                on_submit: submit_steps,
            },
        },
        TransientAction {
            key: "d",
            group: "Test",
            help: "Derived second step",
            available: |_| true,
            enabled: |_| true,
            command: Command::Steps {
                steps: DERIVED_STEPS,
                on_submit: submit_derived,
            },
        },
    ];

    #[test]
    fn a_two_step_action_collects_both_answers_before_it_runs() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, STEP_ACTIONS);
        assert!(matches!(t.handle_key(&FakeEnv, key('m')), Outcome::None));
        let view = t.input_view().expect("the first step is open");
        assert_eq!(view.prompt, "first:");
        assert_eq!(
            view.candidates.expect("a picker step").matches,
            vec!["apple", "apricot"]
        );

        t.handle_key(&FakeEnv, key_code(KeyCode::Down));
        assert!(
            matches!(
                t.handle_key(&FakeEnv, key_code(KeyCode::Enter)),
                Outcome::None
            ),
            "picking is not running"
        );

        let view = t.input_view().expect("the second step opens in its place");
        assert_eq!(view.prompt, "second:");
        assert!(view.candidates.is_none(), "a free-text step lists nothing");
        assert_eq!(
            view.typed, "",
            "the second step starts empty rather than keeping the first answer"
        );
        for c in "hello".chars() {
            t.handle_key(&FakeEnv, key(c));
        }
        assert_eq!(
            run(t.handle_key(&FakeEnv, key_code(KeyCode::Enter)), &FakeEnv),
            Ok(())
        );
        assert!(
            t.input_view().is_none(),
            "the sub-step closes once the row runs"
        );
    }

    #[test]
    fn a_later_steps_candidates_can_depend_on_the_earlier_answer() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, STEP_ACTIONS);
        t.handle_key(&FakeEnv, key('d'));
        t.handle_key(&FakeEnv, key_code(KeyCode::Enter));
        let view = t.input_view().expect("the second step is open");
        assert_eq!(
            view.candidates.expect("a picker step").matches,
            vec!["apple-remote"]
        );
        assert_eq!(
            run(t.handle_key(&FakeEnv, key_code(KeyCode::Enter)), &FakeEnv),
            Ok(())
        );
    }

    #[test]
    fn escape_during_a_later_step_abandons_the_whole_action() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, SWITCHES, STEP_ACTIONS);
        t.handle_key(&FakeEnv, key('m'));
        t.handle_key(&FakeEnv, key_code(KeyCode::Enter));
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::None
        ));
        assert!(
            t.input_view().is_none(),
            "escaping the second step does not fall back to the first"
        );
        // The transient itself is still open, so a further Esc closes it.
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::Close
        ));
    }

    /// Chords that differ only in their *prefix* are different arguments.
    ///
    /// `Options` used to key by a chord's last character, which made the
    /// log popup's `-S` and `=S` one argument - harmless only while `=S`
    /// stayed dim - and would have made `magit-patch-create`'s `C-m d r`
    /// and `C-m r` the same one, which is not harmless at all.
    const COLLIDING_SWITCHES: &[Switch] = &[
        Switch {
            key: "-S",
            label: "search occurrences",
            enabled: true,
            group: "Arguments",
        },
        Switch {
            key: "=S",
            label: "show signatures",
            enabled: true,
            group: "Arguments",
        },
    ];

    #[test]
    fn two_chords_sharing_a_last_character_are_different_arguments() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, COLLIDING_SWITCHES, ACTIONS);

        t.handle_key(&FakeEnv, key('-'));
        t.handle_key(&FakeEnv, key('S'));

        assert!(t.options().contains("-S"));
        assert!(!t.options().contains("=S"), "the other is untouched");

        t.handle_key(&FakeEnv, key('='));
        t.handle_key(&FakeEnv, key('S'));
        assert!(t.options().contains("-S"), "and still is");
        assert!(t.options().contains("=S"));
    }

    /// Magit binds seven of `magit-patch-create`'s arguments behind `RET`,
    /// which it writes `C-m` - so a chord is a *sequence*, and one that is
    /// only a prefix so far waits for the rest exactly as a half-typed
    /// action key does.
    const RET_SWITCHES: &[Switch] = &[
        Switch {
            key: "C-m r",
            label: "RFC subject prefix",
            enabled: true,
            group: "Patch arguments",
        },
        Switch {
            key: "C-m d r",
            label: "Insert range-diff",
            enabled: true,
            group: "Patch arguments",
        },
    ];

    #[test]
    fn a_chord_can_take_more_than_two_keystrokes() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, RET_SWITCHES, ACTIONS);

        // RET alone is a prefix of both, so nothing resolves yet.
        t.handle_key(&FakeEnv, key_code(KeyCode::Enter));
        assert!(!t.options().contains("C-m r"));
        // `r` completes the shorter one outright - an exact match wins
        // over a longer chord it merely prefixes.
        t.handle_key(&FakeEnv, key('r'));
        assert!(t.options().contains("C-m r"));
        assert!(!t.options().contains("C-m d r"));

        // And the three-keystroke one, whose middle key resolves nothing.
        t.handle_key(&FakeEnv, key_code(KeyCode::Enter));
        t.handle_key(&FakeEnv, key('d'));
        assert!(!t.options().contains("C-m d r"), "still incomplete");
        t.handle_key(&FakeEnv, key('r'));
        assert!(t.options().contains("C-m d r"));
        assert!(t.options().contains("C-m r"), "the first is untouched");
    }

    /// Esc drops a half-typed chord before it closes the popup, for a
    /// three-keystroke one as for `-`.
    #[test]
    fn esc_drops_a_half_typed_chord_first() {
        let mut t: Transient<FakeEnv, Option<u32>, FakeErr> =
            Transient::new(None, RET_SWITCHES, ACTIONS);

        t.handle_key(&FakeEnv, key_code(KeyCode::Enter));
        t.handle_key(&FakeEnv, key('d'));
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::None
        ));
        assert!(matches!(
            t.handle_key(&FakeEnv, key_code(KeyCode::Esc)),
            Outcome::Close
        ));
    }
}
