//! `x`, `magit-reset-quickly` - `git reset --mixed <target>`, reached
//! through a bare prompt rather than the `X` popup. It is the same
//! command `X m` runs; only the entry point differs. The full `--mixed`
//! contract (HEAD/index move, worktree untouched) is already pinned by
//! `wagit-git/tests/reset_usecases.rs::mixed_moves_head_and_index_and_leaves_the_worktree`
//! - this file only has to prove `x` reaches that same code, the same
//! lightweight bar `popups.rs::resetting_from_the_popup_moves_head` sets
//! for the `X` popup's own rows.

mod support;

use support::{init_repo, run};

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

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(c));
    }
}

fn prompt(app: &App) -> Option<(String, Vec<String>)> {
    match app.view().modal {
        Some(ModalView::Input {
            prompt, candidates, ..
        }) => Some((
            prompt.to_string(),
            candidates
                .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
                .unwrap_or_default(),
        )),
        _ => None,
    }
}

fn head_subject(repo: &std::path::Path) -> String {
    String::from_utf8(
        std::process::Command::new("git")
            .args(["log", "-1", "--pretty=%s"])
            .current_dir(repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string()
}

/// `x` reads a target and nothing else - magit shows no popup here,
/// because `magit-reset-quickly` is a plain command like `magit-init`.
/// The target is a picker, not a bare line editor - the same candidates
/// `X b`'s own branch-reset step offers, since `git reset` can target any
/// branch just as readily as a bare commit.
#[test]
fn x_opens_a_bare_prompt_offering_branches_as_candidates() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.handle_key(key('x'));

    let (question, candidates) = prompt(&app).expect("a picker");
    assert_eq!(
        question,
        "Reset HEAD and index to (enter to confirm, esc to cancel):"
    );
    assert!(candidates.contains(&"main".to_string()), "{candidates:?}");
    assert!(
        !matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "a transient here would be a widget magit does not draw"
    );
}

/// `x` reaches the same `git reset --mixed` the `X` popup's own `m` row
/// runs - checked the way that row's own test checks it, by confirming
/// HEAD actually moved to the typed target.
#[test]
fn x_on_a_real_target_moves_head() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    app.handle_key(key('x'));
    type_text(&mut app, "HEAD~1");
    app.handle_key(Key::new(KeyCode::Enter));

    assert_eq!(head_subject(repo.path()), "initial commit");
    assert!(app.view().modal.is_none(), "the prompt closed");
}

/// An empty answer (Esc, or Enter with nothing typed) resets nothing.
#[test]
fn x_does_nothing_on_an_empty_answer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    app.handle_key(key('x'));
    app.handle_key(Key::new(KeyCode::Enter));

    assert_eq!(head_subject(repo.path()), "second commit", "HEAD untouched");
}
