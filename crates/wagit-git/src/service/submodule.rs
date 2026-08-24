use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::SubmoduleOps;

impl SubmoduleOps for Repository {
    fn list_submodules(&self) -> Result<Vec<wagit_domain::types::Submodule>, GitError> {
        Ok(crate::commands::list_module_paths(self.workdir())?
            .into_iter()
            .map(|path| wagit_domain::types::Submodule {
                populated: self.workdir().join(&path).join(".git").exists(),
                path,
            })
            .collect())
    }
    fn submodule_add(
        &self,
        url: &str,
        path: &str,
        name: Option<&str>,
        args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        crate::commands::submodule_add(self.workdir(), url, path, name, args)
    }
    fn submodule_register(&self, module: &str) -> Result<(), GitError> {
        crate::commands::submodule(
            self.workdir(),
            &["init"],
            &wagit_domain::types::SubmoduleArgs::default(),
            &crate::commands::SubmoduleFilter::FORCE,
            &[module],
        )
    }
    fn submodule_populate(
        &self,
        module: &str,
        args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        crate::commands::submodule(
            self.workdir(),
            &["update", "--init"],
            args,
            &crate::commands::SubmoduleFilter::RECURSIVE,
            &[module],
        )
    }
    fn submodule_update(
        &self,
        module: &str,
        args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        crate::commands::submodule(
            self.workdir(),
            &["update"],
            args,
            &crate::commands::SubmoduleFilter::ALL,
            &[module],
        )
    }
    fn submodule_synchronize(
        &self,
        module: &str,
        args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        crate::commands::submodule(
            self.workdir(),
            &["sync"],
            args,
            &crate::commands::SubmoduleFilter::RECURSIVE,
            &[module],
        )
    }
    fn submodule_unpopulate(
        &self,
        module: &str,
        args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        crate::commands::submodule(
            self.workdir(),
            &["deinit"],
            args,
            &crate::commands::SubmoduleFilter::FORCE,
            &[module],
        )
    }
    fn submodule_is_dirty(&self, module: &str) -> bool {
        crate::commands::submodule_is_dirty(&self.workdir().join(module))
    }
    fn submodule_stash(&self, module: &str) -> Result<(), GitError> {
        crate::commands::stash_in(
            &self.workdir().join(module),
            "backup before removal of this module",
        )
    }
    fn submodule_remove(
        &self,
        module: &str,
        args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        let force = crate::commands::SubmoduleFilter::FORCE;
        let none = wagit_domain::types::SubmoduleArgs::default();
        // Magit's order, and its argument split: `absorbgitdirs` takes no
        // switches, the other two take `--force`.
        crate::commands::submodule(self.workdir(), &["absorbgitdirs"], &none, &force, &[module])?;
        crate::commands::submodule(self.workdir(), &["deinit"], args, &force, &[module])?;
        crate::commands::remove_path(self.workdir(), module, args.force)
    }
    fn fetch_modules(&self) -> Result<(), GitError> {
        crate::commands::fetch_modules(self.workdir())
    }
}
