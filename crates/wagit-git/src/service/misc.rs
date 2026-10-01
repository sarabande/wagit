use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::MiscOps;

impl MiscOps for Repository {
    fn process_log(&self) -> Vec<wagit_domain::types::ProcessEntry> {
        crate::commands::process_log(self.workdir())
    }
    fn current_tag(&self) -> Option<String> {
        crate::commands::current_tag(self.workdir())
    }
    fn run_git_command(&self, line: &str) -> Result<(), GitError> {
        crate::commands::run_git_command(self.workdir(), line)
    }
    fn run_shell_command(&self, line: &str) -> Result<(), GitError> {
        crate::commands::run_shell_command(self.workdir(), line)
    }
    fn shortlog(
        &self,
        args: &wagit_domain::types::ShortlogArgs,
        range: &str,
    ) -> Result<String, GitError> {
        crate::commands::shortlog(self.workdir(), args, range)
    }
    fn unmerged_files(&self) -> Result<Vec<String>, GitError> {
        crate::commands::unmerged_files(self.workdir())
    }
    fn mergetool(&self, file: &str, tool: Option<&str>) -> Result<(), GitError> {
        crate::commands::mergetool(self.workdir(), file, tool)
    }
    fn launch_detached(&self, program: &str, args: &[&str]) -> Result<(), GitError> {
        crate::commands::launch_detached(self.workdir(), program, args)
    }

    fn mergetool_tools(&self) -> Result<Vec<String>, GitError> {
        crate::commands::mergetool_tools(self.workdir())
    }
}
