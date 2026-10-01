use wagit_domain::types::DiffArgs;
mod support;

use support::{init_repo, run};
use wagit_git::stash::list_stashes;

#[test]
fn list_stashes_is_empty_when_none_exist() {
    let repo = init_repo();
    assert_eq!(
        list_stashes(&repo_handle(repo.path())).expect("list_stashes"),
        Vec::new()
    );
}

#[test]
fn list_stashes_returns_newest_first_with_custom_messages() {
    let repo = init_repo();

    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nFIRST_STASH\nline3\n",
    )
    .unwrap();
    run(repo.path(), &["stash", "push", "-m", "first stash"]);

    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nSECOND_STASH\nline3\n",
    )
    .unwrap();
    run(repo.path(), &["stash", "push", "-m", "second stash"]);

    let stashes = list_stashes(&repo_handle(repo.path())).expect("list_stashes");
    let messages: Vec<(u32, &str)> = stashes
        .iter()
        .map(|s| (s.index, s.message.as_str()))
        .collect();

    assert_eq!(
        messages,
        vec![(0, "On main: second stash"), (1, "On main: first stash")]
    );
}

/// magit reads `%gd%x00%aN%x00%at%x00%gs` over `refs/stash`, so every stash
/// row carries an author and a date besides its message - the two fields
/// `magit-stashes-margin` needs. They come off the reflog line's own
/// signature here rather than from a second read, since that is where git
/// wrote them.
#[test]
fn a_stash_carries_the_author_and_date_its_margin_is_drawn_from() {
    let repo = init_repo();
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_secs() as i64;

    std::fs::write(repo.path().join("committed.txt"), "stashed\n").unwrap();
    run(repo.path(), &["stash", "push", "-q", "-m", "dated"]);

    let stashes = list_stashes(&repo_handle(repo.path())).expect("list_stashes");
    let stash = stashes.first().expect("one stash");
    assert_eq!(stash.author, "Test");
    assert!(
        stash.date >= before,
        "stashed just now, not at the epoch: {} < {before}",
        stash.date
    );
}

fn repo_handle(path: &std::path::Path) -> wagit_git::Repository {
    wagit_git::Repository::open(path).expect("open repository")
}

/// magit's `RET` on a stash row is `magit-stash-show`, which renders three
/// sections - one per parent of the stash's merge commit, and not one
/// flattened diff. Dumped from a real Doom Magit:
///
///   Unstaged         git diff stash@{N}^2 stash@{N}   (index -> worktree)
///   Staged           git diff stash@{N}^  stash@{N}^2 (HEAD  -> index)
///   Untracked files  git show stash@{N}^3             (absent without -u)
///
/// A path changed in the index *and* again in the worktree appears in two
/// of them, with different content - which is why flattening would lose
/// information rather than merely reorder it.
#[test]
fn stash_diff_separates_unstaged_staged_and_untracked() {
    let repo = init_repo();
    let handle = repo_handle(repo.path());

    // One path changed twice: staged, then dirtied again. Plus an
    // untracked file, so all three sections are non-empty.
    std::fs::write(repo.path().join("committed.txt"), "staged-change\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "staged-change\nfurther-unstaged\n",
    )
    .unwrap();
    std::fs::write(repo.path().join("untracked.txt"), "brand-new\n").unwrap();
    run(repo.path(), &["stash", "push", "-u", "-m", "mixed", "-q"]);

    let diff = wagit_git::stash::stash_diff(&handle, 0, &DiffArgs::default()).expect("stash_diff");

    assert_eq!(
        diff.unstaged.iter().map(|e| &e.path).collect::<Vec<_>>(),
        vec!["committed.txt"],
        "index -> worktree"
    );
    assert_eq!(
        diff.staged.iter().map(|e| &e.path).collect::<Vec<_>>(),
        vec!["committed.txt"],
        "HEAD -> index: the same path, a different change"
    );
    assert_eq!(
        diff.untracked.iter().map(|e| &e.path).collect::<Vec<_>>(),
        vec!["untracked.txt"]
    );
}

/// Stashed without `-u` and with nothing in the index, only the Unstaged
/// section has content. Magit omits the empty ones entirely.
#[test]
fn a_plain_stash_has_only_unstaged_content() {
    let repo = init_repo();
    let handle = repo_handle(repo.path());

    std::fs::write(repo.path().join("committed.txt"), "just-unstaged\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "simple", "-q"]);

    let diff = wagit_git::stash::stash_diff(&handle, 0, &DiffArgs::default()).expect("stash_diff");
    assert_eq!(
        diff.unstaged.iter().map(|e| &e.path).collect::<Vec<_>>(),
        vec!["committed.txt"]
    );
    assert!(diff.staged.is_empty(), "nothing was staged");
    assert!(
        diff.untracked.is_empty(),
        "no ^3 parent exists without -u: {:?}",
        diff.untracked
    );
}
