use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::DiffOps;
use wagit_domain::types::{CommitDetail, DiffArgs, FileEntry};

impl DiffOps for Repository {
    fn commit_diff(&self, sha: &str, args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        crate::log::commit_diff(self, sha, args)
    }
    fn diff_range(
        &self,
        from: &str,
        to: &str,
        args: &DiffArgs,
    ) -> Result<Vec<FileEntry>, GitError> {
        crate::log::diff_range(self, from, to, args)
    }
    fn diff_worktree(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        crate::status::diff_worktree(self, args)
    }
    fn diff_unstaged(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        crate::status::diff_unstaged(self, args)
    }
    fn diff_staged(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        crate::status::diff_staged(self, args)
    }
    fn commit_detail(&self, sha: &str, args: &DiffArgs) -> Result<CommitDetail, GitError> {
        crate::revision::commit_detail(self, sha, args)
    }
}
