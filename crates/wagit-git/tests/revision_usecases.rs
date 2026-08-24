use wagit_domain::types::DiffArgs;
// What `commit_detail` reports for a real commit - the data behind magit's
// revision buffer (`RET` on a commit). Every expectation here was read off
// a real Doom Magit revision buffer, dumped as plain text rather than
// recalled: which lines appear, which are omitted when empty, and
// whether remote-tracking branches count.

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn sha(repo: &std::path::Path, rev: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", rev])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A branch, a commit on it, and a no-fast-forward merge back into main -
/// the shape that exercises two parents at once.
fn repo_with_merge() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("feature.txt"), "f\n").unwrap();
    run(repo.path(), &["add", "feature.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "feature work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("main.txt"), "m\n").unwrap();
    run(repo.path(), &["add", "main.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "main work"]);
    run(
        repo.path(),
        &[
            "merge",
            "-q",
            "--no-ff",
            "feature",
            "-m",
            "Merge branch 'feature'",
        ],
    );
    repo
}

#[test]
fn the_identity_fields_come_from_the_commit_itself() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "-am",
            "a summary line\n\na body paragraph\nover two lines\n",
        ],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    let detail = service
        .commit_detail(&sha(repo.path(), "HEAD"), &DiffArgs::default())
        .expect("commit_detail");

    assert_eq!(
        detail.sha.len(),
        40,
        "magit prints the hash in full here, not abbreviated"
    );
    assert_eq!(detail.author.name, "Test");
    assert_eq!(detail.author.email, "test@example.com");
    assert_eq!(detail.committer.name, "Test");
    let git_date = std::process::Command::new("git")
        .args(["show", "-s", "--format=%ad", "HEAD"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(
        detail.author.date,
        String::from_utf8_lossy(&git_date.stdout).trim(),
        "the date is formatted exactly as git's own default does it"
    );
    assert_eq!(
        detail.message, "a summary line\n\na body paragraph\nover two lines",
        "the whole message, not just the summary a log row shows"
    );
    assert_eq!(detail.diff.len(), 1, "and its diff");
}

#[test]
fn a_merge_commit_lists_both_parents_and_has_no_diff_of_its_own() {
    let repo = repo_with_merge();
    let service = Repository::open(repo.path()).expect("open repo");

    let detail = service
        .commit_detail(&sha(repo.path(), "HEAD"), &DiffArgs::default())
        .expect("commit_detail");

    let summaries: Vec<&str> = detail.parents.iter().map(|p| p.summary.as_str()).collect();
    assert_eq!(
        summaries,
        vec!["main work", "feature work"],
        "first parent first, as git orders them"
    );
    assert!(
        detail.parents.iter().all(|p| p.sha.len() < 40),
        "parents are abbreviated, as magit shows them"
    );
    assert!(
        detail.diff.is_empty(),
        "a merge's own diff is empty - magit renders that as (empty)"
    );
}

/// Magit lists local branches only, and omits the line entirely when the
/// answer is empty.
#[test]
fn merged_and_contained_report_local_branches_and_nothing_else() {
    let repo = repo_with_merge();
    let bare = tempfile::TempDir::new().unwrap();
    run(bare.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", bare.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let merge = service
        .commit_detail(&sha(repo.path(), "HEAD"), &DiffArgs::default())
        .expect("commit_detail");
    assert_eq!(
        merge.merged,
        vec!["feature", "main"],
        "both branch tips are ancestors of the merge"
    );
    assert_eq!(
        merge.contained,
        vec!["main"],
        "only main contains the merge itself"
    );
    assert!(
        merge.refs.contains(&"origin/main".to_string()),
        "the refs line does show remotes: {:?}",
        merge.refs
    );

    let first = service
        .commit_detail(&sha(repo.path(), "v1.0"), &DiffArgs::default())
        .expect("commit_detail");
    assert!(
        first.merged.is_empty(),
        "no branch tip is an ancestor of the first commit"
    );
    assert_eq!(
        first.contained,
        vec!["feature", "main"],
        "but both branches contain it"
    );
}

#[test]
fn follows_names_the_nearest_earlier_tag_and_the_distance_to_it() {
    let repo = repo_with_merge();
    let service = Repository::open(repo.path()).expect("open repo");

    let tagged = service
        .commit_detail(&sha(repo.path(), "v1.0"), &DiffArgs::default())
        .expect("commit_detail");
    let follows = tagged
        .follows
        .expect("the tagged commit follows its own tag");
    assert_eq!(
        (follows.tag.as_str(), follows.commits_since),
        ("v1.0", 0),
        "0 means the tag is on it"
    );

    let merge = service
        .commit_detail(&sha(repo.path(), "HEAD"), &DiffArgs::default())
        .expect("commit_detail");
    let follows = merge.follows.expect("the merge follows v1.0");
    assert_eq!(
        (follows.tag.as_str(), follows.commits_since),
        ("v1.0", 3),
        "three commits on from the tag"
    );
}

#[test]
fn precedes_names_the_nearest_later_tag() {
    let repo = init_repo();
    let first = sha(repo.path(), "HEAD");
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);
    run(repo.path(), &["tag", "v2.0"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let detail = service
        .commit_detail(&first, &DiffArgs::default())
        .expect("commit_detail");
    assert_eq!(detail.precedes.as_deref(), Some("v2.0"));
    assert!(detail.follows.is_none(), "nothing is tagged before it");
}

// ---- the diff popup's reads: a range, and the worktree ----

/// `d r`: any two revisions, which is what magit's `Diff range` asks for.
#[test]
fn a_range_diff_reports_what_changed_between_two_revisions() {
    let repo = init_repo();
    let first = sha(repo.path(), "HEAD");
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);
    std::fs::write(repo.path().join("added.txt"), "new\n").unwrap();
    run(repo.path(), &["add", "added.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "third"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let files = service
        .diff_range(&first, "HEAD", &DiffArgs::default())
        .expect("diff_range");

    let paths: Vec<&str> = files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(
        paths,
        vec!["added.txt", "committed.txt"],
        "both commits' worth of change"
    );

    // And it is directional, as `git diff a b` is.
    let reversed = service
        .diff_range("HEAD", &first, &DiffArgs::default())
        .expect("diff_range");
    let kinds: Vec<_> = reversed.iter().map(|f| f.kind).collect();
    assert!(
        kinds.contains(&wagit_domain::types::ChangeKind::Deleted),
        "reversed, the added file reads as deleted: {kinds:?}"
    );
}

/// `d w`: HEAD against the worktree - staged *and* unstaged in one diff,
/// which is what makes it different from the status buffer's two sections.
#[test]
fn a_worktree_diff_combines_staged_and_unstaged_change() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nSTAGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nSTAGED\nWORKTREE\n",
    )
    .unwrap();
    let service = Repository::open(repo.path()).expect("open repo");

    let files = service
        .diff_worktree(&DiffArgs::default())
        .expect("diff_worktree");

    assert_eq!(files.len(), 1, "one path, one entry - not one per section");
    let text: String = files[0]
        .hunks
        .iter()
        .flat_map(|hunk| hunk.lines.iter())
        .map(|line| format!("{line:?}"))
        .collect();
    assert!(
        text.contains("STAGED"),
        "the staged change is in it: {text}"
    );
    assert!(
        text.contains("WORKTREE"),
        "and the unstaged one too: {text}"
    );
}

/// An untracked file is not part of `git diff HEAD`, and magit's worktree
/// diff doesn't invent it.
#[test]
fn a_worktree_diff_leaves_untracked_files_out() {
    let repo = init_repo();
    std::fs::write(repo.path().join("untracked.txt"), "nobody asked\n").unwrap();
    let service = Repository::open(repo.path()).expect("open repo");

    assert!(
        service
            .diff_worktree(&DiffArgs::default())
            .expect("diff_worktree")
            .is_empty()
    );
}
