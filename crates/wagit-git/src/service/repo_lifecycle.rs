use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::RepoLifecycleOps;

impl RepoLifecycleOps for Repository {
    fn clone(
        &self,
        repository: &str,
        directory: &str,
        args: &wagit_domain::types::CloneArgs,
    ) -> Result<(), GitError> {
        crate::commands::clone(self.workdir(), repository, directory, args)
    }
    fn init_repository(&self, directory: &str) -> Result<(), GitError> {
        crate::commands::init_repository(self.workdir(), directory)
    }
    fn toplevel_of(&self, directory: &str) -> Option<String> {
        crate::commands::toplevel_of(std::path::Path::new(directory))
    }
    fn worktree_root(&self) -> String {
        self.workdir().display().to_string()
    }
}
