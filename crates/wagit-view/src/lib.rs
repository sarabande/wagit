//! The contract between the application layer and whatever draws it.
//!
//! `wagit-app` builds a [`View`]; `wagit-render` renders one. Neither depends on
//! the other — they meet here. That's what stops the presenter reaching
//! into `App`'s internals: it never receives an `App`, and (outside its own
//! tests) cannot even name one.
//!
//! Everything here is plain borrowed data. No ratatui types, because a
//! second front end shouldn't have to care; and no decisions, because
//! deciding is the application's job. Where a choice is presentational —
//! that a highlighted picker candidate gets a `>` marker, that a disabled
//! action is dimmed — the data says *which* item is highlighted or
//! disabled, and the renderer picks the glyph.

pub mod node;

use std::borrow::Cow;
use wagit_domain::types::Branch;

pub use node::{LineKind, Node, SectionKind};

/// What the renderer measured while drawing, handed back so the session can
/// size its paging. The renderer never writes to app state - it reports,
/// and the composition root feeds this in.
#[derive(Default, Clone, Copy)]
pub struct Metrics {
    /// Rows the outline list could show.
    pub list_height: u16,
    /// Rows the open modal could show.
    pub modal_height: u16,
    /// Rows the open modal *wanted* - more than `modal_height` means it is
    /// scrollable.
    pub modal_content: u16,
}

/// Which buffer the rows came from, and what heads it.
///
/// wagit has two buffers over one row vocabulary, as magit does. They share
/// everything below the header - the rows, the cursor, the folding - and
/// differ only in what is written above them, so this is the whole of the
/// difference as far as the renderer is concerned.
pub enum Header<'a> {
    /// The status buffer's `Head:`/`Merge:`/`Push:`/`Tag:` lines.
    Status(&'a Branch),
    /// The log buffer's single heading, e.g. `Commits in main`.
    Log { subject: &'a str },
    /// The revision buffer's first line: the refs pointing at the commit,
    /// then its full hash. Magit heads that buffer with exactly this line,
    /// which is why it is a header rather than a row - putting it in the
    /// rows would print the hash twice.
    Revision { refs: &'a [String], sha: &'a str },
    /// The cherry buffer's two lines - magit inserts them into the buffer
    /// (`magit-insert-cherry-headers`) rather than into a header line, but
    /// they are the status buffer's own `Head:`/upstream inserters and so
    /// belong in the slot wagit puts those in. The label is `Upstream:`
    /// here, which magit passes explicitly in place of `Merge:`/`Rebase:`.
    Cherry {
        head: &'a str,
        head_summary: &'a str,
        upstream: &'a str,
        upstream_summary: &'a str,
    },
}

/// The bottom line: magit's echo area and its `mode-line-process` status,
/// merged into the one row a single-pane TUI has to spare.
///
/// Magit puts nothing at the bottom of its *buffer* - the mode line and
/// echo area below it belong to Emacs. wagit has neither, so the row does
/// double duty: key hints while there is nothing to say, and the last
/// command's outcome when there is.
pub enum StatusLine<'a> {
    /// Nothing to report, so the row shows what the keys do instead.
    Hints,
    /// A command is in flight. Set by the composition root rather than by
    /// the session: git runs synchronously inside `handle_key`, so the only
    /// frame that can appear while a command runs is the one drawn just
    /// before dispatching it - and the loop, not the session, is what knows
    /// that moment.
    Busy,
    Message(&'a str),
    /// A git command that failed. Reported here rather than in a modal:
    /// magit tints the mode line and lets you carry on, and a refused push
    /// is a routine outcome, not something to block on.
    Error(&'a str),
}

/// How the age in a commit row's margin is spelled - magit's
/// `magit-log-margin` STYLE field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarginStyle {
    /// `age`: `" 3 days"`.
    Age,
    /// `age-abbreviated`: `" 3d"`.
    Abbreviated,
    /// The third style `magit-cycle-margin-style` reaches: a
    /// `format-time-string` date rather than a relative age.
    /// `magit-log-margin`'s own STYLE slot is the symbol `age` (not a
    /// string) under the Doom configuration wagit is calibrated against,
    /// so `magit-cycle-margin-style`'s own fallback format applies -
    /// `"%Y-%m-%d %H:%M "`, checked against `magit-margin.el` rather than
    /// assumed.
    Date,
}

/// The margin drawn at the right edge of every commit row.
///
/// Which buffer is showing decides this, exactly as magit keys it off the
/// major mode (`magit-status-margin` vs `magit-log-margin`), so it arrives
/// here already resolved rather than being re-derived while drawing.
/// `None` for a buffer whose rows aren't commits, and for one whose margin
/// is configured off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Margin {
    pub style: MarginStyle,
    /// `magit-log-margin`'s AUTHOR: whether the author is shown beside the
    /// age at all. Magit's `magit-toggle-margin-details` flips it, and
    /// with it off the margin is the age alone.
    pub details: bool,
    /// `magit-log-margin`'s AUTHOR-WIDTH: the columns the author's name
    /// gets, truncated or space-padded to fit.
    pub author_width: usize,
    /// `magit-log-margin-show-shortstat`, flipped by `L x`
    /// (`magit-toggle-log-margin-style`).
    ///
    /// **Not a fourth [`MarginStyle`], and deliberately so.** Magit keeps
    /// it in a `defvar-local` of its own, and `magit-log-format-margin`
    /// consults it *before* the style: on, the margin is the shortstat and
    /// nothing else - no author, no age - and `magit-log-margin-width`
    /// hard-returns 16, ignoring the AUTHOR and STYLE fields entirely. So
    /// it overrides the other two fields rather than sitting beside them
    /// as a third value of one of them.
    pub shortstat: bool,
}

/// Everything needed to draw one frame.
pub struct View<'a> {
    pub header: Header<'a>,
    /// The commit-row margin for this buffer, if it has one.
    pub margin: Option<Margin>,
    /// The status outline, already flattened and folded.
    pub rows: &'a [Node],
    /// Index into `rows`, or `None` on an empty buffer.
    pub selected: Option<usize>,
    /// The rows a valid region covers - `magit-region-sections` (#125).
    /// Empty when there is no region, which is the common case.
    ///
    /// **On the `View`, not on `Node`.** #125 asked which of the two
    /// carries the selection; `selected` above already settles it by
    /// precedent. A `Node` says what a row *is*, and being in a region is
    /// transient session state about where point and the mark happen to
    /// be - the same reason the cursor is an index here rather than a flag
    /// on a row.
    ///
    /// Indices rather than a span: magit paints the *heading* of each
    /// selected section and leaves the rows between them alone, so a
    /// contiguous range would colour hunk bodies magit does not.
    pub region: Vec<usize>,
    /// Whether the hunk point is in gets word-level refinement -
    /// `magit-diff-refine-hunk`, flipped by `magit-diff-toggle-refine-hunk`
    /// (`D t`).
    ///
    /// Session state rather than configuration, and it reaches the renderer
    /// through the `View` because refinement happens while rows are built.
    /// Magit's variable has three values; wagit's is a boolean, because
    /// `'all` is a divergence this repo keeps on purpose - wagit rebuilds
    /// rows every frame, where magit refines once at wash time.
    pub refine_hunks: bool,
    /// Token colour in diffs (#179). Not magit: opt-in through the git
    /// config key `wagit.syntax`, default off so the stock look is magit's.
    pub syntax_highlight: bool,
    pub status: StatusLine<'a>,
    /// The popup drawn over the buffer, if one is open.
    pub modal: Option<ModalView<'a>>,
}

/// A popup, in the three shapes it can take.
/// One row of a popup: its key, its label, and whether it can actually
/// run. A row that cannot is still listed - magit lists them, and the
/// renderer dims them - so the flag travels with the row rather than the
/// row being dropped.
pub type ActionRow = (&'static str, String, bool);

/// A popup group: its heading, then its rows. The heading is owned because
/// it can be built per-open from the transient's subject (`Configure
/// {remote}`), which is not known until the popup opens.
pub type ActionGroup = (String, Vec<ActionRow>);

pub enum ModalView<'a> {
    /// A transient's switch rows and action columns.
    Transient {
        title: &'static str,
        switches: Vec<SwitchRow>,
        /// Action rows bucketed by column heading, as
        /// `(key, label, enabled)`. The key is a string rather than a char
        /// because Magit binds multi-keystroke rows (`fu`, `pp`, `d u`), and
        /// the label is owned because it may name what the popup acts on
        /// (`remote.origin.url`), which is only known at open time. The
        /// `bool` is whether the action can actually run; rows that can't
        /// are still listed (matching Magit) for the renderer to dim.
        groups: Vec<ActionGroup>,
    },
    /// A transient's open text-entry or picker sub-step, which replaces the
    /// switch/action display while active.
    Input {
        /// Borrowed for a question whose wording is fixed, owned for one
        /// that names a runtime value - `Move <file> to destination`,
        /// `Push <source> to`. A view is rebuilt per frame, so an owned
        /// `String` here would allocate for every fixed prompt too.
        prompt: Cow<'a, str>,
        typed: &'a str,
        candidates: Option<CandidateList<'a>>,
    },
    /// A yes/no prompt guarding a destructive action. Rendered as a single
    /// line; the action itself is held by the session, not described here.
    Confirm { prompt: Cow<'a, str> },
}

/// One toggleable switch, with its current state already resolved - the
/// renderer shouldn't have to cross-reference a separate set of enabled
/// chords to decide between `[x]` and `[ ]`.
pub struct SwitchRow {
    /// Column heading this switch belongs under.
    pub group: &'static str,
    /// The chord that toggles it, e.g. `"-a"`.
    pub chord: &'static str,
    pub label: &'static str,
    /// Whether wagit implements this switch at all. Unsupported ones are
    /// still listed (matching Magit) for the renderer to dim.
    pub supported: bool,
    /// Whether it is currently toggled on.
    pub on: bool,
    /// What a value-carrying option currently holds - magit's `-n256`,
    /// `--grep=x`. `None` for a plain toggle, which has no value to show,
    /// and for a value option that is unset.
    ///
    /// Resolved here rather than in the renderer for the same reason `on`
    /// is: the popup's state stays in the session, and presentation
    /// receives an answer rather than a lookup.
    pub value: Option<String>,
}

/// A picker's live-filtered candidates and which one is highlighted.
pub struct CandidateList<'a> {
    pub matches: Vec<&'a str>,
    pub selected: usize,
}
