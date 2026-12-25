use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

use wagit_view::node::Node;

use crate::keymap::{Keymap, default_keymap};
use crate::log_buffer::LogBuffer;
use crate::modal::Modal;
use crate::transient::Flow;

/// What the bottom row has to say. Cleared by the next keypress, the way
/// Emacs' echo area is - a message stays put until you do something else,
/// rather than timing out or needing dismissal.
///
/// Crate-internal, like `Modal`: it reaches the outside as
/// `wagit_view::StatusLine`, through `view()`.
#[derive(Default)]
pub(crate) enum Status {
    #[default]
    Idle,
    Message(String),
    Error(String),
}
use crate::outline::{self, Outline};

/// Declares [`Buffer`] and [`Buffer::ALL`] from one list.
///
/// A macro because the two must not diverge, and nothing else can promise
/// that: `ALL` is what `G` walks, a `match` cannot enumerate itself, and a
/// variant left out of a hand-written list is a buffer nobody refreshes -
/// silently, which is the failure this whole area was fixed for. A test
/// cannot close it either; the obvious one iterates `ALL` and so asserts a
/// tautology. Emitting both from the same tokens is the only version where
/// forgetting is impossible rather than merely noticed.
macro_rules! buffers {
    ($( $(#[$meta:meta])* $name:ident ),+ $(,)?) => {
        /// Which buffer is on screen. Magit's status and log are separate
        /// buffers you switch between; wagit has one pane, so "which
        /// buffer" is this.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub(crate) enum Buffer {
            $( $(#[$meta])* $name, )+
        }

        impl Buffer {
            /// Every buffer kind, for the one operation that visits all of
            /// them: `G` (`magit-refresh-all`).
            pub(crate) const ALL: &'static [Buffer] = &[ $( Buffer::$name, )+ ];
        }
    };
}

buffers! {
    Status,
    Log,
    /// Magit's `$`: every `git` wagit ran, with its output.
    Process,
    /// A diff - magit's `magit-diff-mode`, and its `magit-revision-mode`
    /// subtype for a commit in full. `RET` on a commit row opens the
    /// latter.
    Diff,
    /// Magit's `magit-cherry-mode`, opened by `Y`: the commits one branch
    /// has that another does not.
    Cherry,
    /// Magit's `magit-refs-mode`, opened by `y`: branches and tags, each
    /// compared against one focus ref.
    Refs,
    /// Magit's `magit-reflog-mode`, opened by the log popup's `r`/`O`/`H`.
    Reflog,
    /// Magit's `magit-stashes-mode`, opened by the stash popup's `l`. It
    /// derives from `magit-reflog-mode` and is not that buffer - see
    /// `crate::stashes_buffer`.
    Stashes,
    /// `*magit-shortlog*`, opened by `l s`'s two rows. The one buffer here
    /// that is not a section outline - see `crate::log_buffer::ShortlogBuffer`.
    Shortlog,
    /// Magit's `magit-submodule-list-mode`, opened by the submodule
    /// popup's `l` - see `crate::submodule_list_buffer`.
    Submodules,
    /// Magit's `magit-log-select-mode`: a log you navigate and pick a
    /// commit from, opened by a row that needs one. It *derives* from
    /// `magit-log-mode` and keeps every one of its bindings - see
    /// `crate::log_buffer::LogSelectBuffer`.
    LogSelect,
}

mod context;
pub(crate) mod dispatch;
mod git_actions;
mod view;

pub struct App {
    service: Box<dyn GitService>,
    snapshot: wagit_domain::types::RepoSnapshot,
    /// Rows, cursor and fold state. Owns no git access of its own - see
    /// `crate::outline`.
    outline: Outline,
    /// `magit--right-margin-config` for the status buffer - the field
    /// `margin_for`'s own comment named as where this state would go once
    /// `L` could reach it (#166). Unlike every other buffer's margin,
    /// this one is never re-seeded on an "open": the status buffer is
    /// never reconstructed the way `l l` rebuilds the log, so there is no
    /// carry-over question here at all - it simply persists on `App` for
    /// the life of the session, matching `permanent-local`'s effect by
    /// construction rather than by a `carry_margin` call.
    status_margin: crate::margin::MarginState,
    /// The log view, held once opened whether or not it is showing, so
    /// that switching back is a field read rather than a re-read. Opening
    /// the log rebuilds it from a fresh `git log`, which is what magit's
    /// `l l` does too - it refreshes rather than restoring the buffer you
    /// last had.
    ///
    /// `None` until first opened, like `diff` and for a sharper reason
    /// than symmetry: `G` (`magit-refresh-all`) refreshes every buffer
    /// that *exists*, and magit has no buffer here at all until `l`. Held
    /// as a value with an `empty()` default, "never opened" would be a
    /// flag somebody has to remember to set - and a buffer whose refresh
    /// was silently skipped is exactly the failure this codebase keeps
    /// finding. `Option` makes it unforgettable: there is nothing to
    /// refresh because there is nothing there.
    log: Option<LogBuffer>,
    /// The refs buffer's rows, held once opened. It has a query of its own
    /// (which ref everything is compared against) that `g` re-runs -
    /// which is also why a never-opened one must not be refreshed: its
    /// focus would be the empty string.
    refs: Option<crate::refs_buffer::RefsBuffer>,
    /// The cherry buffer's rows, held once opened - it too has a query of
    /// its own (head and upstream) that `g` re-runs, and that a
    /// never-opened buffer has no answer for.
    cherry: Option<crate::cherry_buffer::CherryBuffer>,
    /// The reflog buffer, held once opened - `Option` for the same reason
    /// the three above are: `G` refreshes what exists, and a never-opened
    /// one has no refname to re-read.
    reflog: Option<crate::reflog_buffer::ReflogBuffer>,
    /// The stashes buffer, held once opened - `Option` for the same reason
    /// as the four above, though its query is the fixed `refs/stash`: `G`
    /// refreshes what exists, and a buffer never opened is not one of
    /// them.
    stashes: Option<crate::stashes_buffer::StashesBuffer>,
    /// The modules-list buffer, held once opened - `Option` for the same
    /// reason as the buffers above: `G` refreshes what exists, and a
    /// never-opened one has no module list to re-read.
    submodules: Option<crate::submodule_list_buffer::SubmoduleListBuffer>,
    /// `magit-log-select-mode`'s buffer, present only while a row is
    /// waiting for a commit to be chosen. `Option` for the reason the
    /// buffers above are: `G` refreshes what exists, and there is nothing
    /// to re-read when no selection is pending.
    log_select: Option<crate::log_buffer::LogSelectBuffer>,
    active: Buffer,
    /// The `$` buffer's rows. Entries are re-read from the service each
    /// time it opens, since anything you do adds to them.
    process: crate::log_buffer::ProcessBuffer,
    shortlog: crate::log_buffer::ShortlogBuffer,
    /// The diff buffer, present only while one is open - unlike the log
    /// and process buffers, which are held whether showing or not. There
    /// is nothing to hold onto: it is built from one read and discarded
    /// when `q` buries it.
    diff: Option<crate::diff_buffer::DiffBuffer>,
    /// `magit-diff-refine-hunk`, which `D t` flips. Session-wide rather
    /// than per buffer: magit's is a global option, and its
    /// `magit-diff-toggle-refine-hunk` setq's that variable rather than a
    /// buffer-local one - unlike the margin settings, which are per buffer.
    refine_hunks: bool,
    /// `wagit.syntax` (#179), read once at start. Not a magit variable.
    syntax_highlight: bool,
    /// `(get 'magit-log-mode 'magit-log-current-arguments)` and its diff
    /// twin - the session default `L s`/`D s` write and the `l`/`d`
    /// prefixes read back.
    ///
    /// Clause **3** of `magit-log--get-value`/`magit-diff--get-value`.
    /// `Option` rather than a value because the clause is
    /// `plist-member`: the property is either set or absent, and an
    /// absent one falls through to the table's own defaults (clause 5)
    /// rather than to an empty argument set.
    ///
    /// Held as [`crate::transient::Options`] rather than as `LogArgs`
    /// because magit stores the raw `transient-args` list - the popup's
    /// own value, not the read's parameters - and round-tripping through
    /// the typed args would put a lossy step in the middle of a
    /// verbatim one.
    ///
    /// Session-scoped and never written to disk: that is the whole of
    /// what separates `s` from `w` beside it, which reaches
    /// `transient-save-values` and is the row wagit's
    /// no-configuration rule actually rules out.
    log_defaults: Option<crate::transient::Options>,
    /// One entry per mode, because magit's is one property per mode
    /// *symbol*: `magit-show-commit--arguments` reads
    /// `magit-revision-mode`'s and `magit-stash-show` reads
    /// `magit-stash-mode`'s, so a default set from a plain diff buffer
    /// must not reach either. A missing key is clause 3 not firing.
    diff_defaults:
        std::collections::HashMap<crate::diff_buffer::DiffMode, crate::transient::Options>,
    modal: Option<Modal>,
    /// Popups suspended behind [`App::modal`], outermost first - transient's
    /// own `transient--stack`.
    ///
    /// A prefix invoked from a prefix **stacks** rather than replaces:
    /// transient's suffix dispatch sends a prefix suffix to
    /// `transient--do-stack` (or `transient--do-recurse`, which is the
    /// same call) in every arm, and `transient-quit-one` is documented as
    /// "Exit the current transients, *returning to outer transient, if
    /// any*". `transient--do-replace`, the one that does not push, is not
    /// what a sub-prefix gets.
    ///
    /// Only a *transient* stacks. A prompt or a confirmation is a read
    /// inside a suffix, and by the time one runs magit's transient has
    /// already exited - so aborting it lands in the buffer, which is what
    /// replacing the modal already does.
    modal_parents: Vec<Modal>,
    keymap: Keymap,
    /// What the renderer measured on the last frame - the page size for
    /// outline and modal paging alike.
    metrics: wagit_view::Metrics,
    status: Status,
    /// A row chosen but not yet run, with the popup's name for the message
    /// it will produce. The composition root takes it, dispatches it, and
    /// hands back the result - see `take_job`/`job_finished`.
    /// A worktree the session should re-open at, for the composition root
    /// to act on. Parked rather than acted on here for the same reason
    /// `pending_job` is: opening a `Repository` belongs to the root, and
    /// `wagit-app` names only a path.
    pending_reopen: Option<std::path::PathBuf>,
    /// `M P`'s remote and the stale refspecs found for it, parked across
    /// the question that follows. Empty for the all-stale prompt, which
    /// replaces or removes rather than pruning a list.
    pub(crate) pending_prune_refspecs: Option<(String, Vec<wagit_domain::refspec::Stale>)>,
    /// `t p`'s remote and what it found there, parked across the two
    /// questions `magit-tag-prune` asks about it. Both carry magit's
    /// `'noabort`, so declining one still asks the other - which is what
    /// makes this a parked plan rather than a single confirmation.
    pub(crate) pending_tag_prune: Option<(String, wagit_domain::tag::Prune)>,
    /// `r i`/`r m`/`r w`/`r k` between one of
    /// `magit-rebase-interactive-assert`'s questions and its answer. A
    /// `Modal::Confirm` carries no `Ctx`, so the commit, the action and
    /// the popup's arguments wait here. `A h`'s conditional second read
    /// used the same shape until it became
    /// [`crate::modal::PromptCtx::Cherry`]; this one stays because the
    /// ladder spans several modals rather than riding on one.
    pub(crate) pending_rebase: Option<crate::app::dispatch::PendingRebase>,
    /// `magit--rebase-public-edit-confirmed`: the rebase now running
    /// already asked the published-commits question and got an answer, so
    /// `r r` does not ask its own.
    ///
    /// Magit keys a *list* by worktree because one Emacs session spans
    /// repositories; a wagit session is one repository, so the same fact
    /// is one flag. Not persisted there either - a `defvar` that resets
    /// with the session, which a field of `App` matches exactly.
    pub(crate) rebase_public_edit_confirmed: bool,
    /// `?`'s own `q` row (`magit-mode-bury-buffer`) burying the *status*
    /// buffer, which ends the session.
    ///
    /// **Not the same shape as the three `pending_*` fields above**, despite
    /// the name: those cross a boundary with no return path at all -
    /// `pending_reopen`/`pending_job` into the composition root (`wagit-app`
    /// cannot name a `Repository`), and the accumulators across *several
    /// modals*, one answer refining a plan a later one carries out. This one is set and taken inside a single
    /// `handle_key`, purely because the modal path is `Result<(), GitError>`
    /// and so has nowhere to put a `Flow`. Threading `Result<Flow, _>` out
    /// instead would touch all sixteen `app/dispatch/*` signatures and the
    /// router's ~35 arms for the sake of one row, which is why it doesn't.
    ///
    /// Consumed in `dispatch_key`, deliberately *before* its `?` - see the
    /// note there.
    pending_quit: bool,
    /// Emacs' `current-prefix-arg`, armed by `C-u` and spent by the next
    /// command (#123).
    ///
    /// **Boolean, not a number.** #112 read all twelve rows that cite this
    /// capability and every one only ever tests `current-prefix-arg` for
    /// non-nil, so an accumulator would be machinery with no reader.
    ///
    /// Not a `pending_*` field despite the shape, and the distinction is
    /// the same one drawn for the four that are: those are
    /// accumulators mutated across several modals, where this is spent by
    /// the very next keypress and belongs to no modal at all. A row that
    /// needs it *after* its prompt is answered copies it onto the modal as
    /// a `PromptCtx`, which is what ADR 0006 is for.
    prefix_arg: bool,
    pending_job: Option<(
        crate::transient::Job<dyn GitService, GitError>,
        &'static str,
    )>,
    /// The same, for a row that opens an editor - see
    /// `crate::transient::Command::Terminal`. A separate slot rather than a
    /// flag on `pending_job` because the two are run in genuinely different
    /// ways: one on a worker while the loop keeps painting, the other on
    /// the main thread with the screen given up entirely.
    pending_terminal_job: Option<(
        crate::transient::Job<dyn GitService, GitError>,
        &'static str,
    )>,
}

/// `magit-log--get-value`/`magit-diff--get-value`'s clause order - the
/// same five-clause cascade magit writes twice, written once here.
///
/// A free function rather than a method: it reads no session state, and
/// taking `&self` would say it did. What it *is* responsible for is the
/// ordering - `showing` outranks `session`, clause 1 over clause 3 -
/// which is the half a mutation can tell apart, and is pinned by
/// `the_showing_buffer_outranks_the_session_default` rather than left to
/// read correctly.
///
/// **The subtle half lives at the call sites, not here.** Which buffer
/// counts as "showing" is the clause-1 predicate, and it differs between
/// the two prefixes: `Buffer::Log`, against `Buffer::Diff` *and*
/// `DiffSubject::Plain`. See `App::open_log_menu` and
/// `App::open_diff_transient`, which carry that argument each.
///
/// `session` is clause **3**. Clause **4** reads `transient-values`,
/// which only a `w` row writes and wagit never does. Clause **5** is the
/// table's own `DEFAULTS`, which is what `None` means here - the popup
/// builder applies it, so it stays declared in exactly one place.
fn prefix_options(
    showing: Option<crate::transient::Options>,
    session: Option<&crate::transient::Options>,
) -> Option<crate::transient::Options> {
    showing.or_else(|| session.cloned())
}

impl App {
    /// Uses the built-in default keymap - real usage loads the user's config
    /// file instead via `with_keymap`.
    pub fn new(service: Box<dyn GitService>) -> Result<Self, GitError> {
        Self::with_keymap(service, default_keymap())
    }

    /// No repo path parameter: `service` is already scoped to one repo (see
    /// `GitService`'s doc comment), so `App` has nothing to do with a path.
    /// Reports a config naming actions that do not exist, once, at
    /// startup - see [`Keymap::ignored`]. It lands in the status row
    /// because that is where wagit says things; stderr would be printed
    /// and then hidden behind the alternate screen, and the composition
    /// root cannot reach `report_error`, the session's contract being
    /// `handle_key`, `view()` and construction.
    ///
    /// Reddened rather than shown as a message: a config that binds
    /// nothing is a defect in the user's setup, not information. Written
    /// as one line per entry because the status row truncates rather than
    /// wrapping, and grows only for newline-separated lines.
    pub fn with_keymap(service: Box<dyn GitService>, keymap: Keymap) -> Result<Self, GitError> {
        let snapshot = crate::snapshot::build_snapshot(service.as_ref())?;
        let outline = Outline::new(&snapshot);
        let syntax_highlight = service
            .config_string("wagit.syntax")
            .is_some_and(|v| matches!(v.trim(), "true" | "on" | "1" | "yes"));
        Ok(App {
            service,
            snapshot,
            outline,
            status_margin: crate::margin::MarginState::status(),
            log: None,
            refs: None,
            cherry: None,
            reflog: None,
            stashes: None,
            submodules: None,
            log_select: None,
            active: Buffer::Status,
            process: crate::log_buffer::ProcessBuffer::default(),
            diff: None,
            refine_hunks: true,
            syntax_highlight,
            log_defaults: None,
            diff_defaults: std::collections::HashMap::new(),
            modal: None,
            modal_parents: Vec::new(),
            shortlog: crate::log_buffer::ShortlogBuffer::default(),
            metrics: Default::default(),
            status: if keymap.ignored.is_empty() {
                Status::default()
            } else {
                let mut lines = vec![format!(
                    "{} keymap {} named no action that exists and {} ignored:",
                    keymap.ignored.len(),
                    if keymap.ignored.len() == 1 {
                        "entry"
                    } else {
                        "entries"
                    },
                    if keymap.ignored.len() == 1 {
                        "was"
                    } else {
                        "were"
                    },
                )];
                lines.extend(keymap.ignored.iter().map(|name| format!("  {name}")));
                Status::Error(lines.join("\n"))
            },
            keymap,
            pending_reopen: None,
            pending_tag_prune: None,
            pending_prune_refspecs: None,
            pending_rebase: None,
            rebase_public_edit_confirmed: false,
            pending_quit: false,
            prefix_arg: false,
            pending_job: None,
            pending_terminal_job: None,
        })
    }

    /// Re-points the session at another worktree's repository.
    ///
    /// Swaps the service in place rather than rebuilding `App`, so the
    /// keymap (moved in at construction) survives without the composition
    /// root having to clone it back out. **Every buffer resets** - each one
    /// describes the *old* repository, and magit likewise gives you a fresh
    /// status buffer for the worktree you visit rather than carrying the
    /// previous one's views across.
    ///
    /// Magit gets that scoping for free and wagit has to do it here: its
    /// `magit-mode-get-buffers` is `(equal magit--default-directory
    /// topdir)`, so a buffer belonging to the repository you left is
    /// invisible to `J` and `G` by construction. wagit holds one set of
    /// fields for the whole session, which makes this function the only
    /// place that scoping can happen - and a field left out of it is not a
    /// cosmetic staleness but a *cross-repository* one. An arch-review
    /// found `stashes`, `submodules` and `shortlog` missing here and
    /// demonstrated the sharp end: `z l`, `q`, re-point, then `J` back to
    /// the parked Stashes buffer listed the old repository's stashes, where
    /// `a`/`p`/`k` would run `git stash apply stash@{N}` - an index
    /// resolved against one repository, applied in another.
    ///
    /// So: when a buffer field is added to `App`, it must be cleared here.
    /// The compiler cannot catch an omission (these are assignments, not a
    /// match), which is what `reopening_leaves_no_buffer_of_the_old_
    /// repository_behind` in `tests/popups.rs` is for.
    pub fn reopen(&mut self, service: Box<dyn GitService>) -> Result<(), GitError> {
        let snapshot = crate::snapshot::build_snapshot(service.as_ref())?;
        self.outline = Outline::new(&snapshot);
        self.snapshot = snapshot;
        self.service = service;
        self.log = None;
        self.refs = None;
        self.cherry = None;
        self.reflog = None;
        self.stashes = None;
        self.submodules = None;
        self.process = crate::log_buffer::ProcessBuffer::default();
        self.shortlog = crate::log_buffer::ShortlogBuffer::default();
        self.diff = None;
        self.modal = None;
        self.active = Buffer::Status;
        // Buffer-specific state, reset with the rest of it (#166) - a
        // different repository's status buffer is a different buffer in
        // magit, not this one re-pointed, so its margin starts at the
        // `magit-status-margin` default rather than carrying over.
        self.status_margin = crate::margin::MarginState::status();
        Ok(())
    }

    /// The buffer currently on screen. Every cursor, fold and dispatch
    /// operation goes through this rather than naming `self.outline`, which
    /// is what lets the whole `KEYMAP_ACTIONS` table work unchanged in the
    /// log buffer - magit's log carries the full command set for the same
    /// reason: it is not a special mode, just another section buffer.
    pub(crate) fn active_outline(&self) -> &Outline {
        match self.active {
            Buffer::Status => &self.outline,
            Buffer::Log => &self.log().outline,
            Buffer::Refs => &self.refs().outline,
            Buffer::Cherry => &self.cherry().outline,
            Buffer::Reflog => &self.reflog().outline,
            Buffer::Stashes => &self.stashes().outline,
            Buffer::Submodules => &self.submodules().outline,
            Buffer::Process => &self.process.outline,
            Buffer::Shortlog => &self.shortlog.outline,
            Buffer::LogSelect => &self.log_select().log.outline,
            Buffer::Diff => &self.diff().outline,
        }
    }

    /// The log, refs and cherry buffers, each present once opened. Same
    /// invariant as `diff` below and enforced the same way: whatever
    /// switches `active` to one of them builds it first, so reaching for
    /// it while it is showing cannot fail. Callers that run *without* a
    /// buffer showing - `G`, which refreshes whatever exists - go through
    /// the `Option` directly instead.
    pub(crate) fn shortlog(&self) -> &crate::log_buffer::ShortlogBuffer {
        &self.shortlog
    }

    /// Opens `l s`'s output buffer over whatever is showing.
    pub(crate) fn open_shortlog_buffer(&mut self, text: &str, subject: String) {
        self.shortlog = crate::log_buffer::ShortlogBuffer::open(text, subject);
        self.active = Buffer::Shortlog;
    }

    pub(crate) fn log(&self) -> &LogBuffer {
        self.log.as_ref().expect("the log buffer is open")
    }

    pub(crate) fn log_mut(&mut self) -> &mut LogBuffer {
        self.log.as_mut().expect("the log buffer is open")
    }

    pub(crate) fn log_select(&self) -> &crate::log_buffer::LogSelectBuffer {
        self.log_select.as_ref().expect("the select buffer is open")
    }

    pub(crate) fn log_select_mut(&mut self) -> &mut crate::log_buffer::LogSelectBuffer {
        self.log_select.as_mut().expect("the select buffer is open")
    }

    pub(crate) fn refs(&self) -> &crate::refs_buffer::RefsBuffer {
        self.refs.as_ref().expect("the refs buffer is open")
    }

    pub(crate) fn refs_mut(&mut self) -> &mut crate::refs_buffer::RefsBuffer {
        self.refs.as_mut().expect("the refs buffer is open")
    }

    pub(crate) fn cherry(&self) -> &crate::cherry_buffer::CherryBuffer {
        self.cherry.as_ref().expect("the cherry buffer is open")
    }

    pub(crate) fn cherry_mut(&mut self) -> &mut crate::cherry_buffer::CherryBuffer {
        self.cherry.as_mut().expect("the cherry buffer is open")
    }

    pub(crate) fn reflog(&self) -> &crate::reflog_buffer::ReflogBuffer {
        self.reflog.as_ref().expect("the reflog buffer is open")
    }

    pub(crate) fn reflog_mut(&mut self) -> &mut crate::reflog_buffer::ReflogBuffer {
        self.reflog.as_mut().expect("the reflog buffer is open")
    }

    /// The showing buffer's own `magit--right-margin-config`, or `None`
    /// where `magit--right-margin-option` answers nil.
    ///
    /// **Which buffer, not which popup.** magit's three margin suffixes
    /// all mutate the buffer-local `magit--right-margin-config`, so they
    /// edit whatever buffer they were invoked over - which is why one
    /// popup serves four buffers here rather than four popups serving one
    /// each.
    ///
    /// The status buffer's `L` is `magit-log-refresh` too, and reaches
    /// this via `Modal::LogRefresh`'s own `[Margin]` group rather than
    /// `Modal::MarginSettings` - both edit a `MarginState` through this
    /// one accessor either way (#166).
    pub(crate) fn active_margin_mut(&mut self) -> Option<&mut crate::margin::MarginState> {
        match self.active {
            Buffer::Log => Some(&mut self.log_mut().margin),
            // `magit-log-select-margin`, on the `LogBuffer` the selection
            // holds rather than a field of its own - the same one
            // `margin_for` already reads for rendering.
            Buffer::LogSelect => Some(&mut self.log_select_mut().log.margin),
            Buffer::Refs => Some(&mut self.refs_mut().margin),
            Buffer::Reflog => Some(&mut self.reflog_mut().margin),
            Buffer::Stashes => Some(&mut self.stashes_mut().margin),
            Buffer::Cherry => Some(&mut self.cherry_mut().margin),
            Buffer::Status => Some(&mut self.status_margin),
            Buffer::Process | Buffer::Shortlog | Buffer::Diff | Buffer::Submodules => None,
        }
    }

    /// The status buffer's own margin, for `margin_for`'s render read -
    /// `Copy`, so a plain value back is simpler than a reference into a
    /// field that view-building code never needs to mutate.
    pub(crate) fn status_margin(&self) -> crate::margin::MarginState {
        self.status_margin
    }

    /// Carry a buffer's margin across a re-open, which is what
    /// `(put 'magit--right-margin-config 'permanent-local t)`
    /// (magit-margin.el:57) buys.
    ///
    /// Every one of these buffers is *re-read* rather than reconstructed
    /// when you open it again, and magit re-runs the major mode while
    /// doing so - `magit-setup-buffer-internal` reuses the buffer, and
    /// `define-derived-mode` opens with `kill-all-local-variables`. The
    /// `permanent-local` put is exactly what survives that, so a margin
    /// turned on stays on.
    ///
    /// **`None` means there was no previous buffer**, and the fresh
    /// default stands - a first open takes the `magit-*-margin` defcustom,
    /// as magit's own buffer-local does when it is first set.
    ///
    /// The refs buffer is where forgetting this bites hardest: its margin
    /// ships hidden, so `L` `L` is the only way to get one and re-opening
    /// threw it away. Its neighbouring `counts` already carried over for
    /// the identical reason.
    fn carry_margin(
        previous: Option<crate::margin::MarginState>,
        fresh: &mut crate::margin::MarginState,
    ) {
        if let Some(previous) = previous {
            *fresh = previous;
        }
    }

    pub(crate) fn stashes(&self) -> &crate::stashes_buffer::StashesBuffer {
        self.stashes.as_ref().expect("the stashes buffer is open")
    }

    pub(crate) fn stashes_mut(&mut self) -> &mut crate::stashes_buffer::StashesBuffer {
        self.stashes.as_mut().expect("the stashes buffer is open")
    }

    pub(crate) fn submodules(&self) -> &crate::submodule_list_buffer::SubmoduleListBuffer {
        self.submodules
            .as_ref()
            .expect("the modules-list buffer is open")
    }

    pub(crate) fn submodules_mut(
        &mut self,
    ) -> &mut crate::submodule_list_buffer::SubmoduleListBuffer {
        self.submodules
            .as_mut()
            .expect("the modules-list buffer is open")
    }

    /// The open diff buffer. `active` is only ever `Diff` while one
    /// exists - whatever opens it builds it before switching - so this is
    /// an invariant rather than a case to handle.
    pub(crate) fn diff(&self) -> &crate::diff_buffer::DiffBuffer {
        self.diff
            .as_ref()
            .expect("the diff buffer is only active once opened")
    }

    fn active_outline_mut(&mut self) -> &mut Outline {
        match self.active {
            Buffer::Status => &mut self.outline,
            Buffer::Log => &mut self.log_mut().outline,
            Buffer::Refs => &mut self.refs_mut().outline,
            Buffer::Cherry => &mut self.cherry_mut().outline,
            Buffer::Reflog => &mut self.reflog_mut().outline,
            Buffer::Stashes => &mut self.stashes_mut().outline,
            Buffer::Submodules => &mut self.submodules_mut().outline,
            Buffer::Shortlog => &mut self.shortlog.outline,
            Buffer::LogSelect => &mut self.log_select_mut().log.outline,
            Buffer::Process => &mut self.process.outline,
            Buffer::Diff => {
                &mut self
                    .diff
                    .as_mut()
                    .expect("the diff buffer is only active once opened")
                    .outline
            }
        }
    }

    pub(crate) fn buffer(&self) -> Buffer {
        self.active
    }

    pub fn nodes(&self) -> &[Node] {
        self.active_outline().nodes()
    }

    /// The current branch/upstream state, for the status buffer's own
    /// `Head:`/`Merge:`/`Push:`/`Tag:` header lines - the only part of
    /// `self.snapshot` presentation code needs, so this exposes just that
    /// rather than the whole `RepoSnapshot`.
    pub fn branch(&self) -> &wagit_domain::types::Branch {
        &self.snapshot.branch
    }

    pub fn focused_node(&self) -> Option<&Node> {
        self.active_outline().focused_node()
    }

    /// Magit's `q` is `magit-mode-bury-buffer` in every buffer: in the log
    /// it returns to status, and in status it leaves magit. One key, one
    /// concept, different depth in the stack.
    pub(crate) fn bury(&mut self) -> Flow {
        match self.active {
            Buffer::Log
            | Buffer::Process
            | Buffer::Refs
            | Buffer::Cherry
            | Buffer::Reflog
            | Buffer::Stashes
            | Buffer::Submodules
            // `*magit-shortlog*` is a plain buffer with no keymap of
            // magit's own, so `q` there is `quit-window` rather than
            // `magit-mode-bury-buffer` - it leaves the buffer and puts the
            // previous one back, which is what this arm does.
            | Buffer::Shortlog => {
                self.active = Buffer::Status;
                Flow::Continue
            }
            // `q` here is `magit-log-select-quit`, not the ordinary bury:
            // it aborts the *selection*, calling the quit function if one
            // was set and **killing** the buffer either way. wagit's rows
            // set no quit function, so dropping the buffer is the whole of
            // it.
            //
            // **Unobservable rather than equivalent, and the difference
            // matters.** Deleting this line survives the whole suite, but
            // it is not a no-op: a leaked selection really is re-read by
            // every later `G`, since `G` refreshes every buffer that
            // *exists* - the parked-buffer hazard this file already has a
            // bullet about. That extra read is invisible only because
            // `log` sits in `READ_ONLY`, so it never reaches the `$`
            // buffer where a test could see it. Kept because magit
            // `'kill`s the buffer, and because the day `log` stops being a
            // silent read the leak becomes a visible one.
            Buffer::LogSelect => {
                // Where it was opened *from*, not a fixed place: `r` is
                // bound globally, so a selection can be started in the log
                // buffer as easily as in status, and
                // `magit-mode-bury-buffer` restores the previous buffer.
                self.active = self.log_select().return_to;
                self.log_select = None;
                Flow::Continue
            }
            // A diff can be opened from the status buffer or from the log,
            // and magit's bury returns you where you came from rather than
            // to a fixed place.
            Buffer::Diff => {
                self.active = self.diff().return_to;
                self.diff = None;
                Flow::Continue
            }
            Buffer::Status => Flow::Quit,
        }
    }

    /// What one of the diff popup's rows asked for. `u`/`s` are served
    /// from the snapshot wagit already holds - magit re-runs `git diff`
    /// for them, but the answer is the same one the status buffer is
    /// showing, and a second read could only disagree with what is on
    /// screen.
    fn diff_query(
        &mut self,
        tag: u8,
        answers: &[String],
    ) -> Result<crate::diff_buffer::DiffQuery, GitError> {
        use crate::diff_actions::{
            DIFF_PATHS, DIFF_RANGE, DIFF_STAGED, DIFF_UNSTAGED, DIFF_WORKTREE, SHOW_COMMIT,
            SHOW_STASH,
        };
        use crate::diff_buffer::DiffQuery;
        Ok(match tag {
            DIFF_UNSTAGED => DiffQuery::SnapshotUnstaged,
            DIFF_STAGED => DiffQuery::SnapshotStaged,
            DIFF_WORKTREE => DiffQuery::Worktree { rev: None },
            DIFF_RANGE => {
                let spec = answers.first().cloned().unwrap_or_default();
                // Magit reads one range spec, parsed by `magit-range-re`.
                // What a spec that is *not* a range becomes is
                // `range_query`'s business and is stated there - it said
                // the opposite here for one commit, this comment having
                // survived the change that closed it while the doc ninety
                // lines below was edited. One record, not two.
                //
                // Splitting on the *first* `".."` was wrong for `a...b`,
                // which came out as `a` against `.b` and then failed to
                // resolve - `range::parse` reads both separators, and
                // `resolve` gives `...` its merge-base meaning.
                self.range_query(&spec)?
            }
            // `(expand-file-name a)` - magit makes both absolute before
            // handing them to git, so a relative answer means "under the
            // worktree" rather than "under whatever cwd wagit was started
            // in".
            DIFF_PATHS => {
                let [a, b] = answers else {
                    return Err(GitError::Refused("two files are needed".to_string()));
                };
                DiffQuery::NoIndex {
                    a: self.absolute(a),
                    b: self.absolute(b),
                }
            }
            SHOW_COMMIT => DiffQuery::Revision(answers.first().cloned().unwrap_or_default()),
            // The same `DiffQuery` `RET` on a stash row and `z v` both
            // build (#108). All three rows are one magit command -
            // `magit-stash-show`, dumped from the live diff popup - so
            // the buffer has to be one too; `z v`'s own arm already said
            // as much ("so `v` and `RET` cannot drift into two notions of
            // what a stash shows") and this was the route that disagreed.
            //
            // It built `DiffQuery::CommitFiles`, which is `commit_diff`:
            // the commit against its **first parent**. For a stash that
            // is HEAD, and the stash commit's own tree does not hold the
            // untracked files at all - those live only in `^3` - so a
            // `-u` stash silently lost them.
            //
            // The picker is `Match::Exact` over `stash@{N}` candidates,
            // so the parse cannot fail through the UI; a spec that is not
            // one is refused rather than defaulted, since guessing an
            // index would show a different stash than the one named.
            SHOW_STASH => {
                let spec = answers.first().cloned().unwrap_or_default();
                let index = wagit_domain::stash::index_of(&spec)
                    .ok_or_else(|| GitError::Refused(format!("not a stash: {spec}")))?;
                DiffQuery::Stash(index)
            }
            // Every row of the diff popup is matched above, and
            // `DIFF_DWIM` returns before reaching this function - so an
            // unmatched tag is a row wired up without a query, which must
            // fail loudly rather than open an empty diff of nothing
            // against nothing (which is what it did: a `CommitFiles`
            // whose title and rev were both empty).
            //
            // **An equivalent mutant, recorded rather than tested
            // around**: with all eight tags matched there is no input
            // that reaches this, so replacing it with any other query
            // leaves the workspace green. It is `app/dispatch/`'s
            // `unhandled` in spirit but deliberately stronger - that one
            // returns `Ok(())`, a silent no-op in release, where a diff
            // row with no query should say so on the status row.
            other => {
                debug_assert!(false, "diff popup tag {other} has no query");
                return Err(GitError::Refused(format!(
                    "diff popup row {other} is not wired to a query"
                )));
            }
        })
    }

    /// `expand-file-name`, whose `default-directory` in every magit buffer
    /// is the worktree root - so a relative answer to `d p` is relative to
    /// the repository, not to wherever wagit was launched from.
    fn absolute(&self, path: &str) -> String {
        let given = std::path::Path::new(path);
        if given.is_absolute() {
            return path.to_string();
        }
        std::path::Path::new(&self.service.worktree_root())
            .join(given)
            .display()
            .to_string()
    }

    /// A `d r` spec as a query, with `...` resolved through its merge base.
    /// A spec that is not a range at all names one revision, and the body
    /// below says what that becomes and why - stated there rather than
    /// twice, this doc having gone on asserting the tree-to-tree rule the
    /// same commit removed.
    ///
    /// Every named side has to resolve first, and to a *commit*: magit
    /// hashes the range before reading it (`magit-diff-refresh-buffer` ->
    /// `magit-hash-range`, magit-diff.el:2390), and `magit-commit-oid`
    /// signals `"<rev> cannot be dereferenced as a commit"` when one does
    /// not - the same guard, and the same message, `commit_range` already
    /// applies to a root commit's missing `^`. An omitted side is not
    /// checked, matching magit's own `(and beg (magit-commit-oid beg))`:
    /// it stands for `HEAD`, which it never names.
    pub(crate) fn range_query(
        &self,
        spec: &str,
    ) -> Result<crate::diff_buffer::DiffQuery, GitError> {
        let range = wagit_domain::range::parse(spec);
        let named: Vec<&str> = match &range {
            Some(range) => range
                .beg
                .iter()
                .chain(range.end.iter())
                .map(String::as_str)
                .collect(),
            None => vec![spec],
        };
        if let Some(rev) = named.into_iter().find(|rev| !self.service.rev_verify(rev)) {
            return Err(GitError::Refused(format!(
                "{rev} cannot be dereferenced as a commit"
            )));
        }
        // **A bare revision is not a range**, and resolving its missing
        // side to `HEAD` made it one. `git diff <rev>` with no second
        // revision compares against the *working tree*, which is the read
        // `magit-diff-working-tree` performs with `(or rev "HEAD")`
        // (magit-diff.el:1456) - and `magit-diff-range` reaches that same
        // `magit-diff-setup-buffer` call with whatever was typed. So the
        // two rows are one read, and pairing the revision with `HEAD`
        // produced a tree-to-tree diff that silently omitted uncommitted
        // work magit shows.
        let Some(range) = range else {
            return Ok(crate::diff_buffer::DiffQuery::Worktree {
                rev: Some(spec.to_string()),
            });
        };
        let (from, to) = range.resolve(self.service.as_ref())?;
        Ok(crate::diff_buffer::DiffQuery::Range {
            spec: spec.to_string(),
            from,
            to,
        })
    }

    /// Shows `subject` in the diff buffer, remembering the buffer to bury
    /// back to. Every diff entry point goes through here - `RET` on a
    /// commit, and (once it exists) each row of the diff popup - so there
    /// is one place that knows what "open a diff" means.
    pub(crate) fn open_diff_buffer(
        &mut self,
        query: crate::diff_buffer::DiffQuery,
    ) -> Result<(), GitError> {
        let args = self.visit_args(query.mode());
        let args = self.command_args(&query, args);
        self.open_diff_buffer_with(query, args)
    }

    /// The argument massaging `magit-stash-show` and `magit-show-commit`
    /// do in their **own interactive specs**, rather than in the cascade.
    ///
    /// That distinction is the whole reason this is a function: an
    /// interactive spec runs on every interactive invocation, the diff
    /// popup's own rows included - where `magit-diff-arguments` has
    /// already short-circuited to `(transient-args 'magit-diff)` and no
    /// cascade runs at all. So `d t` and `d c` reach these rules just as
    /// `RET` does. `magit-diff-refresh`'s `g` does **not**: it assigns
    /// `magit-buffer-diff-args` and refreshes, reaching neither command,
    /// which is why this is not folded into `open_diff_buffer_with`.
    ///
    /// wagit applied both rules on the `RET` route alone until an
    /// arch-review read the specs; `d t` opened a stash carrying the
    /// popup's `--stat`, and `d c` in a log buffer kept a `--` magit
    /// discards while dropping the limit magit imposes.
    pub(crate) fn command_args(
        &self,
        query: &crate::diff_buffer::DiffQuery,
        mut args: wagit_domain::types::DiffArgs,
    ) -> wagit_domain::types::DiffArgs {
        let mode = query.mode();
        // `magit-stash-show`'s `(delete "--stat" args)`, applied to
        // whatever reached it - so a stash never opens with a diffstat,
        // even when `magit-stash-mode`'s property carries one (which
        // `D -s s` in a stash buffer really can put there) or the popup
        // does (which its defaults do).
        //
        // Belt and braces with `DiffMode::Stash`'s clause-5 default,
        // which omits `--stat` too, and the redundancy is magit's. The
        // *mode default* half is the one no mutation can catch alone -
        // clause 5 is only reached when nothing has been written, and
        // then this line fires as well. This line is catchable on its
        // own, by writing that property with `--stat` on first, which
        // `a_stash_visit_strips_a_stat_written_into_its_own_default`
        // does.
        //
        // **Matched on the query, not the mode.** Every route to
        // `magit-stash-show` - `RET` on a stash row, `z v` and `d t` -
        // builds `DiffQuery::Stash` (#108), so one arm covers the command
        // the deletion belongs to.
        if matches!(query, crate::diff_buffer::DiffQuery::Stash(_)) {
            args.stat = false;
        }
        // `magit-show-commit--arguments`' second half, which is not
        // about arguments at all: from a **log buffer** the revision
        // inherits the *log's* file limit and discards whatever else
        // reached it, unless `--follow` is on - a `--follow` log's paths
        // trace a rename rather than filter, and
        // `magit-revision-filter-files-on-follow` is nil. Outside a log
        // buffer the clause takes `diff-files`, the cascade's own answer,
        // which is what `args` already carries.
        if mode == crate::diff_buffer::DiffMode::Revision && self.active == Buffer::Log {
            let log = self.log();
            args.paths = if log.args.follow {
                Vec::new()
            } else {
                log.args.paths.clone()
            };
        }
        args
    }

    /// The same, with the arguments to read it under - `d`'s `-U` on the
    /// way in, and `D`'s on a re-read.
    pub(crate) fn open_diff_buffer_with(
        &mut self,
        query: crate::diff_buffer::DiffQuery,
        args: wagit_domain::types::DiffArgs,
    ) -> Result<(), GitError> {
        let subject =
            crate::diff_buffer::resolve(self.service.as_ref(), &self.snapshot, &query, &args)?;
        // `return_to` is where `q` buries back to, so a re-read of a diff
        // that is already showing must not record the diff buffer itself.
        let return_to = match &self.diff {
            Some(diff) if self.active == Buffer::Diff => diff.return_to,
            _ => self.active,
        };
        self.diff = Some(crate::diff_buffer::DiffBuffer::open(
            subject, query, args, return_to,
        ));
        self.active = Buffer::Diff;
        Ok(())
    }

    /// Magit's `y`, `magit-show-refs`.
    /// Magit's `Y`, `magit-cherry` - a plain command, so it reads its two
    /// branches through a bare prompt rather than a popup.
    pub fn open_cherry_prompt(&mut self) {
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::cherry_actions::CHERRY_STEPS,
            crate::dispatch_actions::OPEN_CHERRY,
            crate::modal::PromptCtx::None,
        ));
    }

    /// Opens the reflog buffer for one ref - the log popup's `r`, `O` and
    /// `H` all land here, differing only in which ref they resolved.
    pub fn open_reflog_buffer(&mut self, refname: String) -> Result<(), GitError> {
        let entries = self
            .service
            .reflog_entries(&refname, Some(crate::log_actions::REFLOG_LIMIT))?;
        let previous = self.reflog.as_ref().map(|buffer| buffer.margin);
        let mut buffer = crate::reflog_buffer::ReflogBuffer::open(refname, entries);
        Self::carry_margin(previous, &mut buffer.margin);
        self.reflog = Some(buffer);
        self.active = Buffer::Reflog;
        Ok(())
    }

    /// Magit's `magit-stash-list`, the stash popup's `l`. Always over
    /// `refs/stash`: the command takes no ref, so the buffer has no query
    /// of its own to remember.
    pub fn open_stashes_buffer(&mut self) -> Result<(), GitError> {
        let stashes = self.service.list_stashes()?;
        let previous = self.stashes.as_ref().map(|buffer| buffer.margin);
        let mut buffer = crate::stashes_buffer::StashesBuffer::open(stashes);
        Self::carry_margin(previous, &mut buffer.margin);
        self.stashes = Some(buffer);
        self.active = Buffer::Stashes;
        Ok(())
    }

    /// Magit's `magit-list-submodules`, the submodule popup's `l`.
    pub fn open_submodule_list_buffer(&mut self) -> Result<(), GitError> {
        let entries = self.service.submodule_list_entries()?;
        self.submodules = Some(crate::submodule_list_buffer::SubmoduleListBuffer::open(
            entries,
        ));
        self.active = Buffer::Submodules;
        Ok(())
    }

    /// Opens the cherry buffer for one branch against another.
    pub fn open_cherry_buffer(&mut self, head: &str, upstream: &str) -> Result<(), GitError> {
        let listing = self.service.cherry_listing(head, upstream)?;
        let previous = self.cherry.as_ref().map(|buffer| buffer.margin);
        let mut buffer = crate::cherry_buffer::CherryBuffer::open(listing);
        Self::carry_margin(previous, &mut buffer.margin);
        self.cherry = Some(buffer);
        self.active = Buffer::Cherry;
        Ok(())
    }

    /// Magit's `W`, `magit-patch`.
    pub fn open_patch_transient(&mut self) {
        self.modal = Some(Modal::patch(self.active == Buffer::Diff));
    }

    /// Magit's `w`, `magit-am`.
    pub fn open_am_transient(&mut self) {
        self.modal = Some(Modal::am(self.service.am_in_progress()));
    }

    /// Magit's `O`, `magit-subtree`.
    pub fn open_subtree_transient(&mut self) {
        self.modal = Some(Modal::subtree());
    }

    /// Magit's `o`, `magit-submodule`.
    pub fn open_submodule_transient(&mut self) {
        self.modal = Some(Modal::submodule());
    }

    /// Magit's `T`, `magit-notes`.
    pub fn open_notes_transient(&mut self) {
        self.modal = Some(Modal::notes(
            self.service.notes_merging(),
            self.branch_or_commit_at_point(),
        ));
    }

    /// Magit's `C`, `magit-clone`.
    pub fn open_clone_transient(&mut self) {
        self.modal = Some(Modal::clone());
    }

    /// Magit's `I`, `magit-init` - a plain command rather than a
    /// transient, so it opens a bare prompt rather than a popup.
    pub fn open_init_prompt(&mut self) {
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::cherry_actions::INIT_STEPS,
            crate::dispatch_actions::OPEN_INIT,
            crate::modal::PromptCtx::None,
        ));
    }

    /// Magit's `x`, `magit-reset-quickly` - a plain command, so it reads
    /// its target through a bare prompt rather than the `X` popup.
    /// The prefix argument is read *here*, when the row runs, exactly as
    /// magit's `interactive` spec reads `current-prefix-arg` - and carried
    /// on the modal, because it is spent before the answer comes back.
    pub fn open_reset_quickly_prompt(&mut self) {
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::reset_actions::QUICK_STEPS,
            crate::dispatch_actions::RESET_QUICKLY,
            crate::modal::PromptCtx::ResetQuickly {
                hard: self.prefix_arg(),
            },
        ));
    }

    /// Magit's `R`, `magit-file-rename`. The source is resolved from
    /// point here, the same directness `K` already has, and rides on the
    /// modal as [`crate::modal::PromptCtx::Rename`] for
    /// `dispatch_from_modal` to pick back up once the destination is
    /// answered - and `RENAME_STEPS` words its question from that same
    /// value, which is what `Step::prompt_for` seeing the context is for.
    pub fn open_rename_prompt(&mut self) {
        let Some(path) = self.context().current_file_to_rename() else {
            return;
        };
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::cherry_actions::RENAME_STEPS,
            crate::dispatch_actions::RENAME_FILE,
            crate::modal::PromptCtx::Rename(path),
        ));
    }

    pub fn open_show_refs_transient(&mut self) {
        // Magit's `magit-show-refs-arguments` returns the *showing*
        // buffer's own arguments when the major mode is `magit-refs-mode`,
        // so reopening the popup there arrives holding them rather than
        // resetting to the defaults.
        let in_refs = self.active == Buffer::Refs;
        let options = if in_refs {
            crate::show_refs_actions::options_from(&self.refs().args)
        } else {
            crate::transient::Options::new()
        };
        self.modal = Some(Modal::show_refs(in_refs, options));
    }

    /// Opens the refs buffer comparing everything against `focus` -
    /// magit's `magit-refs-setup-buffer`, which its three `y` rows all end
    /// in with a different ref.
    ///
    /// The verbosity carries over from whatever the last refs buffer was
    /// showing, as magit's buffer-local `magit-refs-show-commit-count`
    /// does when `magit-refs-setup-buffer` reuses the same buffer.
    pub fn open_refs_buffer(
        &mut self,
        focus: String,
        args: wagit_domain::types::RefArgs,
    ) -> Result<(), GitError> {
        // Carried over from the last refs buffer, as magit's buffer-local
        // `magit-refs-show-commit-count` is when `magit-refs-setup-buffer`
        // reuses the buffer - and `RefCounts::default()` (Off) on a first
        // open, which is the value `RefsBuffer::empty` used to hold.
        let counts = self
            .refs
            .as_ref()
            .map_or_else(Default::default, |refs| refs.counts);
        // The margin this open will carry over (`carry_margin`, below) is
        // what decides whether the read is worth paying for - reading it
        // first is what lets `list_refs` see it rather than always
        // reading against the default (hidden).
        let previous = self.refs.as_ref().map(|buffer| buffer.margin);
        let margin = previous.is_some_and(|m| m.visible);
        let listing = self.service.list_refs(&focus, counts, &args, margin)?;
        let mut buffer = crate::refs_buffer::RefsBuffer::open(focus, counts, args, listing);
        Self::carry_margin(previous, &mut buffer.margin);
        self.refs = Some(buffer);
        self.active = Buffer::Refs;
        Ok(())
    }

    /// `r` in the `y` popup - `magit-refs-set-show-commit-count`, which
    /// `setq-local`s the verbosity and then refreshes. Re-reads rather
    /// than rebuilding: the counts are something the read computes, and
    /// only when it will show them.
    pub fn set_ref_counts(
        &mut self,
        counts: wagit_domain::types::RefCounts,
    ) -> Result<(), GitError> {
        self.refs_mut().counts = counts;
        let listing = self.service.list_refs(
            &self.refs().focus,
            counts,
            &self.refs().args,
            self.refs().margin.visible,
        )?;
        self.refs_mut().listing = listing;
        self.refs_mut().rebuild();
        Ok(())
    }

    /// `git init <directory>`, then re-point the session there - magit's
    /// `magit-init`, whose last act is `magit-status-setup-buffer`.
    ///
    /// Magit asks first when the directory is already inside a repository,
    /// with two different questions: one for re-initialising a repository
    /// root and one for creating a repository *inside* another. Both are
    /// its own wording.
    fn init_repository(&mut self, directory: String) -> Result<(), GitError> {
        if let Some(toplevel) = self.service.toplevel_of(&directory) {
            let same = std::path::Path::new(&toplevel) == std::path::Path::new(&directory);
            let prompt = if same {
                format!("Reinitialize existing repository {directory}? (y or n)")
            } else {
                format!("{toplevel} is a repository.  Create another in {directory}? (y or n)")
            };
            self.modal = Some(Modal::confirm_tagged(
                prompt,
                crate::dispatch_actions::CONFIRM_INIT,
                vec![directory],
            ));
            return Ok(());
        }
        self.service.init_repository(&directory)?;
        self.pending_reopen = Some(std::path::PathBuf::from(directory));
        Ok(())
    }

    /// What the showing diff buffer is a diff *of*, for `W s` to re-run
    /// as `git diff`. `None` when no diff buffer is open, which is the
    /// case magit refuses outright.
    fn patch_source(&self) -> Option<wagit_domain::types::PatchSource> {
        use crate::diff_buffer::DiffQuery;
        use wagit_domain::types::PatchSource;
        let query = self.diff.as_ref().map(|d| &d.query)?;
        Some(match query {
            DiffQuery::Revision(sha) => PatchSource::Commit(sha.clone()),
            DiffQuery::Stash(index) => PatchSource::Stash(*index),
            DiffQuery::Range { from, to, .. } => PatchSource::Range {
                from: from.clone(),
                to: to.clone(),
            },
            DiffQuery::Worktree { rev } => PatchSource::Worktree(rev.clone()),
            DiffQuery::Unstaged | DiffQuery::SnapshotUnstaged => PatchSource::Unstaged,
            DiffQuery::Staged | DiffQuery::SnapshotStaged => PatchSource::Staged,
            // There is no patch: a merge preview is what merging *would*
            // produce, and `git diff` has no way to name it.
            DiffQuery::MergePreview { .. } => return None,
            // Nor here, for the opposite reason - `git diff --no-index`
            // names two paths and no revision at all, so there is nothing
            // for `magit-patch-create`'s range to be.
            DiffQuery::NoIndex { .. } => return None,
        })
    }

    /// `o k`'s tail: magit stashes a dirty module before removing it, so
    /// the work is recoverable, and then runs its three commands.
    fn remove_submodule(
        &mut self,
        module: &str,
        args: &wagit_domain::types::SubmoduleArgs,
        stash_first: bool,
        trash: bool,
    ) -> Result<(), GitError> {
        if stash_first {
            self.service.submodule_stash(module)?;
        }
        // **Before the removal**, because `submodule foreach` visits
        // populated modules only: once `deinit` has run the name is
        // unrecoverable. Magit reads the whole mapping at the same point
        // and for the same reason.
        let name = if trash {
            self.service.module_gitdir_name(module)?
        } else {
            None
        };
        self.service.submodule_remove(module, args)?;
        // Magit asks *after* removing the module, not before - the gitdir
        // is a second, separately-confirmed act, and its own docstring
        // calls it "very dangerous".
        //
        // A name it cannot resolve is magit's own
        // `(error "BUG: Weird module name and/or path for %s")`
        // (magit-submodule.el:437) - it refuses rather than guessing which
        // directory to delete, and **says so** rather than reporting the
        // removal as wholly done. The module itself really is gone by
        // then, which is what the wording has to convey.
        //
        // **`magit-submodule-remove-trash-gitdirs` is not modelled**
        // (magit-submodule.el:145). It is an Emacs `defcustom`, nil by
        // default, that forces this on independently of the prefix
        // argument; wagit reads no Emacs configuration, which is #10's
        // standing reason, and inventing a knob whose only purpose is to
        // force a destructive act would be worse than not having one.
        if trash && name.is_none() {
            self.status = Status::Error(format!(
                "{module} is removed, but its gitdir could not be named and was left in place"
            ));
            return self.refresh();
        }
        if let Some(name) = name {
            self.modal = Some(crate::modal::Modal::confirm_tagged(
                format!("Trash gitdir of module {module}? (y or n)"),
                crate::dispatch_actions::TRASH_MODULE_GITDIR,
                vec![name],
            ));
            return Ok(());
        }
        self.refresh()
    }

    /// Magit's `$`. Re-read on every open: anything you did since last time
    /// added to it.
    pub fn open_process_buffer(&mut self) {
        self.process = crate::log_buffer::ProcessBuffer::open(self.service.process_log());
        self.active = Buffer::Process;
    }

    pub fn open_commit_transient(&mut self) {
        self.modal = Some(Modal::commit_transient(self.context().current_commit()));
    }

    pub fn open_stash_transient(&mut self) {
        let ctx = crate::stash_actions::Ctx {
            target: self.context().current_stash(),
            // `(magit-region-values 'stash)`, which only `z k` reads.
            region: self.context().region_stashes(),
        };
        self.modal = Some(Modal::stash_transient(ctx));
    }

    pub fn open_push_transient(&mut self) {
        self.modal = Some(Modal::push_transient(&self.snapshot.branch.name));
    }

    pub fn open_fetch_transient(&mut self) {
        self.modal = Some(Modal::fetch_transient());
    }

    pub fn open_pull_transient(&mut self) {
        self.modal = Some(Modal::pull_transient(&self.snapshot.branch.name));
    }

    pub fn open_merge_transient(&mut self) {
        self.modal = Some(Modal::merge_transient(self.service.merge_in_progress()));
    }

    /// `magit-diff`'s own `transient-init-value`, which goes through
    /// `magit-diff--get-value 'magit-diff-mode 'prefix`.
    ///
    /// **A revision or a stash does not answer clause 1**, though both
    /// are diff buffers here: the cascade tests `(eq major-mode
    /// 'magit-diff-mode)` and `magit-revision-mode`/`magit-stash-mode`
    /// merely *derive* from it. `DiffSubject::Plain` is where wagit draws
    /// that line, the same predicate `D` already uses for its `[Do]`
    /// group.
    pub fn open_diff_transient(&mut self) {
        let showing = self
            .diff
            .as_ref()
            .filter(|_| self.active == Buffer::Diff)
            // The same test `visit_args` makes, said the same way now
            // that `DiffSubject::mode` exists - and this hardcoded
            // `DiffMode::Diff` is `magit-diff`'s own
            // `transient-init-value`, which asks the cascade for
            // `magit-diff-mode` and nothing else.
            .filter(|diff| diff.subject.mode() == crate::diff_buffer::DiffMode::Diff)
            .map(|diff| crate::diff_actions::options_from(&diff.args));
        let options = prefix_options(
            showing,
            self.diff_defaults.get(&crate::diff_buffer::DiffMode::Diff),
        );
        self.modal = Some(Modal::diff_transient(options));
    }

    /// Magit's `Z`. No context: every question the popup asks is answered
    /// by a fresh `list_worktrees` when the picker opens, since a row can
    /// create or delete one while the popup is still up.
    pub fn open_worktree_transient(&mut self) {
        self.modal = Some(Modal::worktree_transient());
    }

    /// `L`, dispatched by buffer - which is what magit gets for free from
    /// having a keymap per mode.
    ///
    /// `magit-mode-map` binds `L` to `magit-log-refresh`; three mode maps
    /// override it with `magit-margin-settings`, and a fourth buffer
    /// inherits that override. Everywhere else `magit-log-refresh` is what
    /// `L` names - the log, status and log-select buffers (#166) - and
    /// `open_log_refresh` is where those three are told apart.
    pub fn open_l_popup(&mut self) {
        match self.active {
            Buffer::Refs | Buffer::Reflog | Buffer::Stashes | Buffer::Cherry => {
                self.modal = Some(Modal::margin_settings(self.active == Buffer::Refs));
            }
            _ => self.open_log_refresh(),
        }
    }

    /// `magit-refs-set-show-commit-count`'s own read - one
    /// `magit-read-char-case`, three answers, no default.
    ///
    /// **Three things run this command**, which is why the question lives
    /// here rather than at any of them: the `y` popup's `r` row,
    /// `magit-margin-settings`' `v` row, and `C-y` bound directly in
    /// `magit-refs-mode-map` (magit-refs.el:286). One suffix, three
    /// bindings. The *answers* need no sharing at all - they are tags
    /// routed by `prompt_confirm`'s deliberately flat table, keyed by tag
    /// rather than by what asked.
    ///
    /// The popup rows have already established they are in the refs
    /// buffer (`:if-derived`, resolved when the popup opened); `C-y` has
    /// not, so it gates here.
    pub(crate) fn open_refs_verbosity(&mut self) {
        if self.active != Buffer::Refs {
            return;
        }
        use crate::show_refs_actions::{COUNTS_ALL, COUNTS_BRANCHES, COUNTS_OFF};
        self.modal = Some(Modal::choose_tagged(
            "Show commit counts for [a]ll refs, [b]ranches only, [n]othing".to_string(),
            vec![('a', COUNTS_ALL), ('b', COUNTS_BRANCHES), ('n', COUNTS_OFF)],
        ));
    }

    /// Magit's `L`, `magit-log-refresh` - reachable in three buffers
    /// (#166), told apart by `crate::log_actions::RefreshBuffer`.
    ///
    /// **Outside the log buffer the `[Arguments]` group is the reduced
    /// five-row one** (`:if-not-mode magit-log-mode`: `-n`, order, `-g`,
    /// `-c`, `-d`, #168). Log-select edits its own `LogArgs` through it;
    /// the status buffer's rows are listed dim, because its commit
    /// sections carry no graph/colour/decoration/order/limit parameters.
    /// `[Margin]` needed no such thing: all three buffers carry a
    /// `MarginState`.
    pub fn open_log_refresh(&mut self) {
        use crate::log_actions::RefreshBuffer;
        let (buffer, options) = match self.active {
            Buffer::Log => (
                RefreshBuffer::Log,
                crate::log_actions::options_from(&self.log().args),
            ),
            Buffer::Status => (RefreshBuffer::Status, crate::transient::Options::new()),
            Buffer::LogSelect => (
                RefreshBuffer::LogSelect,
                crate::log_actions::options_from(&self.log_select().log.args),
            ),
            _ => return,
        };
        self.modal = Some(Modal::log_refresh(buffer, options));
    }

    /// Magit's `D`, `magit-diff-refresh`. Diff buffer only - see
    /// `diff_refresh_actions`' module comment for why the status half is
    /// absent.
    pub fn open_diff_refresh(&mut self) {
        let Some(diff) = &self.diff else { return };
        if self.active != Buffer::Diff {
            return;
        }
        // `magit-diff-refresh` opens with
        // `(when (derived-mode-p 'magit-merge-preview-mode) (user-error
        // "Cannot use %s in %s" this-command major-mode))` - the preview
        // buffer is a diff-mode buffer that refuses this one command.
        if matches!(
            diff.subject,
            crate::diff_buffer::DiffSubject::MergePreview { .. }
        ) {
            self.status = Status::Error(
                "Cannot use magit-diff-refresh in magit-merge-preview-mode".to_string(),
            );
            return;
        }
        let plain = matches!(diff.subject, crate::diff_buffer::DiffSubject::Plain { .. });
        let options = crate::diff_actions::options_from(&diff.args);
        self.modal = Some(Modal::diff_refresh(plain, options));
    }

    /// Magit's `B`, `magit-bisect`.
    pub fn open_bisect_transient(&mut self) {
        self.modal = Some(Modal::bisect(self.service.bisect_in_progress()));
    }

    /// Magit's `>`, `magit-sparse-checkout`. Not gated to the status
    /// buffer: `>` is bound in `magit-mode-map` itself, so it opens
    /// wherever point is.
    pub fn open_sparse_transient(&mut self) {
        self.modal = Some(Modal::sparse(wagit_domain::sparse::enabled(
            self.service.as_ref(),
        )));
    }

    /// Magit's `i`, `magit-gitignore`. The pattern is prefilled from the
    /// file at point, as `magit-gitignore-read-pattern` does.
    pub fn open_gitignore_transient(&mut self) {
        let ctx = crate::gitignore_actions::Ctx {
            at_point: self.context().current_file_path(),
            // `magit-gitignore-on-system`'s `:inapt-if-not` and its
            // `:description` both read this, so the popup resolves it once
            // when it opens - as magit resolves both at the same moment.
            excludes_file: self.service.config_string("core.excludesFile"),
        };
        self.modal = Some(Modal::gitignore(ctx));
    }

    /// Magit's `j`, and only in the status buffer - `magit-status-jump`
    /// lives in `magit-status-mode-map`, while the log buffer binds `j` to
    /// something else entirely. Elsewhere this does nothing, rather than
    /// offering a popup whose every row names a section that buffer hasn't
    /// got.
    ///
    /// **This doc was stranded on `open_log_refresh`** - two blocks fused
    /// into one by an insertion, so that function carried a paragraph
    /// about `j` and this one carried none. Occurrence #8 of the trap, and
    /// the first found *pre-existing* rather than freshly introduced.
    pub fn open_jump_transient(&mut self) {
        if self.active != Buffer::Status {
            return;
        }
        self.modal = Some(Modal::jump_transient(crate::jump_actions::Sections {
            present: self.outline.section_kinds(),
            unpushed: crate::snapshot::shows_unpushed(&self.snapshot.branch),
        }));
    }

    /// `j`, dispatched by buffer - the same shape `L` took in #159, and
    /// for the same reason: magit has a keymap per mode and wagit has one.
    ///
    /// **`j` is five commands in magit**, probed with each mode entered in
    /// a real buffer. `magit-status-jump` in status;
    /// `magit-log-move-to-revision` in the log, log-select, reflog and
    /// stashes buffers; `magit-jump-to-diffstat-or-diff` in diff and
    /// stash; `magit-revision-jump` in the revision buffer; and
    /// `magit-status-quick` inherited from `magit-mode-map` in refs,
    /// cherry and process. The diff family landed with #162, the revision
    /// buffer with #163; `magit-status-quick` is unfiled, so `j` is still
    /// inert in refs/cherry/process rather than approximating it.
    pub fn open_jump(&mut self) -> Result<(), GitError> {
        match self.active {
            Buffer::Status => self.open_jump_transient(),
            Buffer::Log | Buffer::LogSelect | Buffer::Reflog | Buffer::Stashes => {
                self.open_jump_to_revision();
            }
            Buffer::Diff => {
                use crate::diff_buffer::DiffSubject;
                if matches!(self.diff().subject, DiffSubject::Revision { .. }) {
                    return self.open_revision_jump();
                }
                return self.jump_to_diffstat_or_diff();
            }
            _ => {}
        }
        Ok(())
    }

    /// `magit-revision-jump` (magit-diff.el:2224), `j` in a revision
    /// buffer - the one buffer where `magit-diff-mode-map`'s own binding
    /// is overridden. Its `interactive` spec is `(list (or (not
    /// (magit-section-match 'file)) current-prefix-arg))`: `'file` is the
    /// type both a diffstat entry and the diff's own file heading share
    /// in magit (wagit's `Node::DiffStatFile`/`Node::File`), so standing
    /// on either - without a prefix argument - degrades to
    /// `magit-jump-to-diffstat-or-diff` (#162) instead of opening this
    /// menu; a prefix argument forces the menu regardless, and standing
    /// anywhere else always opens it.
    fn open_revision_jump(&mut self) -> Result<(), GitError> {
        let on_file_row = matches!(
            self.focused_node(),
            Some(Node::File { .. }) | Some(Node::DiffStatFile { .. })
        );
        if on_file_row && !self.prefix_arg() {
            return self.jump_to_diffstat_or_diff();
        }
        let nodes = self.active_outline().nodes();
        let ctx = crate::revision_jump_actions::Ctx {
            headers: nodes
                .iter()
                .any(|n| matches!(n, Node::RevisionField { .. })),
            message: nodes.iter().any(|n| matches!(n, Node::MessageLine { .. })),
            diffstat: nodes.iter().any(|n| {
                matches!(
                    n,
                    Node::SectionHeader {
                        kind: wagit_view::node::SectionKind::DiffStat,
                        ..
                    }
                )
            }),
            diff: nodes.iter().any(|n| matches!(n, Node::File { .. })),
        };
        self.modal = Some(Modal::revision_jump(ctx));
        Ok(())
    }

    /// `magit-jump-to-diffstat-or-diff` (magit-diff.el:2285), `j` in a
    /// diff buffer.
    ///
    /// **Resolved by section identity in magit, by row kind here**, and
    /// the two agree because wagit's row model already splits what magit
    /// keeps as one type at two depths. magit's `magit-section-case` has
    /// to write `[file diffstat]` against a bare `file` to tell a
    /// diffstat's entry from the diff's own file section; wagit has
    /// `Node::DiffStatFile` and `Node::File`, so the four arms are a
    /// match on the row under point:
    ///
    /// - a diffstat entry -> that file's section in the **diff**
    /// - a file section   -> that file's entry in the **diffstat**
    /// - a hunk           -> its file's entry in the diffstat
    ///   (`magit-section-parent-value`, which is the path the row already
    ///   carries)
    /// - anything else    -> the diffstat heading itself
    ///
    /// **A revision buffer reaches this too, but only via
    /// `open_revision_jump` (#163)** - `magit-revision-mode` binds `j` to
    /// `magit-revision-jump` instead, whose own `interactive` spec calls
    /// straight through to this command when point is on a file section
    /// and there is no prefix argument. wagit's one `Buffer::Diff` covers
    /// plain, revision, stash and merge-preview, so `focused_node`/
    /// `self.diff().subject` are what tell the four apart, not the
    /// caller.
    fn jump_to_diffstat_or_diff(&mut self) -> Result<(), GitError> {
        use crate::diff_buffer::DiffSubject;

        // **A stash buffer can never find one**, and that is magit's
        // behaviour rather than a wagit shortcut. `magit-stash-mode`
        // nests each diffstat under a `commit` section - probed:
        // `((diffstat) (commit . "stash@{0}") (stash))` - while the
        // command looks up `(append '((diffstat)) root-ident)`, which is
        // `((diffstat) (stash))`. No ident matches, so every arm falls to
        // the `user-error`, however many diffstats the buffer draws.
        // #107 is where that nesting is recorded.
        if matches!(self.diff().subject, DiffSubject::Stash { .. }) {
            return Err(GitError::Refused("No diffstat in this buffer".to_string()));
        }

        enum Target {
            /// The diff's own file section - `[file diffstat]`'s arm.
            DiffFile(String),
            /// An entry inside the diffstat - the `file` and `hunk` arms.
            StatFile(String),
            /// The diffstat heading - the `t` arm.
            Stat,
        }

        let target = match self.focused_node() {
            Some(Node::DiffStatFile { path, .. }) => Target::DiffFile(path.clone()),
            Some(Node::File { path, .. }) => Target::StatFile(path.clone()),
            Some(Node::Hunk { path, .. }) => Target::StatFile(path.clone()),
            // **A diff line is its hunk**, so it takes the `hunk` arm too.
            // `magit-section-case` binds `it` to `magit-current-section`,
            // and magit's hunk body is diff-line text rather than child
            // sections - the same fact that sends `^` from a diff line to
            // its *file* and gives it its hunk's depth. A first cut sent
            // it to the `t` arm, and wrote a test asserting that as
            // magit's behaviour, which is the half-parity the standing
            // rule exists to catch.
            Some(Node::DiffLine { path, .. }) => Target::StatFile(path.clone()),
            _ => Target::Stat,
        };

        // **Found by path, not positionally** - the shape this repo
        // records as a recurring bug ("a row's section is resolved by
        // position, never by path", because one path can appear in two
        // sections at once). It is safe here only because the two
        // subjects that reach this point draw **one** diffstat and one
        // diff between them; the buffer that does not - a stash, with a
        // diffstat per section (#107) - is refused above. So that guard
        // is load-bearing for *correctness* as well as for parity, and
        // widening it without revisiting this would reintroduce exactly
        // the ambiguity the positional rule exists for.
        let found = self
            .active_outline()
            .nodes()
            .iter()
            .position(|node| match &target {
                Target::DiffFile(path) => matches!(node, Node::File { path: p, .. } if p == path),
                Target::StatFile(path) => {
                    matches!(node, Node::DiffStatFile { path: p, .. } if p == path)
                }
                // **`SectionKind::DiffStat` is an equivalent mutant
                // here, recorded rather than tested around.** Widening it
                // to any `SectionHeader` changes nothing: the two
                // subjects that reach this code - a plain diff and a
                // merge preview - draw exactly one section header each,
                // and it is the diffstat. The buffers with several (a
                // stash's three, a revision's headers-and-diffstat) are
                // both refused above. Named anyway, because it says what
                // the row is and because the equivalence is a fact about
                // today's subjects rather than about the match.
                Target::Stat => matches!(
                    node,
                    Node::SectionHeader {
                        kind: wagit_view::node::SectionKind::DiffStat,
                        ..
                    }
                ),
            });

        match found {
            Some(index) => {
                self.active_outline_mut().select(index);
                Ok(())
            }
            None => Err(GitError::Refused("No diffstat in this buffer".to_string())),
        }
    }

    /// `magit-log-move-to-revision`'s `interactive` spec.
    ///
    /// The DEF is `(or (and$ (magit-commit-at-point) (magit-rev-fixup-target $))
    /// (magit-get-current-branch))` - **not the commit at point**. On an
    /// ordinary commit `magit-rev-fixup-target` answers nil and the whole
    /// `and$` collapses, so the default is the current branch; only on a
    /// `squash!`/`fixup!`/`amend!` commit is it a commit, and then it is
    /// the commit being fixed up rather than the fixup itself.
    fn open_jump_to_revision(&mut self) {
        let default = self
            .fixup_target_at_point()
            .or_else(|| self.service.current_branch())
            .unwrap_or_default();
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::log_actions::JUMP_STEPS,
            crate::dispatch_actions::JUMP_TO_REVISION,
            crate::modal::PromptCtx::JumpToRevision { default },
        ));
    }

    /// `magit-log-move-to-revision`'s body: pick the buffer, then move.
    ///
    /// **The `cond` has three arms and wagit takes all three.**
    ///
    /// 1. `(derived-mode-p 'magit-log-mode)` - the log and log-select
    ///    buffers, where point moves in the buffer you are standing in.
    /// 2. a log buffer exists - `magit-get-mode-buffer` is called with no
    ///    FRAME argument, so a **parked** one counts, and magit
    ///    `pop-to-buffer-same-window`s it. Reached from the reflog and
    ///    stashes buffers, whose maps inherit `j` but whose *modes* derive
    ///    from `magit-mode`, so arm 1 is false for them.
    /// 3. otherwise `magit-log-all-branches` - note **all branches**, not
    ///    the current one.
    ///
    /// Arms 2 and 3 are why this is not simply "move point": from the
    /// reflog, `j` leaves the buffer.
    fn jump_to_revision(&mut self, rev: &str) -> Result<(), GitError> {
        // **The buffer is chosen first, and a failure to resolve leaves
        // you in it.** That is magit's order rather than the tidier one:
        // `with-current-buffer (cond ...)` runs the whole `cond` before
        // `magit-rev-abbrev` is evaluated inside it. So a rev that does
        // not resolve still takes you to the log buffer - and in arm 3
        // still *creates* one. An earlier cut resolved first, which is
        // friendlier and is not what magit does.
        if !matches!(self.active, Buffer::Log | Buffer::LogSelect) {
            if self.log.is_some() {
                self.active = Buffer::Log;
            } else {
                // `magit-log-all-branches`: `("--branches" "--remotes")`,
                // with `HEAD` prepended on a detached head.
                let mut revs = Vec::new();
                if self.service.current_branch().is_none() {
                    revs.push("HEAD".to_string());
                }
                revs.push("--branches".to_string());
                revs.push("--remotes".to_string());
                // `(apply #'magit-log-all-branches (magit-log-arguments))`
                // - the arguments are the **cascade**, not the mode
                // defaults. Clauses 1 and 2 collapse here by construction
                // (this arm is only reached when no log buffer exists, so
                // there is no showing or displayed one to read), but
                // clause 3 is live: after `L -n64 s`, the log this
                // creates is `-n64`. `None` means clause 5, which is what
                // `LogArgs::default()` already is.
                let options = prefix_options(None, self.log_defaults.as_ref());
                let mut args = options
                    .map(|options| crate::log_actions::args_from(&options))
                    .unwrap_or_default();
                args.revs = revs;
                self.open_log_with(args, false)?;
            }
        }

        let full = self.service.rev_parse(rev)?;

        // `magit-log-goto-commit-section` matches a **direct child of the
        // root section** whose value is the commit's `%h`. wagit's rows
        // carry that same `%h` as `Commit::sha`, so this compares the
        // resolved full hash against each row's abbreviation by prefix -
        // equivalent, because git guarantees `%h` is an unambiguous
        // prefix, and it avoids a second read just to re-abbreviate.
        let found = self
            .active_outline()
            .nodes()
            .iter()
            .position(|node| matches!(node, Node::Commit { sha, .. } if full.starts_with(sha)));

        match found {
            Some(index) => {
                self.active_outline_mut().select(index);
                Ok(())
            }
            // magit's `user-error`. The buffer switch above has already
            // happened by then, as it has in magit - the `with-current-buffer`
            // wraps the move, so arm 2 or 3 runs first and the complaint
            // is about the buffer you have just been taken to.
            None => Err(GitError::Refused(format!(
                "{rev} isn't visible in the current log buffer"
            ))),
        }
    }

    /// `magit-rev-fixup-target` (magit-git.el:1581) of the commit under
    /// point, if that row is a fixup at all.
    ///
    /// ```elisp
    /// (let ((msg (magit-rev-format "%s" rev)))
    ///   (and (string-match "\\`\\(squash!\\|fixup!\\|amend!\\) \\(.+\\)" msg)
    ///        (magit-rev-format "%h" (format "%s^{/^%s}" rev
    ///                                       (magit--ext-regexp-quote (match-str 2 msg))))))
    /// ```
    ///
    /// **The subject comes from git, not from the row**, and that is not
    /// pedantry. A first cut read `Node::Commit`'s own `summary` - which
    /// really is `%s` there, and free - but it matched only that one kind,
    /// so the default never fired in the **reflog**, one of the four
    /// buffers this command reaches. And a reflog row's `summary` is not
    /// `%s` at all: it is what is left of `%gs` after the action column is
    /// split off, so `reset: moving to HEAD~1` would have been read as a
    /// commit subject. Asking git is both simpler and correct, and lets
    /// the row resolve through `current_commit` - the `ActionId`-gated
    /// resolver every other commit-ish question already uses - rather than
    /// a second match on node kinds.
    fn fixup_target_at_point(&self) -> Option<String> {
        let rev = self.context().current_commit()?;
        let subject = self.service.rev_subject(&rev)?;
        let target = wagit_domain::log::fixup_target_subject(&subject)?;
        let quoted = wagit_domain::log::ext_regexp_quote(target);
        // `%h`, as magit returns - so the editor opens holding an
        // abbreviation rather than forty characters.
        self.service.rev_abbrev(&format!("{rev}^{{/^{quoted}}}"))
    }

    /// Opens `modal` *over* the popup already showing, which stays
    /// suspended until this one is quit - transient's `transient--do-stack`.
    ///
    /// The caller says which transitions stack, because only some do: a
    /// prefix invoked from a prefix does, a prompt or confirmation opened
    /// by a suffix does not. See [`App::modal_parents`].
    pub(crate) fn open_sub_transient(&mut self, modal: Modal) {
        if let Some(parent) = self.modal.take() {
            self.modal_parents.push(parent);
        }
        self.modal = Some(modal);
    }

    /// Removes the popup on top without touching what is suspended
    /// beneath it - the first half of stacking one popup under another
    /// when the opener cannot be told from the outside which it is doing.
    /// What the showing prompt was opened on, leaving `None` behind.
    ///
    /// `PromptCtx::None` for anything that is not a prompt, or a prompt
    /// carrying nothing - a handler reading a payload it was not given
    /// falls through to its own `else`, which is the same shape the
    /// `Option` cells had and reaches `unhandled` in a debug build.
    pub(crate) fn take_prompt_ctx(&mut self) -> crate::modal::PromptCtx {
        match &mut self.modal {
            Some(Modal::Prompt(prompt)) => prompt.replace_ctx(crate::modal::PromptCtx::None),
            _ => crate::modal::PromptCtx::None,
        }
    }

    pub(crate) fn take_modal(&mut self) -> Option<Modal> {
        self.modal.take()
    }

    pub(crate) fn has_modal(&self) -> bool {
        self.modal.is_some()
    }

    /// The other half: puts `parent` back *underneath* whatever is showing
    /// now. A `None` parent means there was nothing to suspend.
    pub(crate) fn stack_under(&mut self, parent: Option<Modal>) {
        if let Some(parent) = parent {
            self.modal_parents.push(parent);
        }
    }

    /// How deep the popup stack is, for tests: 0 with nothing suspended.
    pub fn suspended_popups(&self) -> usize {
        self.modal_parents.len()
    }

    /// Magit's `!`.
    pub fn open_run_transient(&mut self) {
        self.modal =
            Some(Modal::run_transient(crate::run_actions::Ctx {
                // A conflicted path is listed in *both* halves, as magit shows
                // it, so either one answers this.
                unmerged: self.snapshot.unstaged.iter().any(|entry| {
                    matches!(entry.kind, wagit_domain::types::ChangeKind::Conflict(_))
                }),
            }));
    }

    /// Magit's `r`. Like the cherry popups, this resolves both of its
    /// facts when it opens: whether a rebase is half-finished, and the
    /// commit at point.
    ///
    /// `magit-commit-at-point` rather than `magit-branch-or-commit-at-point`
    /// - see [`crate::rebase_actions::Rebasing`] for why the difference
    ///   matters here where it does not for `A`/`V`.
    pub fn open_rebase_transient(&mut self) {
        let ctx = crate::rebase_actions::Rebasing {
            in_progress: self.service.rebase_in_progress(),
            commit: self.context().current_commit(),
        };
        self.modal = Some(Modal::rebase_transient(ctx, &self.snapshot.branch.name));
    }

    /// Magit's `A` and `V`. Both resolve the same context when they open:
    /// whether a sequence is half-finished, and the commit at point.
    pub fn open_cherry_pick_transient(&mut self) {
        self.modal = Some(Modal::cherry_pick_transient(self.sequencing()));
    }

    pub fn open_revert_transient(&mut self) {
        self.modal = Some(Modal::revert_transient(self.sequencing()));
    }

    fn sequencing(&self) -> crate::sequence_actions::Sequencing {
        crate::sequence_actions::Sequencing {
            in_progress: self.service.sequencer_in_progress(),
            // `magit-read-other-branch-or-commit`/`magit-read-branch-or-commit`
            // both DEF to `magit-branch-or-commit-at-point`, the same
            // resolution `l o` reads with - branch name where the commit
            // is one's tip, revision otherwise.
            target: self.branch_or_commit_at_point(),
            // magit reads the region in the `interactive` spec, which runs
            // when the row fires; wagit reads it here because nothing can
            // change it while the popup is open. Row order - which of the
            // two popups reverses it is `sequence_actions::region_picks`.
            region: self.context().region_commits(),
        }
    }

    /// Magit's `M`. The current remote is read now rather than per
    /// keypress, as magit resolves the transient's scope when it opens.
    pub fn open_remote_transient(&mut self) {
        self.modal = Some(Modal::remote_transient(self.service.current_remote()));
    }

    /// Magit's `t`.
    pub fn open_tag_transient(&mut self) {
        let ctx = crate::tag_actions::Ctx {
            // `(magit-region-values 'tag)`, resolved when the popup opens
            // rather than when the row fires - see `Modal::tag_transient`.
            region: self.context().region_tags(),
        };
        self.modal = Some(Modal::tag_transient(ctx));
    }

    pub fn open_reset_transient(&mut self) {
        self.modal = Some(Modal::reset_transient(&self.snapshot.branch.name));
    }

    pub fn open_branch_transient(&mut self) {
        let ctx = crate::branch_actions::Current {
            branch: self.snapshot.branch.name.clone(),
            // `(magit-region-values 'branch t)`, which only `k` reads.
            region: self.context().region_branches(),
        };
        self.modal = Some(Modal::branch_transient(ctx, &self.snapshot.branch.name));
    }

    pub fn open_help(&mut self) {
        self.modal = Some(Modal::dispatch_transient(
            self.active == Buffer::Status,
            self.open_buffer_names(),
        ));
    }

    /// `J`'s candidate list - every buffer this repository currently holds,
    /// magit's `magit-get-mode-buffer`-style enumeration. `Process` and
    /// `Shortlog` are plain fields rather than `Option`s (there is only
    /// ever one of each), so "open" for them means "has ever held
    /// anything" - matching that neither buffer exists in magit until the
    /// first `git` command or `l s` respectively; a fresh `App` offers
    /// neither.
    ///
    /// **The modules-list buffer is deliberately absent**, and that is
    /// parity rather than an omission: `J` is
    /// `magit-display-repository-buffer`, whose candidates come from
    /// `magit-mode-get-buffers` - `(derived-mode-p 'magit-mode)` - and
    /// `magit-submodule-list-mode` derives from `tabulated-list-mode`, not
    /// from `magit-mode`. So real magit cannot reach it through `J`
    /// either. Noted because the reasoning is invisible from this function
    /// alone (an arch-review had to go find it), and because it is the one
    /// held buffer whose absence here is intended.
    fn open_buffer_names(&self) -> Vec<&'static str> {
        let mut names = vec!["Status"];
        if self.log.is_some() {
            names.push("Log");
        }
        if self.diff.is_some() {
            names.push("Diff");
        }
        if self.refs.is_some() {
            names.push("Refs");
        }
        if self.cherry.is_some() {
            names.push("Cherry");
        }
        if self.reflog.is_some() {
            names.push("Reflog");
        }
        if self.stashes.is_some() {
            names.push("Stashes");
        }
        if !self.process.entries.is_empty() {
            names.push("Process");
        }
        if !self.shortlog.lines.is_empty() {
            names.push("Shortlog");
        }
        names
    }

    /// `J`'s answer names one of `open_buffer_names`' own labels -
    /// `Match::Exact` guarantees it, so this only has to know the mapping,
    /// not validate the text. No re-read: displaying a buffer that already
    /// exists is exactly the read-free path `bury` gives every buffer it
    /// parks.
    pub(crate) fn display_buffer_named(&mut self, name: &str) {
        self.active = match name {
            "Status" => Buffer::Status,
            "Log" => Buffer::Log,
            "Diff" => Buffer::Diff,
            "Refs" => Buffer::Refs,
            "Cherry" => Buffer::Cherry,
            "Reflog" => Buffer::Reflog,
            "Stashes" => Buffer::Stashes,
            "Process" => Buffer::Process,
            "Shortlog" => Buffer::Shortlog,
            _ => return,
        };
    }

    /// `j` outside the status buffer, `magit-status-quick`'s reachable
    /// half - see the row's own comment in `dispatch_actions.rs`.
    pub(crate) fn display_status(&mut self) {
        self.active = Buffer::Status;
    }

    pub fn open_log_menu(&mut self) {
        // Clause 1, and clause 2 with it. Both prefixes pass `'prefix`,
        // so the gate is `magit-prefix-use-buffer-arguments` -
        // `'selected` by default and unset in the reference
        // configuration - and clause 2's `magit-get-mode-buffer mode nil
        // t` considers only buffers *displayed in a window of the
        // selected frame*. Emacs can show the log in one window while
        // point is in another, which is the state clause 2 exists for;
        // wagit has one pane, so "displayed" and "is showing" are one
        // condition clause 1 has already answered. A **parked** buffer is
        // deliberately not offered - it is not displayed, so magit
        // declines it too. Widening this to `self.log.is_some()` is
        // `'always`, which nothing here is configured to.
        let options = prefix_options(
            (self.active == Buffer::Log)
                .then(|| crate::log_actions::options_from(&self.log().args)),
            self.log_defaults.as_ref(),
        );
        self.modal = Some(Modal::log_menu(self.branch_or_commit_at_point(), options));
    }

    /// Clause 3's write - `(put mode 'magit-log-current-arguments args)`.
    pub(crate) fn set_log_defaults(&mut self, options: crate::transient::Options) {
        self.log_defaults = Some(options);
    }

    pub(crate) fn set_diff_defaults(
        &mut self,
        mode: crate::diff_buffer::DiffMode,
        options: crate::transient::Options,
    ) {
        self.diff_defaults.insert(mode, options);
    }

    /// `magit-diff--get-value mode 'direct` - the arguments a diff buffer
    /// opened by `RET` reads with, as against `d`'s own
    /// `prefix_options`.
    ///
    /// The same five clauses, and the same collapse of 1 into 2: this
    /// gate is `magit-direct-use-buffer-arguments`, a different variable
    /// from the prefix one but also `'selected`, so clause 2 again asks
    /// for a *displayed* buffer and wagit's one pane has already answered
    /// that with clause 1. Clause 1 compares modes with `eq`, so the
    /// showing buffer answers only for its own kind.
    ///
    /// **Clause 1 is unreachable in wagit today, and is kept anyway.**
    /// Opening a diff needs a row that opens one, and no diff buffer has
    /// such a row: a file or a hunk is `magit-diff-visit-file`, which
    /// wagit leaves inert, and there are no commit, ref or stash rows in
    /// any diff buffer. A stash buffer's own `Unstaged`/`Staged`
    /// headings look like a route and are not - magit makes those
    /// `commit` sections whose `RET` is `magit-show-commit`, and
    /// `App::visit` now declines them.
    ///
    /// So no mutation can distinguish the `showing` branch from its
    /// absence. It stays because it is magit's clause 1 rather than a
    /// guard wagit invented, and because the day a diff buffer grows a
    /// row that opens another diff, the wrong behaviour would be silent.
    /// **An earlier version of this comment claimed the stash route made
    /// it reachable, and a test asserted so citing magit** - both were
    /// reasoned rather than probed, and an arch-review's live probe
    /// disproved them. Recorded here so the claim is not made a third
    /// time.
    ///
    /// Clause 5 is [`DiffMode::defaults`] rather than
    /// `DiffArgs::default()`: the four modes declare different
    /// `magit-diff-default-arguments`, and a stash's omits `--stat`.
    fn visit_args(&self, mode: crate::diff_buffer::DiffMode) -> wagit_domain::types::DiffArgs {
        let showing = self
            .diff
            .as_ref()
            .filter(|_| self.active == Buffer::Diff)
            .filter(|diff| diff.subject.mode() == mode)
            .map(|diff| diff.args.clone());
        showing
            .or_else(|| {
                self.diff_defaults
                    .get(&mode)
                    .map(crate::diff_actions::args_from)
            })
            .unwrap_or_else(|| mode.defaults())
    }

    /// `magit-branch-or-commit-at-point`, which `l o` and the cherry
    /// popups read their defaults with. A ref row gives its name outright;
    /// a commit row goes through `(or (magit-name-branch rev) rev)`, so a
    /// commit that *is* a branch's tip is offered by that branch's name
    /// rather than as a hash.
    ///
    /// `rev_branch` is `magit-name-local-branch`, which is
    /// `magit-rev-branch` written twice over - so one service call serves
    /// both. `magit-name-branch` also tries `magit-name-remote-branch`
    /// after it; a commit that is only a *remote* branch's tip therefore
    /// comes through here as a hash where magit would name it.
    fn branch_or_commit_at_point(&self) -> crate::log_actions::Ctx {
        let context = self.context();
        if let Some(name) = context.ref_name_at_point() {
            return Some(name);
        }
        let rev = context.current_commit()?;
        Some(self.service.rev_branch(&rev).unwrap_or(rev))
    }

    /// Routes a keypress: to the open popup if there is one, otherwise
    /// through the keymap to a top-level action.
    ///
    /// This is the whole input contract. The composition root reads
    /// terminal events and hands them here; it doesn't need to know whether
    /// a popup is open, what the keymap says, or which action table exists -
    /// all of which live in this crate, and used to be reachable only by
    /// exposing `modal()` and `keymap()` so the binary could re-implement
    /// the routing itself.
    pub(crate) fn handle_key(&mut self, key: crate::transient::Key) -> Flow {
        // Anything you type clears the previous message first, so the row
        // always describes the *current* command rather than a stale one.
        self.status = Status::Idle;

        // `C-u` arms the prefix argument and does nothing else. It is the
        // one key that does not spend the flag, being what sets it - so
        // `C-u C-u` stays armed rather than cancelling itself.
        //
        // **An open popup arms it too** (#124). #123 restricted this to
        // the top level deliberately, transient doing its own
        // prefix-argument handling; probing one settled that it needs no
        // separate mechanism. Driven through Emacs' real command loop
        // rather than read out of `transient.el`: `C-u` inside an open
        // menu reaches the next suffix as `(4)`, one pressed *before*
        // opening it reaches the suffix as nil, and it is spent by the
        // next command of any kind - an infix toggle included, which is
        // exactly the "spent by the next keypress" rule below.
        //
        // **There is deliberately no exemption for a step that is reading
        // text**, though magit has one: a `C-u` typed into a minibuffer
        // belongs to that read's own command loop and never reaches the
        // outer command, whose `current-prefix-arg` the interactive spec
        // captured before the read began. It was written that way here
        // first - excluding `ModalView::Input`/`Confirm` - and removed,
        // because **a guard no mutation can distinguish from its absence
        // is not a guard** (the rule `Unterminated::of`'s empty-text check
        // was deleted under).
        //
        // Unobservable because of where the flag is *read*, which is the
        // part to re-check before reintroducing it - by grepping
        // `prefix_arg()`, not by trusting this sentence. Every reader
        // today takes it at a transient row (`d w`, `j`) or at the moment
        // a bare row runs, before its prompt opens (`x` copies it onto
        // the modal as `PromptCtx::ResetQuickly`, `K` onto the
        // confirmation) - so none is reached by a submit, and the flag
        // armed inside an editor is spent by the very next keypress with
        // nothing having read it. A reader on a submit path would change
        // that, and is the thing to look for.
        // The line editor refuses ctrl chords outright, so it cannot
        // become literal text either.
        if self.is_prefix_key(key) {
            self.prefix_arg = true;
            return Flow::Continue;
        }

        let result = self.dispatch_key(key);

        // Spent by whatever this keypress reached, **whether or not the row
        // read it** - Emacs clears `current-prefix-arg` on any command,
        // including one bound to nothing. Cleared out here rather than
        // inside `dispatch_key` so that the error path clears it too: a row
        // that fails would otherwise leave it armed for the next keypress,
        // which is the "fallible work after the state was set" shape the
        // `pending_quit` take below already guards against.
        self.prefix_arg = false;

        match result {
            Ok(flow) => flow,
            // A git command failing is a normal outcome, not a reason to end
            // the session - nor to block on. It goes to the status row and
            // you carry on, which is what magit does by tinting the mode
            // line rather than opening anything.
            Err(error) => {
                // A command can change the worktree and *still* fail: a
                // conflicting merge is exactly that - git exits non-zero
                // having left conflict markers and MERGE_HEAD behind. The
                // buffer has to be rebuilt before the failure is reported,
                // or it keeps showing the pre-command state until the next
                // manual `g`, which is how a conflict used to become
                // invisible at the moment it happened.
                let _ = self.refresh();
                self.status = Status::Error(error.to_string());
                Flow::Continue
            }
        }
    }

    /// The work a popup chose, for the composition root to dispatch. `None`
    /// unless a row was just selected.
    pub(crate) fn take_job(
        &mut self,
    ) -> Option<(
        crate::transient::Job<dyn GitService, GitError>,
        &'static str,
    )> {
        self.pending_job.take()
    }

    /// The worktree the session should re-open at - magit's `Z g`
    /// (`magit-worktree-status`), and the tail of `Z b`/`Z c`, both of
    /// which end in `magit-diff-visit-directory`.
    ///
    /// Magit gets this free because another repository is just another
    /// buffer. wagit has one session over one `Repository`, so re-pointing
    /// it means rebuilding at the root - the same hand-back shape as
    /// `take_job`, and for the same reason: `wagit-app` cannot name a
    /// `Repository`.
    /// The editor row waiting to run, if any. The caller must suspend its
    /// terminal, run this on the main thread, restore, and report back
    /// through `job_finished` exactly as it does for `take_job`.
    pub(crate) fn take_terminal_job(
        &mut self,
    ) -> Option<(
        crate::transient::Job<dyn GitService, GitError>,
        &'static str,
    )> {
        self.pending_terminal_job.take()
    }

    pub(crate) fn take_reopen(&mut self) -> Option<std::path::PathBuf> {
        self.pending_reopen.take()
    }

    /// A failure the composition root hit doing work the session asked
    /// for - opening the repository `take_reopen` named, say.
    ///
    /// Widens the session's contract for the same reason `job_finished`
    /// does: the root performs work on the session's behalf and has to be
    /// able to say it went wrong. It lands in the status row, like every
    /// other failed command - not a modal.
    pub(crate) fn report_error(&mut self, message: &str) {
        self.status = Status::Error(message.to_string());
    }

    /// A dispatched job's result, applied. Refreshes either way: a command
    /// can change the worktree and still fail - a conflicting merge does
    /// exactly that.
    pub(crate) fn job_finished(&mut self, label: &str, result: Result<(), GitError>) {
        let _ = self.refresh();
        self.status = match result {
            // Fetch and pull can succeed while changing nothing the outline
            // shows, so silence would be indistinguishable from "nothing
            // happened".
            Ok(()) => Status::Message(format!("{label} finished.")),
            Err(error) => Status::Error(error.to_string()),
        };
    }

    pub(crate) fn status(&self) -> &Status {
        &self.status
    }

    /// Whether `key` is the one bound to arming the prefix argument.
    ///
    /// Resolved through the keymap rather than compared against a literal,
    /// so the binding is configurable like every other and a config that
    /// moves it moves this too.
    fn is_prefix_key(&self, key: crate::transient::Key) -> bool {
        crate::keymap::resolve_action(&crate::keymap::key_string(key), &self.keymap)
            .is_some_and(|name| name == "prefix_argument")
    }

    /// Emacs' `current-prefix-arg` for the command now running.
    pub(crate) fn prefix_arg(&self) -> bool {
        self.prefix_arg
    }

    fn dispatch_key(&mut self, key: crate::transient::Key) -> Result<Flow, GitError> {
        if self.modal.is_some() {
            let result = self.handle_modal_key(key);
            // Taken *before* `?`, not after: an error propagating out of a
            // row that had already set the flag would otherwise leave it
            // set for good - nothing else clears it - and the next modal
            // keypress in any popup would end the session with that popup
            // still on screen. Not reachable today (`bury` is infallible
            // and the `RUN_BURY` arm sets the flag last), but it is the
            // same "fallible work after the state was set" shape the
            // `u` upstream review already caught once.
            let quit = std::mem::take(&mut self.pending_quit);
            result?;
            // `?`'s `q` row is the one modal row that can end the session.
            return Ok(if quit { Flow::Quit } else { Flow::Continue });
        }
        // Plain line scrolling bypasses `keymap.move` entirely, matching
        // the precedent `Transient`'s own picker navigation already sets
        // (`transient.rs`'s `KeyCode::Up`/`Down` arms, unconditional
        // there too): an arrow key - and, since #173, a mouse-wheel notch
        // converted to the identical `Key` - must always move point by
        // one line. `next_line`/`prev_line` in `keymap.move` are a
        // *single* key each, so rebinding them (a Colemak remap onto
        // "n"/"e", say) doesn't add a second key - it takes "down"/"up"
        // away, and #173 explicitly resolves those through the keymap.
        // The result was a wheel notch that silently did nothing whenever
        // a user's own config no longer named "down"/"up" - reported as
        // "scroll doesn't work" and traced to this. Modifier-gated so a
        // config binding `alt+down`/`ctrl+down` to something else, should
        // one ever exist, is untouched.
        match key.code {
            crate::transient::KeyCode::Down if key.is_unmodified() => {
                self.move_line(true);
                return Ok(Flow::Continue);
            }
            crate::transient::KeyCode::Up if key.is_unmodified() => {
                self.move_line(false);
                return Ok(Flow::Continue);
            }
            _ => {}
        }
        let Some(name) =
            crate::keymap::resolve_action(&crate::keymap::key_string(key), &self.keymap)
        else {
            return Ok(Flow::Continue);
        };
        let Some(action) = crate::keymap_actions::KEYMAP_ACTIONS
            .iter()
            .find(|a| a.name == name)
        else {
            return Ok(Flow::Continue);
        };
        (action.handler)(self)
    }

    /// Routes a keypress to the open modal, dispatches whatever git action
    /// it decides on, and refreshes on success. A failed command
    /// propagates via `?` - same behavior as `stage`/`unstage`/`discard`
    /// already have, so popup and non-popup actions fail the same way.
    fn handle_modal_key(&mut self, key: crate::transient::Key) -> Result<(), GitError> {
        let Some(modal) = self.modal.as_mut() else {
            return Ok(());
        };
        let title = modal.title();
        match modal.handle_key(self.service.as_ref(), key, self.metrics, self.prefix_arg) {
            crate::transient::Outcome::None => Ok(()),
            crate::transient::Outcome::Close => {
                // `transient-quit-one`: one level, not the whole stack.
                self.modal = self.modal_parents.pop();
                // A closed modal answers nothing, so anything parked for
                // its answer is dropped with it. `n` on a `magit-confirm`
                // reaches here too, and that is magit's `user-error
                // "Abort"` - the command is over either way, and state
                // left behind would be read by whatever asks next.
                self.pending_rebase = None;
                Ok(())
            }
            crate::transient::Outcome::Done(result) => {
                self.modal = None;
                self.modal_parents.clear();
                result?;
                self.refresh()
            }
            crate::transient::Outcome::Run(job) => {
                self.modal = None;
                self.modal_parents.clear();
                // Handed out rather than run: a popup's row is the slow
                // kind - fetch, pull, push, merge - and running it here
                // would block the loop that has to keep painting.
                self.status = Status::Message(format!("Running {}...", title.to_lowercase()));
                self.pending_job = Some((job, title));
                Ok(())
            }
            crate::transient::Outcome::RunOnTerminal(job) => {
                self.modal = None;
                self.modal_parents.clear();
                // Handed out through the *other* slot: this one opens an
                // editor, so it cannot go to a worker - the terminal
                // belongs to the composition root, which has to give up the
                // alternate screen around it. Nothing is painted meanwhile
                // because there is nothing to paint on: the editor has the
                // screen.
                self.status = Status::Message(format!("Running {}...", title.to_lowercase()));
                self.pending_terminal_job = Some((job, title));
                Ok(())
            }
            crate::transient::Outcome::Dispatch { tag, answers } => {
                let result = self.dispatch_from_modal(tag, answers);
                // A row that ran and closed its popup ends the whole
                // chain, as transient's `transient--do-exit` does - only
                // `q` walks back out one level at a time.
                if self.modal.is_none() {
                    self.modal_parents.clear();
                }
                result
            }
        }
    }

    /// Hands a job out through one of the two slots, for a dispatch
    /// handler that has finished asking and has work left to do.
    ///
    /// The popup engine picks the slot for a row that runs straight from
    /// the popup (`Command::Terminal`/`TerminalIf`); a row that had
    /// questions asked in between is long past its popup by the time there
    /// is a job, so it says which slot it needs here instead.
    pub(crate) fn start_job(
        &mut self,
        title: &'static str,
        job: crate::transient::Job<dyn GitService, GitError>,
        opens_an_editor: bool,
    ) {
        self.status = Status::Message(format!("Running {}...", title.to_lowercase()));
        if opens_an_editor {
            self.pending_terminal_job = Some((job, title));
        } else {
            self.pending_job = Some((job, title));
        }
    }

    /// Re-reads one buffer, if it exists and has anything to re-read.
    ///
    /// The match is written out here rather than behind `refreshable`
    /// because a method taking `&mut self` would borrow the whole session,
    /// and this needs `self.service` and `self.snapshot` at the same time
    /// as one buffer field. Written inline they are disjoint fields, which
    /// the borrow checker allows.
    fn refresh_buffer(&mut self, kind: Buffer) -> Result<(), GitError> {
        use crate::buffer::Refresh;
        let service = self.service.as_ref();
        let snapshot = &self.snapshot;
        let buffer: Option<&mut dyn Refresh> = match kind {
            Buffer::Log => self.log.as_mut().map(|b| b as &mut dyn Refresh),
            Buffer::Refs => self.refs.as_mut().map(|b| b as &mut dyn Refresh),
            Buffer::Cherry => self.cherry.as_mut().map(|b| b as &mut dyn Refresh),
            Buffer::Reflog => self.reflog.as_mut().map(|b| b as &mut dyn Refresh),
            Buffer::Stashes => self.stashes.as_mut().map(|b| b as &mut dyn Refresh),
            Buffer::Submodules => self.submodules.as_mut().map(|b| b as &mut dyn Refresh),
            Buffer::Diff => self.diff.as_mut().map(|b| b as &mut dyn Refresh),
            Buffer::Process => Some(&mut self.process),
            // The status buffer's content *is* the snapshot, which every
            // refresh re-reads before reaching here.
            Buffer::Status => None,
            // A shortlog is one command's output, asked for once. magit's
            // buffer is text with no refresh function at all -
            // `magit-git-shortlog` fills it and nothing re-fills it - so
            // there is nothing to re-read.
            Buffer::Shortlog => None,
            // `magit-log-select-refresh-buffer` re-runs the same
            // `magit--insert-log` the log buffer does, so `g`/`G` here
            // re-read the candidates against the arguments the selection
            // was opened with.
            Buffer::LogSelect => self
                .log_select
                .as_mut()
                .map(|b| b as &mut dyn crate::buffer::Refresh),
        };
        match buffer {
            Some(buffer) => buffer.refresh(service, snapshot),
            None => Ok(()),
        }
    }

    /// `g` - magit's `magit-refresh`: the buffer point is in, plus the
    /// status buffer, which it refreshes as well
    /// (`magit-refresh-status-buffer`). Everything else keeps whatever it
    /// last read, which is what `G` exists to fix.
    pub fn refresh(&mut self) -> Result<(), GitError> {
        self.snapshot = crate::snapshot::build_snapshot(self.service.as_ref())?;
        self.refresh_buffer(self.active)?;
        self.rebuild();
        Ok(())
    }

    /// `G` - `magit-refresh-all`, which is
    /// `(dolist (buffer (magit-mode-get-buffers)) … (magit-refresh-buffer))`:
    /// every buffer of this repository, not just the one showing.
    ///
    /// The distinction is real here, not a formality. `App::refresh`
    /// re-reads only the active buffer, and `bury` gives a read-free path
    /// back onto a stale one - `l`, `RET`, `q` lands on the log's captured
    /// entries. Rows rebuilding every frame does not help: they rebuild
    /// from held *data*, and the data is what goes stale.
    ///
    /// A buffer that was never opened is not refreshed, because in magit
    /// it does not exist. That is `Option::is_none` here rather than a
    /// flag, so it cannot be forgotten.
    pub fn refresh_all(&mut self) -> Result<(), GitError> {
        self.snapshot = crate::snapshot::build_snapshot(self.service.as_ref())?;
        // **Every buffer is refreshed even if an earlier one fails**, which
        // is why these are collected rather than `?`-chained. A parked
        // buffer can become unreadable while you are elsewhere - open `Y`
        // against a branch, `q` back to status, delete the branch - and
        // `bury` does not drop it, so a chain of `?` here would make `G`
        // fail on that buffer *forever*, from any buffer, refreshing
        // nothing else on the way. Verified by hand before this shape was
        // chosen.
        //
        // Magit reaches the same place differently: `magit--git-insert`
        // ignores git's exit code unless `magit-git-debug` is set, so a
        // stale buffer's washer inserts nothing and the `dolist` carries
        // on. wagit reports the failure instead of swallowing it - the
        // status row is where a failed command goes here - but it reports
        // it *after* doing all the work, not instead of it.
        let outcomes: Vec<_> = Buffer::ALL
            .iter()
            .map(|&kind| self.refresh_buffer(kind))
            .collect();
        self.rebuild();
        match outcomes.into_iter().find_map(Result::err) {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.active_outline().selected()
    }

    pub fn select(&mut self, index: usize) {
        self.active_outline_mut().select(index);
    }

    pub fn set_list_height(&mut self, height: u16) {
        self.active_outline_mut().set_list_height(height);
    }

    /// Feeds back what the last frame measured. Called by the composition
    /// root after each draw.
    pub fn observe(&mut self, metrics: wagit_view::Metrics) {
        self.metrics = metrics;
        self.active_outline_mut()
            .set_list_height(metrics.list_height);
    }

    /// Runs `f` against the outline plus the context it needs. Destructures
    /// `self` so the outline is borrowed mutably while the snapshot and
    /// visited-diff cache are borrowed immutably - the compiler can't see
    /// those are disjoint through a `&mut self` method call.
    fn with_outline<R>(&mut self, f: impl FnOnce(&mut Outline, &outline::Context) -> R) -> R {
        let App {
            active,
            outline,
            log,
            refs,
            cherry,
            reflog,
            stashes,
            submodules,
            process,
            shortlog,
            diff,
            snapshot,
            log_select,
            ..
        } = self;
        match active {
            Buffer::Status => f(outline, &outline::Context::Status { snapshot }),
            Buffer::Refs => {
                let crate::refs_buffer::RefsBuffer {
                    focus,
                    counts,
                    listing,
                    cherries,
                    outline,
                    ..
                } = refs.as_mut().expect("the refs buffer is open");
                f(
                    outline,
                    &outline::Context::Refs {
                        listing,
                        focus,
                        counts: *counts,
                        cherries,
                    },
                )
            }
            Buffer::Cherry => {
                let crate::cherry_buffer::CherryBuffer {
                    listing, outline, ..
                } = cherry.as_mut().expect("the cherry buffer is open");
                f(outline, &outline::Context::Cherry { listing })
            }
            Buffer::Reflog => {
                let crate::reflog_buffer::ReflogBuffer {
                    entries,
                    outline,
                    limit,
                    ..
                } = reflog.as_mut().expect("the reflog buffer is open");
                f(
                    outline,
                    &outline::Context::Reflog {
                        entries,
                        limit: *limit,
                    },
                )
            }
            Buffer::Stashes => {
                let crate::stashes_buffer::StashesBuffer {
                    stashes, outline, ..
                } = stashes.as_mut().expect("the stashes buffer is open");
                f(outline, &outline::Context::Stashes { stashes })
            }
            Buffer::Submodules => {
                let crate::submodule_list_buffer::SubmoduleListBuffer { entries, outline } =
                    submodules
                        .as_mut()
                        .expect("the modules-list buffer is open");
                f(outline, &outline::Context::Submodules { entries })
            }
            Buffer::Log => {
                let LogBuffer {
                    entries,
                    outline,
                    args,
                    ..
                } = log.as_mut().expect("the log buffer is open");
                f(
                    outline,
                    &outline::Context::Log {
                        entries,
                        limit: args.limit,
                    },
                )
            }
            Buffer::Process => {
                let crate::log_buffer::ProcessBuffer { entries, outline } = process;
                f(outline, &outline::Context::Process { entries })
            }
            Buffer::Shortlog => {
                let crate::log_buffer::ShortlogBuffer { lines, outline, .. } = shortlog;
                f(outline, &outline::Context::Shortlog { lines })
            }
            // The selection's rows *are* a log's, so it borrows the log
            // context rather than a shape of its own.
            Buffer::LogSelect => {
                let select = log_select
                    .as_mut()
                    .expect("the select buffer is open while it is showing");
                let crate::log_buffer::LogBuffer {
                    entries,
                    outline,
                    args,
                    ..
                } = &mut select.log;
                f(
                    outline,
                    &outline::Context::Log {
                        entries,
                        limit: args.limit,
                    },
                )
            }
            Buffer::Diff => {
                let diff = diff
                    .as_mut()
                    .expect("the diff buffer is only active once opened");
                f(
                    &mut diff.outline,
                    &outline::Context::Diff {
                        subject: &diff.subject,
                        stat: diff.args.stat,
                    },
                )
            }
        }
    }

    // Cursor motion and folding live on `Outline`; `App` forwards so the
    // keymap table and `wagit-render` keep a single entry point.
    pub fn move_next(&mut self) {
        self.active_outline_mut().move_next();
    }
    /// Emacs' `set-mark-command`, on whatever buffer is showing (#125).
    /// Pressing it again on the row the mark is already on **drops** it,
    /// which is Emacs' own `C-SPC C-SPC` - and the only way to get out of a
    /// region without moving point.
    pub fn set_mark(&mut self) {
        let outline = self.active_outline_mut();
        if outline.mark_is_at_point() {
            outline.clear_mark();
        } else {
            outline.set_mark();
        }
    }
    pub fn move_prev(&mut self) {
        self.active_outline_mut().move_prev();
    }
    pub fn move_line(&mut self, forward: bool) {
        self.active_outline_mut().move_line(forward);
    }
    pub fn move_page(&mut self, forward: bool) {
        self.active_outline_mut().move_page(forward);
    }
    pub fn move_sibling(&mut self, forward: bool) {
        self.with_outline(|outline, ctx| outline.move_sibling(ctx, forward));
    }
    /// Jump to the next/previous file row (a wagit extension, not magit).
    pub fn move_file(&mut self, forward: bool) {
        self.active_outline_mut().move_file(forward);
    }
    /// Jump to the next/previous run of changed lines (a wagit extension).
    pub fn move_change(&mut self, forward: bool) {
        self.active_outline_mut().move_change(forward);
    }
    /// `^`, `magit-section-up`.
    pub fn move_parent(&mut self) {
        self.active_outline_mut().move_parent();
    }
    /// `TAB`. In the log buffer a commit row folds its own diff open, which
    /// means fetching it the first time - the one fold that needs git, and
    /// the reason this returns a `Result` where the others don't.
    pub fn toggle(&mut self) -> Result<(), GitError> {
        // A ref row's body is its cherry commits, and reading them is one
        // `git cherry` per ref - so it happens here, once, on the way in.
        // Magit's own washer runs once per section for the same reason.
        if self.active == Buffer::Refs {
            if let Some(Node::Ref { id, .. }) = self.focused_node() {
                let id = id.clone();
                // Refs open collapsed, so a row with nothing cached is
                // always on its way open - there is no wasted read here.
                if !id.is_empty() && !self.refs().cherries.contains_key(&id) {
                    let cherries = self.service.cherries(&self.refs().focus, &id)?;
                    self.refs_mut().cherries.insert(id, cherries);
                }
            }
        }
        if self.active == Buffer::Process {
            if let Some(index) = self.process.entry_at(self.selected()) {
                let crate::log_buffer::ProcessBuffer { entries, outline } = &mut self.process;
                outline.toggle_process(index, &outline::Context::Process { entries });
            }
            return Ok(());
        }
        // A commit is a leaf, as in magit: `magit-section-toggle` on a
        // commit section reports `children: 0` and changes nothing, in the
        // log and the status buffer alike. `RET` (`magit-show-commit`,
        // `visit`) is the only route to a commit's diff. `Node::Commit`
        // offers no `ActionId::Fold`, so `Outline::toggle`'s own gate is
        // what makes this inert - there is no case for it here.
        self.with_outline(|outline, ctx| outline.toggle(ctx));
        Ok(())
    }
    pub fn toggle_all(&mut self) {
        self.with_outline(|outline, ctx| outline.toggle_all(ctx));
    }

    /// `M-1`..`M-4`. Status buffer only for now - a diff/revision
    /// buffer's files sit at a different depth than the status buffer's
    /// own (root-level siblings of the diffstat, not nested under a
    /// section header), and the log/refs/cherry buffers' shapes each need
    /// their own mapping - the same buffer-by-buffer rollout `L`/`D` and
    /// `a`/`v` already followed, rather than one mapping approximated
    /// across shapes it doesn't actually fit.
    pub fn show_level(&mut self, level: u8) {
        self.with_outline(|outline, ctx| outline.show_level(ctx, level));
    }

    /// `1`..`4`, the positional siblings of `M-1`..`M-4` - they fold only
    /// the branch point is in.
    ///
    /// **No longer restricted to the status buffer.** Magit binds both
    /// families in `magit-section-mode-map`, so they work in every section
    /// buffer; the restriction here existed because the depth mapping was
    /// a table written for the status buffer's tree. Depth is derived from
    /// each buffer's own tree now - see `Outline::depth_of` (#141).
    pub fn show_level_at(&mut self, level: u8) {
        self.with_outline(|outline, ctx| outline.show_level_at(ctx, level));
    }

    /// Both buffers, not just the visible one: an action taken from the log
    /// buffer still changes the working tree the status buffer is showing.
    fn rebuild(&mut self) {
        let App {
            outline,
            snapshot,
            log,
            ..
        } = self;
        outline.rebuild(&outline::Context::Status { snapshot });
        if let Some(log) = log {
            log.rebuild();
        }
    }
}
