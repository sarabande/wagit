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
    fn create_branch(&self, name: &str, start_point: &str) -> Result<(), GitError> {
        crate::commands::create_branch(self.workdir(), name, start_point)
    }
    fn list_branches_by_recency(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_branches_by_recency(self.workdir())
    }
    fn list_local_branches(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_local_branches_by_recency(self.workdir())
    }
    fn containing_branches(&self, rev: &str) -> Result<Vec<String>, GitError> {
        Ok(
            crate::commands::branch_query(self.workdir(), "--contains", rev)?
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty())
                .map(str::to_string)
                .collect(),
        )
    }
    fn list_remote_branches(&self, remote: &str) -> Result<Vec<String>, GitError> {
        crate::commands::list_remote_branches_by_recency(self.workdir(), remote)
    }
    fn delete_branches(&self, names: &[&str], force: bool) -> Result<(), GitError> {
        crate::commands::delete_branches(self.workdir(), names, force)
    }
    fn rename_branch(&self, from: &str, to: &str) -> Result<(), GitError> {
        crate::commands::rename_branch(self.workdir(), from, to)
    }
    fn set_branch_ref(&self, branch: &str, to: &str) -> Result<(), GitError> {
        crate::commands::set_branch_ref(self.workdir(), branch, to)
    }
    fn edit_branch_description(&self, branch: &str) -> Result<(), GitError> {
        crate::commands::edit_branch_description(self.workdir(), branch)
    }
    fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<(), GitError> {
        crate::commands::set_upstream(self.workdir(), branch, upstream)
    }
    /// `magit-get-current-branch`: `HEAD`'s short name, or `None` on a
    /// detached `HEAD`.
    fn branch_upstreams(&self) -> Result<Vec<(String, Option<String>)>, GitError> {
        crate::commands::branch_upstreams(self.workdir())
    }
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
