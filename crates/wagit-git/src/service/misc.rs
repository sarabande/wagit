use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::MiscOps;

impl MiscOps for Repository {
    fn process_log(&self) -> Vec<wagit_domain::types::ProcessEntry> {
        crate::commands::process_log(self.workdir())
    }
    fn describe_tags(&self) -> Option<String> {
        crate::commands::describe_tags(self.workdir())
    }
    fn run_git_command(&self, line: &str) -> Result<(), GitError> {
        crate::commands::run_git_command(self.workdir(), line)
    }
}
