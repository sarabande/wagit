//! Building the [`View`] the renderer consumes - the application side of
//! the port in `wagit-view`.
//!
//! This is where `Modal`'s internals get read, and the only place they are
//! read outside this crate's own dispatch. Presentation used to reach into
//! those variants directly; now it receives the result.

use wagit_view::{Header, Margin, MarginStyle, StatusLine, View};

use super::App;
use crate::modal::Modal;

/// The commit-row margin each buffer gets, which magit keys off the major
/// mode - `magit-status-margin` in the status buffer, `magit-log-margin` in
/// the log.
///
/// The two are **not** the same, and the difference comes from the Doom
/// configuration wagit is calibrated against rather than from magit's own
/// defaults. `magit-status-margin` ships as `(nil age ... t 18)` - hidden -
/// and that configuration sets `(t age-abbreviated ... author 18)`,
/// turning it on and shortening the unit to one character.
/// `magit-log-margin` ships as `(t age ... t 18)`, already on and
/// unabbreviated, and that config leaves it alone. So the status buffer
/// reads `3d` where the log reads `3 days`.
///
/// The process and diff buffers have no commit rows, so no margin.
///
/// The log's INIT and AUTHOR fields are buffer state rather than
/// configuration, because `magit-toggle-margin` and
/// `magit-toggle-margin-details` flip them per buffer - which is why this
/// takes the log buffer rather than only the `Buffer` discriminant.
fn margin_for(
    buffer: crate::app::Buffer,
    log: Option<&crate::log_buffer::LogBuffer>,
) -> Option<Margin> {
    match buffer {
        crate::app::Buffer::Status => Some(Margin {
            style: MarginStyle::Abbreviated,
            details: true,
            author_width: 18,
        }),
        crate::app::Buffer::Log => {
            // Showing the log buffer means it exists, the same invariant
            // `App::log()` rests on.
            let log = log.expect("the log buffer is open while it is showing");
            log.margin_visible.then_some(Margin {
                style: MarginStyle::Age,
                details: log.margin_details,
                author_width: 18,
            })
        }
        // `magit-refs-margin`'s INIT field ships nil - the refs buffer's
        // margin is hidden by default, and the reference configuration
        // does not change it.
        crate::app::Buffer::Process | crate::app::Buffer::Diff | crate::app::Buffer::Refs => None,
        // `magit-cherry-margin` is `(t age … t 18)` - shown, with the
        // author - where `magit-refs-margin`'s INIT is nil.
        crate::app::Buffer::Cherry => Some(Margin {
            style: MarginStyle::Age,
            details: true,
            author_width: 18,
        }),
    }
}

impl App {
    /// Everything the renderer needs for one frame, and nothing else.
    pub fn view(&self) -> View<'_> {
        View {
            margin: margin_for(self.buffer(), self.log.as_ref()),
            refine_hunks: self.refine_hunks,
            header: match self.buffer() {
                crate::app::Buffer::Status => Header::Status(&self.snapshot.branch),
                crate::app::Buffer::Log => Header::Log {
                    subject: &self.log().subject,
                },
                crate::app::Buffer::Process => Header::Log {
                    subject: "Process log",
                },
                // Magit's own header line for this buffer is
                // `(format "%s %s" magit-buffer-refs-upstream args)` - the
                // focus ref, then whatever arguments it was opened with.
                crate::app::Buffer::Refs => Header::Log {
                    subject: &self.refs().focus,
                },
                crate::app::Buffer::Cherry => Header::Cherry {
                    head: &self.cherry().listing.head,
                    head_summary: &self.cherry().listing.head_summary,
                    upstream: &self.cherry().listing.upstream,
                    upstream_summary: &self.cherry().listing.upstream_summary,
                },
                // Magit heads the revision buffer with the refs pointing at
                // the commit and its full hash, which is exactly what this
                // carries - see `Header::Revision`.
                // A revision heads its buffer with refs + hash, as magit
                // does. A plain diff has no heading in magit at all - but
                // wagit heads every buffer, so it names what is being
                // diffed in the slot the log's "Commits in main" fills.
                crate::app::Buffer::Diff => match &self.diff().subject {
                    crate::diff_buffer::DiffSubject::Revision(detail) => Header::Revision {
                        refs: &detail.refs,
                        sha: &detail.sha,
                    },
                    crate::diff_buffer::DiffSubject::Plain { title, .. } => {
                        Header::Log { subject: title }
                    }
                    // magit's stash buffer has no heading line of its own,
                    // but wagit heads every buffer - so the stash's own
                    // ref fills the slot, as `stash list` writes it.
                    crate::diff_buffer::DiffSubject::Stash { title, .. } => {
                        Header::Log { subject: title }
                    }
                },
            },
            rows: self.nodes(),
            selected: self.selected(),
            status: match self.status() {
                crate::app::Status::Idle => StatusLine::Hints,
                crate::app::Status::Message(text) => StatusLine::Message(text),
                crate::app::Status::Error(text) => StatusLine::Error(text),
            },
            modal: self.modal.as_ref().map(Modal::view),
        }
    }
}
