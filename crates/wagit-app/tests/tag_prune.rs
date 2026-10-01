//! `t p`, `magit-tag-prune`: compare the local tags against a remote's and
//! offer each difference for deletion.
//!
//! Two questions rather than one, and each carries magit's `'noabort` -
//! declining the local deletion still asks about the remote one. That is
//! the whole reason this is a small state machine and not a confirmation.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn confirm_prompt(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => Some(prompt.to_string()),
        _ => None,
    }
}

fn status_message(app: &App) -> Option<String> {
    match app.view().status {
        wagit_view::StatusLine::Message(text) => Some(text.to_string()),
        _ => None,
    }
}

fn tags_in(repo: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["tag", "--list"])
        .current_dir(repo)
        .output()
        .expect("git tag");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// A repository and a bare remote, each holding a tag the other does not,
/// plus one they share.
fn repo_and_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );

    run(repo.path(), &["tag", "shared"]);
    run(repo.path(), &["tag", "only-there"]);
    run(repo.path(), &["push", "-q", "origin", "main", "--tags"]);
    // Now make the two disagree: one tag exists only here, and the one
    // pushed as `only-there` is deleted locally.
    run(repo.path(), &["tag", "only-here"]);
    run(repo.path(), &["tag", "-d", "only-there"]);
    (repo, remote)
}

/// Answers the remote picker with `origin`.
fn open_prune(driver: &mut TestDriver, app: &mut App) {
    driver.press(app, key('t'));
    driver.press(app, key('p'));
    for c in "origin".chars() {
        driver.press(app, key(c));
    }
    driver.press(app, Key::new(KeyCode::Enter));
}

/// Both questions answered yes: the local-only tag goes, and the
/// remote-only one is deleted there by a push of an empty refspec.
#[test]
fn pruning_both_ways_deletes_on_both_sides() {
    let (repo, remote) = repo_and_remote();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some("Delete only-here locally? (y or n)")
    );
    driver.press(&mut app, key('y'));

    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some("Delete only-there from remote? (y or n)")
    );
    driver.press(&mut app, key('y'));

    assert_eq!(tags_in(repo.path()), vec!["shared".to_string()]);
    assert_eq!(tags_in(remote.path()), vec!["shared".to_string()]);
}

/// `'noabort`: declining the first question does not end the command, it
/// asks the second one. The local tag survives; the remote one does not.
#[test]
fn declining_the_local_half_still_asks_about_the_remote_one() {
    let (repo, remote) = repo_and_remote();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    driver.press(&mut app, key('n'));

    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some("Delete only-there from remote? (y or n)"),
        "`n` answered the first question rather than cancelling"
    );
    driver.press(&mut app, key('y'));

    assert_eq!(
        tags_in(repo.path()),
        vec!["only-here".to_string(), "shared".into()],
        "kept locally"
    );
    assert_eq!(tags_in(remote.path()), vec!["shared".to_string()]);
}

/// Declining both is a command that ran and did nothing.
#[test]
fn declining_both_halves_changes_nothing() {
    let (repo, remote) = repo_and_remote();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    driver.press(&mut app, key('n'));
    driver.press(&mut app, key('n'));

    assert!(app.view().modal.is_none(), "and the command is over");
    assert_eq!(
        tags_in(repo.path()),
        vec!["only-here".to_string(), "shared".into()]
    );
    assert_eq!(
        tags_in(remote.path()),
        vec!["only-there".to_string(), "shared".into()]
    );
}

/// Esc still abandons the whole command, as `C-g` does in magit - which is
/// the difference between it and `n`.
#[test]
fn escaping_abandons_the_command() {
    let (repo, remote) = repo_and_remote();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    driver.press(&mut app, Key::new(KeyCode::Esc));

    assert!(app.view().modal.is_none());
    assert_eq!(
        tags_in(repo.path()),
        vec!["only-here".to_string(), "shared".into()]
    );
    assert_eq!(
        tags_in(remote.path()),
        vec!["only-there".to_string(), "shared".into()]
    );
}

/// Only one side differs, so only one question is asked - `magit-confirm`
/// with an empty list asks nothing and answers no.
#[test]
fn a_side_with_nothing_missing_is_not_asked_about() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["tag", "only-here"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);

    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some("Delete only-here locally? (y or n)")
    );
    driver.press(&mut app, key('y'));

    assert!(
        app.view().modal.is_none(),
        "the remote is missing nothing, so nothing is asked about it"
    );
    assert!(tags_in(repo.path()).is_empty());
}

/// Several on one side: magit's plural form, which counts rather than
/// naming them.
#[test]
fn several_tags_are_counted_rather_than_named() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["tag", "one"]);
    run(repo.path(), &["tag", "two"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);

    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some("Delete 2 tags locally? (y or n)")
    );
}

/// Magit's own `message` when the two lists agree, and no question at all.
#[test]
fn identical_tag_lists_say_so_and_ask_nothing() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["tag", "shared"]);
    run(repo.path(), &["push", "-q", "origin", "main", "--tags"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);

    assert!(app.view().modal.is_none());
    assert_eq!(
        status_message(&app).as_deref(),
        Some("Same tags exist locally and remotely")
    );
    assert_eq!(tags_in(repo.path()), vec!["shared".to_string()]);
}
