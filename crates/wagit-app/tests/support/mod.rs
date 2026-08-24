// NOTE: identical to the `support/mod.rs` in every other crate's `tests/`
// dir - each crate with git-repo-fixture integration tests carries its own
// copy, since Cargo test binaries can't share a `tests/` helper across
// crates. Keep them in sync by hand.

use std::path::Path;
use std::process::Command;

use tempfile::TempDir;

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
