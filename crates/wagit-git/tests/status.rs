use wagit_domain::types::DiffArgs;
mod support;

use support::{init_repo, run};
use wagit_domain::types::{ChangeKind, ConflictReason, DiffLine};
use wagit_git::status::status;

/// A repo with one path ("committed.txt") conflicting between `main` and a
/// merged-in `topic` branch, left unresolved (merge stops on conflict).
fn init_conflicted_repo() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "topic change"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nOURS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "main change"]);
    let status = std::process::Command::new("git")
        .args(["merge", "-q", "topic"])
        .current_dir(repo.path())
        .status()
        .expect("run git merge");
    assert!(!status.success(), "merge should conflict");
    repo
}

#[test]
fn clean_repo_has_no_changes() {
    let repo = init_repo();
    let (branch, untracked, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(branch.name, "main");
    assert_eq!(branch.upstream, None);
    assert_eq!((branch.ahead, branch.behind), (0, 0));
    assert_eq!(untracked, Vec::new());
    assert_eq!(unstaged, Vec::new());
    assert_eq!(staged, Vec::new());
}

#[test]
fn untracked_file_is_listed() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new_file.txt"), "hi\n").unwrap();

    let (_, untracked, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(untracked.len(), 1);
    assert_eq!(untracked[0].path, "new_file.txt");
    assert_eq!(untracked[0].kind, ChangeKind::Untracked);
    assert_eq!(unstaged, Vec::new());
    assert_eq!(staged, Vec::new());
}

#[test]
fn unstaged_modification_is_listed() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let (_, _, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(unstaged.len(), 1);
    assert_eq!(unstaged[0].path, "committed.txt");
    assert_eq!(unstaged[0].kind, ChangeKind::Modified);
    assert_eq!(
        unstaged[0].hunks[0].lines,
        vec![
            DiffLine::Context {
                text: "line1".into(),
                old_lineno: 1,
                new_lineno: 1
            },
            DiffLine::Del {
                text: "line2".into(),
                old_lineno: 2
            },
            DiffLine::Add {
                text: "CHANGED".into(),
                new_lineno: 2
            },
            DiffLine::Context {
                text: "line3".into(),
                old_lineno: 3,
                new_lineno: 3
            },
        ]
    );
    assert_eq!(staged, Vec::new());
}

#[test]
fn unstaged_deletion_is_listed() {
    let repo = init_repo();
    std::fs::remove_file(repo.path().join("committed.txt")).unwrap();

    let (_, _, unstaged, _) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(unstaged.len(), 1);
    assert_eq!(unstaged[0].path, "committed.txt");
    assert_eq!(unstaged[0].kind, ChangeKind::Deleted);
    assert_eq!(unstaged[0].hunks.len(), 1);
    assert!(
        unstaged[0].hunks[0]
            .lines
            .iter()
            .all(|l| matches!(l, DiffLine::Del { .. }))
    );
}

#[test]
fn staged_addition_is_listed() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new_file.txt"), "hi\n").unwrap();
    run(repo.path(), &["add", "new_file.txt"]);

    let (_, untracked, _, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(untracked, Vec::new());
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, "new_file.txt");
    assert_eq!(staged[0].kind, ChangeKind::Added);
    assert_eq!(
        staged[0].hunks[0].lines,
        vec![DiffLine::Add {
            text: "hi".into(),
            new_lineno: 1
        }]
    );
}

#[test]
fn staged_modification_is_listed() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let (_, _, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(unstaged, Vec::new());
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, "committed.txt");
    assert_eq!(staged[0].kind, ChangeKind::Modified);
    assert_eq!(
        staged[0].hunks[0].lines,
        vec![
            DiffLine::Context {
                text: "line1".into(),
                old_lineno: 1,
                new_lineno: 1
            },
            DiffLine::Del {
                text: "line2".into(),
                old_lineno: 2
            },
            DiffLine::Add {
                text: "CHANGED".into(),
                new_lineno: 2
            },
            DiffLine::Context {
                text: "line3".into(),
                old_lineno: 3,
                new_lineno: 3
            },
        ]
    );
}

#[test]
fn staged_deletion_is_listed() {
    let repo = init_repo();
    run(repo.path(), &["rm", "-q", "committed.txt"]);

    let (_, _, _, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, "committed.txt");
    assert_eq!(staged[0].kind, ChangeKind::Deleted);
    assert_eq!(staged[0].hunks.len(), 1);
    assert!(
        staged[0].hunks[0]
            .lines
            .iter()
            .all(|l| matches!(l, DiffLine::Del { .. }))
    );
}

#[test]
fn branch_reports_upstream_and_ahead_count() {
    let remote = init_repo();
    let repo_dir = tempfile::TempDir::new().unwrap();
    run(
        repo_dir.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    run(
        repo_dir.path(),
        &["config", "user.email", "test@example.com"],
    );
    run(repo_dir.path(), &["config", "user.name", "Test"]);
    run(repo_dir.path(), &["config", "pull.rebase", "false"]);
    run(
        repo_dir.path(),
        &["branch", "--set-upstream-to=origin/main", "main"],
    );

    std::fs::write(
        repo_dir.path().join("committed.txt"),
        "line1\nCHANGED\nline3\n",
    )
    .unwrap();
    run(
        repo_dir.path(),
        &["commit", "-q", "-am", "ahead of upstream"],
    );

    let (branch, ..) = status(&repo_handle(repo_dir.path())).expect("status");

    assert_eq!(branch.upstream.as_deref(), Some("origin/main"));
    assert_eq!((branch.ahead, branch.behind), (1, 0));
    assert_eq!(branch.head_summary.as_deref(), Some("ahead of upstream"));
    assert_eq!(branch.upstream_summary.as_deref(), Some("initial commit"));
    // No distinct push remote is configured, only the fetch upstream - so,
    // matching Magit's `magit-get-push-branch` (which never falls back to
    // the upstream the way git's own `@{push}` resolution does), push_remote
    // stays None rather than duplicating "origin/main".
    assert_eq!(branch.push_remote, None);
    assert_eq!(branch.push_summary, None);
}

#[test]
fn branch_reports_a_distinct_push_remote_when_explicitly_configured() {
    let remote = init_repo();
    let repo_dir = tempfile::TempDir::new().unwrap();
    run(
        repo_dir.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    run(
        repo_dir.path(),
        &["config", "user.email", "test@example.com"],
    );
    run(repo_dir.path(), &["config", "user.name", "Test"]);
    run(repo_dir.path(), &["config", "pull.rebase", "false"]);
    run(
        repo_dir.path(),
        &["branch", "--set-upstream-to=origin/main", "main"],
    );
    run(
        repo_dir.path(),
        &["config", "branch.main.pushRemote", "origin"],
    );

    let (branch, ..) = status(&repo_handle(repo_dir.path())).expect("status");

    assert_eq!(branch.push_remote.as_deref(), Some("origin/main"));
    assert_eq!(branch.push_summary.as_deref(), Some("initial commit"));
}

#[test]
fn branch_header_fields_are_none_without_upstream_or_push_remote() {
    let repo = init_repo();

    let (branch, ..) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(branch.head_summary.as_deref(), Some("initial commit"));
    assert_eq!(branch.upstream_summary, None);
    assert_eq!(branch.push_remote, None);
    assert_eq!(branch.push_summary, None);
}

#[test]
fn branch_tag_is_none_when_unreachable_and_set_once_tagged() {
    let repo = init_repo();

    let (branch, ..) = status(&repo_handle(repo.path())).expect("status");
    assert_eq!(branch.tag, None);

    // Lightweight, so this also covers `--tags` reaching a tag that is not
    // an object of its own.
    run(repo.path(), &["tag", "v1.0.0"]);
    let (branch, ..) = status(&repo_handle(repo.path())).expect("status");
    let tag = branch.tag.expect("a current tag");
    assert_eq!(tag.tag, "v1.0.0");
    assert_eq!(
        tag.commits_since, 0,
        "HEAD is on the tag, and magit prints no count there"
    );
}

#[test]
fn staged_pure_rename_is_listed_with_no_hunks() {
    let repo = init_repo();
    run(repo.path(), &["mv", "committed.txt", "renamed.txt"]);

    let (_, _, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(unstaged, Vec::new());
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, "renamed.txt");
    assert_eq!(staged[0].old_path.as_deref(), Some("committed.txt"));
    assert_eq!(staged[0].kind, ChangeKind::Renamed);
    assert_eq!(staged[0].hunks, Vec::new());
}

#[test]
fn staged_rename_with_modification_carries_a_hunk() {
    let repo = init_repo();
    run(repo.path(), &["mv", "committed.txt", "renamed.txt"]);
    std::fs::write(repo.path().join("renamed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "renamed.txt"]);

    let (_, _, _, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, "renamed.txt");
    assert_eq!(staged[0].old_path.as_deref(), Some("committed.txt"));
    assert_eq!(staged[0].kind, ChangeKind::Renamed);
    assert_eq!(
        staged[0].hunks[0].lines,
        vec![
            DiffLine::Context {
                text: "line1".into(),
                old_lineno: 1,
                new_lineno: 1
            },
            DiffLine::Del {
                text: "line2".into(),
                old_lineno: 2
            },
            DiffLine::Add {
                text: "CHANGED".into(),
                new_lineno: 2
            },
            DiffLine::Context {
                text: "line3".into(),
                old_lineno: 3,
                new_lineno: 3
            },
        ]
    );
}

/// Magit has no "Unmerged changes" section: a conflicted path is listed in
/// *both* Unstaged and Staged, because the worktree still has markers in it
/// and the index still holds three stages - two different facts about one
/// path. The Unstaged entry carries the diff; the Staged one is a bare row.
#[test]
fn a_conflicted_path_is_listed_in_both_unstaged_and_staged() {
    let repo = init_conflicted_repo();

    let (_, _, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(unstaged.len(), 1);
    assert_eq!(unstaged[0].path, "committed.txt");
    assert_eq!(
        unstaged[0].kind,
        ChangeKind::Conflict(ConflictReason::BothModified)
    );
    assert!(
        !unstaged[0].hunks.is_empty(),
        "the worktree side carries the combined diff"
    );

    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, "committed.txt");
    assert_eq!(
        staged[0].kind,
        ChangeKind::Conflict(ConflictReason::BothModified)
    );
    assert!(
        staged[0].hunks.is_empty(),
        "the index side is a bare row, as magit shows it"
    );
}

/// A path deleted on one side has no worktree content to diff, so it shows
/// up only under Staged.
#[test]
fn a_path_deleted_on_one_side_appears_only_under_staged() {
    let repo = init_repo();
    std::fs::write(repo.path().join("gone.txt"), "keep\n").unwrap();
    run(repo.path(), &["add", "gone.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add gone.txt"]);
    run(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::remove_file(repo.path().join("gone.txt")).unwrap();
    run(repo.path(), &["commit", "-q", "-am", "they deleted it"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("gone.txt"), "we changed it\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "we changed it"]);
    std::process::Command::new("git")
        .args(["merge", "other"])
        .current_dir(repo.path())
        .output()
        .unwrap();

    let (_, _, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert!(staged.iter().any(|e| e.path == "gone.txt"), "{staged:?}");
    assert!(
        !unstaged.iter().any(|e| e.path == "gone.txt"),
        "no worktree side to show: {unstaged:?}"
    );
}

/// A conflicted path gets git's *combined* diff, not a two-way one against
/// the "ours" blob. The old version rendered every marker and both
/// candidate versions as ordinary additions, which said nothing about
/// which side was which; the combined diff tags each region, which is what
/// lets the renderer colour ours, base and theirs differently.
#[test]
fn a_conflicted_paths_diff_labels_each_side_of_the_conflict() {
    use wagit_domain::types::ConflictPart;

    let repo = init_conflicted_repo();

    let (_, _, unstaged, _) = status(&repo_handle(repo.path())).expect("status");

    let labelled: Vec<(ConflictPart, &str)> = unstaged[0]
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter_map(|l| match l {
            DiffLine::Conflict { part, text, .. } => Some((*part, text.as_str())),
            _ => None,
        })
        .collect();

    assert!(
        labelled.contains(&(ConflictPart::OurHeading, "<<<<<<< HEAD")),
        "{labelled:?}"
    );
    assert!(
        labelled.iter().any(|(part, _)| *part == ConflictPart::Our),
        "our side is labelled: {labelled:?}"
    );
    assert!(
        labelled
            .iter()
            .any(|(part, text)| *part == ConflictPart::Their && *text == "THEIRS"),
        "{labelled:?}"
    );

    // And nothing is left masquerading as a plain addition.
    let added: Vec<&str> = unstaged[0]
        .hunks
        .iter()
        .flat_map(|h| &h.lines)
        .filter_map(|l| match l {
            DiffLine::Add { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        !added.contains(&"<<<<<<< HEAD"),
        "markers are not additions any more: {added:?}"
    );
}

#[test]
fn staging_a_conflicted_path_after_resolving_it_moves_it_out_of_unmerged() {
    let repo = init_conflicted_repo();
    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nRESOLVED\nline3\n",
    )
    .unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let (_, _, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert!(unstaged.is_empty());
    assert_eq!(staged.len(), 1);
    assert_eq!(staged[0].path, "committed.txt");
}

#[test]
fn unstaged_pure_rename_is_listed_with_no_hunks() {
    let repo = init_repo();
    std::fs::rename(
        repo.path().join("committed.txt"),
        repo.path().join("renamed.txt"),
    )
    .unwrap();

    let (_, _, unstaged, staged) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(staged, Vec::new());
    assert_eq!(unstaged.len(), 1);
    assert_eq!(unstaged[0].path, "renamed.txt");
    assert_eq!(unstaged[0].old_path.as_deref(), Some("committed.txt"));
    assert_eq!(unstaged[0].kind, ChangeKind::Renamed);
    assert_eq!(unstaged[0].hunks, Vec::new());
}

#[test]
fn unstaged_rename_with_modification_carries_a_hunk() {
    let repo = init_repo();
    std::fs::rename(
        repo.path().join("committed.txt"),
        repo.path().join("renamed.txt"),
    )
    .unwrap();
    std::fs::write(repo.path().join("renamed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let (_, _, unstaged, _) = status(&repo_handle(repo.path())).expect("status");

    assert_eq!(unstaged.len(), 1);
    assert_eq!(unstaged[0].path, "renamed.txt");
    assert_eq!(unstaged[0].old_path.as_deref(), Some("committed.txt"));
    assert_eq!(unstaged[0].kind, ChangeKind::Renamed);
    assert_eq!(
        unstaged[0].hunks[0].lines,
        vec![
            DiffLine::Context {
                text: "line1".into(),
                old_lineno: 1,
                new_lineno: 1
            },
            DiffLine::Del {
                text: "line2".into(),
                old_lineno: 2
            },
            DiffLine::Add {
                text: "CHANGED".into(),
                new_lineno: 2
            },
            DiffLine::Context {
                text: "line3".into(),
                old_lineno: 3,
                new_lineno: 3
            },
        ]
    );
}

fn repo_handle(path: &std::path::Path) -> wagit_git::Repository {
    wagit_git::Repository::open(path).expect("open repository")
}

/// magit's `RET` on the "Unstaged changes" header is `magit-diff-unstaged`
/// (worktree against index) and on "Staged changes" is `magit-diff-staged`
/// (index against HEAD). Both genuinely re-run the read, unlike the `d u`/
/// `d s` popup rows, which are served from the snapshot already on screen.
///
/// A path staged and then modified again appears in both, carrying
/// different content - which is what makes them two reads and not one.
#[test]
fn unstaged_and_staged_diffs_are_separate_live_reads() {
    let repo = init_repo();
    let handle = repo_handle(repo.path());

    std::fs::write(repo.path().join("committed.txt"), "staged-change\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "staged-change\nfurther-unstaged\n",
    )
    .unwrap();

    let unstaged =
        wagit_git::status::diff_unstaged(&handle, &DiffArgs::default()).expect("diff_unstaged");
    let staged =
        wagit_git::status::diff_staged(&handle, &DiffArgs::default()).expect("diff_staged");

    assert_eq!(
        unstaged.iter().map(|e| &e.path).collect::<Vec<_>>(),
        vec!["committed.txt"]
    );
    assert_eq!(
        staged.iter().map(|e| &e.path).collect::<Vec<_>>(),
        vec!["committed.txt"]
    );

    // The read is live: staging the rest empties the unstaged side without
    // anyone refreshing a snapshot.
    run(repo.path(), &["add", "committed.txt"]);
    assert!(
        wagit_git::status::diff_unstaged(&handle, &DiffArgs::default())
            .expect("diff_unstaged again")
            .is_empty(),
        "a second read reflects the new index, not the first read's answer"
    );
}
