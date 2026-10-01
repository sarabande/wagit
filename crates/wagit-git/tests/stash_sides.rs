//! The one-sided stash rows against real git: `z i`, `z w`, `Z I`, `Z W`.
//!
//! Asserted through `git status --porcelain`, whose two columns are the
//! index and the worktree - wagit's own view merges them into sections and
//! cannot say which side a change is on, which is the whole thing these
//! rows differ in.

mod support;

use support::{init_repo, run};
use wagit_domain::stash::{self, Switches};
use wagit_git::Repository;

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim_end().to_string()
}

/// `XY <path>` per changed file: the index column, then the worktree one.
fn porcelain(repo: &std::path::Path) -> Vec<String> {
    git(repo, &["status", "--porcelain"])
        .lines()
        .map(str::to_string)
        .collect()
}

fn stash_list(repo: &std::path::Path) -> Vec<String> {
    git(repo, &["stash", "list", "--format=%gs"])
        .lines()
        .map(str::to_string)
        .collect()
}

/// One path staged and *then* dirtied again, so the index and the worktree
/// hold different content - the state that tells the four rows apart.
fn both_sides(repo: &std::path::Path) {
    std::fs::write(repo.join("committed.txt"), "staged\n").expect("write");
    run(repo, &["add", "committed.txt"]);
    std::fs::write(repo.join("committed.txt"), "worktree\n").expect("write");
}

/// `z i`: the staged half goes into the stash, and comes back out of the
/// index *and* the worktree. The unstaged edit on top of it survives.
#[test]
fn stashing_the_index_leaves_the_unstaged_half_behind() {
    let repo = init_repo();
    std::fs::write(repo.path().join("other.txt"), "committed\n").expect("write");
    run(repo.path(), &["add", "other.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add other"]);
    // One path staged, a *different* one dirty in the worktree only, so
    // the two halves can be told apart afterwards.
    std::fs::write(repo.path().join("committed.txt"), "staged\n").expect("write");
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(repo.path().join("other.txt"), "dirty\n").expect("write");
    let service = Repository::open(repo.path()).expect("open repo");

    stash::index(&service, "the index half").expect("stash index");

    assert_eq!(
        porcelain(repo.path()),
        vec![" M other.txt".to_string()],
        "the staged file is back to HEAD on both sides; the dirty one is untouched"
    );
    assert_eq!(stash_list(repo.path()), vec!["the index half".to_string()]);
    // Against its first parent, because a stash is a *merge* commit and
    // `git show` gives a merge no diff at all.
    assert_eq!(
        git(
            repo.path(),
            &["diff", "--name-only", "stash@{0}^", "stash@{0}"]
        ),
        "committed.txt",
        "and the stash holds what was staged"
    );
}

/// `z w`: the unstaged half goes, and what was staged stays staged.
#[test]
fn stashing_the_worktree_keeps_the_index() {
    let repo = init_repo();
    both_sides(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    stash::worktree(&service, Switches::default(), "the worktree half").expect("stash worktree");

    assert_eq!(
        porcelain(repo.path()),
        vec!["M  committed.txt".to_string()],
        "staged, and no longer dirty: the worktree came back from the index"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "staged\n"
    );
    assert_eq!(
        stash_list(repo.path()),
        vec!["the worktree half".to_string()]
    );
}

/// And what that stash holds is the unstaged half *alone* - which is the
/// point of the pre-stash-index commit magit builds for this case. Applied
/// on top of the index state, it restores the worktree edit.
#[test]
fn the_worktree_stash_holds_only_the_unstaged_change() {
    let repo = init_repo();
    both_sides(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    stash::worktree(&service, Switches::default(), "unstaged only").expect("stash worktree");
    run(repo.path(), &["stash", "apply", "-q"]);

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "worktree\n",
        "the edit is back"
    );
    assert_eq!(
        git(repo.path(), &["diff", "--cached", "--name-only"]),
        "committed.txt",
        "and the index still holds the staged version"
    );
}

/// `-u`: untracked files are stashed and then cleaned away.
#[test]
fn stashing_the_worktree_with_untracked_files_takes_and_cleans_them() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").expect("write");
    std::fs::write(repo.path().join("new.txt"), "brand new\n").expect("write");
    let service = Repository::open(repo.path()).expect("open repo");

    stash::worktree(
        &service,
        Switches {
            include_untracked: true,
            all: false,
        },
        "with untracked",
    )
    .expect("stash worktree");

    assert!(
        porcelain(repo.path()).is_empty(),
        "{:?}",
        porcelain(repo.path())
    );
    assert!(!repo.path().join("new.txt").exists(), "cleaned away");
    assert!(
        git(
            repo.path(),
            &["show", "--format=", "--name-only", "stash@{0}^3"]
        )
        .contains("new.txt"),
        "and kept in the stash's third parent, where git puts untracked files"
    );
}

/// `Z I` and `Z W`: a stash is recorded and the working tree is not
/// touched at all - both sides exactly as they were.
#[test]
fn the_snapshots_record_a_stash_and_change_nothing() {
    for (label, snapshot) in [("index", 0), ("worktree", 1)] {
        let repo = init_repo();
        both_sides(repo.path());
        let service = Repository::open(repo.path()).expect("open repo");
        let before = porcelain(repo.path());

        if snapshot == 0 {
            stash::snapshot_index(&service).expect("snapshot index");
        } else {
            stash::snapshot_worktree(&service, Switches::default()).expect("snapshot worktree");
        }

        assert_eq!(porcelain(repo.path()), before, "{label}: nothing moved");
        assert_eq!(
            stash_list(repo.path()),
            vec!["WIP on main: ".to_string() + &git(repo.path(), &["log", "-1", "--format=%h %s"])],
            "{label}: magit's own message"
        );
    }
}

/// `Z` both, which used to be a push followed by an apply - and so used to
/// unstage everything it restored, since `git stash apply` without
/// `--index` does. Now it stores and stops.
#[test]
fn snapshotting_both_sides_preserves_the_staged_half() {
    let repo = init_repo();
    both_sides(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    stash::snapshot(&service, Switches::default(), "").expect("snapshot");

    assert_eq!(
        porcelain(repo.path()),
        vec!["MM committed.txt".to_string()],
        "still staged *and* dirty, which the old push-then-apply flattened"
    );
    assert_eq!(stash_list(repo.path()).len(), 1);
}

/// The stash a snapshot records is a real one: applying it to a clean
/// worktree brings the whole state back.
#[test]
fn a_snapshots_stash_can_be_applied_later() {
    let repo = init_repo();
    both_sides(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    stash::snapshot(&service, Switches::default(), "").expect("snapshot");
    run(repo.path(), &["reset", "--hard", "-q", "HEAD"]);
    run(repo.path(), &["stash", "apply", "-q"]);

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "worktree\n"
    );
}

/// A refusal rather than an empty stash, with magit's own wording.
#[test]
fn nothing_on_the_asked_for_side_refuses() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").expect("write");
    let service = Repository::open(repo.path()).expect("open repo");

    let refusal = stash::index(&service, "msg").expect_err("nothing is staged");

    assert!(
        format!("{refusal}").contains("No staged changes to save"),
        "{refusal}"
    );
    assert!(stash_list(repo.path()).is_empty(), "and nothing was stored");
}

/// The temporary indexes the dance builds do not outlive it.
#[test]
fn the_temporary_indexes_are_cleaned_up() {
    let repo = init_repo();
    both_sides(repo.path());
    std::fs::write(repo.path().join("new.txt"), "brand new\n").expect("write");
    let service = Repository::open(repo.path()).expect("open repo");

    stash::worktree(
        &service,
        Switches {
            include_untracked: true,
            all: false,
        },
        "msg",
    )
    .expect("stash worktree");

    let leftovers: Vec<String> = std::fs::read_dir(repo.path().join(".git"))
        .expect("read .git")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("index.wagit"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}
