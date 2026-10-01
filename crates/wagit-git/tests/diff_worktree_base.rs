// `magit-diff-working-tree` is `(magit-diff-setup-buffer (or rev "HEAD")
// nil args files 'committed)` (magit-diff.el:1456) - so "the working tree
// diff" is a diff of the working tree against *a revision*, and `HEAD` is
// only its default. The same read serves `d r` with a bare revision typed
// into it, which is `magit-diff-range` reaching the identical
// `magit-diff-setup-buffer` call with the revision the user named.
//
// The answer has to be git's own: `git diff <rev>` with no second revision
// diffs `<rev>` against the working tree, so that is what these compare
// against rather than against wagit's idea of the result.

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_domain::types::DiffArgs;
use wagit_git::Repository;

/// Two commits and a dirty working tree, arranged so that the tree-to-tree
/// diff and the worktree diff **disagree**.
///
/// `steady.txt` is byte-identical in `HEAD~1` and `HEAD` and dirty on
/// disk, so it is absent from `HEAD~1..HEAD` and present in
/// `git diff HEAD~1`. A fixture whose dirty file also differs between the
/// two commits cannot tell the two reads apart - it is listed either way.
fn diverging(repo: &std::path::Path) {
    std::fs::write(repo.join("moved.txt"), "one\n").expect("write");
    std::fs::write(repo.join("steady.txt"), "steady\n").expect("write");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "first"]);

    std::fs::write(repo.join("moved.txt"), "two\n").expect("write");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "second"]);

    // Dirty, and only in the working tree.
    std::fs::write(repo.join("steady.txt"), "dirtied\n").expect("write");
}

/// The files `git diff --name-only <rev>` reports - git's own answer for
/// "this revision against the working tree".
fn git_files(repo: &std::path::Path, rev: &str) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["diff", "--no-ext-diff", "--name-only", rev])
        .current_dir(repo)
        .output()
        .expect("git");
    let mut files: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    files.sort();
    files
}

fn wagit_files(repo: &Repository, rev: Option<&str>) -> Vec<String> {
    let mut files: Vec<String> = repo
        .diff_worktree(rev, &DiffArgs::default())
        .expect("diff")
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    files.sort();
    files
}

#[test]
fn diffing_the_working_tree_against_a_revision_agrees_with_git() {
    let dir = init_repo();
    let repo = dir.path();
    diverging(repo);
    let service = Repository::open(repo).expect("open");

    assert_eq!(
        wagit_files(&service, Some("HEAD~1")),
        git_files(repo, "HEAD~1"),
    );
}

/// With no revision the base *is* `HEAD`, which is the default
/// `magit-diff-working-tree` spells `(or rev "HEAD")`.
///
/// The control for the test above: without it the `None` arm of the read
/// is never exercised here, and the helper's own parameter has one caller.
#[test]
fn the_default_base_is_head() {
    let dir = init_repo();
    let repo = dir.path();
    diverging(repo);
    let service = Repository::open(repo).expect("open");

    assert_eq!(wagit_files(&service, None), git_files(repo, "HEAD"));
}

/// A file changed in `HEAD` and put back on disk to what `<rev>` holds is
/// **not** in `git diff <rev>` - the two sides it compares are equal, so
/// there is nothing to report.
///
/// It reaches the read from both path sources at once (it differs from
/// `HEAD`, so the status read lists it; it differs between `<rev>` and
/// `HEAD`, so the tree walk lists it too) and then compares equal, which
/// is a shape that could not arise while the base was always `HEAD`.
#[test]
fn a_file_restored_to_the_revisions_own_content_is_not_listed() {
    let dir = init_repo();
    let repo = dir.path();
    diverging(repo);
    // `moved.txt` is "one" in HEAD~1 and "two" in HEAD; put "one" back.
    std::fs::write(repo.join("moved.txt"), "one\n").expect("write");
    let service = Repository::open(repo).expect("open");

    let listed = wagit_files(&service, Some("HEAD~1"));
    assert_eq!(listed, git_files(repo, "HEAD~1"));
    assert!(
        !listed.contains(&"moved.txt".to_string()),
        "equal on both sides, so git reports nothing for it: {listed:?}"
    );
}

/// An **annotated** tag names a tag *object*, not a commit, so a base
/// resolved with `rev_parse_single` has to be peeled before its tree can
/// be taken. `d r` accepts any revision a user can type, and a release
/// tag is among the likelier ones.
#[test]
fn an_annotated_tag_can_be_the_base() {
    let dir = init_repo();
    let repo = dir.path();
    diverging(repo);
    run(repo, &["tag", "-a", "v1", "HEAD~1", "-m", "release one"]);
    let service = Repository::open(repo).expect("open");

    assert_eq!(wagit_files(&service, Some("v1")), git_files(repo, "v1"));
}

/// An **unborn** `HEAD` must not turn a real difference into an empty
/// diff.
///
/// `git init` then a fetch leaves the branch unborn while a remote-tracking
/// revision exists, so `d r origin/main` is an ordinary way to arrive here.
/// The revision's own tree resolves; `HEAD`'s does not - and skipping the
/// walk on that account reported "these agree" for a revision holding files
/// the working tree does not have.
///
/// That is the trade this codebase has refused before: the unborn-HEAD work
/// records `unpulled_commits` returning the upstream's whole history as
/// "a loud failure traded for a silent lie". A repository with no commits
/// yet is a state wagit renders rather than refuses.
#[test]
fn an_unborn_head_still_reports_what_the_revision_holds() {
    let dir = init_repo();
    let repo = dir.path();
    // `init_repo` commits `committed.txt` on `main`. Deliberately no
    // `diverging` here: it leaves a dirtied file, and `git rm --cached`
    // declines one, which would make the fixture about that instead.
    run(repo, &["checkout", "-q", "--orphan", "fresh"]);
    run(repo, &["rm", "--cached", "committed.txt"]);
    std::fs::remove_file(repo.join("committed.txt")).expect("rm");
    let service = Repository::open(repo).expect("open");

    let listed = wagit_files(&service, Some("main"));
    assert_eq!(listed, git_files(repo, "main"));
    assert!(
        !listed.is_empty(),
        "`main` holds a file the working tree does not, so an empty diff \
         is a claim that they agree"
    );
}

/// The same peel is needed on a **range**, which is a different read:
/// `log::diff_range` resolves both of its sides the same way, so
/// `d r v1..HEAD` failed on an annotated tag exactly as a bare one did.
///
/// This is the second caller of one question - "the tree of a revision" -
/// and the bug is what a second copy of four lines cost.
#[test]
fn an_annotated_tag_can_be_one_side_of_a_range() {
    let dir = init_repo();
    let repo = dir.path();
    diverging(repo);
    run(repo, &["tag", "-a", "v1", "HEAD~1", "-m", "release one"]);
    let service = Repository::open(repo).expect("open");

    let mut files: Vec<String> = service
        .diff_range("v1", "HEAD", &DiffArgs::default())
        .expect("a range with an annotated tag on one side")
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    files.sort();

    assert_eq!(files, vec!["moved.txt"], "the tree-to-tree change v1..HEAD");
}

/// The four change shapes a named base has to carry, against git's own
/// path list.
///
/// The extra paths a named revision contributes come from a tree walk, and
/// #120 replaces that walk with a cheaper one - so this pins the path
/// *set* first, which is the thing such a change can silently narrow. Note
/// `--name-only` lists a rename's **destination only**, measured rather
/// than assumed, and wagit collapses a rename the same way.
#[test]
fn every_change_shape_reaches_the_path_list() {
    let dir = init_repo();
    let repo = dir.path();
    std::fs::write(repo.join("ren.txt"), "aaa\nbbb\nccc\nddd\n").expect("write");
    std::fs::write(repo.join("del.txt"), "del\n").expect("write");
    std::fs::write(repo.join("mod.txt"), "mod\n").expect("write");
    run(repo, &["add", "ren.txt", "del.txt", "mod.txt"]);
    run(repo, &["commit", "-q", "-m", "base"]);

    run(repo, &["mv", "ren.txt", "renamed.txt"]);
    run(repo, &["rm", "-q", "del.txt"]);
    std::fs::write(repo.join("mod.txt"), "changed\n").expect("write");
    std::fs::write(repo.join("add.txt"), "new\n").expect("write");
    run(repo, &["add", "add.txt", "mod.txt"]);
    run(repo, &["commit", "-q", "-m", "work"]);

    let service = Repository::open(repo).expect("open");
    assert_eq!(
        wagit_files(&service, Some("HEAD~1")),
        git_files(repo, "HEAD~1"),
        "add, delete, rename and modify all reach the list"
    );
}

/// A whole directory added or removed between the base and `HEAD` must
/// not put the **directory itself** in the path list.
///
/// gix visits a tree entry before recursing into it, so a bare
/// `change.location()` walk yields `olddir` alongside `olddir/a.txt`.
/// `entry_from_tree_change`'s `is_tree()` guards are what dropped it, and
/// a paths-only walk has to reproduce them: the directory reaches the
/// per-path loop, `lookup_entry_by_path` hands back a *tree*, and
/// `refs::blob_text` fails - so the whole read errors rather than
/// diffing.
#[test]
fn a_removed_directory_does_not_put_itself_in_the_path_list() {
    let dir = init_repo();
    let repo = dir.path();
    std::fs::create_dir(repo.join("olddir")).expect("mkdir");
    std::fs::write(repo.join("olddir/a.txt"), "a\n").expect("write");
    run(repo, &["add", "olddir/a.txt"]);
    run(repo, &["commit", "-q", "-m", "add dir"]);
    run(repo, &["rm", "-q", "-r", "olddir"]);
    run(repo, &["commit", "-q", "-m", "remove dir"]);
    let service = Repository::open(repo).expect("open");

    assert_eq!(
        wagit_files(&service, Some("HEAD~1")),
        git_files(repo, "HEAD~1")
    );
}

/// The same, the other way round: an added directory must contribute its
/// file and not itself, or a phantom hunkless `newdir` row appears.
#[test]
fn an_added_directory_does_not_put_itself_in_the_path_list() {
    let dir = init_repo();
    let repo = dir.path();
    run(repo, &["commit", "-q", "--allow-empty", "-m", "base"]);
    std::fs::create_dir(repo.join("newdir")).expect("mkdir");
    std::fs::write(repo.join("newdir/a.txt"), "a\n").expect("write");
    run(repo, &["add", "newdir/a.txt"]);
    run(repo, &["commit", "-q", "-m", "add dir"]);
    let service = Repository::open(repo).expect("open");

    assert_eq!(
        wagit_files(&service, Some("HEAD~1")),
        git_files(repo, "HEAD~1")
    );
}

/// Under `-C` the copy's **source** must survive when it changed too.
///
/// gix reports only the copy, so `restore_copy_sources` re-walks without
/// copy detection and puts the source back - "the file would silently
/// vanish from a diff opened with `-C`". A paths-only walk that skips
/// that step loses the path rather than the bookkeeping, which is what
/// #120's first attempt did.
#[test]
fn a_copy_source_survives_when_it_changed_too() {
    let dir = init_repo();
    let repo = dir.path();
    std::fs::write(repo.join("src.txt"), "aaa\nbbb\nccc\nddd\neee\n").expect("write");
    run(repo, &["add", "src.txt"]);
    run(repo, &["commit", "-q", "-m", "base"]);
    std::fs::copy(repo.join("src.txt"), repo.join("dst.txt")).expect("copy");
    std::fs::write(repo.join("src.txt"), "aaa\nbbb\nccc\nddd\nCHANGED\n").expect("write");
    run(repo, &["add", "src.txt", "dst.txt"]);
    run(repo, &["commit", "-q", "-m", "copy and change"]);

    let args = wagit_domain::types::DiffArgs {
        copies: Some(wagit_domain::types::Similarity::Default),
        ..Default::default()
    };
    let mut files: Vec<String> = Repository::open(repo)
        .expect("open")
        .diff_worktree(Some("HEAD~1"), &args)
        .expect("diff")
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    files.sort();

    assert!(
        files.contains(&"src.txt".to_string()),
        "the copy's source changed too, so it is its own entry: {files:?}"
    );
    assert!(files.contains(&"dst.txt".to_string()), "{files:?}");
}

/// The paths-only walk reports exactly what the full walk does (#120).
///
/// `diff_worktree`'s named base now asks `log::tree_paths` - `tree_diff`'s
/// own walk with the blob reads skipped - so the two can drift, and
/// nothing else here would notice: every other test compares against
/// `git diff --name-only`, which the *full* walk is not on the hook for.
///
/// With a **clean** working tree `status()` contributes nothing, so
/// `diff_worktree(Some(rev))`'s path set is the walk's alone and can be
/// held against `diff_range(rev, HEAD)`, which still takes the hunks
/// path. A fixture with a dirty file cannot make this comparison - the
/// dirty path is in the first and not the second by design.
#[test]
fn the_paths_only_walk_reports_what_the_full_walk_does() {
    let dir = init_repo();
    let repo = dir.path();
    std::fs::create_dir(repo.join("keep")).expect("mkdir");
    std::fs::write(repo.join("keep/ren.txt"), "aaa\nbbb\nccc\nddd\n").expect("write");
    std::fs::write(repo.join("keep/del.txt"), "del\n").expect("write");
    std::fs::write(repo.join("keep/mod.txt"), "mod\n").expect("write");
    std::fs::create_dir(repo.join("gone")).expect("mkdir");
    std::fs::write(repo.join("gone/a.txt"), "a\n").expect("write");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "base"]);

    // Every shape at once, and every one of them *below the root* - the
    // gap that let the reverted attempt through, since a tree entry is
    // only ever emitted for a nested path.
    run(repo, &["mv", "keep/ren.txt", "keep/renamed.txt"]);
    run(repo, &["rm", "-q", "keep/del.txt"]);
    run(repo, &["rm", "-q", "-r", "gone"]);
    std::fs::write(repo.join("keep/mod.txt"), "changed\n").expect("write");
    std::fs::create_dir(repo.join("fresh")).expect("mkdir");
    std::fs::write(repo.join("fresh/add.txt"), "new\n").expect("write");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "work"]);

    let service = Repository::open(repo).expect("open");
    let args = DiffArgs::default();
    let mut full: Vec<String> = service
        .diff_range("HEAD~1", "HEAD", &args)
        .expect("diff_range")
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    full.sort();

    assert_eq!(
        wagit_files(&service, Some("HEAD~1")),
        full,
        "the walk that skips the blob reads sees the same paths as the one \
         that does not"
    );
    // ...and both are still git's own answer, so agreeing with each other
    // cannot be agreeing on the wrong set.
    assert_eq!(
        wagit_files(&service, Some("HEAD~1")),
        git_files(repo, "HEAD~1")
    );
}
