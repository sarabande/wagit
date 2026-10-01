use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::FileOps;
use wagit_domain::types::{ChangeKind, EntryMode, Hunk};

impl FileOps for Repository {
    fn stage_file(&self, path: &str) -> Result<(), GitError> {
        crate::commands::stage_file(self.workdir(), path)
    }
    fn stage_files(&self, paths: &[&str]) -> Result<(), GitError> {
        crate::commands::stage_files(self.workdir(), paths)
    }
    fn unstage_files(&self, paths: &[&str]) -> Result<(), GitError> {
        crate::commands::unstage_files(self.workdir(), paths)
    }
    fn unstage_file(&self, path: &str) -> Result<(), GitError> {
        crate::commands::unstage_file(self.workdir(), path)
    }
    fn discard_file(&self, path: &str, untracked: bool) -> Result<(), GitError> {
        crate::commands::discard_file(self.workdir(), path, untracked)
    }
    fn untrack_files(&self, paths: &[&str], force: bool) -> Result<(), GitError> {
        crate::commands::untrack_files(self.workdir(), paths, force)
    }
    fn rename_file(&self, from: &str, to: &str) -> Result<(), GitError> {
        crate::commands::rename_file(self.workdir(), from, to)
    }
    fn stage_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), GitError> {
        crate::commands::stage_hunk(self.workdir(), path, kind, mode, hunk)
    }
    fn unstage_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), GitError> {
        crate::commands::unstage_hunk(self.workdir(), path, kind, mode, hunk)
    }
    fn discard_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), GitError> {
        crate::commands::discard_hunk(self.workdir(), path, kind, mode, hunk)
    }
    fn apply_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), GitError> {
        crate::commands::apply_hunk(self.workdir(), path, kind, mode, hunk)
    }
    fn apply_file(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunks: &[Hunk],
    ) -> Result<(), GitError> {
        crate::commands::apply_file(self.workdir(), path, kind, mode, hunks)
    }
    fn reverse_hunk(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: &Hunk,
    ) -> Result<(), GitError> {
        crate::commands::reverse_hunk(self.workdir(), path, kind, mode, hunk)
    }
    fn reverse_file(
        &self,
        path: &str,
        kind: ChangeKind,
        mode: EntryMode,
        hunks: &[Hunk],
    ) -> Result<(), GitError> {
        crate::commands::reverse_file(self.workdir(), path, kind, mode, hunks)
    }
}
