// What `diff.renames` does to the status buffer's staged section (#153,
// the sibling gap #152's own review found in `tree_changes`).
//
// `status.rs`'s `tree_index_track_renames` call passed
// `TrackRenames::Given(rewrites(args))` unconditionally, overriding
// `TrackRenames::AsConfigured` - gix's own read of `status.renames` then
// `diff.renames` - the same shape `tree_changes`'s `track_rewrites` had
// until #152. Fixed the same way: called only when `-M`/`-C` is set,
// leaving gix's own reading stand otherwise.
//
// The *unstaged* (worktree-vs-index) side is deliberately untouched and
// has no test here: gix's own doc on `index_worktree_rewrites` says
// plainly there is no git configuration for that comparison at all, so
// `Rewrites::default()` as an unconditional baseline there was never a
// divergence - see `status.rs`'s own comment beside that call.

mod support;

use support::{init_repo, run};
use wagit_domain::types::{ChangeKind, DiffArgs};
use wagit_git::Repository;
use wagit_git::status::status_with;

/// A staged copy whose **source also changed**, plus a staged plain
/// rename - the same shape `tests/diff_renames.rs`'s `copy_and_rename`
/// uses, staged rather than committed so this exercises the tree-index
/// side rather than a tree-tree one.
fn staged_copy_and_rename(renames: Option<&str>) -> tempfile::TempDir {
    let dir = init_repo();
    let repo = dir.path();
    if let Some(value) = renames {
        run(repo, &["config", "diff.renames", value]);
    }
    std::fs::write(repo.join("src.txt"), "aaa\nbbb\nccc\nddd\neee\nfff\n").expect("write");
    std::fs::write(repo.join("ren.txt"), "111\n222\n333\n444\n555\n666\n").expect("write");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "base"]);
    std::fs::copy(repo.join("src.txt"), repo.join("dst.txt")).expect("copy");
    std::fs::write(repo.join("src.txt"), "aaa\nbbb\nccc\nddd\neee\nCHANGED\n").expect("write");
    run(repo, &["mv", "ren.txt", "renamed.txt"]);
    run(repo, &["add", "-A"]);
    dir
}

/// `git diff --staged --no-ext-diff --name-status`'s own answer, so every
/// assertion is checked against real git rather than a transcribed table.
fn git_staged_name_status(dir: &tempfile::TempDir) -> String {
    let out = std::process::Command::new("git")
        .args(["diff", "--staged", "--no-ext-diff", "--name-status"])
        .current_dir(dir.path())
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn staged_kind_of(repo: &Repository, args: &DiffArgs, path: &str) -> Option<ChangeKind> {
    let (_, _, _, staged) = status_with(repo, args).expect("status");
    staged
        .into_iter()
        .find(|entry| entry.path == path)
        .map(|entry| entry.kind)
}

/// **The staged section now agrees with `git diff --staged` across every
/// `diff.renames` value.**
///
/// Mirrors `tests/diff_renames.rs`'s own test, checked against real git
/// rather than copied from there - the staged (tree-index) and tree-tree
/// walks are different gix code paths and could disagree even though the
/// underlying config-reading bug was the same shape.
#[test]
fn the_staged_section_matches_git_across_every_diff_renames_value() {
    for (value, label) in [
        (None, "unset"),
        (Some("copies"), "copies"),
        (Some("true"), "true"),
        (Some("false"), "false"),
    ] {
        let dir = staged_copy_and_rename(value);
        let status = git_staged_name_status(&dir);
        let repo = Repository::open(dir.path()).expect("open");
        let args = DiffArgs::default();

        let git_saw_a_copy = status.contains("\tsrc.txt\tdst.txt");
        assert_eq!(
            staged_kind_of(&repo, &args, "dst.txt"),
            Some(if git_saw_a_copy {
                ChangeKind::Copied
            } else {
                ChangeKind::Added
            }),
            "dst.txt under diff.renames = {label}: git said {status:?}"
        );

        let git_saw_a_rename = status.contains("\tren.txt\trenamed.txt");
        if git_saw_a_rename {
            assert_eq!(
                staged_kind_of(&repo, &args, "renamed.txt"),
                Some(ChangeKind::Renamed),
                "renamed.txt under diff.renames = {label}: git said {status:?}"
            );
        } else {
            assert_eq!(
                staged_kind_of(&repo, &args, "renamed.txt"),
                Some(ChangeKind::Added),
                "not a rename under diff.renames = {label}: git said {status:?}"
            );
            assert_eq!(
                staged_kind_of(&repo, &args, "ren.txt"),
                Some(ChangeKind::Deleted),
                "ren.txt stays a plain deletion under diff.renames = {label}: git said {status:?}"
            );
        }

        // The copy's source changed too, and gix's copy detection swallows
        // that on the tree-index side exactly as it does tree-to-tree -
        // `restore_copy_sources`'s repair must still run when copies came
        // from config rather than from a switch, or this silently drops
        // back to "the source's own edit vanished".
        if git_saw_a_copy {
            assert_eq!(
                staged_kind_of(&repo, &args, "src.txt"),
                Some(ChangeKind::Modified),
                "the copy source's own edit survives under diff.renames = {label}: git said {status:?}"
            );
        }
    }
}

/// A switch still overrides the reader's `diff.renames` outright, on
/// every value - #153 only changed what happens when neither is set.
#[test]
fn a_switch_still_overrides_diff_renames_on_the_staged_section() {
    use wagit_domain::types::Similarity;

    for value in [None, Some("copies"), Some("true"), Some("false")] {
        let dir = staged_copy_and_rename(value);
        let repo = Repository::open(dir.path()).expect("open");
        let args = DiffArgs {
            copies: Some(Similarity::Default),
            ..DiffArgs::default()
        };
        assert_eq!(
            staged_kind_of(&repo, &args, "dst.txt"),
            Some(ChangeKind::Copied),
            "-C finds the copy regardless of diff.renames = {value:?}"
        );
        assert_eq!(
            staged_kind_of(&repo, &args, "src.txt"),
            Some(ChangeKind::Modified),
            "and the source's own edit still survives, regardless of diff.renames = {value:?}"
        );
    }
}
