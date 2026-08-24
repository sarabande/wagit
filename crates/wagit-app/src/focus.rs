//! Which actions a row supports - application policy about the shared row
//! model in `wagit-view`, so it lives here rather than alongside `Node`.

use wagit_view::node::Node;

/// What a node at point can be asked to do. Every variant here must be
/// offered by at least one `Node` (enforced by
/// `tests/focus.rs::every_action_id_is_produced_by_some_node`) - ids that
/// no node produces read as supported capability while being unreachable.
///
/// Note this answers "does this node *kind* support X", not "is X valid
/// right now": staging a path also depends on which working-tree section
/// it currently sits in, which only `ContextProvider::section_of` knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionId {
    Fold,
    StageFile,
    UnstageFile,
    DiscardFile,
    StageSection,
    UnstageSection,
    Fixup,
    Squash,
    Alter,
    Augment,
    Revise,
    InstantFixup,
    InstantSquash,
    VisitCommit,
    /// Magit's `magit-visit-ref`, bound to `RET` in the refs buffer. A
    /// different command from `magit-show-commit` even though it delegates
    /// to it: `magit-visit-ref-behavior` can make it check out or branch
    /// instead, and the reference configuration leaves it at its default
    /// `nil`.
    VisitRef,
    VisitStash,
    VisitSection,
    ApplyStash,
    PopStash,
    DropStash,
    /// `a`, `magit-apply` - applies the change at point to the worktree
    /// without touching the index. Offered by every `File`/`Hunk` the way
    /// `StageFile` is; `App::apply` is what refuses it inside a
    /// working-tree section, where Magit's own `magit-apply` refuses with
    /// "Change is already in the working tree".
    Apply,
    /// `v`, `magit-reverse` - the inverse of `Apply`. `App::reverse`
    /// refuses it on an unstaged or untracked change, matching Magit's
    /// "Cannot reverse unstaged/untracked changes".
    Reverse,
    /// `K`, `magit-file-untrack`. Offered on `Node::File` only, unlike
    /// `IgnoreFile` - real Magit's own default computation
    /// (`magit-section-value-if`) does not walk up through a hunk to its
    /// file, so from inside one wagit declines rather than approximating.
    UntrackFile,
    /// Magit's `magit-current-file`: the path under point, whatever
    /// section it sits in. Offered wherever a row *names* a file, which
    /// includes a diff buffer's rows and the Untracked section - the one
    /// you most often want to ignore. Deliberately not tied to a
    /// working-tree section the way `StageFile` is.
    IgnoreFile,
    /// `R`, `magit-file-rename`. Offered on `Node::File` only, for the
    /// same reason as `UntrackFile` - but unlike it, *not* excluded from
    /// the Untracked section: `magit-read-file`'s own candidate list
    /// includes untracked paths (`magit-file-rename` falls back to a
    /// plain filesystem rename for one), where `magit-read-tracked-file`
    /// explicitly does not.
    RenameFile,
}

impl ActionId {
    /// Every variant, for exhaustiveness checks. Kept in sync by hand -
    /// the reachability test above is what catches a variant added here
    /// but never offered by a node.
    pub const ALL: &'static [ActionId] = &[
        ActionId::Fold,
        ActionId::StageFile,
        ActionId::UnstageFile,
        ActionId::DiscardFile,
        ActionId::StageSection,
        ActionId::UnstageSection,
        ActionId::Fixup,
        ActionId::Squash,
        ActionId::Alter,
        ActionId::Augment,
        ActionId::Revise,
        ActionId::InstantFixup,
        ActionId::InstantSquash,
        ActionId::VisitCommit,
        ActionId::VisitRef,
        ActionId::VisitStash,
        ActionId::VisitSection,
        ActionId::ApplyStash,
        ActionId::PopStash,
        ActionId::DropStash,
        ActionId::IgnoreFile,
        ActionId::Apply,
        ActionId::Reverse,
        ActionId::UntrackFile,
        ActionId::RenameFile,
    ];
}

pub trait Focus {
    fn available_actions(&self) -> &'static [ActionId];
}

impl Focus for Node {
    fn available_actions(&self) -> &'static [ActionId] {
        match self {
            // Magit treats a section header as an action target: `s` on
            // "Unstaged changes" stages the whole section. Which sections
            // actually accept which verb is `ContextProvider`'s call, the
            // same split as for files.
            Node::SectionHeader { .. } => &[
                ActionId::Fold,
                ActionId::VisitSection,
                ActionId::StageSection,
                ActionId::UnstageSection,
            ],
            Node::File { .. } => &[
                ActionId::Fold,
                ActionId::StageFile,
                ActionId::UnstageFile,
                ActionId::DiscardFile,
                ActionId::IgnoreFile,
                ActionId::Apply,
                ActionId::Reverse,
                ActionId::UntrackFile,
                ActionId::RenameFile,
            ],
            // A diffstat line is a summary of a file, not the file: magit's
            // `magit-jump-to-revision-diffstat` moves point to it and
            // nothing else acts there.
            Node::DiffStatFile { .. } => &[],
            // `UntrackFile` is deliberately absent here, unlike every
            // other id in this list: `K`'s real default
            // (`magit-section-value-if '(file submodule)`) matches only
            // the section *at point*, with no walk up to an enclosing
            // file the way `IgnoreFile`'s `magit-current-file` does - see
            // `ContextProvider::current_file_to_untrack`.
            Node::Hunk { .. } | Node::DiffLine { .. } => &[
                ActionId::StageFile,
                ActionId::UnstageFile,
                ActionId::DiscardFile,
                ActionId::IgnoreFile,
                ActionId::Apply,
                ActionId::Reverse,
            ],
            Node::Commit { .. } => &[
                ActionId::VisitCommit,
                ActionId::Fixup,
                ActionId::Squash,
                ActionId::Alter,
                ActionId::Augment,
                ActionId::Revise,
                ActionId::InstantFixup,
                ActionId::InstantSquash,
            ],
            Node::Stash { .. } => &[
                ActionId::VisitStash,
                ActionId::ApplyStash,
                ActionId::PopStash,
                ActionId::DropStash,
            ],
            // A process entry folds its output away, and nothing else.
            Node::Process { .. } => &[ActionId::Fold],
            // `RET` on a branch or tag is `magit-visit-ref`; `TAB` reveals
            // the ref's cherry commits, which magit's own section opens
            // hidden.
            Node::Ref { .. } => &[ActionId::Fold, ActionId::VisitRef],
            // A cherry is a `commit` section like any other in magit, so
            // `RET` shows it. It has no body of its own to fold.
            Node::Cherry { .. } => &[ActionId::VisitCommit],
            // A revision buffer's header, message and "(empty)" rows are
            // prose about the commit, not things to act on. Its *file*
            // rows are ordinary `Node::File`s and keep their own actions.
            // A fork/join line is the *shape* of the history, not a commit
            // in it: there is nothing at point to visit or rewrite.
            Node::Output { .. }
            | Node::Spacer
            | Node::RevisionField { .. }
            | Node::MessageLine { .. }
            | Node::GraphLine { .. }
            | Node::Empty => &[],
        }
    }
}
