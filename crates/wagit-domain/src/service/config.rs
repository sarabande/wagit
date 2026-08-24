/// Reading and writing a git config variable - every `magit--git-variable`
/// row.
pub trait ConfigOps {
    /// One git configuration value - magit's `magit-get`. Only the clone
    /// popup needs it so far: `magit-clone-name-alist` names a *variable*
    /// (`github.user`) as the owner to use when a shorthand omits one.
    fn config_string(&self, key: &str) -> Option<String>;
    /// Sets or unsets one git variable - magit's `magit-set`, which its
    /// `magit--git-variable` infixes write through. `None` unsets, as
    /// answering transient's prompt with nothing does; `global` picks
    /// `--global` over the repository's own config.
    fn config_set(
        &self,
        key: &str,
        value: Option<&str>,
        global: bool,
    ) -> Result<(), crate::GitError>;
    /// The same variable read back, from the global config specifically -
    /// `config_string` consults the whole cascade, which is the wrong
    /// answer when a row is about to write `--global`.
    fn config_global(&self, key: &str) -> Option<String>;
}
