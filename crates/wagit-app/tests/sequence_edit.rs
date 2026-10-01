//! `-e` on the cherry-pick and revert popups, and the default it lets
//! revert have back.
//!
//! Both switches were dimmed for the editor wall, and revert's `-E`
//! (`--no-edit`) was started *on* in its place - magit's prefix `:value` is
//! `'("--edit")`, so wagit was inverting the default rather than merely
//! omitting a switch. With the terminal handed over, both go back to what
//! magit ships.
//!
//! `-e` is the first row whose editor-ness is decided per *press* rather
//! than per row: `A A` with the switch off is an ordinary worker job, and
//! with it on it needs the screen.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::driver::Ran;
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

fn answer(driver: &mut TestDriver, app: &mut App, text: &str) {
    while matches!(app.view().modal, Some(ModalView::Input { typed, .. }) if !typed.is_empty()) {
        driver.press(app, Key::new(KeyCode::Backspace));
    }
    for c in text.chars() {
        driver.press(app, key(c));
    }
    driver.press(app, Key::new(KeyCode::Enter));
}

fn switches(app: &App) -> Vec<(&'static str, bool, bool)> {
    let Some(ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    switches
        .iter()
        .map(|s| (s.chord, s.supported, s.on))
        .collect()
}

fn topic_ahead() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("cherry.txt"), "cherry\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "cherry"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    repo
}

#[test]
fn both_popups_offer_the_edit_switch_now() {
    let repo = init_repo();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    let e = switches(&app).into_iter().find(|(c, ..)| *c == "-e");
    assert_eq!(e, Some(("-e", true, false)), "cherry-pick: offered, off");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_revert_transient();
    let found = switches(&app);
    assert_eq!(
        found.iter().find(|(c, ..)| *c == "-e"),
        Some(&("-e", true, true)),
        "revert: offered *and on*, which is magit's `:value '(\"--edit\")`"
    );
    assert_eq!(
        found.iter().find(|(c, ..)| *c == "-E"),
        Some(&("-E", true, false)),
        "and `--no-edit` no longer stands in for it"
    );
}

/// Off, the row is an ordinary worker job. On, it needs the screen. Same
/// row, same keypress - the difference is the argument.
#[test]
fn the_edit_switch_decides_whether_the_row_needs_the_terminal() {
    let repo = topic_ahead();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('A'));
    answer(&mut driver, &mut app, "topic");
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "no `-e`, so nothing wants the screen"
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('e'));
    driver.press(&mut app, key('A'));
    answer(&mut driver, &mut app, "topic");
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "`-e` is set, so this must not go to a worker"
    );
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "it opens an editor, so it asks for the terminal"
    );
}

/// And `--edit` reaches git's argv - which the test below shows by the
/// only witness that needs no editor at all: git's own complaint names it.
///
/// **The end-to-end proof that an editor really runs lives in
/// `wagit-git/tests/interactive_editor.rs`**, not here. Naming a stub
/// editor from this layer would mean `std::env::set_var`, which is
/// process-wide: a sibling test spawning git while it was set would get the
/// stub too. That test names the editor as one of the child's own env
/// pairs, which races with nothing.
/// **Both on is git's error to give, not wagit's to prevent.**
/// `magit-cherry-pick`'s `:incompatible` is `'(("--ff" "-x"))` and nothing
/// else, while its `:value` starts on `--ff` - so pressing `-e` without
/// clearing `-F` is a combination magit passes straight through. wagit
/// declines to be cleverer: the row runs, and git says why it cannot.
#[test]
fn the_edit_switch_and_fast_forward_are_left_to_git_to_refuse() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('e'));
    driver.press(&mut app, key('A'));
    answer(&mut driver, &mut app, "topic");

    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "terminal job: {:?}",
        driver.runner().ran()
    );
    // The driver ran it, so git's refusal is where a failed command goes:
    // the status row, unedited.
    match app.view().status {
        wagit_view::StatusLine::Error(text) => assert!(
            text.contains("--edit"),
            "git's own complaint, unedited: {text}"
        ),
        _ => panic!("expected git's refusal in the status row"),
    }
}
