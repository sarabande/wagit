mod support;

use support::{init_repo, run};
use wagit_git::commands::{PushOptions, push};

/// Adds a bare repo as `origin` and returns its path - a real push target,
/// mirroring `init_repo`'s preference for real git state over mocks.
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
fn plain_push_sends_head_to_its_configured_push_remote() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    push(repo.path(), &PushOptions::default()).expect("push");

    assert_eq!(
        remote_log_summaries(remote.path(), "main"),
        vec!["second commit", "initial commit"]
    );
}

#[test]
fn set_upstream_pushes_head_and_records_the_tracking_branch() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());

    push(
        repo.path(),
        &PushOptions {
            remote_args: &["-u", "origin", "HEAD"],
            ..Default::default()
        },
    )
    .expect("push");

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
fn push_to_an_explicit_remote_and_refspec() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());

    push(
        repo.path(),
        &PushOptions {
            remote_args: &["origin", "HEAD:refs/heads/feature"],
            ..Default::default()
        },
    )
    .expect("push");

    assert_eq!(
        remote_log_summaries(remote.path(), "feature"),
        vec!["initial commit"]
    );
}

#[test]
fn no_verify_skips_the_pre_push_hook() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    let hooks_dir = repo.path().join(".git/hooks");
    std::fs::write(hooks_dir.join("pre-push"), "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(
            hooks_dir.join("pre-push"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }

    push(repo.path(), &PushOptions::default())
        .expect_err("blocking pre-push hook should fail the push");
    push(
        repo.path(),
        &PushOptions {
            no_verify: true,
            ..Default::default()
        },
    )
    .expect("no-verify push");
}
