//! `l`'s `-h`, magit's `++header` - the block of body, notes, `Author:`
//! and `Committer:` drawn under each log entry.
//!
//! Every expectation here comes from a dumped magit log buffer over a
//! repository of this exact shape (a commit with a body, one with a note,
//! one with a committer who is not the author), not from reading the
//! format string. Two of them are the sort a reading would have got
//! wrong: the blank-line placement, which `%+b`/`%+N`'s "newline only if
//! non-empty" decides, and the fact that a commit stays a **leaf** with
//! the block on.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

/// The three cases magit was dumped over, oldest first: a body, a note,
/// and a committer distinct from the author.
fn repo_with_header_material() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f"), "one\n").expect("write");
    run(repo.path(), &["add", "f"]);
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "-m",
            "first subject",
            "-m",
            "a body line\nand a second one",
        ],
    );

    std::fs::write(repo.path().join("f"), "two\n").expect("write");
    run(
        repo.path(),
        &["commit", "-qam", "second subject with no body"],
    );
    run(repo.path(), &["notes", "add", "-m", "a note on this one"]);

    std::fs::write(repo.path().join("f"), "three\n").expect("write");
    let committed = std::process::Command::new("git")
        .args(["commit", "-qam", "third, committed by someone else"])
        .env("GIT_COMMITTER_NAME", "Other Person")
        .env("GIT_COMMITTER_EMAIL", "other@example.com")
        .current_dir(repo.path())
        .status()
        .expect("run git commit");
    assert!(committed.success());
    repo
}

/// `l`, toggle `-h`, then `l` again to open the buffer.
fn log_with_header(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    app.open_log_menu();
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('h'));
    driver.press(&mut app, Key::char('l'));
    (app, driver)
}

/// Every row's text, headers included, so ordering and blank lines are
/// visible rather than filtered away.
fn header_texts(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Commit { summary, .. } => Some(format!("commit: {summary}")),
            Node::HeaderLine { text, .. } => Some(format!("header: {text}")),
            Node::GraphLine { .. } => Some("blank".to_string()),
            _ => None,
        })
        .collect()
}

/// **The blank-line placement is the whole of `%+b`/`%+N`.** Each emits a
/// newline *before* its field and nothing at all when the field is empty,
/// so a commit with neither reads `blank / Author / Committer` rather
/// than carrying two stray blanks - and one with a body or a note gets a
/// blank *after* it, from the field's own trailing newline meeting the
/// format's next one.
#[test]
fn each_entry_carries_its_body_notes_author_and_committer() {
    let repo = repo_with_header_material();
    let (mut app, mut driver) = log_with_header(repo.path());
    let rows = header_texts(&app);

    let third = rows
        .iter()
        .position(|r| r.contains("third, committed"))
        .expect("the newest commit");
    assert_eq!(
        &rows[third..third + 3],
        &[
            "commit: third, committed by someone else".to_string(),
            "blank".to_string(),
            "header: Author:    Test <test@example.com>".to_string(),
        ],
        "no body and no notes: one blank, then straight to Author"
    );
    assert_eq!(
        rows[third + 3],
        "header: Committer: Other Person <other@example.com>",
        "the committer is read separately from the author, not assumed equal"
    );

    let second = rows
        .iter()
        .position(|r| r.contains("second subject"))
        .expect("the middle commit");
    assert_eq!(
        &rows[second..second + 4],
        &[
            "commit: second subject with no body".to_string(),
            "blank".to_string(),
            "header: a note on this one".to_string(),
            "blank".to_string(),
        ],
        "a note, and a blank after it before Author"
    );

    let first = rows
        .iter()
        .position(|r| r.contains("first subject"))
        .expect("the oldest commit");
    assert_eq!(
        &rows[first..first + 5],
        &[
            "commit: first subject".to_string(),
            "blank".to_string(),
            "header: a body line".to_string(),
            "header: and a second one".to_string(),
            "blank".to_string(),
        ],
        "a multi-line body arrives one row per line, then a blank"
    );
}

/// Off by default, and nothing is drawn - the row set is exactly what a
/// log without the switch has always been.
#[test]
fn without_the_switch_no_header_rows_are_drawn() {
    let repo = repo_with_header_material();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log_menu();
    driver.press(&mut app, Key::char('l'));

    assert!(
        !app.nodes()
            .iter()
            .any(|n| matches!(n, Node::HeaderLine { .. })),
        "{:?}",
        header_texts(&app)
    );
}

/// **A commit stays a leaf.** wagit's log rows have no children and `TAB`
/// on one does nothing, which is magit's own behaviour (no washer,
/// `children: 0`) and a documented invariant here - the row this switch
/// draws could plausibly have broken it, so it was checked against a real
/// magit buffer before being built: with `++header` on, a commit section
/// still reports `children: 0` and no content, and `magit-section-toggle`
/// there changes nothing.
///
/// A *guard* rather than a behaviour test, and named as one: no mutation
/// of the change that introduced it can kill this, because nothing in the
/// outline makes a commit a parent. It exists for the change that would.
#[test]
fn the_header_block_does_not_make_a_commit_foldable() {
    let repo = repo_with_header_material();
    let (mut app, mut driver) = log_with_header(repo.path());
    let before = header_texts(&app);

    // Point starts on the newest commit; `TAB` is `magit-section-toggle`.
    driver.press(&mut app, Key::new(KeyCode::Tab));

    assert_eq!(header_texts(&app), before, "TAB folded something away");
}

/// `n` steps commit to commit over the block, as it does over a fork/join
/// line: magit draws both inside the commit's *heading* region rather
/// than as a section of their own.
#[test]
fn section_navigation_steps_over_the_header_block() {
    let repo = repo_with_header_material();
    let (mut app, mut driver) = log_with_header(repo.path());

    let summary_at = |app: &App| match &app.nodes()[app.selected().expect("a cursor")] {
        Node::Commit { summary, .. } => Some(summary.clone()),
        other => panic!("cursor landed on {other:?}"),
    };
    assert_eq!(
        summary_at(&app).as_deref(),
        Some("third, committed by someone else")
    );

    driver.press(&mut app, Key::char('n'));
    assert_eq!(
        summary_at(&app).as_deref(),
        Some("second subject with no body"),
        "straight to the next commit, over four header rows"
    );
}
