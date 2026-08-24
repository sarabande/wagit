use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::ConfigOps;

impl ConfigOps for Repository {
    /// Read through the CLI rather than gix's config snapshot, which is
    /// taken when the repository is opened and so cannot see a variable
    /// wagit itself just wrote - the notes and remote popups' rows write
    /// these, and reopening one has to show what it now says.
    fn config_string(&self, key: &str) -> Option<String> {
        crate::commands::config_get(self.workdir(), key)
    }
    fn config_set(&self, key: &str, value: Option<&str>, global: bool) -> Result<(), GitError> {
        crate::commands::config_set(self.workdir(), key, value, global)
    }
    fn config_global(&self, key: &str) -> Option<String> {
        crate::commands::config_global(self.workdir(), key)
    }
}
