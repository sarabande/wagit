use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::DiffOps;
use wagit_domain::types::{CommitDetail, DiffArgs, FileEntry};

/// Every diff read is narrowed here rather than inside each producer:
/// this adapter is the single boundary they all cross, so a producer
/// added later cannot silently escape the `--` limit. The status buffer
/// is deliberately unaffected - it reads through `StatusOps`, and magit
/// likewise keeps `magit-diff-section-arguments` apart from
/// `magit-diff-arguments`.
///
/// `diff::resolved` rides along for the same reason and at the same place,
/// but it is not the same kind of thing: the `--` limit is an *argument*
/// the popup set, while `diff.algorithm` is *configuration* the repository
/// carries, so the status buffer does not escape that one - see
/// `status::status`, which resolves it too.
impl DiffOps for Repository {
    fn commit_diff(&self, sha: &str, args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        let args = &crate::diff::resolved(self, args)?;
        crate::log::commit_diff(self, sha, args).map(|entries| args.limit(entries))
    }
    fn diff_range(
        &self,
        from: &str,
        to: &str,
        args: &DiffArgs,
    ) -> Result<Vec<FileEntry>, GitError> {
        let args = &crate::diff::resolved(self, args)?;
        crate::log::diff_range(self, from, to, args).map(|entries| args.limit(entries))
    }
    fn diff_worktree(
        &self,
        rev: Option<&str>,
        args: &DiffArgs,
    ) -> Result<Vec<FileEntry>, GitError> {
        let args = &crate::diff::resolved(self, args)?;
        crate::status::diff_worktree(self, rev, args).map(|entries| args.limit(entries))
    }
    /// No `args.limit`, unlike its neighbours: the popup's `--` pathspec
    /// is one of the switches magit's `nil` args keeps out of this buffer,
    /// and limiting two named files by a pathspec would be nonsense
    /// anyway. The algorithm still comes from config - see
    /// [`crate::diff::no_index`].
    fn diff_no_index(&self, a: &str, b: &str) -> Result<Vec<FileEntry>, GitError> {
        crate::diff::no_index(
            std::path::Path::new(a),
            std::path::Path::new(b),
            crate::diff::configured_algorithm(self)?,
        )
    }
    fn diff_unstaged(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        let args = &crate::diff::resolved(self, args)?;
        crate::status::diff_unstaged(self, args).map(|entries| args.limit(entries))
    }
    fn diff_staged(&self, args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        let args = &crate::diff::resolved(self, args)?;
        crate::status::diff_staged(self, args).map(|entries| args.limit(entries))
    }
    fn commit_detail(&self, sha: &str, args: &DiffArgs) -> Result<CommitDetail, GitError> {
        let args = &crate::diff::resolved(self, args)?;
        crate::revision::commit_detail(self, sha, args).map(|mut detail| {
            detail.diff = args.limit(detail.diff);
            detail
        })
    }
}
