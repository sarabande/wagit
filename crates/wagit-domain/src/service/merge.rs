use crate::types::MergeState;

/// What a reset moves. Magit's `Reset this` group, one variant per row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResetMode {
    /// `--mixed`: HEAD and index.
    Mixed,
    /// `--soft`: HEAD only.
    Soft,
    /// `--hard`: HEAD, index and worktree.
    Hard,
    /// `--keep`: HEAD and index, keeping uncommitted changes.
    Keep,
    /// The index only - `git reset <commit> -- .`, with no mode argument at
    /// all, which is how magit spells it.
    Index,
}

/// How to resolve one conflicted path. A domain-shaped intent: turning
/// these into `checkout --ours` + `add -u`, `checkout --merge` or `rm` is
/// infra's job, the same split `PushTarget` uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictResolution {
    /// Take our side and mark it resolved.
    Ours,
    /// Take their side and mark it resolved.
    Theirs,
    /// Magit's `[c]onflict`: put the conflict markers back, undoing a
    /// resolution rather than choosing a side.
    RestoreConflict,
    /// The chosen side doesn't have the file - it was deleted there - so
    /// resolving in its favour means removing the path.
    Remove,
}

/// A merge, as the merge popup's rows describe it. `target` is the branch
/// or revision being merged in; the rest are magit's own switches.
///
/// `--ff-only` and `--no-ff` contradict each other, and this layer passes
/// both through rather than resolving them - the complaint stays git's to
/// make. Magit's own `magit-merge-plain` does the same with whatever
/// `transient-args` hands it; what stops the pair arriving at all is the
/// popup's `:incompatible`, one layer up (`merge_actions::INCOMPATIBLE`).
pub struct MergeOptions<'a> {
    pub ff_only: bool,
    pub no_ff: bool,
    /// Magit's `n`: merge but leave the result uncommitted.
    pub no_commit: bool,
    /// Magit's `s`: take the changes without recording a merge commit.
    pub squash: bool,
    /// `-s --strategy=`. Magit declares this argument once
    /// (`magit-merge:--strategy`) and the cherry-pick and revert popups
    /// reference the same one under `=s`, which is why the sequencer's
    /// options carry a field of the same name.
    pub strategy: Option<&'a str>,
    /// `e`, `magit-merge-editmsg`: prepare the message and let the user
    /// edit it. Unlike every other field here this one decides *how* the
    /// command runs, not just its argv - git is handed wagit's terminal so
    /// the editor can use it, which is why a row setting this hands itself
    /// back to the session rather than running on a worker.
    pub edit: bool,
    pub target: &'a str,
}

/// Merge, reset and conflict resolution - kept as one port rather than
/// split further because `wagit_domain::branch::reset` calls both a
/// `BranchOps` method and `reset` in one function, and keeping reset
/// alongside merge/conflict (rather than off on its own) kept that one
/// cross-cutting call site simpler without hurting locality anywhere else.
pub trait MergeOps {
    fn merge(&self, options: &MergeOptions) -> Result<(), crate::GitError>;
    /// `git merge --abort`.
    fn merge_abort(&self) -> Result<(), crate::GitError>;
    fn reset(&self, mode: ResetMode, target: &str) -> Result<(), crate::GitError>;
    /// `m p`, `magit-merge-preview`: what merging `rev` into `head` would
    /// produce, read with the old-style three-argument `git merge-tree`.
    /// `head` is the current branch, or `HEAD` when it is detached -
    /// magit's own `(or branch (magit-rev-verify "HEAD"))`.
    fn merge_preview(
        &self,
        head: &str,
        rev: &str,
    ) -> Result<Vec<crate::types::MergePreviewFile>, crate::GitError>;
    /// `X w`, `magit-reset-worktree` - which runs no `git reset` at all.
    /// `magit-with-temp-index` reads the target's tree into a temporary
    /// index file and `git checkout-index --all --force` writes *that*
    /// over the working tree, leaving HEAD and the real index alone.
    ///
    /// One method rather than three calls the domain sequences: where the
    /// temporary index lives, and deleting it whether or not the checkout
    /// succeeded, are infra's business.
    fn reset_worktree(&self, target: &str) -> Result<(), crate::GitError>;
    fn resolve_conflict(&self, path: &str, how: ConflictResolution) -> Result<(), crate::GitError>;
    /// Rewrites the conflict region at or after `line` in `path`'s worktree
    /// content, keeping one of the three versions. Line-numbered rather
    /// than hunk-numbered because that is what the row at point knows.
    fn keep_conflict_side(
        &self,
        path: &str,
        line: u32,
        keep: crate::merge::Keep,
    ) -> Result<(), crate::GitError>;
    /// Whether a merge is underway (git leaves `MERGE_HEAD` behind while it
    /// is). The merge popup shows a different set of rows either way -
    /// magit gates its whole Actions group on the same question.
    fn merge_in_progress(&self) -> bool;
    /// The heads being merged and what they bring, or `None` when no merge
    /// is underway. Separate from `merge_in_progress` because the popup
    /// only needs the yes/no and asks on every open, while this walks the
    /// revision graph and is built once per snapshot.
    fn merge_state(&self) -> Result<Option<MergeState>, crate::GitError>;
}
