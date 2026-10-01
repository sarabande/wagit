/// `T`, `magit-notes`.
///
/// **Each row takes only what its own magit command reads.** The popup's
/// argument groups are wider than any one row: `--ref=` is read by edit
/// and remove, `--dry-run` by prune, and `--strategy=` by nothing at all
/// (`magit-notes-merge` never calls `transient-args`). Passing the whole
/// argument set to every row emits argv git rejects, so the arguments are
/// spelled out per method rather than travelling together in one struct
/// that each implementation is trusted to read only part of.
pub trait NotesOps {
    /// Whether a notes-ref merge is unresolved - magit's
    /// `magit-notes-merging-p`, which is a *non-empty*
    /// `$GIT_DIR/NOTES_MERGE_WORKTREE`. It swaps the `T` popup's rows the
    /// way a sequence in progress swaps `A`/`V`'s.
    fn notes_merging(&self) -> bool;

    /// `T T` - `git notes [--ref=<ref>] edit <commit>`. The one row here
    /// whose editor is the point rather than incidental, so the only one
    /// that takes wagit's terminal with it.
    fn notes_edit(&self, commit: &str, notes_ref: Option<&str>) -> Result<(), crate::GitError>;

    /// `T r` - `git notes [--ref=<ref>] remove <commit>`.
    fn notes_remove(&self, commit: &str, notes_ref: Option<&str>) -> Result<(), crate::GitError>;

    /// `T m` - `git notes merge <ref>`, which takes no popup argument at
    /// all: magit's own body is `("notes" "merge" ref)`.
    fn notes_merge(&self, reference: &str) -> Result<(), crate::GitError>;

    /// `T p` - `git notes prune [--dry-run]`.
    fn notes_prune(&self, dry_run: bool) -> Result<(), crate::GitError>;

    /// `T c`/`T a` - `git notes merge --commit` / `--abort`.
    fn notes_merge_finish(&self, abort: bool) -> Result<(), crate::GitError>;
}
