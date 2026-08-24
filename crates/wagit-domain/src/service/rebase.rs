/// The rebase popup's switches, as far as wagit can apply them. The dimmed
/// two (`--rebase-merges=`, `--interactive`) have no field: one takes a
/// value there is no way to prompt for, the other opens a todo editor.
pub struct RebaseOptions<'a> {
    pub keep_empty: bool,
    pub update_refs: bool,
    pub committer_date_is_author_date: bool,
    pub ignore_date: bool,
    pub autosquash: bool,
    pub autostash: bool,
    pub no_verify: bool,
    pub onto: &'a str,
}

/// `.git/rebase-merge`/`rebase-apply` - kept separate from
/// [`super::sequencer::SequencerOps`] because a rebase and a cherry-pick/
/// revert sequence are genuinely different state files, not two names for
/// one thing.
pub trait RebaseOps {
    fn rebase_autosquash(&self, target: &str) -> Result<(), crate::GitError>;
    /// Whether a rebase is half-finished - `magit-rebase-in-progress-p`.
    /// The rebase popup shows only Continue/Skip/Edit/Abort while true.
    fn rebase_in_progress(&self) -> bool;
    /// `r p`/`r u`/`r e` - `git rebase [args] ONTO`.
    fn rebase(&self, options: &RebaseOptions) -> Result<(), crate::GitError>;
    /// `r s` - `git rebase [args] --onto NEWBASE START`.
    fn rebase_subset(
        &self,
        newbase: &str,
        start: &str,
        options: &RebaseOptions,
    ) -> Result<(), crate::GitError>;
    fn rebase_continue(&self) -> Result<(), crate::GitError>;
    fn rebase_skip(&self) -> Result<(), crate::GitError>;
    fn rebase_abort(&self) -> Result<(), crate::GitError>;
}
