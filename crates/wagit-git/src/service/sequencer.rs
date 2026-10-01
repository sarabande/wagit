use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{CherryPickOptions, RevertOptions, SequencerOps};

impl SequencerOps for Repository {
    /// `CHERRY_PICK_HEAD`/`REVERT_HEAD`, which is what
    /// `magit-cherry-pick-in-progress-p` and `magit-revert-in-progress-p`
    /// look for.
    fn sequencer_in_progress(&self) -> bool {
        let git_dir = self.gix().path().to_path_buf();
        git_dir.join("CHERRY_PICK_HEAD").exists() || git_dir.join("REVERT_HEAD").exists()
    }
    fn cherry_pick(&self, options: &CherryPickOptions) -> Result<(), GitError> {
        crate::commands::cherry_pick(self.workdir(), options)
    }
    fn revert(&self, options: &RevertOptions) -> Result<(), GitError> {
        crate::commands::revert(self.workdir(), options)
    }
    fn sequencer_continue(&self) -> Result<(), GitError> {
        crate::commands::sequencer_continue(self.workdir())
    }
    fn sequencer_skip(&self) -> Result<(), GitError> {
        crate::commands::sequencer_skip(self.workdir())
    }
    fn sequencer_abort(&self) -> Result<(), GitError> {
        crate::commands::sequencer_abort(self.workdir())
    }
}
