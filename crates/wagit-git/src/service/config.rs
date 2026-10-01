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
    fn config_bool(&self, key: &str) -> bool {
        crate::commands::config_bool(self.workdir(), key)
    }
    fn config_bool_global(&self, key: &str) -> Option<String> {
        crate::commands::config_bool_global(self.workdir(), key)
    }
    fn config_get_all(&self, key: &str) -> Vec<String> {
        crate::commands::config_get_all(self.workdir(), key)
    }
    fn config_unset_value(&self, key: &str, value: &str) -> Result<(), GitError> {
        crate::commands::config_unset_value(self.workdir(), key, value)
    }
    fn config_set_all(&self, key: &str, values: &[String]) -> Result<(), GitError> {
        crate::commands::config_set_all(self.workdir(), key, values)
    }
    fn fetch_refspecs(&self) -> Vec<(String, String, String)> {
        crate::commands::fetch_refspecs(self.workdir())
    }
}
