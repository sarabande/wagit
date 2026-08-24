use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{GitignoreOps, IgnoreTarget};

impl GitignoreOps for Repository {
    fn add_ignore_rule(&self, rule: &str, target: IgnoreTarget) -> Result<(), GitError> {
        let file = match target {
            // `gix().path()` is the git directory itself, so this is
            // `$GIT_DIR/info/exclude` even in a worktree or a submodule,
            // where it is not `<workdir>/.git`.
            IgnoreTarget::GitDir => self.gix().path().join("info").join("exclude"),
            IgnoreTarget::Toplevel => self.workdir().join(".gitignore"),
        };
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let existing = std::fs::read_to_string(&file).unwrap_or_default();
        std::fs::write(&file, crate::gitignore::append_rule(&existing, rule))?;
        // Magit stages the shared file and only refreshes for the private
        // one, which has nothing to stage.
        if target == IgnoreTarget::Toplevel {
            crate::commands::stage_file(self.workdir(), ".gitignore")?;
        }
        Ok(())
    }
}
