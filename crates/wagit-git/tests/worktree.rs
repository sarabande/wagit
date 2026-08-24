mod support;

use support::{init_repo, run};

fn repo_handle(path: &std::path::Path) -> wagit_git::Repository {
    wagit_git::Repository::open(path).expect("open repository")
}

/// `git worktree list --porcelain` names the main worktree first. That is
/// what magit's `m`/`k` exclude - it owns the shared `.git` directory and
/// cannot be moved or deleted - and it is a different question from "the
/// one we are looking at now", which is what `g` excludes.
#[test]
fn list_worktrees_reports_the_main_one_first_then_the_linked() {
    let repo = init_repo();
    let handle = repo_handle(repo.path());
    assert_eq!(
        wagit_git::worktree::list_worktrees(&handle)
            .expect("list")
            .len(),
        1,
        "a fresh repo has only its main worktree"
    );

    let linked = repo.path().join("wt-a");
    run(
        repo.path(),
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf-8 path"),
            "-b",
            "wt-a",
        ],
    );

    let all = wagit_git::worktree::list_worktrees(&handle).expect("list");
    assert_eq!(all.len(), 2, "{all:?}");
    assert!(all[0].is_main, "the main worktree is listed first: {all:?}");
    assert!(!all[1].is_main);
    assert_eq!(all[1].branch.as_deref(), Some("wt-a"));
    assert!(all[1].path.ends_with("wt-a"), "{:?}", all[1].path);

    // `is_current` is a different question from `is_main`, and here they
    // coincide only because the handle was opened on the main worktree.
    // `Z g` excludes the current one; `Z m`/`Z k` exclude the main one.
    assert!(all[0].is_current, "we are standing in the main worktree");
    assert!(!all[1].is_current);

    let from_linked = repo_handle(&linked);
    let seen = wagit_git::worktree::list_worktrees(&from_linked).expect("list from the linked one");
    assert!(
        !seen[0].is_current && seen[1].is_current,
        "current follows where we ask from, main does not: {seen:?}"
    );
    assert!(seen[0].is_main, "main is still the first record");
}

/// The four writes, against real git. Magit's argv exactly: `add` with an
/// explicit commit, `add -b` for a new branch, `move`, and `remove
/// --force` followed by a separate `prune`.
#[test]
fn add_move_and_remove_a_worktree() {
    let repo = init_repo();
    let handle = repo_handle(repo.path());
    let paths = |h: &wagit_git::Repository| -> Vec<String> {
        wagit_git::worktree::list_worktrees(h)
            .expect("list")
            .into_iter()
            .map(|w| w.path)
            .collect()
    };

    let a = repo.path().join("wt-a");
    wagit_git::worktree::add_branch(repo.path(), a.to_str().expect("utf-8"), "feature", "HEAD")
        .expect("add -b");
    assert_eq!(paths(&handle).len(), 2);
    assert!(
        a.join("committed.txt").exists(),
        "the worktree is checked out"
    );

    let b = repo.path().join("wt-b");
    wagit_git::worktree::move_worktree(
        repo.path(),
        a.to_str().expect("utf-8"),
        b.to_str().expect("utf-8"),
    )
    .expect("move");
    assert!(!a.exists() && b.exists(), "moved on disk");
    assert!(
        paths(&handle).iter().any(|p| p.ends_with("wt-b")),
        "and git knows: {:?}",
        paths(&handle)
    );

    wagit_git::worktree::remove(repo.path(), b.to_str().expect("utf-8")).expect("remove");
    wagit_git::worktree::prune(repo.path()).expect("prune");
    assert_eq!(paths(&handle).len(), 1, "back to just the main worktree");
}

/// `k`'s confirmation escalates its wording when the target worktree has
/// anything uncommitted - magit checks modified *or* untracked, so an
/// untracked file alone is enough.
#[test]
fn worktree_is_dirty_counts_untracked_alone() {
    let repo = init_repo();
    let wt = repo.path().join("wt-a");
    wagit_git::worktree::add_branch(repo.path(), wt.to_str().expect("utf-8"), "feature", "HEAD")
        .expect("add -b");

    assert!(
        !wagit_git::worktree::worktree_is_dirty(&wt).expect("clean check"),
        "a freshly created worktree is clean"
    );

    std::fs::write(wt.join("untracked.txt"), "new\n").expect("write");
    assert!(
        wagit_git::worktree::worktree_is_dirty(&wt).expect("dirty check"),
        "untracked alone counts, as magit-untracked-files does"
    );
}
