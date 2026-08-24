//! The log buffer: magit's `magit-log-mode` as a second view over the same
//! outline machinery the status buffer uses.
//!
//! In magit the log is a *buffer*, not a popup - it carries the whole
//! command set, and `n`/`p`/`TAB`/`M-n` behave there exactly as they do in
//! the status buffer, because both inherit `magit-section-mode-map`. wagit
//! has one pane rather than windows, so "buffer" becomes "which outline is
//! on screen"; everything else follows, including that its rows are the
//! same `Node` vocabulary and so get the same diff rendering.
//!
//! This owns no git access, and no diffs: a commit is a leaf here as it is
//! in magit, so the log lists commits and nothing else. `RET`
//! (`magit-show-commit`) opens a commit in the revision buffer.

use wagit_domain::types::{LogArgs, LogEntry};

use crate::outline::{Context, Outline};

pub struct LogBuffer {
    /// One entry per *line*, not per commit: `--graph` emits commit-less
    /// lines where lanes fork and join, and magit keeps them. See
    /// [`LogEntry`].
    pub entries: Vec<LogEntry>,
    /// The arguments these rows were read with, kept so `g` can re-read
    /// them and `L` can edit them - magit's buffer-local
    /// `magit-buffer-log-args`. Without this the switches would only ever
    /// affect the *next* log opened, never the one on screen.
    pub args: LogArgs,
    /// Whether the margin is shown, and whether it carries the author -
    /// magit's INIT and AUTHOR fields, which `magit-toggle-margin` and
    /// `magit-toggle-margin-details` flip. Buffer-local in magit, and here
    /// too: hiding the log's margin leaves the status buffer's alone.
    ///
    /// STYLE is absent because wagit does not implement
    /// `magit-cycle-margin-style` - it cycles *three* ways, the third
    /// being a `format-time-string` date, and wagit has no local-time
    /// formatting.
    pub margin_visible: bool,
    pub margin_details: bool,
    pub outline: Outline,
    /// The heading line, e.g. `Commits in main` - magit's own wording for
    /// the log buffer's header.
    pub subject: String,
}

impl LogBuffer {
    pub fn open(entries: Vec<LogEntry>, args: LogArgs, subject: String) -> Self {
        let mut buffer = LogBuffer {
            entries,
            args,
            margin_visible: true,
            margin_details: true,
            outline: Outline::empty(),
            subject,
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn context(&self) -> Context<'_> {
        Context::Log {
            entries: &self.entries,
        }
    }

    pub fn rebuild(&mut self) {
        let LogBuffer {
            entries, outline, ..
        } = self;
        outline.rebuild(&Context::Log { entries });
    }
}

/// The `$` process buffer: every `git` wagit ran, with its output.
///
/// Lives beside `LogBuffer` because it is the same idea - a third view over
/// the one outline - and holds no more than its rows and where they came
/// from.
pub struct ProcessBuffer {
    pub entries: Vec<wagit_domain::types::ProcessEntry>,
    pub outline: Outline,
}

impl Default for ProcessBuffer {
    fn default() -> Self {
        ProcessBuffer {
            entries: Vec::new(),
            outline: Outline::empty(),
        }
    }
}

impl ProcessBuffer {
    pub fn open(entries: Vec<wagit_domain::types::ProcessEntry>) -> Self {
        let mut buffer = ProcessBuffer {
            entries,
            outline: Outline::empty(),
        };
        buffer.rebuild();
        // Magit's process buffer is something you read the end of.
        let last = buffer.outline.nodes().len().saturating_sub(1);
        buffer.outline.select(last);
        buffer
    }

    pub fn rebuild(&mut self) {
        let ProcessBuffer { entries, outline } = self;
        outline.rebuild(&Context::Process { entries });
    }

    /// Which log entry the row at `selected` belongs to - its position among
    /// the `Process` rows, which is its position in the log.
    pub fn entry_at(&self, selected: Option<usize>) -> Option<usize> {
        let index = selected?;
        let node = self.outline.nodes().get(index)?;
        if !matches!(node, wagit_view::node::Node::Process { .. }) {
            return None;
        }
        Some(
            self.outline.nodes()[..index]
                .iter()
                .filter(|n| matches!(n, wagit_view::node::Node::Process { .. }))
                .count(),
        )
    }
}
