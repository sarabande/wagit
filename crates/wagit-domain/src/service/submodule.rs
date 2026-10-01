use crate::types::{Submodule, SubmoduleArgs, SubmoduleListEntry};

/// `o`, `magit-submodule`.
pub trait SubmoduleOps {
    /// Every gitlink the superproject records, with whether each has a
    /// working directory - the candidates the `o` popup's rows pick from,
    /// half of them wanting populated modules and half unpopulated ones.
    fn list_submodules(&self) -> Result<Vec<Submodule>, crate::GitError>;
    /// `o l` - the modules-list buffer's own read. See
    /// [`SubmoduleListEntry`] for why it's a separate method rather than
    /// widening `Submodule`.
    fn submodule_list_entries(&self) -> Result<Vec<SubmoduleListEntry>, crate::GitError>;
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

    /// The name a module's gitdir is filed under inside the superproject -
    /// `$GIT_DIR/modules/<name>`, which is not always the module's path.
    ///
    /// magit builds the whole mapping with
    /// `submodule foreach -q printf "$sm_path\0$name\n"`
    /// (magit-submodule.el:404) and **does so before `deinit`**, which is
    /// the ordering that matters: `foreach` walks *populated* modules, so
    /// after deinit there is nothing left to ask.
    ///
    /// `None` is magit's `"BUG: Weird module name and/or path"` case - it
    /// refuses to guess rather than delete something it cannot name.
    fn module_gitdir_name(&self, module: &str) -> Result<Option<String>, crate::GitError>;

    /// Delete `$GIT_DIR/modules/<name>` outright.
    ///
    /// **A plain recursive delete, not a move to any trash**, and that is
    /// magit's behaviour here rather than a simplification. It ends in
    /// `(delete-directory ... t t)` whose TRASH argument is *disregarded*
    /// unless `delete-by-moving-to-trash` is non-nil - probed in a real
    /// Emacs both ways - and that option defaults nil, with the reference
    /// machine's Doom enabling it only in its macOS module. Building a freedesktop
    /// trash here would be the divergence.
    ///
    /// Guarded by its own confirmation at the call site, as magit guards
    /// it: this is the one wagit operation that destroys data git cannot
    /// recover.
    fn trash_module_gitdir(&self, name: &str) -> Result<(), crate::GitError>;
    /// `o k`'s three commands: `submodule absorbgitdirs`, then
    /// `submodule deinit`, then `rm`. Magit runs them in that order and
    /// passes the same `--force` to the last two.
    fn submodule_remove(&self, module: &str, args: &SubmoduleArgs) -> Result<(), crate::GitError>;
    /// `o f` / `f m` - `git fetch --recurse-submodules --verbose --jobs=4`.
    fn fetch_modules(&self) -> Result<(), crate::GitError>;
}
