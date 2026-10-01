use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{TagOps, TagOptions};

impl TagOps for Repository {
    fn list_tags(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_tags(self.workdir())
    }
    fn create_tag(&self, options: &TagOptions<'_>) -> Result<(), GitError> {
        crate::commands::tag_create(self.workdir(), options)
    }
    fn delete_tags(&self, names: &[String]) -> Result<(), GitError> {
        crate::commands::tag_delete(self.workdir(), names)
    }
}
