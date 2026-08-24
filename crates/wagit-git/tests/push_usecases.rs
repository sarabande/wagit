// Real-git integration tests for `wagit_domain`'s use cases, driven through
// the real `GitService` implementation. They live here rather than in
// wagit-domain's own tests because they need an actual repository, and
// wagit-domain must not dev-depend on the infrastructure beneath it.
// wagit-domain's own tests cover the same use cases' call sequencing
// against a fake.
//
mod support;

use wagit_git::Repository;

use support::{init_repo, run};
use wagit_domain::push::{Switches, push, push_to, set_upstream};

fn add_bare_remote(repo: &std::path::Path) -> tempfile::TempDir {
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    remote
}

fn remote_log_summaries(remote: &std::path::Path, refname: &str) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["log", "--pretty=format:%s", refname])
        .current_dir(remote)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

#[test]
fn push_sends_head_to_the_configured_push_remote() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    push(&service, Switches::default()).expect("push");

    assert_eq!(
        remote_log_summaries(remote.path(), "main"),
        vec!["initial commit"]
    );
}

#[test]
fn set_upstream_pushes_and_records_the_tracking_branch() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let remote = add_bare_remote(repo.path());

    set_upstream(&service, Switches::default()).expect("set_upstream");

    assert_eq!(
        remote_log_summaries(remote.path(), "main"),
        vec!["initial commit"]
    );
    let output = std::process::Command::new("git")
        .args(["status", "-sb"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&output.stdout).contains("...origin/main"));
}

#[test]
fn push_to_splits_the_typed_text_into_remote_and_refspec() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let remote = add_bare_remote(repo.path());

    push_to(
        &service,
        "origin HEAD:refs/heads/feature",
        Switches::default(),
    )
    .expect("push_to");

    assert_eq!(
        remote_log_summaries(remote.path(), "feature"),
        vec!["initial commit"]
    );
}

/// `t`: every tag, to a named remote. Magit's `magit-push-tags`.
#[test]
fn pushing_all_tags_puts_them_on_the_remote() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["tag", "v1"]);
    run(repo.path(), &["tag", "v2"]);

    wagit_domain::push::push_tags(&service, "origin", wagit_domain::push::Switches::default())
        .expect("push tags");

    let out = std::process::Command::new("git")
        .args(["tag", "--list"])
        .current_dir(remote.path())
        .output()
        .expect("git");
    let tags = String::from_utf8_lossy(&out.stdout);
    assert!(tags.contains("v1") && tags.contains("v2"), "{tags:?}");
}
