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
use wagit_domain::push::{Switches, push, push_other, push_other_default, push_to, set_upstream};
use wagit_domain::service::prelude::*;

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

/// `magit-git-push`'s namespace rule, which its own source comments as
/// deliberate: a target already covered by a fetch refspec is pushed
/// **unqualified**, and a new one is qualified with `refs/heads/` -
/// "using the default namespace is wrong in obscure cases".
#[test]
fn push_other_qualifies_only_a_target_that_is_not_yet_tracked() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["branch", "feature"]);
    run(repo.path(), &["push", "-q", "origin", "feature"]);
    run(repo.path(), &["fetch", "-q", "origin"]);
    let service = Repository::open(repo.path()).expect("open repo");

    push_other(&service, "feature", "origin/feature", Switches::default()).expect("tracked push");
    push_other(&service, "feature", "origin/fresh", Switches::default()).expect("untracked push");

    let ran: Vec<String> = service
        .process_log()
        .into_iter()
        .map(|e| e.command)
        .filter(|c| c.starts_with("git push"))
        .collect();
    assert!(
        ran[0].ends_with("feature:feature"),
        "already tracked, so unqualified: {}",
        ran[0]
    );
    assert!(
        ran[1].ends_with("feature:refs/heads/fresh"),
        "not tracked, so qualified: {}",
        ran[1]
    );
    assert!(
        !remote_log_summaries(remote.path(), "refs/heads/fresh").is_empty(),
        "and the qualified form really landed"
    );
}

/// A target that is not `REMOTE/BRANCH` is magit's `user-error`, raised
/// before it shells out - so it must not be reported as a git failure.
#[test]
fn push_other_refuses_a_target_that_names_no_remote() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    let error = push_other(&service, "main", "nosuchremote/x", Switches::default())
        .expect_err("no such remote");

    assert!(
        format!("{error}").contains("REMOTE/BRANCH"),
        "magit's own wording: {error}"
    );
    assert!(
        !format!("{error}").contains("git command failed"),
        "and not reported as a git run that never happened: {error}"
    );
    assert!(
        service
            .process_log()
            .iter()
            .all(|e| !e.command.starts_with("git push")),
        "nothing was pushed"
    );
}

/// `magit-push-other`'s default target is a `cond`, not one lookup: a local
/// branch offers its own push-branch **before** its upstream, and a commit
/// that is an ancestor of HEAD falls back to the *current* branch's.
#[test]
fn push_other_default_follows_magits_cond() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["remote", "add", "other", "/nonexistent.git"]);
    run(repo.path(), &["branch", "feature"]);
    run(repo.path(), &["push", "-q", "origin", "feature"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=origin/feature", "feature"],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    assert_eq!(
        push_other_default(&service, "feature").as_deref(),
        Some("origin/feature"),
        "no pushRemote configured, so the upstream answers"
    );

    // With a push-remote set it wins, which the upstream alone cannot show.
    run(
        repo.path(),
        &["config", "branch.feature.pushRemote", "other"],
    );
    assert_eq!(
        push_other_default(&service, "feature").as_deref(),
        Some("other/feature"),
        "the push-branch is tried before the upstream"
    );

    // A commit rather than a branch: falls back to the *current* branch's.
    run(repo.path(), &["config", "branch.main.pushRemote", "origin"]);
    let head = rev_parse(repo.path(), "HEAD");
    assert_eq!(
        push_other_default(&service, &head).as_deref(),
        Some("origin/main"),
        "an ancestor of HEAD uses the checked-out branch's target"
    );

    // ...and something that is not an ancestor has no default at all.
    run(repo.path(), &["checkout", "-q", "-b", "sideline"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "off to one side"],
    );
    let unrelated = rev_parse(repo.path(), "HEAD");
    run(repo.path(), &["checkout", "-q", "main"]);
    let service = Repository::open(repo.path()).expect("reopen");
    assert_eq!(
        push_other_default(&service, &unrelated),
        None,
        "not an ancestor of HEAD, so magit's cond falls through"
    );
}

fn rev_parse(repo: &std::path::Path, rev: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", rev])
        .current_dir(repo)
        .output()
        .expect("git rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `magit-split-branch-name` resolves the remote against the configured
/// list, **not** against the first slash - and git accepts a remote name
/// carrying one. Splitting on the slash would send `feature` to a remote
/// called `my` under `refs/heads/remote/feature`.
#[test]
fn push_other_splits_the_target_on_the_configured_remote_not_the_first_slash() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "my/remote",
            remote.path().to_str().unwrap(),
        ],
    );
    run(repo.path(), &["branch", "feature"]);
    let service = Repository::open(repo.path()).expect("open repo");

    push_other(
        &service,
        "feature",
        "my/remote/feature",
        Switches::default(),
    )
    .expect("push to a slash-carrying remote");

    let pushed = service
        .process_log()
        .into_iter()
        .map(|e| e.command)
        .find(|c| c.starts_with("git push"))
        .expect("a push ran");
    assert!(
        pushed.contains("my/remote feature:refs/heads/feature"),
        "the remote is the configured one, not the first path element: {pushed}"
    );
    assert!(
        !remote_log_summaries(remote.path(), "refs/heads/feature").is_empty(),
        "and it landed where intended"
    );
}
