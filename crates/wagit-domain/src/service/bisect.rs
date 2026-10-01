/// One move in a bisect session, past the opening one - magit's
/// `magit-git-bisect` with a subcommand and no arguments.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BisectStep {
    Bad,
    Good,
    Skip,
    /// Ends the session and returns to where it started.
    Reset,
}

impl BisectStep {
    pub fn subcommand(self) -> &'static str {
        match self {
            BisectStep::Bad => "bad",
            BisectStep::Good => "good",
            BisectStep::Skip => "skip",
            BisectStep::Reset => "reset",
        }
    }
}

/// `git bisect start`'s two switches, as magit's popup offers them.
///
/// `--term-old`/`--term-new` have no field: both are `:level 6`, which
/// Doom hides at its default verbosity of 4.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct BisectOptions {
    pub no_checkout: bool,
    /// Magit gates this row on `git --version >= 2.29`.
    pub first_parent: bool,
}

pub trait BisectOps {
    /// `$GIT_DIR/BISECT_LOG`, which is what `magit-bisect-in-progress-p`
    /// looks for. Decides which of the bisect popup's two mutually
    /// exclusive action groups is shown.
    fn bisect_in_progress(&self) -> bool;
    /// `git bisect start [args] <bad> <good>`.
    fn bisect_start(
        &self,
        bad: &str,
        good: &str,
        options: &BisectOptions,
    ) -> Result<(), crate::GitError>;
    fn bisect_step(&self, step: BisectStep) -> Result<(), crate::GitError>;
    /// `git bisect run <shell> -c <cmdline>` - magit's
    /// `(magit-git-bisect "run" (list shell-file-name shell-command-switch
    /// cmdline))`. The shell is the caller's `$SHELL`, as
    /// `shell-file-name` is emacs'.
    fn bisect_run(&self, cmdline: &str) -> Result<(), crate::GitError>;
}
