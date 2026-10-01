//! `t r`, `magit-tag-release`: a release tag for `HEAD`, named from the
//! commit's own subject where it says so and from the previous release
//! tag's spelling either way.
//!
//! Three cases, and only one of them asks nothing - which is why the row
//! hands a tag back to the session instead of running from the popup.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::{Header, ModalView};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

/// What the prompt is asking and what it opens holding.
fn prompt(app: &App) -> Option<(String, String)> {
    match app.view().modal {
        Some(ModalView::Input { prompt, typed, .. }) => {
            Some((prompt.to_string(), typed.to_string()))
        }
        _ => None,
    }
}

fn tags(repo: &std::path::Path) -> Vec<String> {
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

fn commit(repo: &std::path::Path, subject: &str) {
    std::fs::write(repo.join("committed.txt"), format!("{subject}\n")).expect("write");
    run(repo, &["commit", "-q", "-am", subject]);
}

/// The case that asks nothing: `HEAD` is a release commit
/// (`magit-release-commit-regexp`) and a previous release tag says how a
/// tag is spelled here, so magit composes the name itself.
#[test]
fn a_release_commit_is_tagged_without_a_question() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    commit(repo.path(), "Release version 1.1");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));

    assert!(app.view().modal.is_none(), "nothing left to ask");
    assert_eq!(tags(repo.path()), vec!["v1.0".to_string(), "v1.1".into()]);
}

/// Magit's process sentinel opens the refs buffer once `git tag` exits, so
/// a release lands you looking at the refs rather than back in status.
#[test]
fn tagging_a_release_leaves_the_refs_buffer_showing() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    commit(repo.path(), "Release version 1.1");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));

    assert!(
        matches!(app.view().header, Header::Log { subject } if subject == "HEAD"),
        "the refs buffer, focused on HEAD"
    );
}

/// The prefix is the previous tag's, not a house style: a repository that
/// tags `release-1.0` gets `release-1.1`.
#[test]
fn the_new_tag_is_spelled_like_the_previous_one() {
    let repo = init_repo();
    run(repo.path(), &["tag", "release-1.0"]);
    commit(repo.path(), "Release version 1.1");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));

    assert!(tags(repo.path()).contains(&"release-1.1".to_string()));
}

/// The previous release is the *highest* version, not the newest tag:
/// magit sorts them with `version-list-<`, so a patch tagged after a minor
/// one does not become the base.
#[test]
fn the_previous_release_is_the_highest_version_not_the_latest_tag() {
    let repo = init_repo();
    // The two candidates carry *different* prefixes, so which one the sort
    // picks is visible in the name: `v1.10` is the higher version and the
    // later-tagged `release-1.9` is the more recent tag.
    run(repo.path(), &["tag", "v1.10"]);
    commit(repo.path(), "in between");
    run(repo.path(), &["tag", "release-1.9"]);
    commit(repo.path(), "Release version 2.0");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));

    assert!(
        tags(repo.path()).contains(&"v2.0".to_string()),
        "spelled like v1.10, not like release-1.9: {:?}",
        tags(repo.path())
    );
}

/// Without a release commit, magit asks - offering the previous tag for
/// editing, and naming it in the question.
#[test]
fn without_a_release_commit_the_previous_tag_is_offered_for_editing() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    commit(repo.path(), "an ordinary commit");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));

    let (prompt, typed) = prompt(&app).expect("a prompt");
    assert!(
        prompt.starts_with("Create release tag (previous was v1.0)"),
        "{prompt}"
    );
    assert_eq!(typed, "v1.0", "opened holding the previous tag");

    // Editing it into the new one and confirming.
    driver.press(&mut app, Key::new(KeyCode::Backspace));
    type_text(&mut driver, &mut app, "1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(tags(repo.path()).contains(&"v1.1".to_string()));
}

/// The first release is always asked about - magit forces even a
/// version-carrying commit through a prompt there, so the format gets
/// reviewed once - and the offered name gains a `v`.
#[test]
fn the_first_release_tag_is_asked_about_and_gains_a_v() {
    let repo = init_repo();
    commit(repo.path(), "Release version 1.0");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));

    let (prompt, typed) = prompt(&app).expect("a prompt");
    assert!(prompt.starts_with("Create first release tag"), "{prompt}");
    assert_eq!(typed, "v1.0");

    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(tags(repo.path()), vec!["v1.0".to_string()]);
}

/// Escaping the prompt tags nothing.
#[test]
fn cancelling_the_prompt_creates_no_tag() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    commit(repo.path(), "an ordinary commit");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, Key::new(KeyCode::Esc));

    assert!(app.view().modal.is_none());
    assert_eq!(tags(repo.path()), vec!["v1.0".to_string()]);
}

/// `magit-tag-release` passes the popup's own arguments to `git tag`, and
/// `-f` is the one of the five wagit runs - so a release tag can move an
/// existing one.
#[test]
fn the_force_switch_moves_an_existing_release_tag() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    commit(repo.path(), "Release version 1.1");
    run(repo.path(), &["tag", "v1.1"]);
    // A second commit with the same subject, so the tag magit composes is
    // `v1.1` again - the name that already exists.
    std::fs::write(repo.path().join("second.txt"), "again\n").expect("write");
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "Release version 1.1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('r'));

    let tagged = std::process::Command::new("git")
        .args(["rev-parse", "v1.1"])
        .current_dir(repo.path())
        .output()
        .expect("git rev-parse");
    let head = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("git rev-parse");
    assert_eq!(
        String::from_utf8_lossy(&tagged.stdout),
        String::from_utf8_lossy(&head.stdout),
        "the tag moved to HEAD"
    );
}

/// **`-f` reaches the tag through the *prompt*, not only the direct row.**
///
/// The switch is read when `t r` runs and the question is asked in
/// between, so it has to ride on the modal to survive - it used to sit in
/// a one-shot cell on `App`. Every other `-f` test takes the no-question
/// path, where the plan composes a name and tags it outright; this one
/// answers a prompt whose name already exists.
#[test]
fn the_force_switch_survives_the_prompt() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    commit(repo.path(), "an ordinary commit");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('r'));
    // Accept the offered `v1.0` unchanged - a name this repository already
    // has, on the commit before HEAD.
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let tagged = std::process::Command::new("git")
        .args(["rev-parse", "v1.0"])
        .current_dir(repo.path())
        .output()
        .expect("git rev-parse");
    let head = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("git rev-parse");
    assert_eq!(
        String::from_utf8_lossy(&tagged.stdout),
        String::from_utf8_lossy(&head.stdout),
        "the existing tag moved to HEAD, which only `-f` allows"
    );
}

/// The control for the test above: the same answer without `-f` leaves the
/// tag where it was. Without this the claim is about tagging, not about
/// the switch.
#[test]
fn without_the_force_switch_the_prompt_cannot_move_a_tag() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    commit(repo.path(), "an ordinary commit");
    let before = std::process::Command::new("git")
        .args(["rev-parse", "v1.0"])
        .current_dir(repo.path())
        .output()
        .expect("git rev-parse");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let after = std::process::Command::new("git")
        .args(["rev-parse", "v1.0"])
        .current_dir(repo.path())
        .output()
        .expect("git rev-parse");
    assert_eq!(
        String::from_utf8_lossy(&before.stdout),
        String::from_utf8_lossy(&after.stdout),
        "git refuses to move an existing tag without `-f`"
    );
}

/// A tag that is not a release leaves the repository with no previous
/// release at all, which is the first-release case rather than an error.
#[test]
fn a_repository_whose_tags_are_not_releases_starts_from_scratch() {
    let repo = init_repo();
    run(repo.path(), &["tag", "nightly"]);
    commit(repo.path(), "Release version 1.0");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('r'));

    let (prompt, typed) = prompt(&app).expect("a prompt");
    assert!(prompt.starts_with("Create first release tag"), "{prompt}");
    assert_eq!(typed, "v1.0");
}
