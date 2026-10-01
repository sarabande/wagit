//! `z r`, `magit-wip-commit`: commit every tracked file to the
//! work-in-progress refs.
//!
//! What the use case *decides* - which parent, which arm, whether
//! anything is committed - is pinned against a fake in
//! `wagit-domain/tests/wip_snapshots.rs`. What is here is the half only a
//! real repository can answer: that the two refs really carry the index
//! and the worktree separately, and that building them leaves the index
//! exactly as it was.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

const INDEX_REF: &str = "refs/wip/index/refs/heads/main";
const WTREE_REF: &str = "refs/wip/wtree/refs/heads/main";

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A file's content as a revision holds it, or `""` when that revision
/// does not have it.
fn content_at(cwd: &std::path::Path, rev: &str, path: &str) -> String {
    git(cwd, &["show", &format!("{rev}:{path}")])
}

fn snapshot(repo: &std::path::Path) -> App {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    app.open_stash_transient();
    driver.press(&mut app, key('r'));
    app
}

/// A repository where the index and the worktree genuinely disagree: one
/// change staged, a second on top of it that is not.
fn diverged() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "staged\n").expect("write");
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(repo.path().join("committed.txt"), "staged then more\n").expect("write");
    repo
}

/// **The two refs are not two names for one snapshot.** `refs/wip/index/`
/// carries `write-tree` over the real index; `refs/wip/wtree/` carries the
/// worktree, read through a temporary index. A repository where the two
/// disagree is the only place that difference shows.
#[test]
fn the_index_ref_holds_what_is_staged_and_the_worktree_ref_what_is_not() {
    let repo = diverged();

    snapshot(repo.path());

    assert_eq!(
        content_at(repo.path(), INDEX_REF, "committed.txt"),
        "staged",
        "the index side stops at what was staged"
    );
    assert_eq!(
        content_at(repo.path(), WTREE_REF, "committed.txt"),
        "staged then more",
        "the worktree side carries the unstaged change too"
    );
}

/// `magit-wip-update-wipref`'s first arm: the wip ref is started *at the
/// branch tip*, with an empty commit carrying the tip's own tree, and the
/// snapshot goes on top. So the ref reads as a history rather than as one
/// orphaned commit.
#[test]
fn a_wip_ref_starts_at_the_branch_tip_and_says_so() {
    let repo = diverged();

    snapshot(repo.path());

    assert_eq!(
        git(repo.path(), &["log", "--format=%s", INDEX_REF])
            .lines()
            .collect::<Vec<_>>(),
        vec![
            "wip-save tracked files",
            "start autosaving index",
            "initial commit"
        ]
    );
    assert_eq!(
        git(repo.path(), &["log", "--format=%s", "-2", WTREE_REF])
            .lines()
            .collect::<Vec<_>>(),
        vec!["wip-save tracked files", "start autosaving worktree"]
    );
}

/// **The snapshot must not disturb what is staged**, which is the whole
/// reason the worktree side goes through a temporary index rather than
/// `git add -u` against the real one.
#[test]
fn snapshotting_leaves_the_index_exactly_as_it_was() {
    let repo = diverged();
    let before = git(repo.path(), &["status", "--porcelain"]);

    snapshot(repo.path());

    assert_eq!(git(repo.path(), &["status", "--porcelain"]), before);
    assert_eq!(before, "MM committed.txt", "staged *and* dirtied again");
}

/// `(when (magit-git-failure "diff-tree" --quiet ...))` - a second press
/// with nothing touched in between records nothing, so a wip ref does not
/// fill with identical commits.
#[test]
fn a_second_snapshot_with_nothing_changed_moves_neither_ref() {
    let repo = diverged();
    snapshot(repo.path());
    let index = git(repo.path(), &["rev-parse", INDEX_REF]);
    let wtree = git(repo.path(), &["rev-parse", WTREE_REF]);

    snapshot(repo.path());

    assert_eq!(git(repo.path(), &["rev-parse", INDEX_REF]), index);
    assert_eq!(git(repo.path(), &["rev-parse", WTREE_REF]), wtree);
}

/// ...and a second press *after* a change records only the side that
/// changed - the worktree here, the index having been left alone.
#[test]
fn a_later_change_is_recorded_on_the_side_it_happened() {
    let repo = diverged();
    snapshot(repo.path());
    let index = git(repo.path(), &["rev-parse", INDEX_REF]);
    std::fs::write(repo.path().join("committed.txt"), "changed again\n").expect("write");

    snapshot(repo.path());

    assert_eq!(
        git(repo.path(), &["rev-parse", INDEX_REF]),
        index,
        "nothing was staged, so the index side has nothing to add"
    );
    assert_eq!(
        content_at(repo.path(), WTREE_REF, "committed.txt"),
        "changed again"
    );
    assert_eq!(
        git(repo.path(), &["log", "--format=%s", WTREE_REF])
            .lines()
            .count(),
        4,
        "one more commit on the worktree side, not a fresh start"
    );
}

/// The reflog is a wip ref's history - the ref itself only ever names the
/// latest snapshot - which is why `update-ref` passes `--create-reflog`.
#[test]
fn each_snapshot_is_written_to_the_wip_refs_reflog() {
    let repo = diverged();

    snapshot(repo.path());

    assert_eq!(
        git(repo.path(), &["reflog", "show", "--format=%gs", INDEX_REF])
            .lines()
            .collect::<Vec<_>>(),
        vec!["wip-save tracked files", "start autosaving index"]
    );
}
