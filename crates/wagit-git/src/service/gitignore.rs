use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{GitignoreOps, IgnoreTarget};

impl GitignoreOps for Repository {
    fn untracked_files(&self, directory: &str) -> Result<Vec<String>, GitError> {
        crate::commands::untracked_entries(self.workdir(), directory, "all", false)
    }
    fn untracked_directories(&self, directory: &str) -> Result<Vec<String>, GitError> {
        crate::commands::untracked_entries(self.workdir(), directory, "normal", true)
    }

    fn list_directories(&self) -> Result<Vec<String>, GitError> {
        // A tracked file names the directories above it; an untracked-only
        // directory names itself, git having collapsed it at
        // `--untracked-files=normal`.
        let from_tracked = crate::commands::tracked_files(self.workdir())?
            .into_iter()
            .filter_map(|path| path.rsplit_once('/').map(|(dir, _)| dir.to_string()));
        let from_untracked =
            crate::commands::untracked_entries(self.workdir(), "", "normal", true)?
                .into_iter()
                .map(|dir| dir.trim_end_matches('/').to_string())
                .filter(|dir| !dir.is_empty());

        let mut found = std::collections::BTreeSet::new();
        for dir in from_tracked.chain(from_untracked) {
            // Every ancestor is an answer too, not just the leaf.
            for (at, _) in dir.match_indices('/') {
                found.insert(dir[..at].to_string());
            }
            found.insert(dir);
        }
        let mut out: Vec<String> = found.into_iter().collect();
        // Shallowest first, alphabetical within a depth - the order
        // `read-directory-name` would walk them in.
        out.sort_by(|a, b| (a.matches('/').count(), a).cmp(&(b.matches('/').count(), b)));
        Ok(out)
    }

    fn add_ignore_rule(&self, rule: &str, target: IgnoreTarget<'_>) -> Result<(), GitError> {
        let file = match target {
            // `gix().path()` is the git directory itself, so this is
            // `$GIT_DIR/info/exclude` even in a worktree or a submodule,
            // where it is not `<workdir>/.git`.
            IgnoreTarget::GitDir => self.gix().path().join("info").join("exclude"),
            IgnoreTarget::Toplevel => self.workdir().join(".gitignore"),
            IgnoreTarget::Subdir(dir) => self.workdir().join(dir).join(".gitignore"),
            // `git config --path` applies git's own tilde expansion, so
            // `~/`, `~user/` and a bare `~` all arrive as real paths.
            IgnoreTarget::System => {
                match crate::commands::config_path(self.workdir(), "core.excludesFile") {
                    Some(path) => std::path::PathBuf::from(path),
                    None => {
                        return Err(GitError::Refused(
                            "Variable `core.excludesFile' isn't set".into(),
                        ));
                    }
                }
            }
        };
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let existing = std::fs::read_to_string(&file).unwrap_or_default();
        std::fs::write(&file, crate::gitignore::append_rule(&existing, rule))?;
        // Magit stages the shared file and only refreshes for the private
        // one, which has nothing to stage.
        // Both tracked files are staged, as magit's `magit--gitignore`
        // stages whatever its `t` argument was passed for; the private and
        // system ones have no index to go into.
        match target {
            IgnoreTarget::Toplevel => crate::commands::stage_file(self.workdir(), ".gitignore")?,
            IgnoreTarget::Subdir(dir) => {
                let relative = std::path::Path::new(dir).join(".gitignore");
                crate::commands::stage_file(self.workdir(), &relative.to_string_lossy())?;
            }
            IgnoreTarget::GitDir | IgnoreTarget::System => {}
        }
        Ok(())
    }
}
