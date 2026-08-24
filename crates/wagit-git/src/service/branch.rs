use crate::Repository;
use gix::bstr::ByteSlice;
use wagit_domain::GitError;
use wagit_domain::service::BranchOps;

impl BranchOps for Repository {
    fn checkout(&self, target: &str) -> Result<(), GitError> {
        crate::commands::checkout(self.workdir(), target)
    }
    fn checkout_file(&self, rev: &str, file: &str) -> Result<(), GitError> {
        crate::commands::checkout_file(self.workdir(), rev, file)
    }
    fn revision_files(&self, rev: &str) -> Result<Vec<String>, GitError> {
        crate::revision::revision_files(self, rev)
    }
    fn create_branch_and_checkout(
        &self,
        name: &str,
        start_point: Option<&str>,
    ) -> Result<(), GitError> {
        crate::commands::create_branch_and_checkout(self.workdir(), name, start_point)
    }
    fn list_branches_by_recency(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_branches_by_recency(self.workdir())
    }
    fn list_local_branches(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_local_branches_by_recency(self.workdir())
    }
    fn delete_branch(&self, name: &str) -> Result<(), GitError> {
        crate::commands::delete_branch(self.workdir(), name)
    }
    fn rename_branch(&self, from: &str, to: &str) -> Result<(), GitError> {
        crate::commands::rename_branch(self.workdir(), from, to)
    }
    fn set_branch_ref(&self, branch: &str, to: &str) -> Result<(), GitError> {
        crate::commands::set_branch_ref(self.workdir(), branch, to)
    }
    fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<(), GitError> {
        crate::commands::set_upstream(self.workdir(), branch, upstream)
    }
    /// `magit-get-current-branch`: `HEAD`'s short name, or `None` on a
    /// detached `HEAD`.
    fn current_branch(&self) -> Option<String> {
        self.gix()
            .head_name()
            .ok()
            .flatten()?
            .as_bstr()
            .strip_prefix(b"refs/heads/")
            .and_then(|b| b.to_str().ok())
            .map(str::to_string)
    }
}
