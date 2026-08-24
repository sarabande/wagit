use crate::types::ProcessEntry;

/// Repo-wide probes and the escape hatch, too small individually to earn
/// their own ports.
pub trait MiscOps {
    fn describe_tags(&self) -> Option<String>;
    /// Every `git` command wagit has run in this repository, oldest first -
    /// magit's `$` process buffer. The status row shows one command's
    /// outcome and is cleared by the next keypress; this is where it goes
    /// afterwards.
    fn process_log(&self) -> Vec<ProcessEntry>;
    /// `! !` - run an arbitrary git subcommand in the repository root,
    /// magit's `magit-git-command-topdir`. The escape hatch for everything
    /// wagit has no row for; its output lands in `$` like any other write.
    fn run_git_command(&self, line: &str) -> Result<(), crate::GitError>;
}
