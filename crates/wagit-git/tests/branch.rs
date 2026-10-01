mod support;

use support::{init_repo, run};
use wagit_git::commands::{
    checkout, commit_authors, create_branch_and_checkout, list_branches_by_recency, list_refnames,
    list_remote_branches_by_recency,
};

fn commit_with_date(repo: &std::path::Path, message: &str, date: &str) {
    let status = std::process::Command::new("git")
        .args([
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            message,
            "--date",
            date,
        ])
        .env("GIT_COMMITTER_DATE", date)
        .current_dir(repo)
        .status()
        .expect("run git commit");
    assert!(status.success());
}

fn current_branch(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn checkout_switches_to_an_existing_local_branch() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);

    checkout(repo.path(), "feature").expect("checkout");

    assert_eq!(current_branch(repo.path()), "feature");
}

#[test]
fn checkout_of_an_unknown_branch_fails() {
    let repo = init_repo();

    checkout(repo.path(), "does-not-exist").expect_err("checkout of missing branch should fail");
}

#[test]
fn create_branch_and_checkout_creates_and_switches_to_a_new_branch_at_head() {
    let repo = init_repo();

    create_branch_and_checkout(repo.path(), "new-feature", None).expect("create+checkout");

    assert_eq!(current_branch(repo.path()), "new-feature");
}

#[test]
fn create_branch_and_checkout_accepts_an_explicit_start_point() {
    let repo = init_repo();
    run(repo.path(), &["branch", "base"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    create_branch_and_checkout(repo.path(), "from-base", Some("base"))
        .expect("create+checkout from base");

    assert_eq!(current_branch(repo.path()), "from-base");
    let log = std::process::Command::new("git")
        .args(["log", "--pretty=format:%s"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&log.stdout), "initial commit");
}

#[test]
fn list_branches_by_recency_orders_local_branches_by_committer_date_descending() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-b", "old-branch"]);
    commit_with_date(repo.path(), "old commit", "2020-01-01T00:00:00");
    run(repo.path(), &["checkout", "main"]);
    run(repo.path(), &["checkout", "-b", "new-branch"]);
    commit_with_date(repo.path(), "new commit", "2030-01-01T00:00:00");
    run(repo.path(), &["checkout", "main"]);

    let branches = list_branches_by_recency(repo.path()).expect("list branches");

    let new_pos = branches
        .iter()
        .position(|b| b == "new-branch")
        .expect("new-branch listed");
    let old_pos = branches
        .iter()
        .position(|b| b == "old-branch")
        .expect("old-branch listed");
    assert!(
        new_pos < old_pos,
        "expected new-branch before old-branch, got {branches:?}"
    );
}

#[test]
fn list_branches_by_recency_includes_remote_tracking_branches() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "origin", "main:remote-only"]);
    run(repo.path(), &["fetch", "-q", "origin"]);

    let branches = list_branches_by_recency(repo.path()).expect("list branches");

    assert!(
        branches.contains(&"origin/remote-only".to_string()),
        "expected origin/remote-only in {branches:?}"
    );
}

/// `magit-list-refs` excludes symbolic references, and
/// `refs/remotes/<remote>/HEAD` is one - so magit never offers it as a
/// branch. wagit filtered it by name (`ends_with("/HEAD")`), which never
/// fired: `%(refname:short)` renders that ref as the bare remote name,
/// so the picker offered a candidate called `origin`, and checking it out
/// silently detaches HEAD at whatever the remote's default branch points
/// at. Found while adding the sibling listing below.
#[test]
fn a_remotes_symbolic_head_is_not_a_branch_candidate() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["remote", "set-head", "origin", "main"]);

    let branches = list_branches_by_recency(repo.path()).expect("list branches");

    assert!(
        branches.contains(&"origin/main".to_string()),
        "the branch itself is still listed: {branches:?}"
    );
    assert!(
        !branches.iter().any(|b| b == "origin"),
        "refs/remotes/origin/HEAD shortens to `origin`, and must not be \
         offered as something to check out: {branches:?}"
    );
}

/// `magit-list-remote-branch-names REMOTE t`: the local
/// `refs/remotes/<remote>/*` refs, named *relative* to the remote - which
/// is what `git fetch <remote> <branch>` wants, and what the fetch
/// popup's `o` completes over.
#[test]
fn remote_branch_candidates_are_relative_to_their_remote() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    let second = tempfile::TempDir::new().expect("create temp dir");
    run(second.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(
        repo.path(),
        &["remote", "add", "other", second.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["push", "-q", "origin", "main:side"]);
    run(repo.path(), &["push", "-q", "other", "main:elsewhere"]);
    run(repo.path(), &["remote", "set-head", "origin", "main"]);

    let mut branches =
        list_remote_branches_by_recency(repo.path(), "origin").expect("list remote branches");
    branches.sort();

    assert_eq!(
        branches,
        vec!["main".to_string(), "side".to_string()],
        "relative to `origin`: no `origin/` prefix, no symbolic HEAD, and \
         nothing from the other remote"
    );
}

/// `magit-list-refnames` with no arguments: `refs/heads`, `refs/remotes`
/// and `refs/tags`, short names - and, being `magit-list-refs` underneath,
/// symbolic refs excluded, so a remote's `HEAD` is no more a candidate
/// here than it is a branch.
#[test]
fn refnames_span_branches_remotes_and_tags_but_not_symrefs() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["remote", "set-head", "origin", "main"]);
    run(repo.path(), &["tag", "v1.0"]);

    let mut names = list_refnames(repo.path()).expect("list refnames");
    names.sort();

    assert_eq!(
        names,
        vec![
            "main".to_string(),
            "origin/main".to_string(),
            "v1.0".to_string()
        ],
        "no bare `origin` from refs/remotes/origin/HEAD"
    );
}

/// `magit-transient-read-person`'s candidates - `git shortlog -n -s -e
/// HEAD`, whose lines are leading spaces, a count, a tab, then
/// `Name <email>`. Only what follows the tab is kept.
#[test]
fn commit_authors_are_shortlogs_people_without_its_counts() {
    let repo = init_repo();
    commit_as(repo.path(), "Ada Lovelace", "ada@example.com");
    commit_as(repo.path(), "Ada Lovelace", "ada@example.com");
    commit_as(repo.path(), "Grace Hopper", "grace@example.com");

    let authors = commit_authors(repo.path()).expect("list authors");

    assert_eq!(
        authors.first().map(String::as_str),
        Some("Ada Lovelace <ada@example.com>"),
        "most commits first, as `-n` asks: {authors:?}"
    );
    assert!(
        authors.contains(&"Grace Hopper <grace@example.com>".to_string()),
        "{authors:?}"
    );
}

fn commit_as(repo: &std::path::Path, name: &str, email: &str) {
    let status = std::process::Command::new("git")
        .args(["commit", "-q", "--allow-empty", "-m", "by someone"])
        .env("GIT_AUTHOR_NAME", name)
        .env("GIT_AUTHOR_EMAIL", email)
        .env("GIT_COMMITTER_NAME", name)
        .env("GIT_COMMITTER_EMAIL", email)
        .current_dir(repo)
        .status()
        .expect("run git commit");
    assert!(status.success());
}
