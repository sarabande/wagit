use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::PatchOps;

impl PatchOps for Repository {
    fn format_patch(
        &self,
        range: &str,
        args: &wagit_domain::types::PatchCreateArgs,
    ) -> Result<(), GitError> {
        crate::commands::format_patch(self.workdir(), range, args)
    }
    fn write_patch(
        &self,
        source: &wagit_domain::types::PatchSource,
        context: u32,
        file: &str,
    ) -> Result<(), GitError> {
        crate::commands::write_patch(self.workdir(), source, context, std::path::Path::new(file))
    }
    fn am_in_progress(&self) -> bool {
        self.gix()
            .path()
            .join("rebase-apply")
            .join("applying")
            .exists()
    }
    fn am_apply(
        &self,
        args: &wagit_domain::types::AmArgs,
        separator: bool,
        paths: &[&str],
    ) -> Result<(), GitError> {
        crate::commands::am(self.workdir(), args, separator, paths)
    }
    fn am_step(&self, flag: &str) -> Result<(), GitError> {
        crate::commands::am_step(self.workdir(), flag)
    }
    fn anything_unstaged(&self) -> Result<bool, GitError> {
        use wagit_domain::service::StatusOps;
        let (_, _, unstaged, _) = self.status()?;
        Ok(!unstaged.is_empty())
    }
    fn apply_patch(
        &self,
        args: &wagit_domain::types::ApplyArgs,
        file: &str,
    ) -> Result<(), GitError> {
        crate::commands::apply_patch_file(self.workdir(), args, file)
    }
}
