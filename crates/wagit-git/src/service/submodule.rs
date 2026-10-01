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
    fn submodule_list_entries(
        &self,
    ) -> Result<Vec<wagit_domain::types::SubmoduleListEntry>, GitError> {
        Ok(crate::commands::list_module_paths(self.workdir())?
            .into_iter()
            .filter(|path| self.workdir().join(path).join(".git").exists())
            .map(|path| {
                let module = self.workdir().join(&path);
                let branch = crate::commands::submodule_branch(&module);
                let upstream = crate::commands::submodule_upstream(&module);
                let push_branch = branch
                    .as_deref()
                    .and_then(|b| crate::commands::submodule_push_branch(&module, b));
                let (unpushed_to_upstream, unpulled_from_upstream) =
                    crate::commands::submodule_diff_count(&module, upstream.as_deref());
                let (unpushed_to_push_remote, unpulled_from_push_remote) =
                    crate::commands::submodule_diff_count(&module, push_branch.as_deref());
                wagit_domain::types::SubmoduleListEntry {
                    version: crate::commands::submodule_version(&module),
                    unpulled_from_push_remote,
                    unpulled_from_upstream,
                    unpushed_to_push_remote,
                    unpushed_to_upstream,
                    stash_count: crate::commands::submodule_stash_count(&module),
                    branch_count: crate::commands::list_local_branches_by_recency(&module)
                        .map(|branches| branches.len() as u32)
                        .unwrap_or(0),
                    branch,
                    path,
                }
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
    fn module_gitdir_name(&self, module: &str) -> Result<Option<String>, GitError> {
        crate::commands::module_gitdir_name(self.workdir(), module)
    }

    fn trash_module_gitdir(&self, name: &str) -> Result<(), GitError> {
        // **`$GIT_DIR/modules/<name>` as git resolves it**, which is what
        // magit's `(magit-gitdir)` gives - not `workdir/.git`. In a linked
        // worktree `.git` is a *file*, so the hardcoded path does not
        // exist and the absent-check below would turn the whole deletion
        // into a silent success. Caught by review.
        let dir = self.gix().git_dir().join("modules").join(name);
        // A name is one path component, and git will not create a module
        // whose name escapes `modules/`. Checked anyway, because this is
        // the one operation here that destroys data git cannot recover and
        // the name is read back out of a repository rather than typed.
        if name.is_empty() || std::path::Path::new(name).components().count() != 1 {
            return Err(GitError::Refused(format!(
                "refusing to remove a gitdir for the unexpected module name {name:?}"
            )));
        }
        if !dir.exists() {
            // Loud rather than silent: nothing here should ask to delete a
            // gitdir that is not where git says it is, and #13's rule is
            // that a loud failure beats a quiet lie.
            return Err(GitError::Refused(format!(
                "no gitdir at {} to remove",
                dir.display()
            )));
        }
        std::fs::remove_dir_all(&dir)
            .map_err(|e| GitError::Command(format!("cannot remove {}: {e}", dir.display())))
    }

    fn fetch_modules(&self) -> Result<(), GitError> {
        crate::commands::fetch_modules(self.workdir())
    }
}
