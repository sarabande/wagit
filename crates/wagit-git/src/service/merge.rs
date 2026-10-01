use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{
    ConflictResolution, MergeOps, MergeOptions as DomainMergeOptions, ResetMode,
};

impl MergeOps for Repository {
    fn merge(&self, options: &DomainMergeOptions) -> Result<(), GitError> {
        crate::commands::merge(
            self.workdir(),
            &crate::commands::MergeOptions {
                ff_only: options.ff_only,
                no_ff: options.no_ff,
                no_commit: options.no_commit,
                squash: options.squash,
                strategy: options.strategy,
                edit: options.edit,
                target: options.target,
            },
        )
    }

    fn merge_abort(&self) -> Result<(), GitError> {
        crate::commands::merge_abort(self.workdir())
    }

    fn reset(&self, mode: ResetMode, target: &str) -> Result<(), GitError> {
        let (arg, path) = match mode {
            ResetMode::Mixed => ("--mixed", None),
            ResetMode::Soft => ("--soft", None),
            ResetMode::Hard => ("--hard", None),
            ResetMode::Keep => ("--keep", None),
            ResetMode::Index => ("", Some(".")),
        };
        crate::commands::reset(self.workdir(), arg, target, path)
    }

    fn merge_preview(
        &self,
        head: &str,
        rev: &str,
    ) -> Result<Vec<wagit_domain::types::MergePreviewFile>, GitError> {
        crate::merge_preview::preview(self.workdir(), head, rev)
    }

    fn reset_worktree(&self, target: &str) -> Result<(), GitError> {
        // gix resolves the git directory for a linked worktree too, where
        // joining `.git` onto the workdir would name a *file*.
        crate::commands::reset_worktree(self.workdir(), self.gix().git_dir(), target)
    }

    fn resolve_conflict(&self, path: &str, how: ConflictResolution) -> Result<(), GitError> {
        match how {
            ConflictResolution::Ours => crate::commands::checkout_ours(self.workdir(), path),
            ConflictResolution::Theirs => crate::commands::checkout_theirs(self.workdir(), path),
            ConflictResolution::RestoreConflict => {
                crate::commands::checkout_merge(self.workdir(), path)
            }
            ConflictResolution::Remove => crate::commands::remove_file(self.workdir(), path),
        }
    }

    /// Emacs does this by visiting the file and letting `smerge-mode` work
    /// on the buffer, then saving. With no buffer to visit, the file is
    /// read, rewritten by `conflict::keep_hunk_side`, and written back.
    fn keep_conflict_side(
        &self,
        path: &str,
        line: u32,
        keep: wagit_domain::merge::Keep,
    ) -> Result<(), GitError> {
        let full = self.workdir().join(path);
        let text = std::fs::read_to_string(&full)?;
        let Some(resolved) = crate::conflict::keep_hunk_side(&text, line, keep) else {
            return Err(GitError::Command(format!(
                "no conflict to resolve at line {line} of {path}"
            )));
        };
        std::fs::write(&full, resolved)?;
        Ok(())
    }

    /// Git leaves `MERGE_HEAD` in the git dir for the duration of a merge,
    /// which is the same thing `magit-merge-in-progress-p` checks.
    fn merge_in_progress(&self) -> bool {
        self.gix().path().join("MERGE_HEAD").exists()
    }

    fn merge_state(&self) -> Result<Option<wagit_domain::types::MergeState>, GitError> {
        crate::log::merge_state(self)
    }
}
