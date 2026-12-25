//! Drives one keypress to completion.
//!
//! `App::handle_key` is only the first half of what a keypress does. The
//! second half is a *protocol* the session states but cannot hold: a
//! popup row hands back work (`take_job`, or `take_terminal_job` for a row
//! that needs the screen), the result has to come back through
//! `job_finished`, `Z g`'s re-pointing arrives as a path through
//! `take_reopen`, and `?`'s `q` row ends the session. Four obligations, in
//! order, none of them enforced.
//!
//! Every caller used to reimplement them. The composition root honoured all
//! four; thirty-nine test helpers across two crates honoured different
//! subsets, and two honoured almost none - `revision.rs` drained neither
//! slot, so any row that handed off work was asserted against a session
//! that never ran it. That is not a mistake anyone made carelessly: the
//! interface promised nothing, so each caller defended against what it
//! imagined the protocol might do. Twenty-two of them looped over a chained
//! job that cannot occur, because `job_finished` only refreshes and sets
//! the status row, and one keypress arms at most one slot.
//!
//! So the protocol lives here instead, behind [`Driver::drive`]. What
//! genuinely varies between the real session and a test is one thing - how
//! a job actually gets run - and that is the [`Runner`] seam. Everything
//! else (ordering, quitting, re-pointing, dropping keypresses while work is
//! outstanding) is the same code in both, which is the whole point: a test
//! and the event loop now traverse identical driver logic rather than two
//! hand-written approximations of it.
//!
//! **What deliberately stays outside.** Drawing, [`App::observe`] and the
//! busy frame belong to the composition root, because `wagit-render` is
//! unreachable from here - the same manifest-enforced wall that stops this
//! crate naming a terminal library.

use std::path::{Path, PathBuf};

use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

use crate::app::App;
use crate::transient::{Flow, Job, Key};

/// A job a [`Runner`] has accepted but not necessarily finished.
///
/// Deliberately an associated type rather than a concrete `Receiver`: only
/// the real runner has a worker thread to lose, and making every runner
/// name `std::sync::mpsc` for its benefit would force a synchronous one to
/// fabricate a channel it has no use for. It also leaves the lost-worker
/// path *reachable by a test* for the first time - a runner that drops its
/// sender exercises it.
pub trait InFlight {
    /// The result, if the job has finished. `None` means still running,
    /// and the driver will ask again.
    fn try_take(&mut self) -> Option<Result<(), GitError>>;
}

/// How a job gets run, and where a repository comes from.
///
/// The runner owns *which repository* because it is the only participant
/// that can open one - `wagit-app` talks to the `GitService` port and never
/// to the infrastructure behind it, which is enforced by the manifests
/// rather than by discipline. A background job's service is built on the
/// worker's own thread, so the path has to travel into the runner in any
/// case; having it own the path outright keeps "which repository" and
/// "build a service for this job" one concept in one place.
///
/// **Running a job is two methods rather than one, with different return
/// types**, because a terminal job is not a background job with a flag set:
/// it needs *this* thread and *this* screen, and must never reach a worker.
/// That rule used to live in a doc file, a single hand-written assertion in
/// `notes.rs`, and nowhere else. Here it is the signature.
pub trait Runner {
    type InFlight: InFlight;

    /// Runs a job somewhere the session can carry on painting past.
    fn run_background(
        &mut self,
        job: Job<dyn GitService, GitError>,
        label: &'static str,
    ) -> Self::InFlight;

    /// Runs a job that needs the terminal - an editor, a mergetool - on
    /// the calling thread, with the screen given up and taken back. Always
    /// synchronous: there is nothing to paint while an editor owns the
    /// screen, and a worker would leave the loop drawing over it.
    fn run_on_terminal(
        &mut self,
        job: Job<dyn GitService, GitError>,
        label: &'static str,
    ) -> Result<(), GitError>;

    /// Builds a service for another repository - `Z g`, and the tail of
    /// `Z b`/`Z c`/`C`/`I`. Does **not** move: opening can succeed while
    /// the session still refuses the repository (a sparse index, say), and
    /// later jobs must not run somewhere the session never went.
    fn open(&mut self, path: &Path) -> Result<Box<dyn GitService>, GitError>;

    /// The session really is there now; run later jobs against it. Split
    /// from [`Runner::open`] because only the driver learns whether
    /// `App::reopen` accepted the service, and the old event loop moved
    /// its path on exactly that condition.
    fn repointed(&mut self, path: &Path);
}

/// A [`Runner`] that finishes every job before returning, so polling it
/// terminates.
///
/// A marker with no methods, existing so [`Driver::settle`] and
/// [`Driver::press`] can be offered to a test and be *uncallable* by the
/// event loop, where blocking until a fetch finishes would freeze the
/// paint. The alternative was a doc comment asking nicely; this codebase
/// already prefers making a misuse unrepresentable over asking somebody to
/// remember - the same call `Option` over a "was it opened" flag makes on
/// `App`'s buffer fields.
pub trait SyncRunner: Runner {}

/// What a drive ended in.
///
/// Absorbs [`Flow`], which existed only because `handle_key` was reachable
/// from outside this crate. `Running` is the state `Flow` could not name:
/// the keypress was accepted and work is outstanding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settled {
    /// Nothing outstanding; carry on.
    Continue,
    /// The session is over.
    Quit,
    /// A background job is still running. Keep painting; keypresses are
    /// refused until it lands.
    Running,
}

/// A bound on [`Driver::settle`], so a `SyncRunner` that fails to finish
/// its work fails the test rather than hanging it. This repo has hung a
/// test suite once already by looping until a condition that never came.
const MAX_SETTLE_POLLS: usize = 64;

/// Owns the post-keypress protocol. Borrows the [`App`] rather than owning
/// it: 2352 call sites in the test suite reach `app.view()`, `app.nodes()`
/// and friends, and an owning driver would either rewrite all of them or
/// hand the session straight back out through an accessor - which is the
/// escape hatch this module exists to close. Enforcement comes from
/// `App`'s protocol methods being crate-private instead.
pub struct Driver<R: Runner> {
    runner: R,
    in_flight: Option<(R::InFlight, &'static str)>,
    last_reopen: Option<PathBuf>,
}

impl<R: Runner> Driver<R> {
    pub fn new(runner: R) -> Self {
        Self {
            runner,
            in_flight: None,
            last_reopen: None,
        }
    }

    pub fn runner(&self) -> &R {
        &self.runner
    }

    /// The composition root reaches through this for the terminal the real
    /// runner owns - it is the thing that gives the screen up and takes it
    /// back, so it holds it.
    pub fn runner_mut(&mut self) -> &mut R {
        &mut self.runner
    }

    /// Where the last drive asked the session to re-point, whether or not
    /// opening it succeeded.
    ///
    /// Recorded rather than only acted on because *what a row asked for*
    /// and *where the session ended up* are different claims, and the
    /// tests covering `I`, `C` and `o k` are making the first one. Cleared
    /// at the start of every drive, so it always describes the keypress
    /// just handled.
    pub fn last_reopen(&self) -> Option<&Path> {
        self.last_reopen.as_deref()
    }

    /// True while a background job is outstanding.
    pub fn is_running(&self) -> bool {
        self.in_flight.is_some()
    }

    /// One keypress, and everything it produced.
    ///
    /// Refuses the key outright while a background job is outstanding -
    /// the session is not mutated from two places at once, and there is
    /// nothing sensible to do with `s` in the middle of a fetch. That is a
    /// session invariant rather than a terminal one, which is why it lives
    /// here and not in the event loop that used to hold it.
    pub fn drive(&mut self, app: &mut App, key: Key) -> Settled {
        if self.in_flight.is_some() {
            return Settled::Running;
        }
        self.last_reopen = None;

        tracing::debug!(?key, buffer = ?app.buffer(), "key");
        let flow = app.handle_key(key);

        // The composition root's order, kept: background, then terminal,
        // then re-point. A keypress arms at most one of these, so the
        // order is not load-bearing today - but reproducing it costs
        // nothing and keeps this from being a second opinion about what a
        // keypress does.
        if let Some((job, label)) = app.take_job() {
            tracing::info!(label, "job: background");
            let in_flight = self.runner.run_background(job, label);
            self.in_flight = Some((in_flight, label));
        }
        if let Some((job, label)) = app.take_terminal_job() {
            tracing::info!(label, "job: on the terminal");
            let result = self.runner.run_on_terminal(job, label);
            tracing::info!(label, ok = result.is_ok(), error = ?result.as_ref().err(), "job: finished");
            app.job_finished(label, result);
        }
        self.repoint(app);

        if self.in_flight.is_some() {
            debug_assert!(
                matches!(flow, Flow::Continue),
                "a keypress that ends the session must not also arm a job"
            );
            return Settled::Running;
        }
        match flow {
            Flow::Quit => Settled::Quit,
            Flow::Continue => Settled::Continue,
        }
    }

    /// Applies a finished background job, if there is one. Cheap and safe
    /// to call with nothing outstanding, which is what lets the event loop
    /// call it unconditionally at the top of every frame.
    pub fn poll(&mut self, app: &mut App) -> Settled {
        let result = match &mut self.in_flight {
            None => return Settled::Continue,
            Some((in_flight, _)) => match in_flight.try_take() {
                None => return Settled::Running,
                Some(result) => result,
            },
        };
        let (_, label) = self.in_flight.take().expect("checked just above");
        tracing::info!(label, ok = result.is_ok(), error = ?result.as_ref().err(), "job: finished");
        app.job_finished(label, result);
        Settled::Continue
    }

    /// `Z g` and friends: the session re-points at another worktree.
    ///
    /// A failure is reported rather than propagated, because the row it
    /// came from already succeeded - `git worktree add` created the
    /// worktree; only showing it failed - and the status row is where a
    /// failure the composition root hit doing session work goes.
    fn repoint(&mut self, app: &mut App) {
        let Some(path) = app.take_reopen() else {
            return;
        };
        self.last_reopen = Some(path.clone());
        let outcome = self
            .runner
            .open(&path)
            .and_then(|service| app.reopen(service));
        match outcome {
            Ok(()) => self.runner.repointed(&path),
            Err(error) => app.report_error(&error.to_string()),
        }
    }
}

impl<R: SyncRunner> Driver<R> {
    /// Runs outstanding work to completion. Only offered for a runner that
    /// finishes synchronously - see [`SyncRunner`].
    pub fn settle(&mut self, app: &mut App) -> Settled {
        for _ in 0..MAX_SETTLE_POLLS {
            match self.poll(app) {
                Settled::Running => {}
                settled => return settled,
            }
        }
        panic!("a SyncRunner still had work in flight after {MAX_SETTLE_POLLS} polls");
    }

    /// A keypress, run to completion. The whole of what a test needs, and
    /// what thirty-nine hand-written helpers were each approximating.
    pub fn press(&mut self, app: &mut App, key: Key) -> Settled {
        match self.drive(app, key) {
            Settled::Running => self.settle(app),
            settled => settled,
        }
    }
}

/// An [`InFlight`] whose result is already known.
pub struct Ready(Option<Result<(), GitError>>);

impl Ready {
    pub fn new(result: Result<(), GitError>) -> Self {
        Self(Some(result))
    }
}

impl InFlight for Ready {
    fn try_take(&mut self) -> Option<Result<(), GitError>> {
        self.0.take()
    }
}

/// What a [`RecordingRunner`] was asked to do, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ran {
    /// A job that could go to a worker.
    Background(&'static str),
    /// A job that needed the terminal.
    Terminal(&'static str),
    /// A re-point at another repository.
    Repoint(PathBuf),
}

/// Records what it is handed and runs none of it.
///
/// For a test whose claim is about *routing* - which slot a row landed in -
/// rather than about what the command does. Several such tests sweep every
/// row of a popup asserting only "`{row}` in the wrong slot"; actually
/// running a rebase per row would be a different test, and a slower one
/// that could fail for reasons the claim is not about. Those tests never
/// ran their jobs before this refactor either, so this is a faithful port
/// of what they did rather than a way around converting them.
///
/// A background job reports success it never earned, which is the honest
/// meaning of "dry": the status row will say the row finished. Use
/// [`RecordingRunner`] where the command's effect is the point.
#[derive(Default)]
pub struct DryRunner {
    ran: Vec<Ran>,
}

impl DryRunner {
    pub fn new() -> Self {
        Self::default()
    }

    /// Everything this runner was asked to do, oldest first.
    pub fn ran(&self) -> &[Ran] {
        &self.ran
    }
}

impl Runner for DryRunner {
    type InFlight = Ready;

    fn run_background(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        label: &'static str,
    ) -> Ready {
        self.ran.push(Ran::Background(label));
        Ready::new(Ok(()))
    }

    fn run_on_terminal(
        &mut self,
        _job: Job<dyn GitService, GitError>,
        label: &'static str,
    ) -> Result<(), GitError> {
        self.ran.push(Ran::Terminal(label));
        Ok(())
    }

    fn open(&mut self, path: &Path) -> Result<Box<dyn GitService>, GitError> {
        self.ran.push(Ran::Repoint(path.to_path_buf()));
        Err(GitError::Command(
            "a dry runner opens no repository - use RecordingRunner to re-point".into(),
        ))
    }

    fn repointed(&mut self, _path: &Path) {}
}

impl SyncRunner for DryRunner {}

/// The runner tests drive the session with: everything inline, everything
/// recorded.
///
/// **It does not open repositories itself.** Building a `Repository` means
/// naming `wagit-git`, which this crate may not depend on - the manifests
/// forbid it, and `arch-guard.py` checks. So the caller supplies a factory,
/// which in a test crate is a one-line closure over `Repository::open`. The
/// awkwardness is the layering doing its job rather than getting in the
/// way: the seam that keeps infrastructure out of the session is the same
/// seam that lets a test decide what a "repository" is.
///
/// Shipped rather than hidden behind a feature, because with no dependency
/// to gate a feature would buy only surface hygiene - and would cost a
/// self-dev-dependency to make this crate's own integration tests see it,
/// plus a second one for `wagit-render`'s.
///
/// The recording is what preserves the routing claims the old helpers made
/// by hand: `assert!(app.take_job().is_none(), "an editor row must never go
/// to a worker")` becomes an assertion about [`RecordingRunner::ran`],
/// which can also speak to order and count.
pub struct RecordingRunner<F> {
    factory: F,
    path: PathBuf,
    ran: Vec<Ran>,
}

impl<F> RecordingRunner<F>
where
    F: FnMut(&Path) -> Result<Box<dyn GitService>, GitError>,
{
    pub fn new(path: impl Into<PathBuf>, factory: F) -> Self {
        Self {
            factory,
            path: path.into(),
            ran: Vec::new(),
        }
    }

    /// Everything this runner was asked to do, oldest first.
    pub fn ran(&self) -> &[Ran] {
        &self.ran
    }

    /// The repository jobs are currently run against - it moves when a row
    /// re-points the session.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn run(&mut self, job: Job<dyn GitService, GitError>) -> Result<(), GitError> {
        let path = self.path.clone();
        (self.factory)(&path).and_then(|service| job(service.as_ref()))
    }
}

impl<F> Runner for RecordingRunner<F>
where
    F: FnMut(&Path) -> Result<Box<dyn GitService>, GitError>,
{
    type InFlight = Ready;

    fn run_background(&mut self, job: Job<dyn GitService, GitError>, label: &'static str) -> Ready {
        self.ran.push(Ran::Background(label));
        Ready::new(self.run(job))
    }

    fn run_on_terminal(
        &mut self,
        job: Job<dyn GitService, GitError>,
        label: &'static str,
    ) -> Result<(), GitError> {
        self.ran.push(Ran::Terminal(label));
        self.run(job)
    }

    fn open(&mut self, path: &Path) -> Result<Box<dyn GitService>, GitError> {
        self.ran.push(Ran::Repoint(path.to_path_buf()));
        (self.factory)(path)
    }

    fn repointed(&mut self, path: &Path) {
        self.path = path.to_path_buf();
    }
}

impl<F> SyncRunner for RecordingRunner<F> where
    F: FnMut(&Path) -> Result<Box<dyn GitService>, GitError>
{
}
