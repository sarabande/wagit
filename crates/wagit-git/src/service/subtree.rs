use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::SubtreeOps;

impl SubtreeOps for Repository {
    fn subtree(
        &self,
        subcommand: &str,
        prefix: &str,
        args: &wagit_domain::types::SubtreeArgs,
        trailing: &[&str],
    ) -> Result<(), GitError> {
        crate::commands::subtree(self.workdir(), subcommand, prefix, args, trailing)
    }
}
