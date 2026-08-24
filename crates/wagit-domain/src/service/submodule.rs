use crate::types::{Submodule, SubmoduleArgs};

/// `o`, `magit-submodule`.
pub trait SubmoduleOps {
    /// Every gitlink the superproject records, with whether each has a
    /// working directory - the candidates the `o` popup's rows pick from,
    /// half of them wanting populated modules and half unpopulated ones.
    fn list_submodules(&self) -> Result<Vec<Submodule>, crate::GitError>;
    /// `o a` - `git submodule add [--name <name>] [--force] -- <url> <path>`.
    fn submodule_add(
        &self,
        url: &str,
        path: &str,
        name: Option<&str>,
        args: &SubmoduleArgs,
    ) -> Result<(), crate::GitError>;
    /// `o r` - `git submodule init`. Registers rather than initialises:
    /// git's own wording, and magit's comment says so at length.
    fn submodule_register(&self, module: &str) -> Result<(), crate::GitError>;
    /// `o p` - `git submodule update --init [--recursive]`.
    fn submodule_populate(&self, module: &str, args: &SubmoduleArgs)
    -> Result<(), crate::GitError>;
    /// `o u` - `git submodule update` with the six switches it passes.
    fn submodule_update(&self, module: &str, args: &SubmoduleArgs) -> Result<(), crate::GitError>;
    /// `o s` - `git submodule sync [--recursive]`.
    fn submodule_synchronize(
        &self,
        module: &str,
        args: &SubmoduleArgs,
    ) -> Result<(), crate::GitError>;
    /// `o d` - `git submodule deinit [--force]`.
    fn submodule_unpopulate(
        &self,
        module: &str,
        args: &SubmoduleArgs,
    ) -> Result<(), crate::GitError>;
    /// Whether a module's working directory holds anything uncommitted.
    /// `o k` refuses such a module outright unless `--force` is given.
    fn submodule_is_dirty(&self, module: &str) -> bool;
    /// `git -C <module> stash push -m …` - magit's backup before removing
    /// a dirty module, taken *inside* the module.
    fn submodule_stash(&self, module: &str) -> Result<(), crate::GitError>;
    /// `o k`'s three commands: `submodule absorbgitdirs`, then
    /// `submodule deinit`, then `rm`. Magit runs them in that order and
    /// passes the same `--force` to the last two.
    fn submodule_remove(&self, module: &str, args: &SubmoduleArgs) -> Result<(), crate::GitError>;
    /// `o f` / `f m` - `git fetch --recurse-submodules --verbose --jobs=4`.
    fn fetch_modules(&self) -> Result<(), crate::GitError>;
}
