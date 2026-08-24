use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::TagOps;

impl TagOps for Repository {
    fn list_tags(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_tags(self.workdir())
    }
    fn create_tag(&self, name: &str, rev: &str, force: bool) -> Result<(), GitError> {
        crate::commands::tag_create(self.workdir(), name, rev, force)
    }
    fn delete_tag(&self, name: &str) -> Result<(), GitError> {
        crate::commands::tag_delete(self.workdir(), name)
    }
}
