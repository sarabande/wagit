// What `diff.renames` does to wagit's rewrite tracking (#152, following
// #126's measurement).
//
// `tree_changes` used to pass `.options(|o| o.track_rewrites(Some(rewrites
// (args))))` unconditionally, which replaced whatever `diff.renames`
// resolved to with `Rewrites::default()` on every walk where neither `-M`
// nor `-C` was set. #126 measured that this was an override, not a follow
// - a no-op only on a machine that configures nothing, which is why it went
// unnoticed here (the reference machine's own global sets `diff.renames =
// copies`). #152 is fixing it: `track_rewrites` is now called only when a
// switch is actually set, so `Tree::changes()`'s own `gix::diff::Options::
// from_configuration` reading (gix-0.86.0/src/diff.rs:51) stands unless a
// switch overrides it - matching magit, which passes no `-M`/`-C` unless
// the switch is set and so shows whatever `git diff` resolves `diff.renames`
// to.
//
// These are the same four `diff.renames` values #126 measured, inverted:
// the walk now differs across them, and agrees with real `git diff`.

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_domain::types::{ChangeKind, DiffArgs};
use wagit_git::Repository;

/// A copy whose **source also changed**, plus a plain rename.
///
/// The source has to change: git draws copy sources from the set of
/// modified files, so an untouched source is reported as a plain addition
/// whatever `diff.renames` says - a fixture without that cannot tell the
/// configurations apart, and the first cut of this measurement could not.
fn copy_and_rename(renames: Option<&str>) -> tempfile::TempDir {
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
    run(repo, &["commit", "-q", "-m", "copy and rename"]);
    dir
}

fn kind_of(repo: &Repository, path: &str) -> Option<ChangeKind> {
    repo.diff_range("HEAD~1", "HEAD", &DiffArgs::default())
        .expect("diff_range")
        .into_iter()
        .find(|entry| entry.path == path)
        .map(|entry| entry.kind)
}

/// `git diff --no-ext-diff --name-status`'s own answer, the ground truth
/// every assertion below is checked against rather than a table copied from
/// the ticket - the same discipline the file's own header states.
fn git_name_status(dir: &tempfile::TempDir) -> String {
    let out = std::process::Command::new("git")
        .args(["diff", "--no-ext-diff", "--name-status", "HEAD~1", "HEAD"])
        .current_dir(dir.path())
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// **The walk now agrees with `git diff` across every `diff.renames`
/// spelling, where it used to agree with none of them but `unset`.**
///
/// Four values, not one, for the same reason the pre-fix version of this
/// test pinned all four: a fix that happened to match `git diff` at one
/// value could still be ignoring the variable, coincidentally landing on
/// the right answer the way `Rewrites::default()` used to. Measured
/// against `git diff` directly (`git_name_status`) rather than a
/// transcribed table, so a mistranscription cannot pass silently.
///
/// Real git's answers, checked by hand before writing this (`unset` here
/// still means "whatever the reference machine's `diff.renames` global resolves
/// to" - repo-local `--unset` does not detach from it, and the reference
/// machine's is `copies`, which is exactly why `unset` and `copies` below
/// read identically):
///
/// ```text
/// diff.renames  dst.txt        ren.txt/renamed.txt
/// unset         C100 (copy)    R100 (rename)
/// copies        C100 (copy)    R100 (rename)
/// true          A (not copy)   R100 (rename)
/// false         A (not copy)   D + A (not a rename)
/// ```
#[test]
fn the_walk_matches_git_across_every_diff_renames_value() {
    for (value, label) in [
        (None, "unset"),
        (Some("copies"), "copies"),
        (Some("true"), "true"),
        (Some("false"), "false"),
    ] {
        let dir = copy_and_rename(value);
        let status = git_name_status(&dir);
        let repo = Repository::open(dir.path()).expect("open");

        let git_saw_a_copy = status.contains("\tsrc.txt\tdst.txt");
        assert_eq!(
            kind_of(&repo, "dst.txt"),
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
                kind_of(&repo, "renamed.txt"),
                Some(ChangeKind::Renamed),
                "renamed.txt under diff.renames = {label}: git said {status:?}"
            );
        } else {
            assert_eq!(
                kind_of(&repo, "renamed.txt"),
                Some(ChangeKind::Added),
                "not a rename under diff.renames = {label}: git said {status:?}"
            );
            assert_eq!(
                kind_of(&repo, "ren.txt"),
                Some(ChangeKind::Deleted),
                "ren.txt stays a plain deletion under diff.renames = {label}: git said {status:?}"
            );
        }
    }
}

/// **A switch still overrides the reader's `diff.renames` outright**, on
/// every value - `-M`/`-C` are magit's own escape hatch from whatever the
/// repository configures, and #152 only changed what happens when neither
/// is set. `-C` here finds the copy regardless of a `false` configuration
/// that would otherwise suppress it.
#[test]
fn a_switch_still_overrides_diff_renames_on_every_value() {
    use wagit_domain::types::Similarity;

    for value in [None, Some("copies"), Some("true"), Some("false")] {
        let dir = copy_and_rename(value);
        let repo = Repository::open(dir.path()).expect("open");
        let args = DiffArgs {
            copies: Some(Similarity::Default),
            ..DiffArgs::default()
        };
        let entries = repo
            .diff_range("HEAD~1", "HEAD", &args)
            .expect("diff_range");
        let dst = entries
            .into_iter()
            .find(|e| e.path == "dst.txt")
            .expect("dst.txt in the diff");
        assert_eq!(
            dst.kind,
            ChangeKind::Copied,
            "-C found the copy regardless of diff.renames = {value:?}"
        );
    }
}
