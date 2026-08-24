use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::RebaseOps;

/// The domain's rebase options in this crate's own shape - the same
/// boundary conversion `merge` does, keeping `commands` free of any
/// dependency on the port's types.
fn convert_rebase<'a>(
    options: &'a wagit_domain::service::RebaseOptions,
) -> crate::commands::RebaseOptions<'a> {
    crate::commands::RebaseOptions {
        keep_empty: options.keep_empty,
        update_refs: options.update_refs,
        committer_date_is_author_date: options.committer_date_is_author_date,
        ignore_date: options.ignore_date,
        autosquash: options.autosquash,
        autostash: options.autostash,
        no_verify: options.no_verify,
        onto: options.onto,
    }
}

impl RebaseOps for Repository {
    fn rebase_autosquash(&self, target: &str) -> Result<(), GitError> {
        crate::commands::rebase_autosquash(self.workdir(), target)
    }
    /// `rebase-merge`/`rebase-apply` in the git dir, which is what
    /// `magit-rebase-in-progress-p` looks for.
    fn rebase_in_progress(&self) -> bool {
        let git_dir = self.gix().path().to_path_buf();
        git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists()
    }
    fn rebase(&self, options: &wagit_domain::service::RebaseOptions) -> Result<(), GitError> {
        crate::commands::rebase(self.workdir(), &convert_rebase(options))
    }
    fn rebase_subset(
        &self,
        newbase: &str,
        start: &str,
        options: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        crate::commands::rebase_subset(self.workdir(), newbase, start, &convert_rebase(options))
    }
    fn rebase_continue(&self) -> Result<(), GitError> {
        crate::commands::rebase_continue(self.workdir())
    }
    fn rebase_skip(&self) -> Result<(), GitError> {
        crate::commands::rebase_skip(self.workdir())
    }
    fn rebase_abort(&self) -> Result<(), GitError> {
        crate::commands::rebase_abort(self.workdir())
    }
}
