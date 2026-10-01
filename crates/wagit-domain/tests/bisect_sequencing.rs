//! What `B s` / `s` *decide*: `magit-bisect-run`'s one ordering rule.
//!
//! Whether `git bisect run` then finds the right commit is git's business,
//! not wagit's; what is decided here is that a `run` is never issued
//! before the `start` it depends on, and that the mid-session row does not
//! start anything at all.

use std::cell::RefCell;

use wagit_domain::GitError;
use wagit_domain::bisect::run_script;
use wagit_domain::service::{BisectOps, BisectOptions, BisectStep};

/// A narrow fake, one port wide - the shape every `wagit-domain` test file
/// takes since the port was split.
#[derive(Default)]
struct FakeService {
    calls: RefCell<Vec<String>>,
    /// Whether `bisect start` refuses, which is how the ordering is proven
    /// to be a dependency rather than a coincidence.
    start_fails: bool,
}

impl FakeService {
    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl BisectOps for FakeService {
    fn bisect_in_progress(&self) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn bisect_start(&self, bad: &str, good: &str, options: &BisectOptions) -> Result<(), GitError> {
        self.calls.borrow_mut().push(format!(
            "start {bad} {good} no_checkout={} first_parent={}",
            options.no_checkout, options.first_parent
        ));
        if self.start_fails {
            return Err(GitError::Command("bad revision".to_string()));
        }
        Ok(())
    }
    fn bisect_step(&self, _step: BisectStep) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn bisect_run(&self, cmdline: &str) -> Result<(), GitError> {
        self.calls.borrow_mut().push(format!("run {cmdline}"));
        Ok(())
    }
}

const SCRIPT: &str = "make check";

/// `"git bisect start; git bisect run"`, in magit's own words, and in that
/// order.
#[test]
fn starting_a_session_runs_the_script_after_the_start() {
    let service = FakeService::default();

    run_script(
        &service,
        Some(("v2.0", "v1.0")),
        &BisectOptions {
            no_checkout: true,
            first_parent: false,
        },
        SCRIPT,
    )
    .expect("ran");

    assert_eq!(
        service.calls(),
        vec![
            "start v2.0 v1.0 no_checkout=true first_parent=false".to_string(),
            format!("run {SCRIPT}"),
        ]
    );
}

/// **The order is a dependency, not a preference** - magit drops to a
/// synchronous call here precisely so the start has finished before the
/// run begins ("the next \"git bisect run\" call requires the bisect to be
/// started"). A start that failed leaves nothing to run against, so the
/// script must not be issued at all.
#[test]
fn a_failed_start_never_reaches_the_script() {
    let service = FakeService {
        start_fails: true,
        ..Default::default()
    };

    let outcome = run_script(
        &service,
        Some(("v2.0", "v1.0")),
        &BisectOptions::default(),
        SCRIPT,
    );

    assert!(outcome.is_err(), "the failure is reported");
    assert_eq!(
        service.calls(),
        vec!["start v2.0 v1.0 no_checkout=false first_parent=false".to_string()],
        "and the script was not run against a session that never started"
    );
}

/// The mid-session row, which is `git bisect run`'s ordinary meaning:
/// a session is already under way, so there is nothing to start and the
/// switches that would have started it are gone with the popup's
/// `[Arguments]` group.
#[test]
fn the_mid_session_row_starts_nothing() {
    let service = FakeService::default();

    run_script(&service, None, &BisectOptions::default(), SCRIPT).expect("ran");

    assert_eq!(service.calls(), vec![format!("run {SCRIPT}")]);
}
