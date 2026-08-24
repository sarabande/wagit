use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::NotesOps;

impl NotesOps for Repository {
    fn notes_merging(&self) -> bool {
        let dir = self.gix().path().join("NOTES_MERGE_WORKTREE");
        std::fs::read_dir(&dir).is_ok_and(|mut entries| {
            // Magit's own test is a *non-empty* directory: `git notes
            // merge` leaves it behind empty in some states.
            entries
                .any(|entry| entry.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.')))
        })
    }
    fn notes_remove(
        &self,
        commit: &str,
        args: &wagit_domain::types::NotesArgs,
    ) -> Result<(), GitError> {
        crate::commands::notes(self.workdir(), &["remove"], args, Some(commit))
    }
    fn notes_merge(
        &self,
        reference: &str,
        args: &wagit_domain::types::NotesArgs,
    ) -> Result<(), GitError> {
        crate::commands::notes(self.workdir(), &["merge"], args, Some(reference))
    }
    fn notes_prune(&self, args: &wagit_domain::types::NotesArgs) -> Result<(), GitError> {
        crate::commands::notes(self.workdir(), &["prune"], args, None)
    }
    fn notes_merge_finish(&self, abort: bool) -> Result<(), GitError> {
        let flag = if abort { "--abort" } else { "--commit" };
        crate::commands::notes(
            self.workdir(),
            &["merge", flag],
            &wagit_domain::types::NotesArgs::default(),
            None,
        )
    }
}
