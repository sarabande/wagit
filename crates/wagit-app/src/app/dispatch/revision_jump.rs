//! `magit-revision-jump`'s own menu, opened by `App::open_revision_jump`
//! (#163). Every row moves the cursor and touches no git, so - like the
//! status buffer's own `Jump` popup - these hand a tag back rather than
//! becoming a job. `enabled` already refused any row whose section is
//! absent, so a real dispatch here can only be for a section that exists.

use super::App;
use wagit_domain::GitError;
use wagit_view::node::{Node, SectionKind};

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    use crate::revision_jump_actions::{JUMP_DIFF, JUMP_DIFFSTAT, JUMP_HEADERS, JUMP_MESSAGE};

    // Read before the modal is dropped - `magit-define-section-jumper`
    // and the diffstat/diff suffixes are all `(interactive "P")`, so each
    // reads its own prefix argument at press time. Nothing here clears
    // it; the flag belongs to this keypress either way.
    let expand = app.prefix_arg();
    app.modal = None;

    let index = match tag {
        JUMP_HEADERS => app
            .active_outline()
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::RevisionField { .. })),
        JUMP_MESSAGE => app
            .active_outline()
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::MessageLine { .. })),
        JUMP_DIFFSTAT => diffstat_target(app),
        JUMP_DIFF => app
            .active_outline()
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { .. })),
        _ => return super::unhandled("revision-jump", tag),
    };

    // `enabled` already refused a row whose target is missing, so this
    // can only miss if the buffer somehow changed under an open popup -
    // which nothing can do. A no-op rather than an error either way,
    // matching `jump.rs`'s own precedent for the identical situation.
    if let Some(index) = index {
        app.with_outline(|outline, ctx| outline.jump_to_row(ctx, index, expand));
    }
    Ok(())
}

/// `magit-jump-to-revision-diffstat` (magit-diff.el:2252): standing on a
/// file section - the diff's own heading or an existing diffstat entry,
/// both sharing magit's `file` type - or on the hunk/diff-line inside
/// one, names that path's diffstat entry; standing anywhere else names
/// the diffstat heading itself. Three arms, not #162's four: that
/// command's own `[file diffstat]` split (an entry stays on itself
/// rather than re-resolving to its own diff) has no counterpart here,
/// since this suffix always names the *diffstat* side regardless of
/// which of the two file rows point started on.
fn diffstat_target(app: &App) -> Option<usize> {
    let path = match app.focused_node() {
        Some(Node::File { path, .. })
        | Some(Node::DiffStatFile { path, .. })
        | Some(Node::Hunk { path, .. })
        | Some(Node::DiffLine { path, .. }) => Some(path.clone()),
        _ => None,
    };
    let nodes = app.active_outline().nodes();
    match path {
        Some(path) => nodes
            .iter()
            .position(|n| matches!(n, Node::DiffStatFile { path: p, .. } if *p == path)),
        None => nodes.iter().position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::DiffStat,
                    ..
                }
            )
        }),
    }
}
