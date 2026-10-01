use crate::types::{ChangeKind, EntryMode, Hunk};

/// Staging, hunk and whole-file worktree/index operations - the fourteen
/// `s`/`u`/`k`/`a`/`v`/`K`/`R` operations a status or diff buffer's file and
/// hunk rows reach for. The seven hunk methods are kept as seven distinct
/// methods on purpose: `apply_hunk`/`reverse_hunk`/`discard_hunk` share the
/// same worktree-only `git apply` mechanics but are bound to different UI
/// actions, and merging any two would blur which row reaches which git
/// behaviour.
pub trait FileOps {
    fn stage_file(&self, path: &str) -> Result<(), crate::GitError>;
    /// Stage several paths in one invocation - staging a whole section
    /// shouldn't cost one `git` process per file.
    fn stage_files(&self, paths: &[&str]) -> Result<(), crate::GitError>;
    fn unstage_files(&self, paths: &[&str]) -> Result<(), crate::GitError>;
    fn unstage_file(&self, path: &str) -> Result<(), crate::GitError>;
    fn discard_file(&self, path: &str, untracked: bool) -> Result<(), crate::GitError>;
    /// `K`, `magit-file-untrack` - `git rm --cached [--force] -- <paths>`.
    ///
    /// `force` is magit's own `(and force "--force")`, read off the prefix
    /// argument (#123): it untracks a path carrying staged *and* unstaged
    /// changes, which plain `git rm --cached` refuses outright. This doc
    /// said the flag was "never passed, wagit having no
    /// numeric-prefix-argument input" until there was one.
    /// Takes a slice because magit runs **one** `git rm` for the whole
    /// selection - a region of several files or a single read one
    /// (#128). Its own body has no singular form to mirror.
    fn untrack_files(&self, paths: &[&str], force: bool) -> Result<(), crate::GitError>;
    /// `R`, `magit-file-rename` - `git mv` for a tracked file, a plain
    /// filesystem rename for an untracked one (`magit-file-tracked-p`'s
    /// own branch). Which one applies is resolved live against the index
    /// at call time, not inferred from whichever buffer's row named the
    /// path - a stale snapshot (a stash buffer's own "Untracked files"
    /// section, say) could otherwise get this backwards.
    fn rename_file(&self, from: &str, to: &str) -> Result<(), crate::GitError>;
    /// `kind` is the file's own `ChangeKind` - `git apply` needs to know
    /// whether the file exists on the old/new side at all (an added or
    /// deleted file needs `--- /dev/null`/`+++ /dev/null` and a `new
    /// file`/`deleted file mode` line, not just an ordinary `a/`/`b/`
    /// pair) to build a patch it will actually accept, checked against a
    /// real `git apply` rather than assumed - without the mode line it
    /// tries to open a literal path named `dev/null` and fails outright.
    ///
    /// `mode` is that same mode line's *value*, and it has to be passed
    /// rather than assumed: it used to be hardcoded `100644`, so an
    /// executable silently lost its `+x` and a symlink became a regular
    /// file holding its target as text. It comes from the `FileEntry` the
    /// hunk belongs to, so it describes the read that produced the row -
    /// a revision buffer's file may have a different mode today.
    fn stage_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), crate::GitError>;
    fn unstage_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), crate::GitError>;
    fn discard_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), crate::GitError>;
    /// `a` on a hunk - `magit-apply-hunk`. Unlike `stage_hunk` this never
    /// touches the index: it applies the hunk's patch to the worktree
    /// only, which is what makes it meaningful on a *committed* hunk
    /// (there is no index entry for it to stage against).
    fn apply_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), crate::GitError>;
    /// `a` on a file - `magit-apply-diff`, every one of its hunks applied
    /// as one patch.
    fn apply_file(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunks: &[Hunk],
    ) -> Result<(), crate::GitError>;
    /// `v` on a hunk - `magit-reverse-hunk`: applies the hunk's patch to
    /// the worktree *reversed*, undoing it. The worktree-only shape is
    /// shared with `discard_hunk`; the two exist for disjoint rows
    /// (`k` on an unstaged hunk, `v` everywhere `k` refuses), not as two
    /// names for one operation.
    fn reverse_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), crate::GitError>;
    /// `v` on a file - `magit-reverse-file`.
    fn reverse_file(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunks: &[Hunk],
    ) -> Result<(), crate::GitError>;
}
