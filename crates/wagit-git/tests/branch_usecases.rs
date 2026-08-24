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
use wagit_domain::branch::{
    delete, do_checkout, do_create_and_checkout, has_upstream, rename, set_upstream,
};

fn current_branch(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn do_checkout_switches_to_the_named_branch() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["branch", "feature"]);

    do_checkout(&service, "feature").expect("checkout");

    assert_eq!(current_branch(repo.path()), "feature");
}

#[test]
fn do_create_and_checkout_creates_and_switches_to_a_new_branch() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    do_create_and_checkout(&service, "new-feature").expect("create+checkout");

    assert_eq!(current_branch(repo.path()), "new-feature");
}

/// `k`: git itself is the guard. `branch -d` drops a merged branch happily -
/// nothing is lost, its commits are reachable - and refuses an unmerged one,
/// which is exactly the deletion worth stopping.
#[test]
fn deleting_a_merged_branch_succeeds_and_an_unmerged_one_is_refused() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    run(repo.path(), &["branch", "merged"]);
    delete(&service, "merged").expect("a merged branch deletes");
    assert!(!branches(repo.path()).contains(&"merged".to_string()));

    run(repo.path(), &["checkout", "-q", "-b", "unmerged"]);
    std::fs::write(repo.path().join("new.txt"), "work\n").expect("write");
    run(repo.path(), &["add", "new.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "unmerged work"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let error = delete(&service, "unmerged").expect_err("git refuses to drop unmerged work");
    assert!(
        error.to_string().contains("not fully merged"),
        "and says why: {error}"
    );
    assert!(
        branches(repo.path()).contains(&"unmerged".to_string()),
        "the branch survives"
    );
}

#[test]
fn renaming_moves_the_branch_and_keeps_head_on_it() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    rename(&service, "main", "trunk").expect("rename");

    let names = branches(repo.path());
    assert!(
        names.contains(&"trunk".to_string()) && !names.contains(&"main".to_string()),
        "{names:?}"
    );
    let head = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("git");
    assert_eq!(
        String::from_utf8_lossy(&head.stdout).trim(),
        "trunk",
        "still checked out"
    );
}

fn branches(repo: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// `magit-branch-reset` on a branch you are not standing on: the ref moves
/// and nothing else does. The worktree is deliberately dirty here, since
/// leaving it untouched is the whole difference from the hard-reset case.
#[test]
fn resetting_another_branch_moves_only_its_ref() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["branch", "feature"]);
    std::fs::write(repo.path().join("second.txt"), "more\n").expect("write");
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    std::fs::write(repo.path().join("dirty.txt"), "uncommitted\n").expect("write");

    wagit_domain::branch::reset(&service, "feature", "main", "main")
        .expect("reset the other branch");

    assert_eq!(
        rev_parse(repo.path(), "feature"),
        rev_parse(repo.path(), "main")
    );
    assert!(
        repo.path().join("dirty.txt").exists(),
        "the worktree is left alone"
    );
}

/// The branch you are standing on can't move by rewriting the ref alone -
/// the worktree would still hold the old commit - so this one resets hard.
#[test]
fn resetting_the_checked_out_branch_rewinds_the_worktree_too() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let first = rev_parse(repo.path(), "HEAD");
    std::fs::write(repo.path().join("second.txt"), "more\n").expect("write");
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);

    wagit_domain::branch::reset(&service, "main", &first, "main")
        .expect("reset the current branch");

    assert_eq!(rev_parse(repo.path(), "main"), first);
    assert!(
        !repo.path().join("second.txt").exists(),
        "a hard reset takes the worktree back with it"
    );
}

#[test]
fn tag_candidates_lists_tags_newest_first() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["tag", "v1.0"]);
    std::fs::write(repo.path().join("second.txt"), "more\n").expect("write");
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    run(repo.path(), &["tag", "v2.0"]);

    assert_eq!(
        wagit_domain::push::tag_candidates(&service),
        vec!["v2.0".to_string(), "v1.0".to_string()]
    );
}

/// `u`'s "set" half - `git branch --set-upstream-to`, which resolves
/// whether the target is a local or remote-tracking branch itself and
/// writes `branch.<name>.remote`/`.merge` accordingly. `has_upstream`
/// mirrors `magit--git-branch:upstream`'s own check (both variables set),
/// so it flips true the moment the write lands.
#[test]
fn setting_upstream_to_a_remote_tracking_branch_configures_both_variables() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let remote = tempfile::TempDir::new().unwrap();
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["fetch", "-q"]);
    assert!(!has_upstream(&service, "main"), "unset to start");

    set_upstream(&service, "main", Some("origin/main")).expect("set upstream");

    assert!(has_upstream(&service, "main"));
    assert_eq!(config(repo.path(), "branch.main.remote"), "origin");
    assert_eq!(config(repo.path(), "branch.main.merge"), "refs/heads/main");
}

/// `u`'s "unset" half - `git branch --unset-upstream`, leaving both
/// variables unset again.
#[test]
fn unsetting_upstream_clears_both_variables() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["branch", "feature"]);
    set_upstream(&service, "main", Some("feature")).expect("set upstream");
    assert!(has_upstream(&service, "main"), "set to start");

    set_upstream(&service, "main", None).expect("unset upstream");

    assert!(!has_upstream(&service, "main"));
    assert_eq!(config(repo.path(), "branch.main.remote"), "");
    assert_eq!(config(repo.path(), "branch.main.merge"), "");
}

/// `has_upstream` requires *both* `branch.<name>.remote` and `.merge` -
/// `magit--git-branch:upstream`'s own `transient-init-value` reads both via
/// `and-let*`, so a partial config (one set, the other not - reachable by
/// hand, or by a `git config` typo) does not count.
#[test]
fn has_upstream_is_false_when_only_one_of_the_two_variables_is_set() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["config", "branch.main.remote", "origin"]);

    assert!(
        !has_upstream(&service, "main"),
        "remote alone, no merge, is not a configured upstream"
    );
}

/// `--set-upstream-to` onto a *local* branch writes `.` as the remote -
/// `magit-set-upstream-branch` passes the name through unchanged and lets
/// git itself decide, which this pins so a future change can't quietly
/// start special-casing local targets.
#[test]
fn setting_upstream_to_a_local_branch_uses_the_dot_remote_convention() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["branch", "feature"]);

    set_upstream(&service, "main", Some("feature")).expect("set upstream");

    assert_eq!(config(repo.path(), "branch.main.remote"), ".");
    assert_eq!(
        config(repo.path(), "branch.main.merge"),
        "refs/heads/feature"
    );
}

fn config(repo: &std::path::Path, key: &str) -> String {
    std::process::Command::new("git")
        .args(["config", "--get", key])
        .current_dir(repo)
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .unwrap_or_default()
}

fn rev_parse(repo: &std::path::Path, rev: &str) -> String {
    let output = std::process::Command::new("git")
        .args(["rev-parse", rev])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}
