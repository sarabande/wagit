// Real-git tests for `wagit_domain::reset`. Each mode moves a different
// combination of HEAD, index and worktree, which is the whole point of
// there being five of them.

mod support;

use support::{init_repo, run};
use wagit_domain::reset;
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

/// Two commits, with a third change staged and a fourth in the worktree -
/// so every mode has something distinguishable to move or leave alone.
fn loaded(repo: &std::path::Path) {
    std::fs::write(repo.join("committed.txt"), "second\n").expect("write");
    run(repo, &["commit", "-q", "-am", "second"]);
    std::fs::write(repo.join("committed.txt"), "staged\n").expect("write");
    run(repo, &["add", "committed.txt"]);
    std::fs::write(repo.join("committed.txt"), "worktree\n").expect("write");
}

fn head_subject(repo: &std::path::Path) -> String {
    git(repo, &["log", "-1", "--pretty=%s"])
}

#[test]
fn mixed_moves_head_and_index_and_leaves_the_worktree() {
    let repo = init_repo();
    loaded(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    reset::mixed(&service, "HEAD~1").expect("reset --mixed");

    assert_eq!(head_subject(repo.path()), "initial commit", "HEAD moved");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "worktree\n",
        "worktree untouched"
    );
    assert!(
        git(repo.path(), &["diff", "--cached", "--name-only"]).is_empty(),
        "index matches the new HEAD"
    );
}

#[test]
fn soft_moves_head_only_and_keeps_what_was_staged() {
    let repo = init_repo();
    loaded(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    reset::soft(&service, "HEAD~1").expect("reset --soft");

    assert_eq!(head_subject(repo.path()), "initial commit");
    assert!(
        !git(repo.path(), &["diff", "--cached", "--name-only"]).is_empty(),
        "the staged change survives"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "worktree\n"
    );
}

#[test]
fn hard_moves_everything_and_discards_the_worktree() {
    let repo = init_repo();
    loaded(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    reset::hard(&service, "HEAD~1").expect("reset --hard");

    assert_eq!(head_subject(repo.path()), "initial commit");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "the worktree is back to the target commit"
    );
    assert!(
        git(repo.path(), &["status", "--porcelain"]).is_empty(),
        "nothing left over"
    );
}

/// `keep` is the safe counterpart to `hard`: it refuses rather than
/// discarding when uncommitted work would be lost.
#[test]
fn keep_refuses_rather_than_discarding_uncommitted_work() {
    let repo = init_repo();
    loaded(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    let before = std::fs::read_to_string(repo.path().join("committed.txt")).unwrap();

    let result = reset::keep(&service, "HEAD~1");

    assert!(result.is_err(), "it refused");
    assert_eq!(head_subject(repo.path()), "second", "and moved nothing");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        before
    );
}

/// `i`: the index alone. Magit spells this `git reset <commit> -- .`, with
/// no mode argument at all - which is what restricts it.
#[test]
fn index_only_unstages_without_moving_head_or_the_worktree() {
    let repo = init_repo();
    loaded(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    reset::index(&service, "HEAD").expect("reset the index");

    assert_eq!(head_subject(repo.path()), "second", "HEAD stayed");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "worktree\n",
        "worktree stayed"
    );
    assert!(
        git(repo.path(), &["diff", "--cached", "--name-only"]).is_empty(),
        "but the staged change is gone"
    );
}

/// `f`: not a reset at all - `git checkout <rev> -- <file>` restores one
/// path into the worktree *and* the index, moving neither HEAD nor any
/// other path.
#[test]
fn checkout_file_restores_one_path_without_moving_head() {
    let repo = init_repo();
    std::fs::write(repo.path().join("other.txt"), "other\n").expect("write");
    run(repo.path(), &["add", "other.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    std::fs::write(repo.path().join("committed.txt"), "second\n").expect("write");
    run(repo.path(), &["commit", "-q", "-am", "third"]);
    let service = Repository::open(repo.path()).expect("open repo");

    reset::checkout_file(&service, "HEAD~1", "committed.txt").expect("checkout file");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "the file is back to HEAD~1's content"
    );
    assert_eq!(head_subject(repo.path()), "third", "HEAD never moved");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("other.txt")).unwrap(),
        "other\n",
        "the other path is untouched"
    );
    assert_eq!(
        git(repo.path(), &["diff", "--name-only", "committed.txt"]),
        "",
        "the index was updated too, not just the worktree"
    );
}

/// `f`'s own picker: the paths that exist in a revision, not the ones that
/// exist now - a file added *after* the target revision must not appear.
#[test]
fn revision_files_lists_only_paths_that_existed_at_that_revision() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let first = git(repo.path(), &["rev-parse", "HEAD"]);
    std::fs::write(repo.path().join("other.txt"), "other\n").expect("write");
    run(repo.path(), &["add", "other.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);

    assert_eq!(
        service.revision_files(&first).expect("files at first"),
        vec!["committed.txt".to_string()],
        "other.txt did not exist yet"
    );
    assert_eq!(
        service.revision_files("HEAD").expect("files at HEAD"),
        vec!["committed.txt".to_string(), "other.txt".to_string()]
    );
}

/// A subdirectory's own name must not appear as a candidate - only the
/// files under it, at their full path. Real Magit's own reader offers
/// directories too (a `git checkout <rev> -- <dir>` restores everything
/// under it); wagit's row is scoped to files only, a documented divergence.
#[test]
fn revision_files_excludes_directory_entries_themselves() {
    let repo = init_repo();
    std::fs::create_dir(repo.path().join("sub")).expect("mkdir");
    std::fs::write(repo.path().join("sub/nested.txt"), "nested\n").expect("write");
    run(repo.path(), &["add", "sub/nested.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let files = service.revision_files("HEAD").expect("files at HEAD");

    assert!(files.contains(&"sub/nested.txt".to_string()), "{files:?}");
    assert!(
        !files.contains(&"sub".to_string()),
        "the directory itself is not a candidate: {files:?}"
    );
}

/// `w`, `magit-reset-worktree` - which is not a reset at all.
/// `magit-with-temp-index` reads the target's tree into a *temporary*
/// index file and runs `git checkout-index --all --force` against that,
/// so the worktree becomes the target's content while HEAD and the real
/// index are left exactly where they were.
#[test]
fn worktree_moves_while_head_and_the_index_stay() {
    let repo = init_repo();
    loaded(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    let staged_before = git(repo.path(), &["diff", "--cached", "--name-status"]);

    reset::worktree(&service, "HEAD~1").expect("reset worktree");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "the worktree carries the target commit's content"
    );
    assert_eq!(head_subject(repo.path()), "second", "HEAD did not move");
    assert_eq!(
        git(repo.path(), &["diff", "--cached", "--name-status"]),
        staged_before,
        "and neither did the index"
    );
}

/// The temporary index is magit's `index.magit.<random>` in the git
/// directory, deleted by an `unwind-protect` - so a run leaves none
/// behind.
#[test]
fn the_temporary_index_is_cleaned_up() {
    let repo = init_repo();
    loaded(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    reset::worktree(&service, "HEAD~1").expect("reset worktree");

    assert!(
        temp_indexes(repo.path()).is_empty(),
        "{:?}",
        temp_indexes(repo.path())
    );
}

/// Any temporary index left in the git directory - magit puts its own
/// `index.magit.<random>` there rather than in the worktree, where it
/// would show up as an untracked file for as long as it existed.
fn temp_indexes(repo: &std::path::Path) -> Vec<String> {
    std::fs::read_dir(repo.join(".git"))
        .expect("read .git")
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("index.wagit"))
        .collect()
}

/// A tree git cannot read is an error rather than a silent no-op. Nothing
/// is left behind, though that is because `read-tree` never wrote the file
/// - the case the `unwind-protect` is actually for is the next test.
#[test]
fn a_tree_that_cannot_be_read_is_an_error() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    let failure = reset::worktree(&service, "no-such-revision");

    assert!(failure.is_err(), "git refused the tree");
    assert!(temp_indexes(repo.path()).is_empty());
}

/// The cleanup that magit's `unwind-protect` is for: the tree read fine,
/// the temporary index was written, and then the *checkout* failed. The
/// file still goes.
///
/// A read-only parent directory is what makes `checkout-index` fail
/// ("unable to unlink old 'sub/f.txt': Permission denied") - it has to be
/// restored afterwards, or the temporary directory cannot be cleaned up
/// either.
#[test]
fn a_failed_checkout_still_removes_the_temporary_index() {
    let repo = init_repo();
    std::fs::create_dir(repo.path().join("sub")).expect("mkdir");
    std::fs::write(repo.path().join("sub/f.txt"), "one\n").expect("write");
    run(repo.path(), &["add", "sub/f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    let service = Repository::open(repo.path()).expect("open repo");
    set_mode(&repo.path().join("sub"), 0o500);

    let failure = reset::worktree(&service, "HEAD");

    set_mode(&repo.path().join("sub"), 0o700);
    assert!(
        failure.is_err(),
        "the checkout could not write: {failure:?}"
    );
    assert!(
        temp_indexes(repo.path()).is_empty(),
        "{:?}",
        temp_indexes(repo.path())
    );
}

fn set_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).expect("chmod");
}
