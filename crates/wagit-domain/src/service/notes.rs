use crate::types::NotesArgs;

/// `T`, `magit-notes`.
pub trait NotesOps {
    /// Whether a notes-ref merge is unresolved - magit's
    /// `magit-notes-merging-p`, which is a *non-empty*
    /// `$GIT_DIR/NOTES_MERGE_WORKTREE`. It swaps the `T` popup's rows the
    /// way a sequence in progress swaps `A`/`V`'s.
    fn notes_merging(&self) -> bool;
    /// `T r` - `git notes [--ref=<ref>] remove <commit>`.
    fn notes_remove(&self, commit: &str, args: &NotesArgs) -> Result<(), crate::GitError>;
    /// `T m` - `git notes merge [--strategy=<s>] <ref>`.
    fn notes_merge(&self, reference: &str, args: &NotesArgs) -> Result<(), crate::GitError>;
    /// `T p` - `git notes prune [--dry-run]`.
    fn notes_prune(&self, args: &NotesArgs) -> Result<(), crate::GitError>;
    /// `T c`/`T a` - `git notes merge --commit` / `--abort`.
    fn notes_merge_finish(&self, abort: bool) -> Result<(), crate::GitError>;
}
