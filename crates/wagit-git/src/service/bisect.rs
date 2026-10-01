use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{BisectOps, BisectOptions, BisectStep};

impl BisectOps for Repository {
    fn bisect_in_progress(&self) -> bool {
        self.gix().path().join("BISECT_LOG").exists()
    }
    fn bisect_start(&self, bad: &str, good: &str, options: &BisectOptions) -> Result<(), GitError> {
        crate::commands::bisect_start(self.workdir(), bad, good, options)
    }
    fn bisect_step(&self, step: BisectStep) -> Result<(), GitError> {
        crate::commands::bisect_step(self.workdir(), step)
    }
    fn bisect_run(&self, cmdline: &str) -> Result<(), GitError> {
        crate::commands::bisect_run(self.workdir(), cmdline)
    }
}
