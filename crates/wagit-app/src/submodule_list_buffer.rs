//! The modules-list buffer: magit's `magit-submodule-list-mode`, opened by
//! the submodule popup's `l` (`magit-list-submodules`).
//!
//! Unlike every other wagit buffer, real magit's own widget here is
//! `tabulated-list-mode`, not a section outline - `magit-repolist-mode`
//! (which it derives from) derives from that in turn. It has no heading of
//! its own inside the buffer text; magit's column headers live in Emacs'
//! header-line, a separate widget wagit has no layer for (see issue #100's
//! research). wagit heads every buffer regardless - "Process log" for the
//! `$` buffer plays the identical role - so this one gets a plain subject
//! text rather than a fabricated section heading.
//!
//! Full column parity (#101-#103): path, branch, version, the four
//! ahead/behind columns, stash count, branch count - all read via
//! `SubmoduleOps::submodule_list_entries`, populated modules only,
//! matching `magit-submodule-list-refresh`'s own filter. `RET` is
//! `magit-repolist-status` (#104), which re-points the session at the
//! module at point rather than opening a buffer over this repository -
//! the one row here that leaves the superproject behind, and the reason
//! `ActionId::VisitModule` is its own id rather than a reuse of the other
//! `Visit*` ids.

use wagit_domain::types::SubmoduleListEntry;

use crate::outline::{Context, Outline};

/// The buffer's header subject - see the module doc comment for why this
/// is a plain title rather than a `magit-insert-heading` reproduction.
pub const HEADING: &str = "Modules";

pub struct SubmoduleListBuffer {
    pub entries: Vec<SubmoduleListEntry>,
    pub outline: Outline,
}

impl SubmoduleListBuffer {
    pub fn open(entries: Vec<SubmoduleListEntry>) -> Self {
        let mut buffer = SubmoduleListBuffer {
            entries,
            outline: Outline::empty(),
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn rebuild(&mut self) {
        let SubmoduleListBuffer { entries, outline } = self;
        outline.rebuild(&Context::Submodules { entries });
    }
}
