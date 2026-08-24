/// `.git/sequencer` - cherry-pick and revert, magit's `A`/`V` popups. Kept
/// separate from [`super::rebase::RebaseOps`] because the two are genuinely
/// different state files.
pub trait SequencerOps {
    /// Whether a cherry-pick or revert is half-finished -
    /// `magit-sequencer-in-progress-p`. Both popups show only
    /// Continue/Skip/Abort while it is true.
    fn sequencer_in_progress(&self) -> bool;
    /// `A A`/`A a` - `git cherry-pick [--ff|-x] [-n] COMMIT`.
    fn cherry_pick(
        &self,
        commit: &str,
        ff: bool,
        reference: bool,
        no_commit: bool,
    ) -> Result<(), crate::GitError>;
    /// `V V`/`V v` - `git revert --no-edit [-n] COMMIT`.
    fn revert(&self, commit: &str, no_commit: bool) -> Result<(), crate::GitError>;
    fn sequencer_continue(&self) -> Result<(), crate::GitError>;
    fn sequencer_skip(&self) -> Result<(), crate::GitError>;
    fn sequencer_abort(&self) -> Result<(), crate::GitError>;
}
