// Real-git integration tests for `wagit_domain::merge`. wagit-domain's own
// tests cover which options each row builds; these cover what git does with
// them - whether a merge conflicts, what `merge_in_progress` sees while it
// is unresolved, and what abort puts back.

mod support;

use support::{init_repo, run};
use wagit_domain::merge::{self, abort, commit_merge, merge, merge_nocommit, merge_squash};
use wagit_domain::service::prelude::*;
use wagit_domain::types::ConflictReason;
use wagit_git::Repository;

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write(repo: &std::path::Path, name: &str, text: &str) {
    std::fs::write(repo.join(name), text).expect("write");
}

/// A branch `other` that changes `committed.txt`'s middle line, with `main`
/// left untouched - so it merges cleanly by fast-forward.
fn branch_with_their_change(repo: &std::path::Path) {
    run(repo, &["checkout", "-q", "-b", "other"]);
    write(repo, "committed.txt", "line1\nTHEIRS\nline3\n");
    run(repo, &["commit", "-q", "-am", "theirs"]);
    run(repo, &["checkout", "-q", "main"]);
}

/// The same, plus a conflicting change on `main`.
fn diverged(repo: &std::path::Path) {
    branch_with_their_change(repo);
    write(repo, "committed.txt", "line1\nOURS\nline3\n");
    run(repo, &["commit", "-q", "-am", "ours"]);
}

fn head_parents(repo: &std::path::Path) -> usize {
    git(repo, &["rev-list", "--parents", "-n", "1", "HEAD"])
        .split_whitespace()
        .count()
        - 1
}

#[test]
fn a_clean_merge_lands_their_change_and_leaves_no_merge_in_progress() {
    let repo = init_repo();
    branch_with_their_change(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    merge(&service, "other", merge::Switches::default()).expect("merge");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nTHEIRS\nline3\n"
    );
    assert!(!service.merge_in_progress(), "nothing left to finish");
}

/// `--no-ff` is the switch with an observable difference on a clean merge:
/// it records a merge commit where a fast-forward would have moved the ref.
#[test]
fn no_ff_records_a_merge_commit_where_a_fast_forward_would_not() {
    let repo = init_repo();
    branch_with_their_change(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    merge(
        &service,
        "other",
        merge::Switches {
            no_ff: true,
            ff_only: false,
            strategy: None,
        },
    )
    .expect("merge --no-ff");

    assert_eq!(head_parents(repo.path()), 2, "a real merge commit");
}

/// `--strategy=ours` is the one strategy whose effect shows on a merge that
/// would otherwise succeed: git records a merge commit and keeps *our*
/// tree, where the same merge without it fast-forwards to theirs. The
/// paired case below is what makes that a claim about the strategy rather
/// than about this repository's shape.
#[test]
fn the_ours_strategy_keeps_our_tree_and_still_records_a_merge() {
    let repo = init_repo();
    branch_with_their_change(repo.path());
    let ours = std::fs::read_to_string(repo.path().join("committed.txt")).unwrap();
    let service = Repository::open(repo.path()).expect("open repo");

    merge(
        &service,
        "other",
        merge::Switches {
            ff_only: false,
            no_ff: false,
            strategy: Some("ours"),
        },
    )
    .expect("merge -s ours");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        ours,
        "their change was discarded"
    );
    assert_eq!(
        head_parents(repo.path()),
        2,
        "and it is a merge, not a no-op: `ours` cannot fast-forward"
    );
}

/// The other half of the pair: the identical merge with no strategy takes
/// their content, so the assertion above is about `--strategy=ours` and not
/// about what this repository happened to contain.
#[test]
fn the_same_merge_without_a_strategy_takes_their_tree_instead() {
    let repo = init_repo();
    branch_with_their_change(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    merge(&service, "other", merge::Switches::default()).expect("merge");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nTHEIRS\nline3\n",
        "a plain merge fast-forwards"
    );
}

#[test]
fn a_fast_forward_only_merge_refuses_divergent_history_and_changes_nothing() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    let before = git(repo.path(), &["rev-parse", "HEAD"]);

    let result = merge(
        &service,
        "other",
        merge::Switches {
            ff_only: true,
            no_ff: false,
            strategy: None,
        },
    );

    assert!(result.is_err(), "--ff-only refused");
    assert_eq!(git(repo.path(), &["rev-parse", "HEAD"]), before);
    assert!(!service.merge_in_progress(), "and started nothing");
}

/// The case the whole in-progress half of the popup exists for.
#[test]
fn a_conflicting_merge_leaves_a_merge_in_progress_that_abort_undoes() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    let before = git(repo.path(), &["rev-parse", "HEAD"]);

    let result = merge(&service, "other", merge::Switches::default());

    assert!(result.is_err(), "git reports the conflict as a failure");
    assert!(
        service.merge_in_progress(),
        "but the merge is underway, awaiting resolution"
    );
    assert!(
        git(repo.path(), &["status", "--porcelain"]).contains("UU"),
        "with a conflicted path"
    );

    abort(&service).expect("abort");

    assert!(!service.merge_in_progress(), "abort ends it");
    assert_eq!(
        git(repo.path(), &["rev-parse", "HEAD"]),
        before,
        "and puts HEAD back"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nOURS\nline3\n"
    );
}

/// Resolving by hand and then committing the merge is the other way out -
/// and the commit takes the message git wrote when the merge began.
#[test]
fn resolving_then_committing_the_merge_records_it_with_gits_own_message() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    merge(&service, "other", merge::Switches::default()).expect_err("conflicts");
    write(repo.path(), "committed.txt", "line1\nRESOLVED\nline3\n");
    run(repo.path(), &["add", "committed.txt"]);

    commit_merge(&service).expect("commit the merge");

    assert!(!service.merge_in_progress());
    assert_eq!(head_parents(repo.path()), 2, "a merge commit");
    assert!(
        git(repo.path(), &["log", "-1", "--pretty=%s"]).contains("Merge branch"),
        "git's own message"
    );
}

/// `n`: the merge is staged but uncommitted, so you can look before it
/// becomes history.
#[test]
fn merging_without_committing_stages_the_result_and_stops() {
    let repo = init_repo();
    branch_with_their_change(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    let before = git(repo.path(), &["rev-parse", "HEAD"]);

    // --no-ff too, or git fast-forwards and there is nothing to hold back.
    merge_nocommit(
        &service,
        "other",
        merge::Switches {
            no_ff: true,
            ff_only: false,
            strategy: None,
        },
    )
    .expect("merge --no-commit");

    assert_eq!(
        git(repo.path(), &["rev-parse", "HEAD"]),
        before,
        "nothing committed yet"
    );
    assert!(service.merge_in_progress(), "and the merge is still open");
}

/// `s`: take their changes without recording a merge at all - the history
/// stays linear and `other` is not recorded as a parent.
#[test]
fn a_squash_merge_takes_the_changes_without_a_merge_commit() {
    let repo = init_repo();
    branch_with_their_change(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    merge_squash(&service, "other", merge::Switches::default()).expect("squash merge");

    assert!(
        !service.merge_in_progress(),
        "a squash records no merge to finish"
    );
    assert!(
        git(repo.path(), &["diff", "--cached", "--name-only"]).contains("committed.txt"),
        "staged, not committed"
    );

    run(repo.path(), &["commit", "-q", "-m", "squashed"]);
    assert_eq!(head_parents(repo.path()), 1, "linear history");
}

/// Regression: a conflicting merge reports on *stdout* - "CONFLICT
/// (content)", "Automatic merge failed" - while stderr carries only
/// incidental noise. Reading stderr alone lost the message; preferring it
/// buried the message under rerere's chatter. Both streams are kept, and
/// what git *did* comes first.
#[test]
fn a_conflicts_error_carries_gits_own_account_of_what_happened() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    let error = merge(&service, "other", merge::Switches::default())
        .expect_err("conflicts")
        .to_string();

    assert!(error.contains("CONFLICT"), "the conflict itself: {error:?}");
    assert!(
        error.contains("fix conflicts"),
        "and what to do about it: {error:?}"
    );
}

/// The status buffer's only sign that a merge is underway. Magit's
/// `magit-insert-merge-log` reads `MERGE_HEAD`, shortens each head, and
/// lists what it brings.
#[test]
fn merge_state_names_the_head_and_the_commits_it_brings() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    assert!(
        service.merge_state().expect("clean").is_none(),
        "nothing to report before a merge"
    );

    merge(&service, "other", merge::Switches::default()).expect_err("conflicts");

    let state = service
        .merge_state()
        .expect("mid-merge")
        .expect("a merge is underway");
    assert_eq!(
        state.heads,
        vec!["other".to_string()],
        "the branch name, not a sha"
    );
    assert_eq!(state.commits.len(), 1, "the one commit it brings");
    assert_eq!(state.commits[0].summary, "theirs");

    abort(&service).expect("abort");
    assert!(
        service.merge_state().expect("after abort").is_none(),
        "and it stops being reported"
    );
}

/// The three conflict kinds in one repository, so resolution can be
/// checked against each: `UU` both modified, `UD` deleted by them, `AA`
/// both added.
fn conflicting_kinds(repo: &std::path::Path) {
    write(repo, "both.txt", "keep\n");
    run(repo, &["add", "both.txt"]);
    run(repo, &["commit", "-q", "-m", "add both.txt"]);

    run(repo, &["checkout", "-q", "-b", "other"]);
    write(repo, "committed.txt", "line1\nTHEIRS\nline3\n");
    write(repo, "added.txt", "theirs\n");
    std::fs::remove_file(repo.join("both.txt")).expect("remove");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "theirs"]);

    run(repo, &["checkout", "-q", "main"]);
    write(repo, "committed.txt", "line1\nOURS\nline3\n");
    write(repo, "added.txt", "ours\n");
    write(repo, "both.txt", "modified\n");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "ours"]);
}

#[test]
fn keeping_our_side_stages_our_content_and_clears_the_conflict() {
    let repo = init_repo();
    conflicting_kinds(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    merge(&service, "other", merge::Switches::default()).expect_err("conflicts");

    merge::resolve(
        &service,
        "committed.txt",
        ConflictReason::BothModified,
        merge::Side::Ours,
    )
    .expect("keep ours");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nOURS\nline3\n"
    );
    // "Resolved" means the index no longer holds the path at stages 1-3.
    // `diff --cached` would be empty here whatever happened, since our side
    // is what HEAD already had - which is exactly why it is the wrong check.
    assert!(
        git(repo.path(), &["ls-files", "-u", "--", "committed.txt"]).is_empty(),
        "no unmerged index entries left"
    );
}

#[test]
fn keeping_their_side_takes_their_content() {
    let repo = init_repo();
    conflicting_kinds(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    merge(&service, "other", merge::Switches::default()).expect_err("conflicts");

    merge::resolve(
        &service,
        "committed.txt",
        ConflictReason::BothModified,
        merge::Side::Theirs,
    )
    .expect("keep theirs");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nTHEIRS\nline3\n"
    );
}

/// The case the reason mapping exists for: they deleted it, so keeping
/// their side is a removal, not a checkout of content that isn't there.
#[test]
fn keeping_the_side_that_deleted_the_file_removes_it() {
    let repo = init_repo();
    conflicting_kinds(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    merge(&service, "other", merge::Switches::default()).expect_err("conflicts");
    assert!(repo.path().join("both.txt").exists(), "ours still has it");

    merge::resolve(
        &service,
        "both.txt",
        ConflictReason::DeletedByThem,
        merge::Side::Theirs,
    )
    .expect("keep theirs");

    assert!(
        !repo.path().join("both.txt").exists(),
        "their side deleted it, so it is gone"
    );
}

/// `[c]onflict` is the undo: markers back, still unresolved.
#[test]
fn restoring_the_conflict_puts_the_markers_back() {
    let repo = init_repo();
    conflicting_kinds(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    merge(&service, "other", merge::Switches::default()).expect_err("conflicts");

    merge::resolve(
        &service,
        "committed.txt",
        ConflictReason::BothModified,
        merge::Side::Ours,
    )
    .expect("keep ours");
    assert!(
        !std::fs::read_to_string(repo.path().join("committed.txt"))
            .unwrap()
            .contains("<<<<<<<")
    );

    merge::resolve(
        &service,
        "committed.txt",
        ConflictReason::BothModified,
        merge::Side::Conflict,
    )
    .expect("restore");

    let text = std::fs::read_to_string(repo.path().join("committed.txt")).unwrap();
    assert!(
        text.contains("<<<<<<<") && text.contains(">>>>>>>"),
        "markers are back: {text:?}"
    );
}
