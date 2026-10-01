// `magit-update-default-branch` against a real repository. The write half
// renames a local branch and repoints other branches' upstreams, so what
// matters is the ref state afterwards, which only real git can produce.

mod support;

use support::{init_repo, run};
use wagit_domain::default_branch;
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repo with a remote whose default branch is `master`, plus two local
/// branches tracking it - the state the command exists to migrate.
fn with_remote(repo: &std::path::Path) -> tempfile::TempDir {
    let remote = tempfile::TempDir::new().expect("temp");
    run(remote.path(), &["init", "-q", "--bare", "-b", "master"]);
    let url = remote.path().to_str().unwrap();
    run(repo, &["branch", "-m", "master"]);
    run(repo, &["remote", "add", "origin", url]);
    run(repo, &["push", "-q", "-u", "origin", "master"]);
    remote
}

/// What `refresh` would have left behind: the remote has renamed its
/// default branch to `main`, and the local repository has fetched it, so
/// `origin/main` exists. `set` repoints upstreams *to* that ref, so
/// without this step it fails on a ref that is not there - which is
/// exactly why magit runs its fetch before ever calling `set`.
fn remote_renames_to_main(repo: &std::path::Path) {
    run(repo, &["push", "-q", "origin", "master:main"]);
    run(repo, &["fetch", "-q", "--prune"]);
}

fn upstream_of(repo: &std::path::Path, branch: &str) -> String {
    git(
        repo,
        &[
            "for-each-ref",
            "--format=%(upstream:short)",
            &format!("refs/heads/{branch}"),
        ],
    )
}

/// The rename half: a local branch named after the old default is renamed
/// to the new one, and branches tracking it follow.
#[test]
fn set_renames_the_local_branch_and_repoints_its_trackers() {
    let repo = init_repo();
    let _remote = with_remote(repo.path());
    remote_renames_to_main(repo.path());
    // A second branch tracking origin/master, which must follow.
    run(repo.path(), &["branch", "feature"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=origin/master", "feature"],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    default_branch::set(&service, "origin", "main", "master").expect("set");

    assert_eq!(
        git(repo.path(), &["branch", "--format=%(refname:short)"]),
        "feature\nmain",
        "the local `master` became `main`"
    );
    assert_eq!(
        upstream_of(repo.path(), "feature"),
        "origin/main",
        "and a tracker of origin/master now tracks origin/main"
    );
}

/// **The guard that keeps this from clobbering work**: magit renames only
/// when `oldname` exists *and* `newname` does not.
#[test]
fn set_does_not_rename_over_an_existing_branch() {
    let repo = init_repo();
    let _remote = with_remote(repo.path());
    remote_renames_to_main(repo.path());
    run(repo.path(), &["branch", "main"]);
    let service = Repository::open(repo.path()).expect("open repo");

    default_branch::set(&service, "origin", "main", "master").expect("set");

    assert_eq!(
        git(repo.path(), &["branch", "--format=%(refname:short)"]),
        "main\nmaster",
        "both survive - neither was renamed away"
    );
}

/// A branch tracking `<remote>/<oldname>` follows the *remote* ref, and
/// does so unconditionally - magit's second `cond` arm always writes
/// `<remote>/<newname>`, never the bare local name, even when a local
/// branch by that name exists. That is the arm this pins; the first arm
/// (a bare local upstream) is `a_local_upstream_is_repointed_as_well`.
#[test]
fn a_remote_tracking_upstream_follows_the_remote_ref() {
    let repo = init_repo();
    let _remote = with_remote(repo.path());
    remote_renames_to_main(repo.path());
    run(repo.path(), &["branch", "main"]);
    run(repo.path(), &["branch", "feature"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=origin/master", "feature"],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    default_branch::set(&service, "origin", "main", "master").expect("set");

    assert_eq!(
        upstream_of(repo.path(), "feature"),
        "origin/main",
        "a tracker of the remote ref follows the remote ref"
    );
}

/// A branch whose upstream is a *local* branch named `oldname` is
/// repointed too - magit's first `cond` arm, distinct from the
/// `<remote>/<oldname>` one below it.
#[test]
fn a_local_upstream_is_repointed_as_well() {
    let repo = init_repo();
    let _remote = with_remote(repo.path());
    remote_renames_to_main(repo.path());
    run(repo.path(), &["branch", "feature"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=master", "feature"],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    default_branch::set(&service, "origin", "main", "master").expect("set");

    assert_eq!(
        upstream_of(repo.path(), "feature"),
        "main",
        "it tracked the local branch, so it tracks the renamed local branch"
    );
}

/// `magit-primary-remote` prefers `magit.primaryRemote`, then `upstream`,
/// then `origin` - and the `upstream`-before-`origin` order is the
/// opposite of `current_remote`'s.
#[test]
fn the_primary_remote_follows_magits_own_order() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    assert_eq!(
        default_branch::primary_remote(&service),
        None,
        "no remotes at all"
    );

    run(
        repo.path(),
        &["remote", "add", "origin", "/nonexistent/a.git"],
    );
    assert_eq!(
        default_branch::primary_remote(&service).as_deref(),
        Some("origin")
    );

    run(
        repo.path(),
        &["remote", "add", "upstream", "/nonexistent/b.git"],
    );
    assert_eq!(
        default_branch::primary_remote(&service).as_deref(),
        Some("upstream"),
        "upstream wins over origin, unlike current_remote's preference"
    );

    run(repo.path(), &["config", "magit.primaryRemote", "origin"]);
    assert_eq!(
        default_branch::primary_remote(&service).as_deref(),
        Some("origin"),
        "and a configured primaryRemote wins over both"
    );

    run(repo.path(), &["config", "magit.primaryRemote", "nope"]);
    assert_eq!(
        default_branch::primary_remote(&service).as_deref(),
        Some("upstream"),
        "a configured name that names no remote is skipped, not honoured"
    );
}

/// `refresh` asks the remote and rewrites `refs/remotes/<remote>/HEAD`.
#[test]
fn refresh_learns_the_remotes_default_branch() {
    let repo = init_repo();
    let _remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    assert_eq!(
        default_branch::current(&service, "origin"),
        None,
        "no symbolic ref until set-head runs"
    );

    let name = default_branch::refresh(&service, "origin").expect("refresh");

    assert_eq!(name, "master", "the remote's own HEAD");
    assert_eq!(
        default_branch::current(&service, "origin").as_deref(),
        Some("master"),
        "and it is recorded locally"
    );
}

/// The scenario the whole command exists for, and the only one that shows
/// `git remote set-head --auto` doing any work.
///
/// Git 2.55 creates `refs/remotes/<remote>/HEAD` during a plain fetch
/// (`remote.<name>.followRemoteHEAD` defaults to `create`), so a fixture
/// that starts with no such ref cannot tell the fetch from the set-head -
/// a mutation deleting the set-head call passed every other test here.
/// `create` only ever *creates*: once the ref exists, fetching leaves it
/// pointing at the old branch however the remote's HEAD moves. Updating it
/// is exactly what `set-head --auto` is for.
#[test]
fn refresh_notices_the_remote_moving_its_head() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    // First refresh records `master`, the remote's HEAD today.
    assert_eq!(
        default_branch::refresh(&service, "origin").expect("refresh"),
        "master"
    );

    // The remote renames its default branch.
    run(repo.path(), &["push", "-q", "origin", "master:main"]);
    run(remote.path(), &["symbolic-ref", "HEAD", "refs/heads/main"]);

    assert_eq!(
        default_branch::refresh(&service, "origin").expect("refresh"),
        "main",
        "set-head --auto is what re-points an existing origin/HEAD"
    );
}

/// `refresh`'s two commands, in order and with their flags - magit's
/// `(magit-git "fetch" "--prune")` followed by `(magit-git "remote"
/// "set-head" "--auto" remote)`.
///
/// The argv is the assertion because the flags are not otherwise
/// observable here: a one-remote fixture with nothing stale behaves the
/// same pruning or not, and the same whether the fetch names a remote or
/// none. Both mutations survived every other test in this file.
#[test]
fn refresh_issues_magits_own_two_commands() {
    let repo = init_repo();
    let _remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    default_branch::refresh(&service, "origin").expect("refresh");

    let commands: Vec<String> = service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .collect();
    let fetch = commands
        .iter()
        .position(|c| c == "git fetch --prune")
        .unwrap_or_else(|| panic!("a bare pruning fetch, not `--all`: {commands:?}"));
    let set_head = commands
        .iter()
        .position(|c| c == "git remote set-head --auto origin")
        .unwrap_or_else(|| panic!("no set-head: {commands:?}"));
    assert!(fetch < set_head, "fetch first: {commands:?}");
}
