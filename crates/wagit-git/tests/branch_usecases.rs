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
    branch_name_suggestions, delete, do_checkout, has_upstream, merged, rename, set_upstream,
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

/// `k`: unforced, `branch -d` drops a merged branch happily - nothing is
/// lost, its commits are reachable - and refuses an unmerged one. Whether
/// to force past that refusal is the reader's question, not this
/// function's (`magit-branch-delete`'s own `cond-let`, ported in
/// `app::dispatch::branch`).
#[test]
fn deleting_a_merged_branch_succeeds_and_an_unmerged_one_is_refused() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    run(repo.path(), &["branch", "merged"]);
    delete(&service, &["merged".to_string()], false).expect("a merged branch deletes");
    assert!(!branches(repo.path()).contains(&"merged".to_string()));

    run(repo.path(), &["checkout", "-q", "-b", "unmerged"]);
    std::fs::write(repo.path().join("new.txt"), "work\n").expect("write");
    run(repo.path(), &["add", "new.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "unmerged work"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let error = delete(&service, &["unmerged".to_string()], false)
        .expect_err("git refuses to drop unmerged work");
    assert!(
        error.to_string().contains("not fully merged"),
        "and says why: {error}"
    );
    assert!(
        branches(repo.path()).contains(&"unmerged".to_string()),
        "the branch survives"
    );

    // Forced, the same set goes through - which is what the reader's
    // second question decides.
    delete(&service, &["unmerged".to_string()], true).expect("--force deletes it");
    assert!(!branches(repo.path()).contains(&"unmerged".to_string()));
}

/// **A set is one invocation, and the checked-out branch is dropped from
/// it rather than refusing the lot** - `(setq branches (delete
/// (magit-get-current-branch) branches))`, which sits in the body's
/// `(length> branches 1)` arm and only there.
#[test]
fn deleting_a_set_skips_the_checked_out_branch_and_deletes_the_rest() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["branch", "one"]);
    run(repo.path(), &["branch", "two"]);

    delete(
        &service,
        &["one".to_string(), "main".to_string(), "two".to_string()],
        false,
    )
    .expect("the set deletes");

    assert_eq!(branches(repo.path()), vec!["main".to_string()]);
}

/// The same name alone still reaches git, whose refusal is the answer:
/// magit's single-branch arm offers to detach `HEAD` first, and wagit
/// ports neither that nor the checkout it offers instead.
#[test]
fn deleting_the_checked_out_branch_alone_is_left_to_git() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    let error = delete(&service, &["main".to_string()], false).expect_err("git refuses");
    assert!(
        error.to_string().contains("cannot delete branch 'main'"),
        "{error}"
    );
}

/// `magit-branch-merged-p` with no TARGET: merged into the current branch,
/// **and** into its own upstream when it has one.
#[test]
fn a_branch_is_merged_only_when_it_is_an_ancestor_of_both() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(repo.path(), &["branch", "sibling"]);
    assert!(
        merged(&service, "sibling"),
        "at the same commit as the current branch"
    );

    run(repo.path(), &["checkout", "-q", "-b", "ahead"]);
    std::fs::write(
        repo.path().join("new.txt"),
        "work
",
    )
    .expect("write");
    run(repo.path(), &["add", "new.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "ahead of main"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    assert!(!merged(&service, "ahead"), "it carries a commit main lacks");

    // With an upstream that is itself behind, the first half of the `and`
    // fails even though the second holds - the case a target-only check
    // would call merged.
    run(repo.path(), &["branch", "-f", "upstream-ref", "main"]);
    run(repo.path(), &["checkout", "-q", "-b", "tracked"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=upstream-ref", "tracked"],
    );
    std::fs::write(
        repo.path().join("more.txt"),
        "more
",
    )
    .expect("write");
    run(repo.path(), &["add", "more.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "beyond the upstream"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "-m", "m", "tracked"],
    );
    assert!(
        !merged(&service, "tracked"),
        "merged into the target but not into its own upstream"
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

/// `magit-branch--read-name`'s one suggestion: the remote-relative name of
/// the starting point, offered only when that starting point really is a
/// remote-tracking branch.
#[test]
fn a_remote_starting_point_suggests_its_own_name() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(
        repo.path(),
        &["push", "-q", "origin", "main:refs/heads/feature"],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    assert_eq!(
        branch_name_suggestions(&service, "origin/feature"),
        vec!["feature".to_string()]
    );
}

/// A local branch with a slash in it is not a remote-tracking branch, and
/// magit's own `magit-split-branch-name` is what says so: it asks whether
/// the part before the slash is a configured *remote*, rather than
/// pattern-matching the name.
#[test]
fn a_local_branch_with_a_slash_suggests_nothing() {
    let repo = init_repo();
    run(repo.path(), &["branch", "topic/one"]);
    let service = Repository::open(repo.path()).expect("open repo");

    assert!(
        branch_name_suggestions(&service, "topic/one").is_empty(),
        "`topic` is no remote of this repository"
    );
}

/// `(seq-difference choices taken)` - a name that is already a local
/// branch is no suggestion at all, since creating it would fail.
#[test]
fn a_name_already_taken_is_not_suggested() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(
        repo.path(),
        &["push", "-q", "origin", "main:refs/heads/feature"],
    );
    run(repo.path(), &["branch", "feature"]);
    let service = Repository::open(repo.path()).expect("open repo");

    assert!(branch_name_suggestions(&service, "origin/feature").is_empty());
}

/// The predicate is `magit-remote-branch-p`, which asks `git show-ref`
/// whether the ref exists - so a `refs/remotes/` ref whose remote is no
/// longer configured still suggests its own name. The neighbouring
/// `magit-split-branch-name` *does* consult `magit-list-remotes`, and
/// borrowing its logic here (the first cut did) declines a suggestion
/// magit gives.
#[test]
fn a_leftover_remote_ref_still_suggests_its_name() {
    let repo = init_repo();
    run(
        repo.path(),
        &["update-ref", "refs/remotes/ghost/one", "HEAD"],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    assert_eq!(
        branch_name_suggestions(&service, "ghost/one"),
        vec!["one".to_string()],
        "no `ghost` remote is configured, and magit does not ask whether \
         one is"
    );
}
