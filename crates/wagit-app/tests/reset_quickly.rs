//! `x`, `magit-reset-quickly` - `git reset --mixed <target>`, reached
//! through a bare prompt rather than the `X` popup. It is the same
//! command `X m` runs; only the entry point differs. The full `--mixed`
//! contract (HEAD/index move, worktree untouched) is already pinned by
//! `wagit-git/tests/reset_usecases.rs::mixed_moves_head_and_index_and_leaves_the_worktree` -
//! this file only has to prove `x` reaches that same code, the same
//! lightweight bar `popups.rs::resetting_from_the_popup_moves_head` sets
//! for the `X` popup's own rows.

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

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('x'));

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

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('x'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(head_subject(repo.path()), "initial commit");
    assert!(app.view().modal.is_none(), "the prompt closed");
}

/// `C-u x` is `--hard`, where a bare `x` is `--mixed`.
///
/// `magit-reset-quickly` is `(commit &optional hard)` with `hard` read
/// straight off `current-prefix-arg` (magit-reset.el:99), ending in
/// `(magit-reset-internal (if hard "--hard" "--mixed") commit)`.
///
/// **Asserted on the worktree, not on the flag**, which is the whole
/// difference between the two: `--mixed` moves `HEAD` and the index and
/// leaves the file alone, `--hard` takes the file back with it. A test
/// that only checked `HEAD` moved would pass for either.
#[test]
fn ctrl_u_before_x_resets_hard_and_takes_the_worktree_with_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('x'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(head_subject(repo.path()), "initial commit", "HEAD moved");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "`--hard` restored the file; `--mixed` would have left `second`"
    );
}

/// **The flag is one-shot**: it is consumed by the command it reaches, so
/// the *next* `x` is an ordinary `--mixed` again.
///
/// A test that arms once and presses once cannot tell a one-shot flag
/// from a sticky one — which is the failure the ticket for this named in
/// advance, and the shape already recorded for the seven
/// `PromptCtx` conversions.
#[test]
fn the_prefix_argument_is_spent_by_the_row_it_reaches() {
    let repo = init_repo();
    for n in ["second", "third"] {
        std::fs::write(repo.path().join("committed.txt"), format!("{n}\n")).unwrap();
        let message = format!("{n} commit");
        run(repo.path(), &["commit", "-q", "-am", &message]);
    }

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Armed, spent on the first `x`.
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('x'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "second\n",
        "the armed reset was hard"
    );

    // Not re-armed: this one must be `--mixed`, leaving the file as it is.
    driver.press(&mut app, key('x'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(head_subject(repo.path()), "initial commit", "HEAD moved");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "second\n",
        "`--mixed` left the worktree alone, so the flag did not survive"
    );
}

/// An empty answer (Esc, or Enter with nothing typed) resets nothing.
#[test]
fn x_does_nothing_on_an_empty_answer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('x'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(head_subject(repo.path()), "second commit", "HEAD untouched");
}

/// The flag is spent by **whatever keypress comes next**, read or not.
///
/// Emacs clears `current-prefix-arg` on any command, including one that
/// ignores it and one bound to nothing at all. Without this, an
/// implementation that only cleared the flag inside the rows that consult
/// it would leave it armed across an unrelated keypress and apply it to
/// the row after - a `--hard` reset nobody asked for.
#[test]
fn an_unrelated_keypress_spends_the_prefix_argument() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    // `g` refreshes and knows nothing about the prefix argument.
    driver.press(&mut app, key('g'));
    driver.press(&mut app, key('x'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(head_subject(repo.path()), "initial commit", "HEAD moved");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "second\n",
        "the refresh spent the flag, so this reset was `--mixed`"
    );
}

/// `C-u C-u` stays armed rather than cancelling itself.
///
/// The arming key is the one key that does not spend the flag, being what
/// sets it. Emacs' own `C-u C-u` is a numeric multiplier, which does not
/// transfer to a boolean - but "still armed" is the half that does, and a
/// naive "any keypress clears it" rule gets it backwards.
#[test]
fn arming_twice_leaves_the_prefix_argument_armed() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('x'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "still armed, so the reset was hard"
    );
}

/// The prompt says so when the reset will be hard.
///
/// magit reads the prefix argument **twice** here: once for `hard`, and
/// once to word the question - `(if current-prefix-arg (concat
/// (magit--propertize-face "Hard" 'bold) " reset %s to") "Reset %s to")`,
/// magit-reset.el:103.
///
/// wagit's base wording is its own ("Reset HEAD and index to" where magit
/// names the branch), so only the *shape* of magit's change is matched -
/// and it has to be, because under `--hard` the existing sentence is
/// actively wrong: a hard reset takes the working tree too, and nothing
/// else on screen says the pending command will discard it.
#[test]
fn the_prompt_says_hard_when_the_reset_will_be() {
    let repo = init_repo();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('x'));
    let (plain, _) = prompt(&app).expect("a picker");
    assert_eq!(
        plain,
        "Reset HEAD and index to (enter to confirm, esc to cancel):"
    );
    driver.press(&mut app, Key::new(KeyCode::Esc));

    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('x'));
    let (armed, candidates) = prompt(&app).expect("a picker");

    assert_eq!(
        armed, "Hard reset HEAD, index and working tree to (enter to confirm, esc to cancel):",
        "the question has to name what a hard reset actually touches"
    );
    assert!(
        candidates.contains(&"main".to_string()),
        "and it is still the same picker: {candidates:?}"
    );
}

/// A ctrl chord types nothing into a prompt.
///
/// `C-u` used to insert a literal `u`, the line editor pushing whatever
/// character arrived regardless of modifiers - the third face of the same
/// dropped-modifier bug (#123), after the composition root and the popup
/// engine. No layout produces a printable character with ctrl held, so
/// refusing it costs no keystroke anyone meant.
///
/// **Alt is deliberately still accepted** and this test says so rather
/// than leaving it to a comment: AltGr is a level shift on some layouts
/// and a terminal may report the character it produces with alt set, so
/// refusing those would cost real typing.
#[test]
fn a_ctrl_chord_types_nothing_into_a_prompt_but_alt_still_does() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('x'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('z')));
    driver.press(&mut app, Key::alt(KeyCode::Char('z')));

    let ModalView::Input { typed, .. } = app.view().modal.expect("the prompt is open") else {
        panic!("expected a line editor");
    };
    assert_eq!(
        typed, "z",
        "the ctrl chord typed nothing; the alt one still typed its character"
    );
}
