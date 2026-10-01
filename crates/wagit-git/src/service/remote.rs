use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::RemoteOps;

impl RemoteOps for Repository {
    fn list_remotes(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_remotes(self.workdir())
    }
    fn remote_refs(&self, remote: &str) -> Result<Vec<String>, GitError> {
        crate::commands::remote_refs(self.workdir(), remote)
    }
    fn remote_tags(&self, remote: &str) -> Result<Vec<String>, GitError> {
        crate::commands::remote_tags(self.workdir(), remote)
    }
    /// `magit-get-current-remote`: the branch's own remote, else the sole
    /// remote if there is exactly one, else the primary one - magit prefers
    /// `origin` there, and falls back to whichever comes first.
    fn current_remote(&self) -> Option<String> {
        if let Some(remote) = crate::refs::upstream_remote_name(self.gix()) {
            return Some(remote);
        }
        let remotes = crate::commands::list_remotes(self.workdir()).ok()?;
        match remotes.len() {
            0 => None,
            1 => remotes.into_iter().next(),
            _ => remotes
                .iter()
                .find(|r| r.as_str() == "origin")
                .cloned()
                .or_else(|| remotes.into_iter().next()),
        }
    }
    fn add_remote(&self, name: &str, url: &str, fetch: bool) -> Result<(), GitError> {
        crate::commands::remote_add(self.workdir(), name, url, fetch)
    }
    fn rename_remote(&self, from: &str, to: &str) -> Result<(), GitError> {
        crate::commands::remote_rename(self.workdir(), from, to)
    }
    fn remove_remote(&self, name: &str) -> Result<(), GitError> {
        crate::commands::remote_remove(self.workdir(), name)
    }
    fn remote_head(&self, remote: &str) -> Option<String> {
        crate::commands::remote_head(self.workdir(), remote)
    }
    fn set_remote_head_auto(&self, remote: &str) -> Result<(), GitError> {
        crate::commands::set_remote_head_auto(self.workdir(), remote)
    }
    fn prune_remote(&self, name: &str) -> Result<(), GitError> {
        crate::commands::remote_prune(self.workdir(), name)
    }
}
