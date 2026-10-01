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
    let precedes = detail.precedes.expect("v2.0 contains it");
    assert_eq!(precedes.tag, "v2.0");
    assert!(detail.follows.is_none(), "nothing is tagged before it");
}

/// **The count is `magit-rev-diff-count`, not the `~N` `describe
/// --contains` prints** - and reading the suffix is the plausible wrong
/// answer this fixture exists to fail.
///
/// `magit-get-next-tag` (magit-git.el:2077) truncates the describe output
/// at the first `^`/`~` to get the *name*, throws the rest away, and asks
/// a second question for the number:
/// `(car (magit-rev-diff-count str rev))`, which is
/// `rev-list --count --left-right TAG...REV` - "the number of commits in
/// TAG but not in REV" per its own docstring. `~N` is a *first-parent
/// generation distance*, so anything merged in from the side is invisible
/// to it and the two disagree.
///
/// Here `describe --contains` says `v2.0~1` while magit says `2`, the
/// merged `feature work` being the commit the suffix cannot see. Dumped
/// from a live Magit 4.6.0 against this exact shape, not reasoned from
/// the elisp: `(magit-get-next-tag rev t)` => `("v2.0" 2)`.
#[test]
fn precedes_counts_commits_in_the_tag_not_in_the_rev() {
    let repo = repo_with_merge();
    run(repo.path(), &["tag", "v2.0"]);
    let main_work = sha(repo.path(), "HEAD~1");
    let service = Repository::open(repo.path()).expect("open repo");

    let detail = service
        .commit_detail(&main_work, &DiffArgs::default())
        .expect("commit_detail");

    let precedes = detail.precedes.expect("v2.0 contains it");
    assert_eq!(
        (precedes.tag.as_str(), precedes.commits_since),
        ("v2.0", 2),
        "the merge and the feature commit are both in v2.0 and not in this \
         rev; `describe --contains` reports the first-parent distance 1"
    );
}

/// A commit does not precede its own tag, so the line is dropped outright
/// rather than printed at distance 0 - `magit-get-next-tag`'s
/// `(unless (equal str (magit-get-current-tag rev)) ...)`.
///
/// Unchanged by #149 and untested before it: the count that ticket added
/// is read *after* this decision, so a version computing it first and
/// letting a `(v1.0 0)` through renders a line magit does not have.
#[test]
fn a_commit_does_not_precede_the_tag_that_is_on_it() {
    let repo = repo_with_merge();
    let service = Repository::open(repo.path()).expect("open repo");

    let tagged = service
        .commit_detail(&sha(repo.path(), "v1.0"), &DiffArgs::default())
        .expect("commit_detail");

    assert!(
        tagged.precedes.is_none(),
        "v1.0 is on this commit, not ahead of it - got {:?}",
        tagged.precedes
    );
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
        .diff_worktree(None, &DiffArgs::default())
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
            .diff_worktree(None, &DiffArgs::default())
            .expect("diff_worktree")
            .is_empty()
    );
}

/// `=g --show-signature` (#74): a commit signed with a throwaway ed25519
/// key, verified through a `gpg.program` wrapper script that points gpg
/// at a scratch keyring - set per *repository* (`git config gpg.program`
/// and `user.signingkey`), never through the process environment.
/// `support::init_repo`'s own doc comment already flags `std::env::
/// set_var` as a race with sibling tests spawning git; gpg's `GNUPGHOME`
/// is exactly that kind of process-wide state, and the wrapper sets it
/// only for the one gpg process it execs, the same way `core.editor` is
/// pinned per repository there instead of through `$EDITOR`.
fn signed_repo() -> tempfile::TempDir {
    let repo = init_repo();
    let keyhome = repo.path().join(".gpg-test-home");
    std::fs::create_dir(&keyhome).expect("create gpg homedir");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&keyhome, std::fs::Permissions::from_mode(0o700))
            .expect("chmod gpg homedir");
    }
    let batch = repo.path().join("genkey.batch");
    std::fs::write(
        &batch,
        "%no-protection\n\
         Key-Type: EDDSA\n\
         Key-Curve: ed25519\n\
         Key-Usage: sign\n\
         Name-Real: Wagit Test\n\
         Name-Email: wagit-test@example.com\n\
         Expire-Date: 0\n\
         %commit\n",
    )
    .expect("write gpg batch file");
    let status = std::process::Command::new("gpg")
        .env("GNUPGHOME", &keyhome)
        .args(["--batch", "--generate-key", batch.to_str().unwrap()])
        .status()
        .expect("run gpg --generate-key");
    assert!(status.success(), "gpg --generate-key failed");

    let listing = std::process::Command::new("gpg")
        .env("GNUPGHOME", &keyhome)
        .args(["--list-secret-keys", "--with-colons"])
        .output()
        .expect("list secret keys");
    // A `fpr` record is `fpr:::::::::<fingerprint>:` - the fingerprint is
    // the last non-empty field, not the first one after the prefix (which
    // is one of eight empty fields gpg's colon format carries ahead of
    // it). Checked against real `gpg --with-colons` output, not assumed.
    let fingerprint = String::from_utf8_lossy(&listing.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("fpr:"))
        .and_then(|rest| rest.rsplit(':').find(|field| !field.is_empty()))
        .expect("a fingerprint in gpg's --with-colons output")
        .to_string();

    let wrapper = repo.path().join("gpg-wrapper.sh");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec env GNUPGHOME=\"{}\" gpg \"$@\"\n",
            keyhome.display()
        ),
    )
    .expect("write gpg wrapper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755))
            .expect("chmod gpg wrapper");
    }

    run(
        repo.path(),
        &["config", "gpg.program", wrapper.to_str().unwrap()],
    );
    run(repo.path(), &["config", "user.signingkey", &fingerprint]);
    repo
}

#[test]
fn a_signed_commits_verification_text_is_reported() {
    let repo = signed_repo();
    std::fs::write(repo.path().join("f"), "x\n").unwrap();
    run(repo.path(), &["add", "f"]);
    run(repo.path(), &["commit", "-q", "-S", "-m", "signed commit"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let args = DiffArgs {
        show_signature: true,
        ..DiffArgs::default()
    };
    let detail = service
        .commit_detail(&sha(repo.path(), "HEAD"), &args)
        .expect("commit_detail");

    let block = detail.signature.expect("a signature block");
    assert!(
        block.heading.starts_with("gpg: Good signature from"),
        "{block:?}"
    );
    assert!(
        block
            .lines
            .iter()
            .any(|line| line.starts_with("gpg: Signature made")),
        "the raw gpg lines are kept for the folded body: {block:?}"
    );
}

/// The switch off is the default (`DiffArgs::default()`), and it means no
/// second shell-out at all - a signed commit's `signature` stays `None`
/// unless `=g` actually asked for it.
#[test]
fn show_signature_off_reports_no_signature_even_for_a_signed_commit() {
    let repo = signed_repo();
    std::fs::write(repo.path().join("f"), "x\n").unwrap();
    run(repo.path(), &["add", "f"]);
    run(repo.path(), &["commit", "-q", "-S", "-m", "signed commit"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let detail = service
        .commit_detail(&sha(repo.path(), "HEAD"), &DiffArgs::default())
        .expect("commit_detail");

    assert_eq!(detail.signature, None);
}

/// An unsigned commit needs no gpg key at all to prove: git 2.55 prints
/// nothing under `--show-signature` when there is nothing to verify, so
/// `signature` stays `None` even with the switch on.
#[test]
fn an_unsigned_commit_reports_no_signature_even_when_asked_for() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    let args = DiffArgs {
        show_signature: true,
        ..DiffArgs::default()
    };
    let detail = service
        .commit_detail(&sha(repo.path(), "HEAD"), &args)
        .expect("commit_detail");

    assert_eq!(detail.signature, None);
}
