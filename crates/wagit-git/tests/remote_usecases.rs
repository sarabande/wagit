// Real-git integration tests for `wagit_domain::fetch`/`pull`, driven
// through the real `GitService`. wagit-domain's own tests cover which
// options each row builds; these cover what git does with them - whether a
// fetch actually advances the remote-tracking ref, whether a pull actually
// lands the commit in the worktree, and what `--ff-only` refuses.

mod support;

use support::{init_repo, run};
use wagit_domain::fetch::{
    self, fetch_all, fetch_from_pushremote, fetch_from_upstream, fetch_other,
};
use wagit_domain::pull::{self, pull_from_upstream};
use wagit_git::Repository;

/// A repo with a bare remote it tracks, plus a second clone standing in for
/// "somebody else", so a commit can appear upstream without touching the
/// repo under test.
struct Remote {
    _bare: tempfile::TempDir,
    other: tempfile::TempDir,
}

fn with_remote(repo: &std::path::Path) -> Remote {
    let bare = tempfile::TempDir::new().expect("temp dir");
    run(bare.path(), &["init", "-q", "--bare"]);
    let url = bare.path().to_str().expect("utf-8 path");
    run(repo, &["remote", "add", "origin", url]);
    run(repo, &["push", "-q", "-u", "origin", "main"]);

    let other = tempfile::TempDir::new().expect("temp dir");
    run(other.path(), &["clone", "-q", url, "."]);
    run(other.path(), &["config", "user.email", "other@example.com"]);
    run(other.path(), &["config", "user.name", "Other"]);
    Remote { _bare: bare, other }
}

/// Commits `text` upstream, as somebody else would.
fn commit_upstream(remote: &Remote, name: &str, text: &str) {
    std::fs::write(remote.other.path().join(name), text).expect("write");
    run(remote.other.path(), &["add", name]);
    run(
        remote.other.path(),
        &["commit", "-q", "-m", "upstream work"],
    );
    run(remote.other.path(), &["push", "-q", "origin", "main"]);
}

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn rev(repo: &std::path::Path, refname: &str) -> String {
    git(repo, &["rev-parse", refname])
}

#[test]
fn fetching_from_upstream_advances_the_remote_tracking_ref_but_not_the_worktree() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    let before = rev(repo.path(), "refs/remotes/origin/main");
    commit_upstream(&remote, "theirs.txt", "from upstream\n");

    fetch_from_upstream(&service, fetch::Switches::default()).expect("fetch");

    assert_ne!(
        rev(repo.path(), "refs/remotes/origin/main"),
        before,
        "origin/main moved"
    );
    assert_eq!(
        rev(repo.path(), "HEAD"),
        rev(repo.path(), "refs/heads/main"),
        "HEAD is untouched"
    );
    assert!(
        !repo.path().join("theirs.txt").exists(),
        "fetch does not touch the worktree"
    );
}

/// With no `branch.<name>.pushRemote` or `remote.pushDefault` configured -
/// the common case - the push-remote row falls back to a bare `git fetch`,
/// which is what git does too. It must not error.
#[test]
fn fetching_from_the_pushremote_falls_back_to_the_plain_fetch_when_none_is_configured() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    commit_upstream(&remote, "theirs.txt", "from upstream\n");
    fetch_from_pushremote(&service, fetch::Switches::default()).expect("fetch from pushRemote");

    assert_eq!(
        rev(repo.path(), "refs/remotes/origin/main"),
        rev(remote.other.path(), "HEAD")
    );
}

#[test]
fn fetching_a_named_remote_and_all_remotes_both_reach_the_same_place() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    commit_upstream(&remote, "theirs.txt", "from upstream\n");
    fetch_other(&service, "origin", fetch::Switches::default()).expect("fetch origin");
    let after_named = rev(repo.path(), "refs/remotes/origin/main");
    assert_eq!(after_named, rev(remote.other.path(), "HEAD"));

    commit_upstream(&remote, "theirs2.txt", "more\n");
    fetch_all(&service, fetch::Switches::default()).expect("fetch --all");
    assert_ne!(
        rev(repo.path(), "refs/remotes/origin/main"),
        after_named,
        "--all fetched too"
    );
}

/// `--prune` is the switch with an observable effect that doesn't need a
/// second commit: a remote branch deleted upstream disappears locally.
#[test]
fn pruning_drops_remote_tracking_refs_whose_branch_is_gone() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    run(
        remote.other.path(),
        &["push", "-q", "origin", "HEAD:refs/heads/doomed"],
    );
    fetch_from_upstream(&service, fetch::Switches::default()).expect("fetch");
    assert!(!rev(repo.path(), "refs/remotes/origin/doomed").is_empty());

    run(
        remote.other.path(),
        &["push", "-q", "origin", "--delete", "doomed"],
    );

    fetch_from_upstream(
        &service,
        fetch::Switches {
            prune: true,
            ..Default::default()
        },
    )
    .expect("fetch --prune");
    assert!(
        git(
            repo.path(),
            &["rev-parse", "--verify", "-q", "refs/remotes/origin/doomed"]
        )
        .is_empty(),
        "the deleted branch's tracking ref is gone"
    );
}

#[test]
fn pulling_from_upstream_lands_the_commit_in_the_worktree() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    commit_upstream(&remote, "theirs.txt", "from upstream\n");

    pull_from_upstream(&service, pull::Switches::default()).expect("pull");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("theirs.txt")).expect("the pulled file exists"),
        "from upstream\n"
    );
    assert_eq!(
        rev(repo.path(), "HEAD"),
        rev(repo.path(), "refs/remotes/origin/main"),
        "HEAD caught up"
    );
}

/// The switch that earns its place: `--ff-only` refuses a pull that would
/// have to merge, and wagit surfaces that as an error rather than crashing.
#[test]
fn a_fast_forward_only_pull_refuses_to_merge_divergent_history() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    commit_upstream(&remote, "theirs.txt", "from upstream\n");
    // ...and a local commit, so the two have genuinely diverged.
    std::fs::write(repo.path().join("mine.txt"), "local work\n").expect("write");
    run(repo.path(), &["add", "mine.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "local work"]);

    let head_before = rev(repo.path(), "HEAD");
    let result = pull_from_upstream(
        &service,
        pull::Switches {
            ff_only: true,
            ..Default::default()
        },
    );

    assert!(result.is_err(), "--ff-only refused the merge");
    assert_eq!(
        rev(repo.path(), "HEAD"),
        head_before,
        "and left HEAD exactly where it was"
    );
}

/// The same divergence, rebased instead - the pull popup's `-r`. The local
/// commit ends up on top of the upstream one rather than beside it.
#[test]
fn a_rebasing_pull_replays_local_work_on_top_of_upstream() {
    let repo = init_repo();
    let remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    commit_upstream(&remote, "theirs.txt", "from upstream\n");
    std::fs::write(repo.path().join("mine.txt"), "local work\n").expect("write");
    run(repo.path(), &["add", "mine.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "local work"]);

    pull_from_upstream(
        &service,
        pull::Switches {
            rebase: true,
            ..Default::default()
        },
    )
    .expect("pull --rebase");

    // Linear history: no merge commit, and both files present.
    assert!(repo.path().join("theirs.txt").exists() && repo.path().join("mine.txt").exists());
    let parents = git(repo.path(), &["rev-list", "--parents", "-n", "1", "HEAD"]);
    assert_eq!(
        parents.split_whitespace().count(),
        2,
        "one parent, so no merge commit: {parents}"
    );
}

#[test]
fn the_remote_list_is_what_the_fetch_popups_picker_offers() {
    use wagit_domain::service::prelude::*;

    let repo = init_repo();
    let _remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    assert_eq!(
        service.list_remotes().expect("list remotes"),
        vec!["origin".to_string()]
    );
}

/// `T`: magit's `magit-push-tag` sends one tag, and only that one - the
/// difference from `t`/`--tags`, which sends every tag there is.
#[test]
fn pushing_one_tag_sends_that_tag_and_no_other() {
    let repo = init_repo();
    let _remote = with_remote(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["tag", "v2.0"]);

    wagit_domain::push::push_tag(&service, "v1.0", "origin", Default::default())
        .expect("push the tag");

    let listed = git(repo.path(), &["ls-remote", "--tags", "origin"]);
    assert!(
        listed.contains("refs/tags/v1.0"),
        "the chosen tag is upstream: {listed}"
    );
    assert!(
        !listed.contains("refs/tags/v2.0"),
        "and only that one: {listed}"
    );
}
