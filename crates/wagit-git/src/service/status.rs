use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::StatusOps;
use wagit_domain::types::{Branch, Commit, FileEntry, LogArgs, LogEntry, ReflogEntry};

impl StatusOps for Repository {
    fn status(&self) -> Result<(Branch, Vec<FileEntry>, Vec<FileEntry>, Vec<FileEntry>), GitError> {
        crate::status::status(self)
    }
    fn recent_commits(&self, limit: usize) -> Result<Vec<Commit>, GitError> {
        crate::log::recent_commits(self, limit)
    }
    fn log_entries(&self, args: &LogArgs, shortstat: bool) -> Result<Vec<LogEntry>, GitError> {
        crate::log::entries(self, args, shortstat)
    }
    fn commit_shortstats(
        &self,
        revs: &[String],
    ) -> Result<Vec<Option<wagit_domain::types::ShortStat>>, GitError> {
        revs.iter()
            .map(|rev| crate::commands::commit_shortstat(self.workdir(), rev))
            .collect()
    }
    fn reflog_entries(
        &self,
        refname: &str,
        limit: Option<usize>,
    ) -> Result<Vec<ReflogEntry>, GitError> {
        crate::commands::reflog_entries(self.workdir(), refname, limit)
    }
    fn unpushed_commits(&self) -> Result<Vec<Commit>, GitError> {
        crate::log::unpushed_commits(self)
    }
    fn unpulled_commits(&self) -> Result<Vec<Commit>, GitError> {
        crate::log::unpulled_commits(self)
    }
    fn unpushed_to_push_remote(&self) -> Result<Vec<Commit>, GitError> {
        crate::log::unpushed_to_push_remote(self)
    }
    fn unpulled_from_push_remote(&self) -> Result<Vec<Commit>, GitError> {
        crate::log::unpulled_from_push_remote(self)
    }
}
