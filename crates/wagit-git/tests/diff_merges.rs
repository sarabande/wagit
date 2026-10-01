//! `-X --diff-merges=` (#73): what each of magit's four settable values
//! actually shows for a merge commit's revision buffer.
//!
//! **The whole feature is about merge commits**, so every fixture here
//! builds one. The default - and what wagit did unconditionally before
//! this - is that a merge gets no diff at all, which is `git show`'s own
//! rule: with two parents there is no single "the" diff, and printing the
//! first-parent one would present the second parent's work as this
//! commit's.

mod support;

use support::{init_repo, run};

use wagit_domain::service::prelude::*;
use wagit_domain::types::{DiffArgs, DiffMerges};

fn args(mode: Option<DiffMerges>) -> DiffArgs {
    DiffArgs {
        diff_merges: mode,
        ..DiffArgs::default()
    }
}

fn write(repo: &std::path::Path, name: &str, text: &str) {
    std::fs::write(repo.join(name), text).expect("write file");
}

/// A merge whose result differs from *both* parents in one region and is
/// taken cleanly from the second parent in another - the only shape that
/// separates `combined` from `dense-combined`, which agree on everything
/// simpler.
///
/// Returns the repository and the merge commit's sha.
fn conflicted_merge() -> (tempfile::TempDir, String) {
    let repo = init_repo();
    let numbered: String = (1..=30).map(|i| format!("line{i}\n")).collect();
    write(repo.path(), "f.txt", &numbered);
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);

    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    let feature = numbered
        .replace("line3\n", "line3-FEAT\n")
        .replace("line25\n", "line25-FEAT-only\n");
    write(repo.path(), "f.txt", &feature);
    run(repo.path(), &["commit", "-q", "-am", "feature"]);

    run(repo.path(), &["checkout", "-q", "main"]);
    write(
        repo.path(),
        "f.txt",
        &numbered.replace("line3\n", "line3-MAIN\n"),
    );
    run(repo.path(), &["commit", "-q", "-am", "main"]);

    // Conflicts on line3; resolve by hand to something neither side has,
    // so both `-c` and `--cc` consider that hunk interesting.
    let _ = std::process::Command::new("git")
        .args(["merge", "--no-ff", "-m", "merge"])
        .arg("feature")
        .current_dir(repo.path())
        .output()
        .expect("merge");
    let resolved = feature
        .replace("line3-FEAT\n", "line3-RESOLVED\n")
        .replace("line25\n", "line25-FEAT-only\n");
    write(repo.path(), "f.txt", &resolved);
    run(repo.path(), &["add", "f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "merge"]);

    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("rev-parse");
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();
    assert_eq!(
        std::process::Command::new("git")
            .args(["rev-list", "--parents", "-n1", "HEAD"])
            .current_dir(repo.path())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout)
                .split_whitespace()
                .count())
            .expect("rev-list"),
        3,
        "the fixture must actually be a merge - two parents plus its own sha"
    );
    (repo, sha)
}

fn entries(
    repo: &std::path::Path,
    sha: &str,
    mode: Option<DiffMerges>,
) -> Vec<wagit_domain::types::FileEntry> {
    wagit_git::Repository::open(repo)
        .expect("open repository")
        .commit_detail(sha, &args(mode))
        .expect("commit_detail")
        .diff
}

/// The default, unchanged by this ticket: a merge shows nothing.
#[test]
fn an_unset_switch_leaves_a_merge_with_no_diff() {
    let (repo, sha) = conflicted_merge();
    assert!(entries(repo.path(), &sha, None).is_empty());
}

/// `[o]ff` is a *value*, not the absence of one - magit offers both, and
/// it is how a `first-parent` set earlier in the same popup is undone
/// without going through `[u]nspecified`. It produces the same empty
/// result, which is exactly why it needs a test of its own: nothing else
/// distinguishes "wagit modelled Off" from "wagit dropped it on the
/// floor and fell through to unset".
#[test]
fn off_shows_nothing_just_as_an_unset_switch_does() {
    let (repo, sha) = conflicted_merge();
    assert!(entries(repo.path(), &sha, Some(DiffMerges::Off)).is_empty());
}

/// `first-parent` is an ordinary two-way diff, so its rows carry no
/// conflict marker column at all - which is what tells it apart from the
/// combined pair rather than merely "it has some rows".
#[test]
fn first_parent_shows_an_ordinary_two_way_diff() {
    use wagit_domain::types::DiffLine;

    let (repo, sha) = conflicted_merge();
    let entries = entries(repo.path(), &sha, Some(DiffMerges::FirstParent));
    let entry = entries.iter().find(|e| e.path == "f.txt").expect("f.txt");
    let lines: Vec<&DiffLine> = entry.hunks.iter().flat_map(|h| h.lines.iter()).collect();

    assert!(
        lines
            .iter()
            .any(|l| matches!(l, DiffLine::Add { text, .. } if text.contains("line25-FEAT-only"))),
        "the second parent's own change is what a first-parent diff shows: {lines:?}"
    );
    assert!(
        !lines.iter().any(|l| matches!(l, DiffLine::Conflict { .. })),
        "a two-way diff has no per-parent marker column: {lines:?}"
    );
}

/// **`combined` and `dense-combined` differ per *hunk*, not per file**,
/// and this is the fixture that separates them: `-c` keeps the hunk whose
/// result matches the second parent exactly, `--cc` drops it. Checked
/// against real `git show` under both before being written as a test -
/// they agree on every simpler merge, so a fixture without the
/// cleanly-taken second region would pass for an implementation that
/// mapped both values to the same flag.
#[test]
fn dense_combined_drops_the_hunk_combined_keeps() {
    let (repo, sha) = conflicted_merge();

    let combined = entries(repo.path(), &sha, Some(DiffMerges::Combined));
    let dense = entries(repo.path(), &sha, Some(DiffMerges::DenseCombined));

    let hunks = |list: &[wagit_domain::types::FileEntry]| {
        list.iter()
            .find(|e| e.path == "f.txt")
            .map(|e| e.hunks.len())
            .unwrap_or(0)
    };

    assert_eq!(hunks(&combined), 2, "-c keeps both regions: {combined:?}");
    assert_eq!(
        hunks(&dense),
        1,
        "--cc drops the one taken cleanly from a parent: {dense:?}"
    );
}

/// A combined diff's rows carry one prefix column per parent, which is the
/// whole reason it is a different read rather than a flag - and what the
/// existing `combined.rs` parser was built to read.
#[test]
fn a_combined_diff_carries_one_marker_column_per_parent() {
    use wagit_domain::types::DiffLine;

    let (repo, sha) = conflicted_merge();
    let entries = entries(repo.path(), &sha, Some(DiffMerges::Combined));
    let entry = entries.iter().find(|e| e.path == "f.txt").expect("f.txt");
    let lines: Vec<&DiffLine> = entry.hunks.iter().flat_map(|h| h.lines.iter()).collect();

    assert!(
        lines
            .iter()
            .any(|l| matches!(l, DiffLine::Add { text, .. } if text.contains("line3-RESOLVED"))),
        "the resolved line is present: {lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| matches!(l, DiffLine::Del { text, .. } if text.contains("line3-MAIN")))
            && lines
                .iter()
                .any(|l| matches!(l, DiffLine::Del { text, .. } if text.contains("line3-FEAT"))),
        "both parents' versions appear, which a two-way diff cannot show: {lines:?}"
    );
}

/// **A first-parent merge diff can contain a rename**, which the first
/// cut of `combined::git_header_path` assumed away ("a merge diff renames
/// nothing") and a real `git show --diff-merges=first-parent` disproved:
/// `diff.renames` has been on by default since git 2.9, so the header
/// reads `diff --git a/old.txt b/new.txt` and the equal-halves
/// arithmetic that handles a path containing `" b/"` cannot apply. The
/// *new* name is the one wanted - it is the path the commit produced.
#[test]
fn a_renaming_first_parent_diff_is_listed_under_its_new_name() {
    let repo = init_repo();
    let body: String = (0..40).map(|i| format!("content line {i}\n")).collect();
    write(repo.path(), "old.txt", &body);
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);

    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    run(repo.path(), &["mv", "old.txt", "new.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "rename on feature"]);

    run(repo.path(), &["checkout", "-q", "main"]);
    write(repo.path(), "other.txt", "other\n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "main work"]);
    run(
        repo.path(),
        &["merge", "--no-ff", "-q", "-m", "merge", "feature"],
    );

    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("rev-parse");
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();

    let listed: Vec<String> = entries(repo.path(), &sha, Some(DiffMerges::FirstParent))
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    assert!(
        listed.contains(&"new.txt".to_string()),
        "the rename is listed under the name the merge produced: {listed:?}"
    );
    assert!(
        !listed.iter().any(|path| path.contains(" b/")),
        "and not under a half-parsed `a/old b/new`: {listed:?}"
    );
}

/// #90: a rename whose *new* path itself contains `" b/"` defeats the
/// header's last-`" b/"` fallback outright - `rfind` lands on the
/// separator inside the new path rather than the one git meant, and
/// truncates it. Checked against real git, not just the synthetic
/// fixture in `combined.rs`'s own unit tests: this is what a genuine
/// `git show --diff-merges=first-parent` produces for such a rename.
#[test]
fn a_renamed_new_path_containing_b_slash_is_listed_whole() {
    let repo = init_repo();
    let body: String = (0..40).map(|i| format!("content line {i}\n")).collect();
    write(repo.path(), "old.txt", &body);
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);

    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::create_dir(repo.path().join("foo b")).expect("mkdir");
    run(repo.path(), &["mv", "old.txt", "foo b/bar.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "rename on feature"]);

    run(repo.path(), &["checkout", "-q", "main"]);
    write(repo.path(), "other.txt", "other\n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "main work"]);
    run(
        repo.path(),
        &["merge", "--no-ff", "-q", "-m", "merge", "feature"],
    );

    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("rev-parse");
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();

    let listed: Vec<String> = entries(repo.path(), &sha, Some(DiffMerges::FirstParent))
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    assert!(
        listed.contains(&"foo b/bar.txt".to_string()),
        "the rename is listed under its whole new name: {listed:?}"
    );
}

/// **`kind` and `mode` are read off git's own header block, not
/// hardcoded** - the first cut set every entry to `Modified`/`Regular`
/// because every fixture that reached it was one. A `first-parent` merge
/// diff carries `new file mode`/`deleted file mode` like any other
/// two-way diff, and this repo has a recorded history of a hardcoded mode
/// here becoming silent corruption downstream: a revision buffer offers
/// `a`/`v`, so these values reach `patch_preamble`, whose `/dev/null`
/// side needs the mode line right or `git apply` fails - and for an
/// executable used to succeed while dropping the `+x`.
#[test]
fn a_first_parent_diff_reports_the_kind_and_mode_git_stated() {
    use wagit_domain::types::{ChangeKind, EntryMode};

    let repo = init_repo();
    write(repo.path(), "base.txt", "base\n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);

    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    write(repo.path(), "run.sh", "#!/bin/sh\necho hi\n");
    let mut perms = std::fs::metadata(repo.path().join("run.sh"))
        .expect("stat")
        .permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(repo.path().join("run.sh"), perms).expect("chmod");
    write(repo.path(), "doomed.txt", "gone\n");
    run(repo.path(), &["add", "-A"]);
    run(
        repo.path(),
        &["commit", "-q", "-m", "feature adds two files"],
    );

    run(repo.path(), &["checkout", "-q", "main"]);
    write(repo.path(), "m.txt", "m\n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "main work"]);
    run(
        repo.path(),
        &["merge", "--no-ff", "-q", "-m", "merge", "feature"],
    );
    // Now a *second* merge whose first-parent diff deletes a file.
    run(repo.path(), &["checkout", "-q", "-b", "cleanup"]);
    run(repo.path(), &["rm", "-q", "doomed.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "remove doomed"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(
        repo.path(),
        &["merge", "--no-ff", "-q", "-m", "merge cleanup", "cleanup"],
    );

    let sha = |rev: &str| {
        let out = std::process::Command::new("git")
            .args(["rev-parse", rev])
            .current_dir(repo.path())
            .output()
            .expect("rev-parse");
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };

    // The first merge brought in an executable as a new file.
    let added = entries(repo.path(), &sha("HEAD~1"), Some(DiffMerges::FirstParent));
    let run_sh = added
        .iter()
        .find(|e| e.path == "run.sh")
        .expect("run.sh is in the first merge's first-parent diff");
    assert_eq!(run_sh.kind, ChangeKind::Added, "{added:?}");
    assert_eq!(
        run_sh.mode,
        EntryMode::Executable,
        "the +x bit is git's, not a default: {added:?}"
    );

    // The second deleted one.
    let removed = entries(repo.path(), &sha("HEAD"), Some(DiffMerges::FirstParent));
    let doomed = removed
        .iter()
        .find(|e| e.path == "doomed.txt")
        .expect("doomed.txt is in the second merge's first-parent diff");
    assert_eq!(doomed.kind, ChangeKind::Deleted, "{removed:?}");
}

/// A non-merge ignores the switch entirely, exactly as git does - so
/// setting `-X` does not change what an ordinary commit's buffer shows.
#[test]
fn an_ordinary_commit_ignores_the_switch() {
    let repo = init_repo();
    write(repo.path(), "f.txt", "one\n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "only commit"]);
    let out = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("rev-parse");
    let sha = String::from_utf8_lossy(&out.stdout).trim().to_string();

    let plain = entries(repo.path(), &sha, None);
    assert!(!plain.is_empty(), "an ordinary commit has a diff");
    for mode in [
        DiffMerges::Off,
        DiffMerges::FirstParent,
        DiffMerges::Combined,
        DiffMerges::DenseCombined,
    ] {
        assert_eq!(
            entries(repo.path(), &sha, Some(mode)).len(),
            plain.len(),
            "{mode:?} changed a non-merge's diff"
        );
    }
}
