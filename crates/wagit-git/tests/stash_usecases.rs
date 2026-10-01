// Real-git integration tests for `wagit_domain::stash`'s creation use cases,
// driven through the real `GitService` implementation. wagit-domain's own
// tests cover which options each builds; these cover what git does with
// them - which is the half that matters for `--keep-index` and snapshots.

mod support;

use support::{init_repo, run};

fn rev_parse(repo: &std::path::Path, rev: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", rev])
        .current_dir(repo)
        .output()
        .expect("git rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}
use wagit_domain::service::prelude::*;
use wagit_domain::stash::{Switches, push, push_keeping_index, snapshot};
use wagit_git::Repository;

fn write(repo: &std::path::Path, name: &str, contents: &str) {
    std::fs::write(repo.join(name), contents).expect("write file");
}

fn read(repo: &std::path::Path, name: &str) -> String {
    std::fs::read_to_string(repo.join(name)).unwrap_or_default()
}

fn staged_paths(repo: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(repo)
        .output()
        .expect("git diff --cached");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn stashing_reverts_the_working_tree_and_records_a_stash() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "committed.txt", "line1\nCHANGED\nline3\n");

    push(&service, Switches::default(), "my stash").expect("stash");

    assert_eq!(
        read(repo.path(), "committed.txt"),
        "line1\nline2\nline3\n",
        "the change is gone from the worktree"
    );
    let stashes = service.list_stashes().expect("list");
    assert_eq!(stashes.len(), 1);
    assert!(
        stashes[0].message.contains("my stash"),
        "the typed message names the stash: {:?}",
        stashes[0].message
    );
}

#[test]
fn an_empty_message_lets_git_name_the_stash_itself() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "committed.txt", "line1\nCHANGED\nline3\n");

    push(&service, Switches::default(), "").expect("stash");

    let stashes = service.list_stashes().expect("list");
    assert_eq!(stashes.len(), 1);
    assert!(
        stashes[0].message.contains("WIP on"),
        "git's own default message: {:?}",
        stashes[0].message
    );
}

#[test]
fn untracked_files_are_left_alone_unless_the_switch_is_set() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "committed.txt", "line1\nCHANGED\nline3\n");
    write(repo.path(), "untracked.txt", "new\n");

    push(&service, Switches::default(), "no untracked").expect("stash");
    assert_eq!(
        read(repo.path(), "untracked.txt"),
        "new\n",
        "an untracked file survives a plain stash"
    );
}

#[test]
fn the_untracked_switch_stashes_untracked_files_too() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "untracked.txt", "new\n");

    push(
        &service,
        Switches {
            include_untracked: true,
            all: false,
        },
        "with untracked",
    )
    .expect("stash");
    assert_eq!(
        read(repo.path(), "untracked.txt"),
        "",
        "-u sweeps the untracked file into the stash"
    );
}

/// The point of `x`: you can still commit what was staged, because the
/// index survives the stash even though the stash contains it.
#[test]
fn keeping_the_index_leaves_staged_content_staged() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "committed.txt", "line1\nSTAGED\nline3\n");
    run(repo.path(), &["add", "committed.txt"]);

    push_keeping_index(&service, Switches::default(), "keep").expect("stash");

    assert_eq!(
        staged_paths(repo.path()),
        vec!["committed.txt"],
        "the index still holds the staged change"
    );
    assert_eq!(read(repo.path(), "committed.txt"), "line1\nSTAGED\nline3\n");
    assert_eq!(service.list_stashes().expect("list").len(), 1);
}

/// Magit's Snapshot column: record the state without disturbing it.
#[test]
fn a_snapshot_records_a_stash_but_leaves_the_working_tree_as_it_was() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "committed.txt", "line1\nCHANGED\nline3\n");

    snapshot(&service, Switches::default(), "snap").expect("snapshot");

    assert_eq!(
        read(repo.path(), "committed.txt"),
        "line1\nCHANGED\nline3\n",
        "the worktree is untouched"
    );
    assert_eq!(
        service.list_stashes().expect("list").len(),
        1,
        "but the state was recorded"
    );
}

/// `b`: `git stash branch` starts the branch at the commit the stash was
/// made on, applies it, and drops the stash if it applied cleanly.
///
/// **HEAD moves on between the stash and the branch**, which is the whole
/// point: without that, "at the commit the stash was made on" and "at
/// HEAD" are the same commit and this test cannot tell them apart. It read
/// that way until issue #37 needed the distinction for `b c`.
#[test]
fn stash_branch_creates_the_branch_at_the_stash_point_and_restores_the_work() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "committed.txt", "line1\nSTASHED\nline3\n");
    push(&service, Switches::default(), "wip").expect("stash");
    let stashed_from = rev_parse(repo.path(), "HEAD");
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "later"],
    );
    assert_ne!(
        rev_parse(repo.path(), "HEAD"),
        stashed_from,
        "the fixture has to have moved on for the next assertion to mean anything"
    );

    wagit_domain::stash::branch(&service, 0, "from-stash").expect("branch from the stash");

    assert_eq!(current_branch(repo.path()), "from-stash");
    assert_eq!(
        rev_parse(repo.path(), "HEAD"),
        stashed_from,
        "the branch starts where the stash was made, not at HEAD"
    );
    assert_eq!(
        read(repo.path(), "committed.txt"),
        "line1\nSTASHED\nline3\n",
        "the work is back"
    );
    assert!(
        service.list_stashes().expect("list").is_empty(),
        "and the stash is gone, having applied cleanly"
    );
}

/// `B`: the same work, but the branch starts *here* - magit spells it out
/// as `checkout -b` then apply, because `git stash branch` offers no choice
/// of start point.
#[test]
fn stash_branch_here_starts_from_head_instead() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    write(repo.path(), "committed.txt", "line1\nSTASHED\nline3\n");
    push(&service, Switches::default(), "wip").expect("stash");
    // Move HEAD on, so "where the stash was made" and "here" differ.
    write(repo.path(), "other.txt", "later\n");
    run(repo.path(), &["add", "other.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "later work"]);

    wagit_domain::stash::branch_here(&service, 0, "here").expect("branch here");

    assert_eq!(current_branch(repo.path()), "here");
    assert!(
        repo.path().join("other.txt").exists(),
        "started from HEAD, so the later commit is present"
    );
    assert_eq!(
        read(repo.path(), "committed.txt"),
        "line1\nSTASHED\nline3\n",
        "with the stash applied on top"
    );
}

fn current_branch(repo: &std::path::Path) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}
