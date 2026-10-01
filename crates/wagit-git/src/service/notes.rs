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
    fn notes_edit(&self, commit: &str, notes_ref: Option<&str>) -> Result<(), GitError> {
        crate::commands::notes_edit(self.workdir(), notes_ref, commit)
    }
    fn notes_remove(&self, commit: &str, notes_ref: Option<&str>) -> Result<(), GitError> {
        crate::commands::notes_remove(self.workdir(), notes_ref, commit)
    }
    fn notes_merge(&self, reference: &str) -> Result<(), GitError> {
        crate::commands::notes_merge(self.workdir(), reference)
    }
    fn notes_prune(&self, dry_run: bool) -> Result<(), GitError> {
        crate::commands::notes_prune(self.workdir(), dry_run)
    }
    fn notes_merge_finish(&self, abort: bool) -> Result<(), GitError> {
        crate::commands::notes_merge_finish(self.workdir(), abort)
    }
}
