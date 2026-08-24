use crate::types::{AmArgs, ApplyArgs, PatchCreateArgs, PatchSource};

/// `W`/`w` - creating and applying patches.
pub trait PatchOps {
    /// `W c` - `git format-patch <range> [args]`.
    fn format_patch(&self, range: &str, args: &PatchCreateArgs) -> Result<(), crate::GitError>;
    /// `W s` - `magit-patch-save`, which writes `git diff`'s own text for
    /// whatever the diff buffer is showing into a file.
    fn write_patch(
        &self,
        source: &PatchSource,
        context: u32,
        file: &str,
    ) -> Result<(), crate::GitError>;
    /// Whether a patch-applying sequence is unresolved - magit's
    /// `magit-am-in-progress-p`, which is `$GIT_DIR/rebase-apply/applying`
    /// existing. It swaps the `w` popup's rows the way a sequence in
    /// progress swaps `A`/`V`'s.
    fn am_in_progress(&self) -> bool;
    /// `w w` - `git am [args] -- <patch…>`, and `w m` for a maildir, which
    /// takes one directory and no separator.
    fn am_apply(
        &self,
        args: &AmArgs,
        separator: bool,
        paths: &[&str],
    ) -> Result<(), crate::GitError>;
    /// `w w`/`w s`/`w a` mid-sequence: `--continue`, `--skip`, `--abort`.
    fn am_step(&self, flag: &str) -> Result<(), crate::GitError>;
    /// Whether anything is unstaged - magit's `magit-anything-unstaged-p`,
    /// which `magit-am-continue` refuses to continue over.
    fn anything_unstaged(&self) -> Result<bool, crate::GitError>;
    /// `w a` / `W a` - `git apply [args] -- <file>`.
    fn apply_patch(&self, args: &ApplyArgs, file: &str) -> Result<(), crate::GitError>;
}
