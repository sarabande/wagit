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
    /// One variable as a boolean - magit's `magit-get-boolean`, which is
    /// `(equal (magit-git-str "config" "--bool" ... key) "true")`.
    ///
    /// Deliberately not `config_string(key) == Some("true")`: git's
    /// `--bool` *normalises*, so a hand-written `yes`, `on` or `1` comes
    /// back `true` where the raw read returns the spelling as typed.
    /// Measured against git 2.55 rather than assumed. The sparse-checkout
    /// popup splits its groups on two of these
    /// (`core.sparseCheckout`/`core.sparseCheckoutCone`), and git writes
    /// them itself as `true` - but nothing stops a user spelling one
    /// another way in `.git/config.worktree`, and reading that as "off"
    /// would offer the wrong half of the popup.
    fn config_bool(&self, key: &str) -> bool;

    /// The same read, scoped `--global` and kept as git's normalised
    /// spelling rather than a `bool` - what
    /// `magit--git-variable:boolean`'s cycle advances through.
    ///
    /// `None` is unset, which the cycle needs to tell from `"false"`:
    /// its states are unset -> `"true"` -> `"false"` -> unset.
    fn config_bool_global(&self, key: &str) -> Option<String>;
    /// Every value of one variable, in config order - magit's
    /// `magit-get-all`. `M P` needs the refspecs *as written*, `+` and
    /// all, since that is the text `git config --unset` has to match.
    fn config_get_all(&self, key: &str) -> Vec<String>;
    /// `git config --unset <key> <value>` - one value of a multi-valued
    /// variable rather than the lot, which is what
    /// `magit-remote-prune-refspecs` removes one stale refspec with.
    /// Quoting the value for git's own value-regexp matching is infra's
    /// job.
    fn config_unset_value(&self, key: &str, value: &str) -> Result<(), crate::GitError>;
    /// `magit-set-all`: the variable ends up holding exactly `values`.
    fn config_set_all(&self, key: &str, values: &[String]) -> Result<(), crate::GitError>;
    /// Every configured `remote.<name>.fetch`, as
    /// `(remote, source, destination)`. `magit-get-tracked` scans
    /// `git config --local --list` for exactly these, so the parsing -
    /// stripping the leading `+`, splitting on the single `:` - is infra's
    /// job and the glob matching is the domain's.
    fn fetch_refspecs(&self) -> Vec<(String, String, String)>;
}
