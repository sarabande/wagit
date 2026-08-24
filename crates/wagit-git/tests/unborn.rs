//! The reads that peel `HEAD`, against a branch that has no commit yet.
//!
//! `git init` leaves `HEAD` naming `refs/heads/main` before that ref
//! exists. Peeling it is an error in gix, and three of wagit's log reads
//! propagated it - which is what stopped the whole session from starting.

#[allow(dead_code)]
mod support;

use support::run;

use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn unborn_repo() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().expect("temp dir");
    run(dir.path(), &["init", "-q", "-b", "main"]);
    run(dir.path(), &["config", "user.email", "test@example.com"]);
    run(dir.path(), &["config", "user.name", "Test"]);
    dir
}

/// No commits is an answer, not a failure.
#[test]
fn recent_commits_is_empty_for_an_unborn_branch() {
    let repo = unborn_repo();
    let handle = Repository::open(repo.path()).expect("open");

    assert!(
        handle
            .recent_commits(100)
            .expect("no commits is not an error")
            .is_empty(),
        "an unborn branch has nothing to list"
    );
}

/// The four push/pull reads, with a **fetched** upstream and push remote.
///
/// The tracking refs have to really exist: with config alone,
/// `refs::upstream_ref` finds no reference and every one of these returns
/// at a guard that predates this change - a first cut of this test did
/// exactly that and passed with the fix reverted, proving nothing.
///
/// The two `unpulled` reads are the sharp ones: an unborn HEAD used to
/// mean "exclude nothing", so they returned the upstream's entire history
/// as unpulled rather than nothing at all. `unpushed_commits` is the
/// mild one - `build_snapshot` gates it behind `ahead > 0`, which an
/// unborn branch never has, so its guard is defence in depth rather than
/// a reachable path.
#[test]
fn the_push_and_pull_reads_are_empty_for_an_unborn_branch() {
    let repo = unborn_repo();
    let origin = support::init_repo();
    let url = origin.path().to_str().unwrap();
    run(repo.path(), &["remote", "add", "origin", url]);
    run(repo.path(), &["remote", "add", "other", url]);
    run(repo.path(), &["fetch", "-q", "origin"]);
    run(repo.path(), &["fetch", "-q", "other"]);
    run(repo.path(), &["config", "branch.main.remote", "origin"]);
    run(
        repo.path(),
        &["config", "branch.main.merge", "refs/heads/main"],
    );
    run(repo.path(), &["config", "branch.main.pushRemote", "other"]);
    let handle = Repository::open(repo.path()).expect("open");

    // The precondition the vacuous first cut was missing: the tracking
    // refs exist, so these reads get past their "no upstream" guards and
    // reach the code under test. `run` panics if git fails.
    run(
        repo.path(),
        &["rev-parse", "--verify", "refs/remotes/origin/main"],
    );
    run(
        repo.path(),
        &["rev-parse", "--verify", "refs/remotes/other/main"],
    );
    assert!(handle.unpushed_commits().expect("not an error").is_empty());
    assert!(
        handle
            .unpushed_to_push_remote()
            .expect("not an error")
            .is_empty()
    );
    assert!(handle.unpulled_commits().expect("not an error").is_empty());
    assert!(
        handle
            .unpulled_from_push_remote()
            .expect("not an error")
            .is_empty()
    );
}

/// A `HEAD` that cannot be *read* stays an error - it is not "no commits
/// yet". The fixture is a repository whose objects are gone: `HEAD` names
/// a ref that names a commit that is not there, so peeling fails rather
/// than reporting an unborn branch.
///
/// This is what `try_peel_to_id` buys over the obvious `head_id().ok()`,
/// which would swallow both alike and quietly render a corrupt repository
/// as an empty one.
#[test]
fn an_unreadable_head_is_still_an_error() {
    let repo = support::init_repo();
    for entry in std::fs::read_dir(repo.path().join(".git/objects")).expect("objects dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            std::fs::remove_dir_all(&path).expect("remove loose objects");
        }
    }
    let handle = Repository::open(repo.path()).expect("open");

    handle
        .recent_commits(100)
        .expect_err("a HEAD that cannot be peeled is a failure, not an empty log");
}

/// `status` reports the branch as unborn, which is what the header reads
/// to draw magit's line instead of a `Head:` row for a branch that does
/// not exist. A committed repository must *not* claim it - the field
/// would otherwise be free to be wrong in the direction nothing notices.
#[test]
fn status_reports_whether_the_branch_is_unborn() {
    let unborn = unborn_repo();
    let handle = Repository::open(unborn.path()).expect("open");
    let (branch, ..) = handle.status().expect("status");
    assert!(branch.unborn, "no commits yet");

    let committed = support::init_repo();
    let handle = Repository::open(committed.path()).expect("open");
    let (branch, ..) = handle.status().expect("status");
    assert!(!branch.unborn, "this one has a commit");
}
