mod support;

use support::{init_repo, run};
use wagit_git::commands::{checkout, create_branch_and_checkout, list_branches_by_recency};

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
