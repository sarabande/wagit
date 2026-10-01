//! The stashes buffer: magit's `magit-stashes-mode`, opened by the stash
//! popup's `l` (`magit-stash-list`).
//!
//! `magit-stashes-mode` derives from `magit-reflog-mode`, and shares
//! nothing that matters with it. The read is `refs/stash`'s reflog under a
//! different format, the wash style is `stash` rather than `reflog` - so
//! `magit-log-wash-rev`'s row-number and action columns, both gated on
//! `(eq style 'reflog)`, are absent - and the section type is `stash`,
//! which is what makes `RET` here `magit-stash-show` rather than
//! `magit-show-commit`.
//!
//! The heading is the buffer's, not a row's: `magit-stashes-refresh-buffer`
//! puts it on the `stashesbuf` section that wraps the whole buffer, and
//! magit refuses to fold `magit-root-section` ("Cannot hide root section"),
//! so there is nothing foldable about it. That is why it goes in the
//! header slot - the same place the cherry buffer's own in-buffer headers
//! go - rather than becoming a `Node::SectionHeader` that `TAB` would
//! collapse.

use wagit_domain::types::Stash;

use crate::outline::{Context, Outline};

/// magit's heading for this buffer, `(t)` and all.
///
/// `magit-insert-heading t` writes ` (t)` as a placeholder for the child
/// count, and `magit-insert-child-count` - which would rewrite it once the
/// rows are in - is called from `magit-insert-section--finish` only for a
/// section that is *not* the root. Here the section carrying the heading
/// is the root, so the placeholder is what a real Magit draws. Dumped from
/// a live Doom Magit rather than inferred; the elisp reads as though it
/// says "Stashes (3)".
///
/// magit's other arm - `Stashes [<ref>]`, for a listing over some ref
/// other than `refs/stash` - is not ported: `magit-stash-list` is the only
/// thing that opens this buffer and it passes no ref, so that branch
/// cannot fire.
pub const HEADING: &str = "Stashes (t)";

pub struct StashesBuffer {
    pub stashes: Vec<Stash>,
    /// `magit--right-margin-config` for this buffer.
    ///
    /// `magit-stashes-margin`, which is byte-identical to
    /// `magit-reflog-margin` - the one thing this buffer really does
    /// inherit from the reflog one, which it otherwise only derives from.
    pub margin: crate::margin::MarginState,
    pub outline: Outline,
}

impl StashesBuffer {
    pub fn open(stashes: Vec<Stash>) -> Self {
        let mut buffer = StashesBuffer {
            stashes,
            margin: crate::margin::MarginState::reflog(),
            outline: Outline::empty(),
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn rebuild(&mut self) {
        let StashesBuffer {
            stashes, outline, ..
        } = self;
        outline.rebuild(&Context::Stashes { stashes });
    }
}
