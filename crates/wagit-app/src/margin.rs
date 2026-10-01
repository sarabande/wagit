//! A buffer's right margin, and the three commands that change it.
//!
//! This is magit's `magit--right-margin-config` (magit-margin.el:56): one
//! buffer-local list per margin-bearing buffer, whose car/cadr/nth-3 are
//! exactly the three things `magit-toggle-margin`,
//! `magit-cycle-margin-style` and `magit-toggle-margin-details` flip.
//!
//! **One struct rather than three fields because magit keeps one list**,
//! and because the three share a property the fourth margin setting does
//! not: `(put 'magit--right-margin-config 'permanent-local t)` at
//! magit-margin.el:57, where `magit-log-margin-show-shortstat`
//! (magit-log.el:1670) carries no such `put`. That asymmetry is already
//! recorded as the reason `open_log_with` takes a `keep_shortstat`
//! parameter; keeping the shortstat *outside* this struct is the same
//! fact expressed in the types.
//!
//! Each buffer's starting value is its own `magit-*-margin` defcustom,
//! read from a live Emacs rather than recalled - see [`MarginState`]'s
//! constructors, which carry the probed values.

use wagit_view::MarginStyle;

/// The permanent-local half of a buffer's margin configuration.
///
/// `width` and `author_width` are absent on purpose: every one of the
/// seven margin defcustoms ships `magit-log-margin-width` and `18`, and
/// no command changes either. They are constants at the point of use
/// rather than state nothing can move.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MarginState {
    /// The list's car - `INIT`, flipped by `magit-toggle-margin` (`L`).
    pub visible: bool,
    /// `STYLE`, cycled by `magit-cycle-margin-style` (`l`).
    pub style: MarginStyle,
    /// `AUTHOR`, flipped by `magit-toggle-margin-details` (`d`) - which
    /// decides whether the author column *exists*, not merely whether it
    /// is blank: `margin::width` drops its 19 columns with it.
    pub details: bool,
}

impl MarginState {
    const fn new(visible: bool, style: MarginStyle, details: bool) -> Self {
        MarginState {
            visible,
            style,
            details,
        }
    }

    /// `magit-log-margin` and `magit-log-select-margin`, which probed
    /// byte-identical: `(t age magit-log-margin-width t 18)`.
    pub const fn log() -> Self {
        Self::new(true, MarginStyle::Age, true)
    }

    /// **The Doom configuration's `magit-status-margin`**, not magit's:
    /// this is the one of the seven the reference machine overrides.
    /// Stock ships `(nil age ... nil 18)` - hidden - and
    /// the reference Doom config sets
    /// `(t age-abbreviated magit-log-margin-width author 18)`, which is
    /// why the status buffer reads ` 3d` where the log reads ` 3 days`.
    pub const fn status() -> Self {
        Self::new(true, MarginStyle::Abbreviated, true)
    }

    /// `magit-cherry-margin`, `(t age ... t 18)` - the one non-log buffer
    /// that shows the author.
    pub const fn cherry() -> Self {
        Self::new(true, MarginStyle::Age, true)
    }

    /// `magit-reflog-margin` and `magit-stashes-margin`, both
    /// `(t age ... nil 18)` - shown, ages, **no author**. So a reflog row
    /// carries an author it never draws.
    pub const fn reflog() -> Self {
        Self::new(true, MarginStyle::Age, false)
    }

    /// `magit-refs-margin`, `(nil age ... nil 18)` - `INIT` nil, so the
    /// refs buffer opens with no margin at all and `L` is how you get one.
    ///
    /// **Not the only one of the seven that ships nil** -
    /// `magit-status-margin` does too (magit-status.el:193), and this doc
    /// said otherwise until a review caught it against the same probe
    /// output it was written from. What makes this the only buffer that
    /// *starts* without a margin is the reference configuration:
    /// `config-magit.el:25` overrides the status one to `t` and leaves
    /// this alone.
    pub const fn refs() -> Self {
        Self::new(false, MarginStyle::Age, false)
    }

    /// `magit-toggle-margin`, `(setcar config (not (magit--right-margin-active)))`.
    pub fn toggle_visible(&mut self) {
        self.visible = !self.visible;
    }

    /// `magit-toggle-margin-details`, `(setf (nth 3 config) (not (nth 3 config)))`.
    pub fn toggle_details(&mut self) {
        self.details = !self.details;
    }

    /// `magit-cycle-margin-style`'s `pcase`: `age` -> `age-abbreviated`
    /// -> the buffer's own configured default if that is a *string*,
    /// else `"%Y-%m-%d %H:%M "` -> back to `age`.
    ///
    /// **The third state is the date format for every buffer here**, not
    /// a per-buffer value: the fallback is consulted only when the
    /// buffer's own `STYLE` default is a string, and all seven
    /// `magit-*-margin` defcustoms ship the symbol `age`. So the cycle is
    /// three-long and identical everywhere, which is why this takes no
    /// buffer.
    pub fn cycle_style(&mut self) {
        self.style = match self.style {
            MarginStyle::Age => MarginStyle::Abbreviated,
            MarginStyle::Abbreviated => MarginStyle::Date,
            MarginStyle::Date => MarginStyle::Age,
        };
    }
}
