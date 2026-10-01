use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::SparseCheckoutOps;

impl SparseCheckoutOps for Repository {
    fn sparse_checkout_init(&self) -> Result<(), GitError> {
        crate::commands::sparse_checkout_init(self.workdir())
    }
    fn sparse_checkout_set(&self, directories: &[String]) -> Result<(), GitError> {
        crate::commands::sparse_checkout_write(self.workdir(), "set", directories)
    }
    fn sparse_checkout_add(&self, directories: &[String]) -> Result<(), GitError> {
        crate::commands::sparse_checkout_write(self.workdir(), "add", directories)
    }
    fn sparse_checkout_reapply(&self) -> Result<(), GitError> {
        crate::commands::sparse_checkout_plain(self.workdir(), "reapply")
    }
    fn sparse_checkout_disable(&self) -> Result<(), GitError> {
        crate::commands::sparse_checkout_plain(self.workdir(), "disable")
    }
}
