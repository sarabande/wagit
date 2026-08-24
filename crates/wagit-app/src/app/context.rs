//! `ContextProvider`: resolves "what's at point" - the current outline
//! selection plus the live `RepoSnapshot` - into the typed target that an
//! action handler (`stage`/`unstage`/`discard`, or a transient's `target`)
//! actually needs. This is the application layer's read side; nothing here
//! mutates `App` or talks to `GitService`.

use crate::focus::{ActionId, Focus};
use wagit_domain::types::{ConflictReason, Hunk, RepoSnapshot};
use wagit_view::node::{Node, SectionKind};

/// `Node::File`/`Node::Hunk` no longer carry which of the 4 status
/// sections they're in (that distinction lives in `RepoSnapshot`'s own
/// `untracked`/`unmerged`/`unstaged`/`staged` field layout, not the node
/// itself) - reconstructed here by walking `RepoSnapshot`'s membership,
/// mirroring which field `build_nodes` drew a given row from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Untracked,
    Unstaged,
    Staged,
}

pub(super) enum ActionTarget {
    /// A whole section, from its header row.
    Section {
        section: Section,
    },
    File {
        path: String,
        section: Section,
    },
    Hunk {
        path: String,
        section: Section,
        hunk_index: usize,
    },
}

/// The working-tree sections a header can act on. `Stashes` and
/// `RecentCommits` have no stage/unstage meaning.
fn section_for_kind(kind: SectionKind) -> Option<Section> {
    match kind {
        SectionKind::Untracked => Some(Section::Untracked),
        SectionKind::Unstaged => Some(Section::Unstaged),
        SectionKind::Staged => Some(Section::Staged),
        // The rest list commits or stashes, not working-tree files.
        SectionKind::Merging
        | SectionKind::Stashes
        | SectionKind::UnpushedToPushRemote
        | SectionKind::RecentCommits
        | SectionKind::UnpulledFromPushRemote
        | SectionKind::UnpulledFromUpstream
        // The refs buffer lists references, which have no working-tree
        // content to stage at all.
        | SectionKind::LocalBranches
        | SectionKind::RemoteBranches(_)
        | SectionKind::Tags
        | SectionKind::CherryCommits
        // The diffstat is a summary of a diff, not a place to stage from.
        | SectionKind::DiffStat => None,
    }
}

pub(super) struct ContextProvider<'a> {
    nodes: &'a [Node],
    selected: Option<usize>,
    snapshot: &'a RepoSnapshot,
}

impl<'a> ContextProvider<'a> {
    pub(super) fn new(
        nodes: &'a [Node],
        selected: Option<usize>,
        snapshot: &'a RepoSnapshot,
    ) -> Self {
        Self {
            nodes,
            selected,
            snapshot,
        }
    }

    pub(super) fn focused_node(&self) -> Option<&'a Node> {
        self.selected.and_then(|i| self.nodes.get(i))
    }

    /// Current row's Commit sha, if any - `CommitPopup`'s target. Gated on
    /// `Focus` rather than on the `Node::Commit` match alone, for the same
    /// reason `action_target` is: which node kinds answer here is
    /// `available_actions`' call, not a second copy of that knowledge. The
    /// match below only extracts the payload once the gate has passed.
    pub(super) fn current_commit(&self) -> Option<String> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitCommit) {
            return None;
        }
        // Two kinds answer: a log or status commit row, and a refs
        // buffer's cherry - which magit likewise makes a `commit` section,
        // so `RET` there is `magit-show-commit` as well.
        match node {
            Node::Commit { sha, .. } | Node::Cherry { sha, .. } => Some(sha.clone()),
            _ => None,
        }
    }

    /// The commit `RET` opens from a refs-buffer row - magit's
    /// `magit-visit-ref`, which with `magit-visit-ref-behavior` at its
    /// default `nil` falls through to `magit-show-commit`. Separate from
    /// `current_commit` because the row kinds are disjoint and so are the
    /// magit commands, even though both end in the revision buffer.
    pub(super) fn ref_to_visit(&self) -> Option<String> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitRef) {
            return None;
        }
        match node {
            Node::Ref { sha, .. } => Some(sha.clone()),
            _ => None,
        }
    }

    /// Which section header `RET` opens a diff for, when magit binds one.
    ///
    /// Untracked and RecentCommits are absent on purpose, and the match
    /// below is what enforces it: `magit-untracked-section-map` carries no
    /// visit remap at all, and the log section's is `magit-diff-dwim`,
    /// which has no exact specification to match. Both were dumped from a
    /// real magit rather than assumed.
    pub(super) fn section_to_visit(&self) -> Option<SectionKind> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitSection) {
            return None;
        }
        match node {
            Node::SectionHeader { kind, .. }
                if matches!(kind, SectionKind::Unstaged | SectionKind::Staged) =>
            {
                Some(*kind)
            }
            _ => None,
        }
    }

    /// The stash `RET` should show - magit's `magit-stash-show`. Separate
    /// from `current_stash` below because they answer different questions:
    /// this one is "what does RET open", that one is "what does the stash
    /// popup act on", and a node kind could offer either without the other.
    pub(super) fn stash_to_visit(&self) -> Option<u32> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitStash) {
            return None;
        }
        match node {
            Node::Stash { index, .. } => Some(*index),
            _ => None,
        }
    }

    /// Current row's Stash index, if any - `StashPopup`'s target. Gated on
    /// `Focus` for the same reason as `current_commit`.
    pub(super) fn current_stash(&self) -> Option<u32> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::ApplyStash) {
            return None;
        }
        match node {
            Node::Stash { index, .. } => Some(*index),
            _ => None,
        }
    }

    /// Which section the row at point is *in*, found by scanning back to
    /// the nearest header.
    ///
    /// By position, never by path. A `File` row carries a path and nothing
    /// else, and one path can appear in several places at once: dirty in
    /// the working tree *and* inside a commit's diff, or - once conflicts
    /// are listed the way magit lists them - in both Unstaged and Staged.
    /// Looking the path up answers "where does this path appear", which is
    /// a different question from "where am I standing".
    ///
    /// Magit has no such problem: one of its sections knows its own parent.
    /// wagit's flat row list has to reconstruct it, as
    /// `Outline::enclosing_commit` does for folding.
    pub(super) fn enclosing_section(&self) -> Option<SectionKind> {
        let index = self.selected?;
        self.nodes[..=index.min(self.nodes.len().saturating_sub(1))]
            .iter()
            .rev()
            .find_map(|node| match node {
                Node::SectionHeader { kind, .. } => Some(*kind),
                _ => None,
            })
    }

    /// What the cursor is currently on, reduced to just what stage/unstage/
    /// discard need to dispatch. Gated on `Node::available_actions` (the
    /// `Focus` impl) rather than re-deriving "which node kinds support
    /// staging" from a second `match` - `Focus` is the single source of
    /// truth for that, `section_of` alone decides which of stage/unstage/
    /// discard is actually valid given current git state.
    pub(super) fn action_target(&self) -> Option<ActionTarget> {
        let node = self.focused_node()?;
        if let Node::SectionHeader { kind, .. } = node {
            return section_for_kind(*kind).map(|section| ActionTarget::Section { section });
        }
        if !node.available_actions().contains(&ActionId::StageFile) {
            return None;
        }
        // `None` for a row in a commit's diff, in the Stashes section, or in
        // the log buffer, which has no headers at all - history is not the
        // working tree, whatever its paths are called.
        let section = section_for_kind(self.enclosing_section()?)?;
        match node {
            Node::File { path, .. } => Some(ActionTarget::File {
                path: path.clone(),
                section,
            }),
            Node::Hunk {
                path, hunk_index, ..
            }
            | Node::DiffLine {
                path, hunk_index, ..
            } => Some(ActionTarget::Hunk {
                path: path.clone(),
                section,
                hunk_index: *hunk_index,
            }),
            _ => None,
        }
    }

    /// The path under point, whatever section it is in - magit's
    /// `magit-current-file`, which `i` offers as the pattern to ignore and
    /// `K` as the file to untrack. Both gate on their own `ActionId` (the
    /// same `IgnoreFile`/`UntrackFile` split every other pair of similarly-
    /// shaped resolvers keeps, e.g. `StageFile`/`DiscardFile`) even though
    /// the extraction itself is identical either way.
    ///
    /// Unlike `action_target` this does not require a working-tree
    /// section: neither ignoring nor untracking is a thing you do to a
    /// staged or unstaged *change*, and the Untracked rows are `i`'s usual
    /// target - a diff/revision buffer's rows are `K`'s.
    fn current_file_for(&self, action: ActionId) -> Option<String> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&action) {
            return None;
        }
        match node {
            Node::File { path, .. } | Node::Hunk { path, .. } | Node::DiffLine { path, .. } => {
                Some(path.clone())
            }
            _ => None,
        }
    }

    pub(super) fn current_file_path(&self) -> Option<String> {
        self.current_file_for(ActionId::IgnoreFile)
    }

    /// `K`'s target - magit's `magit-file-untrack` reads one path via
    /// `magit-read-tracked-file` -> `magit-read-file prompt t`, whose
    /// candidate list is `(magit-list-files)` with `tracked-only` set -
    /// `(magit-untracked-files)` is explicitly excluded (checked against
    /// `magit-files.el`, not assumed). So an Untracked row's path is never
    /// even a valid answer there, and its default (`magit-section-value-if
    /// '(file submodule)`) only ever matches the section *at point* with
    /// no ancestor walk - a hunk or diff-line section is class `hunk`, not
    /// `file`, so real Magit opens with **no default** from inside one
    /// rather than resolving to the enclosing file the way `i`'s
    /// `magit-current-file` does. wagit has no completing-read to hand
    /// either "no default" case to, so both come out as declining rather
    /// than guessing: `ActionId::UntrackFile` is offered on `Node::File`
    /// only (not `Hunk`/`DiffLine` - see `focus.rs`), and this still
    /// excludes the Untracked section explicitly, since a stash buffer's
    /// own "Untracked files" section shows a *frozen* path that may not
    /// even name the same file live - `git rm --cached` on it would
    /// silently act on whatever unrelated tracked file sits there today.
    pub(super) fn current_file_to_untrack(&self) -> Option<String> {
        let path = self.current_file_for(ActionId::UntrackFile)?;
        if self.enclosing_section() == Some(SectionKind::Untracked) {
            return None;
        }
        Some(path)
    }

    /// `R`'s source file - `magit-file-rename` reads it via
    /// `magit-read-file "Rename file"`, called *without* `tracked-only`,
    /// so (unlike `K`'s `current_file_to_untrack`) the Untracked section
    /// is a legitimate answer here: `magit-file-rename` falls back to a
    /// plain filesystem rename for one. The same restriction to
    /// `Node::File` alone still applies - `ActionId::RenameFile` isn't
    /// offered on `Hunk`/`DiffLine`, for the identical reason `K`'s isn't.
    pub(super) fn current_file_to_rename(&self) -> Option<String> {
        self.current_file_for(ActionId::RenameFile)
    }

    /// Why `path` is conflicted, if it is - the resolution needs it to
    /// know whether the side you picked even has content for this path.
    pub(super) fn conflict_reason(&self, path: &str) -> Option<ConflictReason> {
        // Every conflicted path is in `staged` - a path deleted on one side
        // has no worktree content and so appears nowhere else.
        self.snapshot
            .staged
            .iter()
            .find(|e| e.path == path)
            .and_then(|e| match e.kind {
                wagit_domain::types::ChangeKind::Conflict(reason) => Some(reason),
                _ => None,
            })
    }

    /// Every path currently in `section`, in the order the outline shows
    /// them - what staging or unstaging the whole section acts on.
    pub(super) fn paths_in(&self, section: Section) -> Vec<String> {
        let entries = match section {
            Section::Untracked => &self.snapshot.untracked,
            Section::Unstaged => &self.snapshot.unstaged,
            Section::Staged => &self.snapshot.staged,
        };
        entries.iter().map(|e| e.path.clone()).collect()
    }

    /// Conflicted paths are excluded: their diff is a *combined* one, with
    /// a prefix column per parent, which `git apply` cannot take. Resolving
    /// happens at file level (`k`), not by staging half a conflict.
    /// The file's own `ChangeKind` rides along with the hunk: `git apply`
    /// needs to know whether the file exists on the old/new side at all
    /// (`--- /dev/null`/`new file mode` for an added file, the mirror for
    /// a deleted one) to build a patch it will actually accept - see
    /// `wagit-git`'s `patch_preamble`.
    pub(super) fn find_hunk(
        &self,
        path: &str,
        section: Section,
        hunk_index: usize,
    ) -> Option<(
        wagit_domain::types::ChangeKind,
        wagit_domain::types::EntryMode,
        Hunk,
    )> {
        if self.conflict_reason(path).is_some() {
            return None;
        }
        let entries = match section {
            Section::Unstaged => &self.snapshot.unstaged,
            Section::Staged => &self.snapshot.staged,
            // Conflicted files only support whole-file stage (mark
            // resolved) - hunk-level staging against a conflict's "ours"
            // pseudo-diff can't be applied back cleanly with `git apply`.
            Section::Untracked => return None,
        };
        let entry = entries.iter().find(|e| e.path == path)?;
        let hunk = entry.hunks.get(hunk_index)?.clone();
        Some((entry.kind, entry.mode, hunk))
    }
}
