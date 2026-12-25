//! Building the [`View`] the renderer consumes - the application side of
//! the port in `wagit-view`.
//!
//! This is where `Modal`'s internals get read, and the only place they are
//! read outside this crate's own dispatch. Presentation used to reach into
//! those variants directly; now it receives the result.

use wagit_view::{Header, Margin, StatusLine, View};

use super::App;
use crate::modal::Modal;

/// The commit-row margin each buffer gets, resolved from that buffer's own
/// [`MarginState`](crate::margin::MarginState) - magit's
/// `magit--right-margin-config`, which `magit--right-margin-option`
/// (magit-margin.el:62) keys off the major mode.
///
/// **Every margin-bearing buffer holds its own now**, where only the log
/// and the selection used to: `L` is `magit-margin-settings` in the refs,
/// reflog, cherry and stashes buffers, so each has three commands that
/// edit it (#159). The per-buffer *defaults* live on `MarginState`'s
/// constructors, probed from the `magit-*-margin` defcustoms rather than
/// recalled.
///
/// The process, shortlog, diff and submodule buffers have no commit rows;
/// `magit--right-margin-option` answers nil for their modes too, which is
/// what makes `magit-toggle-margin`'s own `user-error` there unreachable
/// in wagit - `L` never opens this popup in one.
///
/// `author_width` is 18 everywhere: all seven defcustoms ship it and no
/// command moves it.
fn margin_for(app: &App) -> Option<Margin> {
    use crate::app::Buffer;

    // Each accessor rests on the same invariant `App::log` does - showing
    // a buffer means it is open.
    let (state, shortstat) = match app.buffer() {
        // Real state now (#166), not the constant this comment used to
        // point at - `L`'s `[Margin]` group edits it through
        // `App::active_margin_mut`. No shortstat: the status buffer's
        // commit rows have no per-buffer shortstat state to draw, which
        // is `x`'s own recorded gap on that row.
        Buffer::Status => (app.status_margin(), false),
        Buffer::Log => {
            let log = app.log();
            (log.margin, log.margin_shortstat)
        }
        // `magit-log-select-margin` probed byte-identical to
        // `magit-log-margin`, and the selection carries its own
        // `LogBuffer` rather than the `l` one, which may not be open.
        Buffer::LogSelect => {
            let select = app.log_select();
            (select.log.margin, select.log.margin_shortstat)
        }
        Buffer::Refs => (app.refs().margin, false),
        Buffer::Reflog => (app.reflog().margin, false),
        Buffer::Stashes => (app.stashes().margin, false),
        Buffer::Cherry => (app.cherry().margin, false),
        // `tabulated-list-mode` has no margin concept at all.
        Buffer::Process | Buffer::Shortlog | Buffer::Diff | Buffer::Submodules => return None,
    };
    state.visible.then_some(Margin {
        style: state.style,
        details: state.details,
        author_width: 18,
        shortstat,
    })
}

impl App {
    /// Everything the renderer needs for one frame, and nothing else.
    pub fn view(&self) -> View<'_> {
        View {
            margin: margin_for(self),
            refine_hunks: self.refine_hunks,
            syntax_highlight: self.syntax_highlight,
            header: match self.buffer() {
                crate::app::Buffer::Status => Header::Status(&self.snapshot.branch),
                crate::app::Buffer::Log => Header::Log {
                    subject: &self.log().subject,
                },
                // Magit replaces this buffer's header line with the
                // usage message - `magit-set-header-line-format` on the
                // `%p`/`%q` sentence - rather than heading it with the
                // log's `Commits in <rev>`. So the message *is* the
                // header, which is why the buffer carries it.
                crate::app::Buffer::LogSelect => Header::Log {
                    subject: &self.log_select().usage,
                },
                crate::app::Buffer::Process => Header::Log {
                    subject: "Process log",
                },
                crate::app::Buffer::Shortlog => Header::Log {
                    subject: &self.shortlog().subject,
                },
                // Magit's own header line for this buffer is
                // `(format "%s %s" magit-buffer-refs-upstream args)` - the
                // focus ref, then whatever arguments it was opened with.
                crate::app::Buffer::Refs => Header::Log {
                    subject: &self.refs().focus,
                },
                // `(magit-set-header-line-format (concat "Reflog for "
                // magit-buffer-refname))`.
                crate::app::Buffer::Reflog => Header::Log {
                    subject: &self.reflog().subject,
                },
                // This buffer's heading is buffer text in magit rather than
                // a header line, and sits on the root section - which
                // magit refuses to fold. So it is a header here, not a
                // foldable row. See `stashes_buffer::HEADING` for the
                // `(t)`.
                crate::app::Buffer::Stashes => Header::Log {
                    subject: crate::stashes_buffer::HEADING,
                },
                // magit's own header here is Emacs' header-line - a
                // widget wagit has no layer for (issue #100) - so this is
                // a plain title, the way the process buffer's "Process
                // log" is.
                crate::app::Buffer::Submodules => Header::Log {
                    subject: crate::submodule_list_buffer::HEADING,
                },
                crate::app::Buffer::Cherry => Header::Cherry {
                    head: &self.cherry().listing.head,
                    head_summary: &self.cherry().listing.head_summary,
                    upstream: &self.cherry().listing.upstream,
                    upstream_summary: &self.cherry().listing.upstream_summary,
                },
                // A revision heads its buffer with the refs pointing at the
                // commit and its full hash, as magit does - see
                // `Header::Revision`.
                //
                // **Every diff-family buffer sets a header line in magit**,
                // which this comment denied on three counts until #119
                // dumped them: `magit-diff-refresh-buffer`
                // (magit-diff.el:2362) heads a plain diff,
                // `magit-stash-refresh-buffer` (magit-stash.el:629) heads a
                // stash, and the merge preview was called "the one that
                // does". Each arm below carries magit's own wording now.
                crate::app::Buffer::Diff => match &self.diff().subject {
                    crate::diff_buffer::DiffSubject::Revision(detail) => Header::Revision {
                        refs: &detail.refs,
                        sha: &detail.sha,
                    },
                    crate::diff_buffer::DiffSubject::Plain { title, .. } => {
                        Header::Log { subject: title }
                    }
                    // `(magit-set-header-line-format
                    // (format "Preview merge of %s into %s" rev branch))`,
                    // magit-diff.el:3352.
                    crate::diff_buffer::DiffSubject::MergePreview { heading, .. } => {
                        Header::Log { subject: heading }
                    }
                    // `magit-stash-refresh-buffer` (magit-stash.el:629):
                    // `(concat (capitalize magit-buffer-revision) " "
                    // (magit-rev-format "%s" ...))` - so `Stash@{0}` with
                    // the stash's own subject after it. The capital is
                    // magit's `capitalize` of the ref, not a spelling
                    // wagit chose.
                    crate::diff_buffer::DiffSubject::Stash { title, .. } => {
                        Header::Log { subject: title }
                    }
                },
            },
            rows: self.nodes(),
            selected: self.selected(),
            region: self.active_outline().region_rows(),
            status: match self.status() {
                crate::app::Status::Idle => StatusLine::Hints,
                crate::app::Status::Message(text) => StatusLine::Message(text),
                crate::app::Status::Error(text) => StatusLine::Error(text),
            },
            modal: self.modal.as_ref().map(Modal::view),
        }
    }
}
