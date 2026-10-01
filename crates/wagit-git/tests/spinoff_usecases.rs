//! `b s` new spin-off and `b S` new spin-out, against real git:
//! `magit--branch-spinoff`, which both rows are.
//!
//! Asserted on the *refs*, since the whole command is about which branch
//! ends up where - and on `HEAD`, since that is the only difference
//! between the two rows.

mod support;

use support::{init_repo, run};
use wagit_domain::branch;
use wagit_git::Repository;

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn head_branch(repo: &std::path::Path) -> String {
    git(repo, &["symbolic-ref", "--short", "HEAD"])
}

fn subjects(repo: &std::path::Path, rev: &str) -> Vec<String> {
    git(repo, &["log", "--format=%s", rev])
        .lines()
        .map(str::to_string)
        .collect()
}

/// `main` tracking `origin/main`, with two commits of its own on top of
/// what the remote has - the unpushed work a spin-off moves away.
fn repo_with_unpushed_work() -> (tempfile::TempDir, tempfile::TempDir) {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    for subject in ["unpushed one", "unpushed two"] {
        std::fs::write(repo.path().join("committed.txt"), format!("{subject}\n")).expect("write");
        run(repo.path(), &["commit", "-q", "-am", subject]);
    }
    (repo, remote)
}

/// The whole of `b s`: a new branch holding the unpushed commits, checked
/// out, and the source branch reset back to where it meets its upstream.
#[test]
fn spinoff_moves_the_unpushed_commits_and_checks_the_new_branch_out() {
    let (repo, _remote) = repo_with_unpushed_work();
    let service = Repository::open(repo.path()).expect("open repo");

    let note = branch::spinoff(&service, "feature", true).expect("spinoff");

    assert_eq!(note, None, "nothing to say on a clean worktree");
    assert_eq!(head_branch(repo.path()), "feature", "checked out");
    assert_eq!(
        subjects(repo.path(), "feature"),
        vec![
            "unpushed two".to_string(),
            "unpushed one".into(),
            "initial commit".into()
        ],
        "the new branch keeps the work"
    );
    assert_eq!(
        subjects(repo.path(), "main"),
        vec!["initial commit".to_string()],
        "and the source is back at its merge base with the upstream"
    );
}

/// `b S` is the same command with `checkout` off: the new branch is
/// created, the source is reset, and you stay on it.
#[test]
fn spinout_leaves_you_on_the_source_branch() {
    let (repo, _remote) = repo_with_unpushed_work();
    let service = Repository::open(repo.path()).expect("open repo");

    let note = branch::spinoff(&service, "feature", false).expect("spinout");

    assert_eq!(note, None);
    assert_eq!(head_branch(repo.path()), "main", "still here");
    assert_eq!(
        subjects(repo.path(), "feature"),
        vec![
            "unpushed two".to_string(),
            "unpushed one".into(),
            "initial commit".into()
        ]
    );
    assert_eq!(subjects(repo.path(), "main"), vec!["initial commit"]);
}

/// The behaviour a name-based guess gets wrong: with uncommitted changes,
/// spin-*out* becomes spin-*off*. Resetting the branch you are standing on
/// would take that work with it, so magit checks the new branch out
/// instead - and says so.
#[test]
fn a_dirty_worktree_turns_a_spinout_into_a_spinoff() {
    let (repo, _remote) = repo_with_unpushed_work();
    std::fs::write(repo.path().join("committed.txt"), "uncommitted\n").expect("write");
    let service = Repository::open(repo.path()).expect("open repo");

    let note = branch::spinoff(&service, "feature", false).expect("spinout");

    assert_eq!(note, Some("Staying on HEAD due to uncommitted changes"));
    assert_eq!(
        head_branch(repo.path()),
        "feature",
        "promoted to a spin-off"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "uncommitted\n",
        "and the uncommitted work is still there"
    );
    assert_eq!(subjects(repo.path(), "main"), vec!["initial commit"]);
}

/// The source branch's ref is moved with magit's own reflog reason, which
/// the reflog buffer shows in its action column - `git branch --force`
/// would have written "branch: Reset to ..." instead.
#[test]
fn the_source_branch_records_why_it_moved() {
    let (repo, _remote) = repo_with_unpushed_work();
    let service = Repository::open(repo.path()).expect("open repo");

    branch::spinoff(&service, "feature", true).expect("spinoff");

    assert!(
        git(repo.path(), &["reflog", "show", "--format=%gs", "main"])
            .lines()
            .next()
            .expect("a reflog entry")
            .starts_with("reset: moving to "),
        "{}",
        git(repo.path(), &["reflog", "show", "--format=%gs", "main"])
    );
}

/// "If the current branch has no upstream or no unpushed commits, then the
/// new branch is created anyway and the previously current branch is not
/// touched."
#[test]
fn without_an_upstream_the_source_branch_is_left_alone() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").expect("write");
    run(repo.path(), &["commit", "-q", "-am", "second"]);
    let service = Repository::open(repo.path()).expect("open repo");

    branch::spinoff(&service, "feature", true).expect("spinoff");

    assert_eq!(head_branch(repo.path()), "feature");
    assert_eq!(
        subjects(repo.path(), "main"),
        vec!["second".to_string(), "initial commit".into()],
        "untouched"
    );
}

/// The same when there is an upstream but nothing unpushed: the merge base
/// *is* the branch, so there is nothing to move.
///
/// The reflog assertion pins the outcome rather than the skip: git makes
/// `update-ref` to a ref's current value a no-op and writes no entry for
/// it (checked), so removing the guard is invisible from outside. It is
/// magit's guard and it is kept, but nothing here can tell the difference
/// - which is worth saying rather than implying the test proves more.
#[test]
fn with_nothing_unpushed_the_source_branch_is_left_alone() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let reflog_before = git(repo.path(), &["reflog", "show", "--format=%gs", "main"]);

    branch::spinoff(&service, "feature", true).expect("spinoff");

    assert_eq!(subjects(repo.path(), "main"), vec!["initial commit"]);
    assert_eq!(subjects(repo.path(), "feature"), vec!["initial commit"]);
    assert_eq!(
        git(repo.path(), &["reflog", "show", "--format=%gs", "main"]),
        reflog_before,
        "the ref was not touched at all"
    );
}

/// Magit refuses rather than overwriting, and says "spin off" either way -
/// both rows go through the one function.
#[test]
fn an_existing_branch_is_refused() {
    let (repo, _remote) = repo_with_unpushed_work();
    run(repo.path(), &["branch", "feature"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let refusal = branch::spinoff(&service, "feature", true).expect_err("it exists");

    assert!(
        format!("{refusal}").contains("Cannot spin off feature.  It already exists"),
        "{refusal}"
    );
    assert_eq!(head_branch(repo.path()), "main", "and nothing happened");
}

/// A detached head has no branch to move back, so the new branch is made
/// where HEAD is and that is all.
#[test]
fn a_detached_head_just_gets_the_branch() {
    let (repo, _remote) = repo_with_unpushed_work();
    run(repo.path(), &["checkout", "-q", "--detach"]);
    let service = Repository::open(repo.path()).expect("open repo");

    branch::spinoff(&service, "feature", true).expect("spinoff");

    assert_eq!(head_branch(repo.path()), "feature");
    assert_eq!(
        subjects(repo.path(), "feature"),
        vec![
            "unpushed two".to_string(),
            "unpushed one".into(),
            "initial commit".into()
        ],
        "at HEAD, with nothing reset"
    );
}
