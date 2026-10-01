//! A modified key must not answer a `magit-read-char-case` - issue #156.
//!
//! `Modal::Confirm` and the two char-case step paths matched an answer on
//! `key.code` alone, though `Key` carries `alt` and `ctrl` beside it - so
//! a modified keypress whose *character* was an offered answer ran that
//! answer. `M-y` on a discard confirmation discarded, measured before the
//! fix as `modal_closed_by_alt_y=true file_reverted=true`.
//!
//! **Why the guard is per site, why `Esc` is exempt, and why the line
//! editor still accepts alt are all at `Key::is_unmodified`** - stated
//! once there rather than restated at each of the sites that call it.
//! What this file pins is the behaviour: each reachable site refuses a
//! modified key, and each still accepts the unmodified one.

mod support;

use support::{init_repo, new_driver};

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

/// A repo with one unstaged change, so `k` on the file row opens
/// `magit-discard`'s confirmation - a `Modal::Confirm` offering `y`.
fn repo_with_unstaged_change() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    repo
}

const PRISTINE: &str = "line1\nline2\nline3\n";
const DIRTIED: &str = "line1\nCHANGED\nline3\n";

fn file_contents(repo: &std::path::Path) -> String {
    std::fs::read_to_string(repo.join("committed.txt")).unwrap()
}

/// A char-case step renders as `ModalView::Confirm` - one line, no editor
/// - which is what `Prompt::view`'s `chars_only` decides.
fn char_case_question(app: &App) -> String {
    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => prompt.to_string(),
        _ => panic!("expected a char-case question to be showing"),
    }
}

/// Opens the discard confirmation with point on the file row.
fn open_discard_confirm(repo: &std::path::Path) -> (App, support::TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    let index = app
        .nodes()
        .iter()
        .position(|n| matches!(n, wagit_view::Node::File { .. }))
        .expect("a file row");
    app.select(index);
    driver.press(&mut app, key('k'));
    assert!(
        matches!(app.view().modal, Some(ModalView::Confirm { .. })),
        "the discard confirmation is open"
    );
    (app, driver)
}

/// **The reported bug: `M-y` discarded.** The file is asserted as well as
/// the modal, because a confirmation that closed without running is a
/// different (and also wrong) outcome from one that ran - and only the
/// worktree tells them apart.
#[test]
fn alt_y_does_not_answer_a_confirmation() {
    let repo = repo_with_unstaged_change();
    let (mut app, mut driver) = open_discard_confirm(repo.path());

    driver.press(&mut app, Key::alt(KeyCode::Char('y')));

    assert!(
        matches!(app.view().modal, Some(ModalView::Confirm { .. })),
        "the confirmation is still waiting"
    );
    assert_eq!(
        file_contents(repo.path()),
        DIRTIED,
        "and nothing was discarded"
    );
}

/// The other modifier, on the same arm. Without this, a fix guarding only
/// `alt` passes.
#[test]
fn ctrl_y_does_not_answer_a_confirmation() {
    let repo = repo_with_unstaged_change();
    let (mut app, mut driver) = open_discard_confirm(repo.path());

    driver.press(&mut app, Key::ctrl(KeyCode::Char('y')));

    assert!(
        matches!(app.view().modal, Some(ModalView::Confirm { .. })),
        "the confirmation is still waiting"
    );
    assert_eq!(file_contents(repo.path()), DIRTIED);
}

/// The cancel arm has the identical hole and needs its own test: `n` and
/// `q` are matched as `KeyCode::Char` in a separate arm from the offered
/// answers, so a guard on the answer arm alone leaves this one open.
#[test]
fn a_modified_cancel_key_does_not_close_a_confirmation() {
    let repo = repo_with_unstaged_change();
    let (mut app, mut driver) = open_discard_confirm(repo.path());

    // Both cancel characters under both modifiers: the arm matches
    // `Char('n') | Char('q')`, and naming only one of each leaves the
    // other pair unexercised.
    for cancel in ['n', 'q'] {
        for modified in [
            Key::alt(KeyCode::Char(cancel)),
            Key::ctrl(KeyCode::Char(cancel)),
        ] {
            driver.press(&mut app, modified);
            assert!(
                matches!(app.view().modal, Some(ModalView::Confirm { .. })),
                "{modified:?} closed the confirmation"
            );
        }
    }
}

/// **The control, and the half that must not regress.** Without it,
/// "ignore every key" passes all three tests above.
#[test]
fn the_unmodified_answer_still_discards() {
    let repo = repo_with_unstaged_change();
    let (mut app, mut driver) = open_discard_confirm(repo.path());

    driver.press(&mut app, key('y'));

    assert!(app.view().modal.is_none(), "the confirmation is answered");
    assert_eq!(
        file_contents(repo.path()),
        PRISTINE,
        "and the change really was discarded"
    );
}

/// The other half of the control: the unmodified cancel still cancels,
/// and still runs nothing.
#[test]
fn the_unmodified_cancel_still_closes_without_running() {
    let repo = repo_with_unstaged_change();
    let (mut app, mut driver) = open_discard_confirm(repo.path());

    driver.press(&mut app, key('n'));

    assert!(app.view().modal.is_none(), "the confirmation is closed");
    assert_eq!(
        file_contents(repo.path()),
        DIRTIED,
        "and nothing was discarded"
    );
}

/// The same hole in a **char-case step inside a transient**, which is a
/// different code path from `Modal::Confirm` - `Transient::handle_key`'s
/// own `open_step().choices` arm. Reached by `C`'s first question,
/// `magit-clone-read-repository`'s `[u]rl or name, [p]ath, [l]ocal url,
/// [b]undle`, the one live char-case step in the codebase.
#[test]
fn a_modified_key_does_not_answer_a_char_case_step() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('C'));
    driver.press(&mut app, key('C'));
    let question = char_case_question(&app);
    assert!(
        question.starts_with("Clone from [u]rl"),
        "the char-case step is showing: {question}"
    );

    driver.press(&mut app, Key::alt(KeyCode::Char('u')));

    assert_eq!(
        char_case_question(&app),
        question,
        "M-u left the question unanswered rather than choosing [u]rl"
    );
}

/// Its control: the unmodified key still answers, moving the prompt on to
/// its next step. Without this, refusing every key passes the test above.
#[test]
fn the_unmodified_key_still_answers_a_char_case_step() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('C'));
    driver.press(&mut app, key('C'));

    driver.press(&mut app, key('u'));

    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input { prompt, .. }) if prompt.contains("Clone from url or name")
        ),
        "answering [u] moved on to the url step"
    );
}
