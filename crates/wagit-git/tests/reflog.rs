//! The reflog read, against a real repository - `magit-reflog-mode`'s own
//! `git reflog show --format=%h%x00%aN%x00%gd%x00%gs --date=raw`.
//!
//! Here rather than against the domain's fake because what is being
//! checked is git's output and how it is cut up: which action git records
//! for an amend, what `%gd` holds under `--date=raw`, and what happens to
//! a row that format cannot fill.

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn service(path: &std::path::Path) -> Repository {
    Repository::open(path).expect("open repo")
}

/// The whole shape in one read: newest first, one entry per recorded
/// action, each carrying the action column magit prints and the message
/// after it.
#[test]
fn a_reflog_reads_newest_first_with_an_action_per_row() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["reset", "-q", "--hard", "HEAD~1"]);

    let entries = service(repo.path())
        .reflog_entries("HEAD", Some(256))
        .expect("reflog");

    let rows: Vec<(&str, &str)> = entries
        .iter()
        .map(|entry| (entry.action.as_str(), entry.summary.as_str()))
        .collect();
    assert_eq!(
        rows,
        vec![
            ("reset", "moving to HEAD~1"),
            ("checkout", "moving from topic to main"),
            ("checkout", "moving from main to topic"),
            ("commit", "second commit"),
            ("initial", "initial commit"),
        ]
    );
}

/// `%gd` is asked for because of its payload: `--date=raw` puts
/// `<seconds> <timezone>` inside the `@{...}`, and that is the only
/// timestamp this format carries. The seconds are what the margin needs.
#[test]
fn each_row_carries_the_seconds_out_of_the_selectors_payload() {
    let repo = init_repo();
    let entries = service(repo.path())
        .reflog_entries("HEAD", Some(256))
        .expect("reflog");

    let entry = entries.first().expect("the initial commit");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    assert!(
        (now - entry.date).abs() < 60 * 60,
        "a timestamp from just now, not a parsed-away zero: {}",
        entry.date
    );
    assert_eq!(entry.author, "Test", "%aN, for the margin");
    assert!(!entry.sha.is_empty());
}

/// The limit is `-n`, magit's `magit-reflog-limit` - it ships 256, and the
/// buffer's own `+`/`-` change it.
#[test]
fn the_limit_bounds_how_many_rows_come_back() {
    let repo = init_repo();
    for n in ["two", "three"] {
        std::fs::write(repo.path().join("committed.txt"), n).unwrap();
        run(repo.path(), &["commit", "-q", "-am", n]);
    }

    let entries = service(repo.path())
        .reflog_entries("HEAD", Some(2))
        .expect("reflog");
    assert_eq!(entries.len(), 2);
}

/// `None` omits `-n` entirely rather than passing a sentinel - `=`'s
/// unlimited (#165) - and `git reflog show` with none shows the whole
/// reflog. A small fixture alone cannot prove this: `Some(256)` and
/// `None` return the identical count under 256 entries, so a version that
/// silently defaulted an unset limit to 256 would pass just as well.
#[test]
fn no_limit_returns_every_entry() {
    let repo = init_repo();
    for n in ["two", "three"] {
        std::fs::write(repo.path().join("committed.txt"), n).unwrap();
        run(repo.path(), &["commit", "-q", "-am", n]);
    }

    let bounded = service(repo.path())
        .reflog_entries("HEAD", Some(2))
        .expect("reflog");
    let unbounded = service(repo.path())
        .reflog_entries("HEAD", None)
        .expect("reflog");

    assert_eq!(bounded.len(), 2);
    assert_eq!(unbounded.len(), 3, "the initial commit plus both new ones");
}

/// **`None` really is unlimited, not a hidden 256** - `-n` is left out of
/// the argv rather than defaulted, which no fixture under 256 commits can
/// see. `an_unset_limit_omits_n_rather_than_defaulting_to_256`
/// (`log.rs`) is the identical claim for the log buffer's own read; this
/// is the reflog's.
#[test]
fn an_unset_limit_omits_n_rather_than_defaulting_to_256() {
    let repo = init_repo();
    // 300 in total, counting `init_repo`'s own commit - far enough past
    // 256 that "omitted" and "defaulted to 256" cannot be confused.
    // Empty commits, so this costs a couple of seconds rather than
    // minutes.
    for n in 2..=300 {
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", &format!("c{n}")],
        );
    }

    let bounded = service(repo.path())
        .reflog_entries("HEAD", Some(256))
        .expect("reflog");
    let unbounded = service(repo.path())
        .reflog_entries("HEAD", None)
        .expect("reflog");

    assert_eq!(
        bounded.len(),
        256,
        "the control: -n256 really does cut at 256"
    );
    assert_eq!(unbounded.len(), 300, "every one of the 300 moves of HEAD");
}

/// A branch has a log of its own from the moment it exists: `git branch`
/// records `branch: Created from <start>`, which is what `l O` opens on a
/// branch nobody has moved yet. (Assumed empty when this test was first
/// written; git says otherwise.)
#[test]
fn a_fresh_branch_starts_with_its_own_creation() {
    let repo = init_repo();
    run(repo.path(), &["branch", "untouched"]);

    let entries = service(repo.path())
        .reflog_entries("untouched", Some(256))
        .expect("reflog");
    let rows: Vec<(&str, &str)> = entries
        .iter()
        .map(|entry| (entry.action.as_str(), entry.summary.as_str()))
        .collect();
    assert_eq!(rows, vec![("branch", "Created from main")]);
}
