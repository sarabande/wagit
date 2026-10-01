//! The driver's own behaviour, against scripted runners.
//!
//! These test the protocol rather than any particular row: ordering, quit,
//! re-pointing, refusing a keypress while work is outstanding, and what
//! happens when a job comes back having failed. The converted suites are
//! the second layer - they prove the rows still work; this proves the
//! machinery they now all share.
//!
//! `TerminalRunner` (the composition root's) is deliberately absent,
//! because no test can reach it - it needs a real terminal and a real
//! thread. That is why it is held to only the three things that need one:
//! spawn, screen handover, and mapping a worker that died without
//! reporting. Everything else lives in `Driver`, where the runners below
//! can drive it.

mod support;

use std::path::Path;

use support::init_repo;

use wagit_app::driver::{
    Driver, InFlight, Ran, Ready, RecordingRunner, Runner, Settled, SyncRunner,
};
use wagit_app::transient::Job;
use wagit_app::{App, Key, KeyCode};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn new_app(repo_path: &Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

/// The runner every converted test uses: inline, recorded, against a real
/// repository the closure opens. It cannot open one itself - `wagit-app`
/// may not depend on `wagit-git` - which is the layering doing its job.
fn recording(
    path: &Path,
) -> RecordingRunner<impl FnMut(&Path) -> Result<Box<dyn GitService>, GitError>> {
    RecordingRunner::new(path, |path: &Path| {
        Repository::open(path).map(|repo| Box::new(repo) as Box<dyn GitService>)
    })
}

/// Accepts jobs and never finishes them, and claims to be synchronous
/// anyway. The lie is the point: `settle` must fail rather than hang.
struct Stalls;

struct Pending;

impl InFlight for Pending {
    fn try_take(&mut self) -> Option<Result<(), GitError>> {
        None
    }
}

impl Runner for Stalls {
    type InFlight = Pending;

    fn run_background(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        _label: &'static str,
    ) -> Pending {
        Pending
    }

    fn run_on_terminal(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        _label: &'static str,
    ) -> Result<(), GitError> {
        Ok(())
    }

    fn open(&mut self, _path: &Path) -> Result<Box<dyn GitService>, GitError> {
        Err(GitError::Command("no".into()))
    }

    fn repointed(&mut self, _path: &Path) {}
}

impl SyncRunner for Stalls {}

/// Finishes every job without running it, reporting the failure a lost
/// worker produces. Nothing else in the workspace exercises that path.
struct LosesTheWorker;

impl Runner for LosesTheWorker {
    type InFlight = Ready;

    fn run_background(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        _label: &'static str,
    ) -> Ready {
        Ready::new(Err(GitError::Command(
            "the command ended without reporting".into(),
        )))
    }

    fn run_on_terminal(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        _label: &'static str,
    ) -> Result<(), GitError> {
        Ok(())
    }

    fn open(&mut self, _path: &Path) -> Result<Box<dyn GitService>, GitError> {
        Err(GitError::Command("no".into()))
    }

    fn repointed(&mut self, _path: &Path) {}
}

impl SyncRunner for LosesTheWorker {}

/// Runs jobs fine but cannot open the repository a row re-points at.
struct CannotOpen;

impl Runner for CannotOpen {
    type InFlight = Ready;

    fn run_background(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        _label: &'static str,
    ) -> Ready {
        Ready::new(Ok(()))
    }

    fn run_on_terminal(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        _label: &'static str,
    ) -> Result<(), GitError> {
        Ok(())
    }

    fn open(&mut self, _path: &Path) -> Result<Box<dyn GitService>, GitError> {
        Err(GitError::Command("cannot open that".into()))
    }

    fn repointed(&mut self, _path: &Path) {}
}

impl SyncRunner for CannotOpen {}

fn status_text(app: &App) -> String {
    match app.view().status {
        wagit_view::StatusLine::Message(text) => text.to_string(),
        wagit_view::StatusLine::Error(text) => text.to_string(),
        _ => String::new(),
    }
}

fn type_text<R: SyncRunner>(driver: &mut Driver<R>, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

/// `z r` (`magit-wip-commit`) hands work off, and one `press` carries it
/// all the way to the status row.
#[test]
fn a_background_row_runs_and_reports_through_one_press() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(recording(repo.path()));

    assert_eq!(driver.press(&mut app, key('z')), Settled::Continue);
    assert_eq!(driver.press(&mut app, key('r')), Settled::Continue);

    assert!(
        matches!(driver.runner().ran(), [Ran::Background(_)]),
        "one job, to a worker: {:?}",
        driver.runner().ran()
    );
    assert!(
        status_text(&app).ends_with("finished."),
        "the result came back through job_finished: {:?}",
        status_text(&app)
    );
}

/// **The rule that used to be a comment.** `T T` (`magit-notes-edit`) needs
/// the terminal, and the driver routes it there - never to a worker. Under
/// the old helpers this was one hand-written assertion in `notes.rs` and
/// nothing at all in the other thirty-eight.
#[test]
fn an_editor_row_never_reaches_a_worker() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(recording(repo.path()));

    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('T'));
    // `T T` reads which commit first; submitting the step is what arms
    // the job.
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        matches!(driver.runner().ran(), [Ran::Terminal(_)]),
        "an editor row must take the terminal and only the terminal: {:?}",
        driver.runner().ran()
    );
}

/// The session is not mutated from two places at once. A keypress arriving
/// while a job is outstanding is dropped, not queued.
#[test]
fn a_keypress_is_refused_while_a_job_is_outstanding() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(Stalls);

    assert_eq!(driver.drive(&mut app, key('z')), Settled::Continue);
    assert_eq!(driver.drive(&mut app, key('r')), Settled::Running);

    let before = app.selected();
    assert_eq!(
        driver.drive(&mut app, key('n')),
        Settled::Running,
        "still running"
    );
    assert_eq!(app.selected(), before, "the refused key moved nothing");
}

/// A `SyncRunner` that fails to finish its work fails the test rather than
/// hanging it. This repo has pinned a core for an hour on a loop that
/// waited for a condition which never came.
#[test]
#[should_panic(expected = "still had work in flight")]
fn settle_is_bounded_rather_than_hanging() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(Stalls);

    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('r'));
}

/// `q` in the status buffer ends the session, and the driver says so -
/// this is the state `Flow` used to carry and `Settled` absorbed.
#[test]
fn quitting_is_reported_as_quit() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(recording(repo.path()));

    assert_eq!(driver.press(&mut app, key('q')), Settled::Quit);
}

/// `I` creates a repository and re-points the session at it. The driver
/// does the re-pointing *and* records what was asked for, because "the row
/// asked for this path" and "the session ended up here" are different
/// claims and the tests covering `I`, `C` and `o k` make the first.
#[test]
fn a_repointing_row_moves_the_session_and_records_the_request() {
    let repo = init_repo();
    let elsewhere = tempfile::TempDir::new().expect("temp dir");
    let target = elsewhere.path().join("brand-new");
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(recording(repo.path()));

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(driver.last_reopen(), Some(target.as_path()));
    assert!(target.join(".git").is_dir(), "git init actually ran");
    assert_eq!(
        driver.runner().path(),
        target.as_path(),
        "later jobs run against the repository we moved to"
    );
    assert!(
        driver
            .runner()
            .ran()
            .contains(&Ran::Repoint(target.clone())),
        "the runner was asked to re-point: {:?}",
        driver.runner().ran()
    );
}

/// A re-point that cannot be opened is reported in the status row and the
/// request is still recorded - the row itself succeeded, only showing the
/// result failed.
#[test]
fn a_failed_repoint_is_reported_without_losing_the_request() {
    let repo = init_repo();
    let elsewhere = tempfile::TempDir::new().expect("temp dir");
    let target = elsewhere.path().join("brand-new");
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(CannotOpen);

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        driver.last_reopen(),
        Some(target.as_path()),
        "what the row asked for survives the failure"
    );
    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Error(_)),
        "the failure reached the status row"
    );
    assert!(
        status_text(&app).contains("cannot open that"),
        "and it is the runner's own complaint: {:?}",
        status_text(&app)
    );
}

/// A worker that ends without sending is not a success. Nothing in the
/// workspace covered this before: the mapping lives in the terminal
/// runner, but what the *driver* does with the resulting error is testable
/// here.
#[test]
fn a_job_that_ends_without_reporting_is_an_error() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(LosesTheWorker);

    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('r'));

    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Error(_)),
        "a lost worker is reported, not silently called finished"
    );
    assert!(
        status_text(&app).contains("ended without reporting"),
        "{:?}",
        status_text(&app)
    );
}

/// `last_reopen` describes the keypress just handled, not one from
/// earlier - otherwise a test asserting on it could pass against a stale
/// request.
#[test]
fn last_reopen_is_cleared_by_the_next_keypress() {
    let repo = init_repo();
    let elsewhere = tempfile::TempDir::new().expect("temp dir");
    let target = elsewhere.path().join("brand-new");
    let mut app = new_app(repo.path());
    let mut driver = Driver::new(recording(repo.path()));

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(driver.last_reopen().is_some());

    driver.press(&mut app, key('n'));
    assert_eq!(driver.last_reopen(), None);
}
