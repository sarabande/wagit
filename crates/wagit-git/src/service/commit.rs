use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{CommitOps, CommitOptions as DomainCommitOptions};

impl CommitOps for Repository {
    fn commit(&self, options: &DomainCommitOptions) -> Result<(), GitError> {
        crate::commands::commit(
            self.workdir(),
            &crate::commands::CommitOptions {
                message: options.message,
                amend: options.amend,
                no_verify: options.no_verify,
                no_edit: options.no_edit,
                only: options.only,
                all: options.all,
                allow_empty: options.allow_empty,
                reset_author: options.reset_author,
                author: options.author,
                reuse_message: options.reuse_message,
                fixup: options.fixup,
                squash: options.squash,
            },
        )
    }
    fn commit_authors(&self) -> Result<Vec<String>, GitError> {
        crate::commands::commit_authors(self.workdir())
    }
}
