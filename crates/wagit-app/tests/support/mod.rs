// NOTE: identical to the `support/mod.rs` in every other crate's `tests/`
// dir - each crate with git-repo-fixture integration tests carries its own
// copy, since Cargo test binaries can't share a `tests/` helper across
// crates. Keep them in sync by hand.

use std::path::Path;
use std::process::Command;

use tempfile::TempDir;
use wagit_app::driver::{Driver, RecordingRunner};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

/// A real git repo in a temp dir, with one commit ("initial commit",
/// adding `committed.txt`) - mirrors the Python test suite's `git_repo`
/// pytest fixture, so gix-backed behavior can be checked against real git
/// state rather than mocks.
pub fn init_repo() -> TempDir {
    let dir = TempDir::new().expect("create temp dir");
    run(dir.path(), &["init", "-q", "-b", "main"]);
    run(dir.path(), &["config", "user.email", "test@example.com"]);
    run(dir.path(), &["config", "user.name", "Test"]);
    // Pin this repo-local so tests are deterministic regardless of the
    // host's global `pull.rebase` (which flips the status header's
    // Merge:/Rebase: label - see `upstream_uses_rebase`).
    run(dir.path(), &["config", "pull.rebase", "false"]);
    // **A test must never launch the developer's editor.** Since wagit
    // learned to hand the terminal over, a row carrying `--edit` really
    // does run whatever git resolves - and git's order is `GIT_EDITOR`,
    // `core.editor`, `VISUAL`, `EDITOR`. A shell exporting `EDITOR=hx`
    // therefore had git start helix inside the test harness, which panicked
    // on a terminal that was not there.
    //
    // Set per *repository* rather than through the environment: `set_var`
    // races with sibling tests spawning git, and this beats `VISUAL`/
    // `EDITOR` while still losing to a `GIT_EDITOR` a test passes on
    // purpose - which is how the stub-editor tests name their own.
    run(dir.path(), &["config", "core.editor", "true"]);
    std::fs::write(dir.path().join("committed.txt"), "line1\nline2\nline3\n").expect("write file");
    run(dir.path(), &["add", "committed.txt"]);
    run(dir.path(), &["commit", "-q", "-m", "initial commit"]);
    dir
}

pub fn run(cwd: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?} failed");
}

/// The session driver every test drives keys through.
///
/// It owns the post-keypress protocol - both job slots, the result coming
/// back, re-pointing and quitting - so a test cannot honour only part of
/// it, which is what thirty-nine hand-written `press` helpers each did
/// differently before `wagit_app::driver` existed.
///
/// It cannot open a repository itself: `wagit-app` may not depend on
/// `wagit-git`, so the factory closure comes from here, where that
/// dependency is legitimate.
// Every other integration test file that does `mod support;` uses these
// two - `driver.rs` itself builds a `Driver`/`RecordingRunner` directly to
// exercise the protocol, so this file's own compilation never calls them,
// and `dead_code` only sees one binary at a time.
#[allow(dead_code)]
pub type TestDriver =
    Driver<RecordingRunner<fn(&Path) -> Result<Box<dyn GitService>, wagit_domain::GitError>>>;

#[allow(dead_code)]
pub fn new_driver(repo_path: &Path) -> TestDriver {
    Driver::new(RecordingRunner::new(repo_path, |path| {
        Repository::open(path).map(|repo| Box::new(repo) as Box<dyn GitService>)
    }))
}
