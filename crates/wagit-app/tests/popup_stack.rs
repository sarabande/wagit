//! Quitting a popup that was opened from another popup returns to it.
//!
//! transient's own behaviour, and not a guess: its suffix dispatch table
//! sends a *prefix* suffix to `transient--do-stack` in every arm
//! (`transient--do-recurse` is the same call), and `transient-quit-one` -
//! what both `C-g` and `q` are bound to - is documented as "Exit the
//! current transients, **returning to outer transient, if any**".
//! `transient--do-replace`, the one that pushes nothing, is not what a
//! sub-prefix gets.
//!
//! wagit replaced instead, so `?` `P` `q` landed in the buffer where magit
//! returns to `?`, and the same for the three `C` rows that reach
//! `magit-branch-configure`.
//!
//! **Only a transient stacks.** A prompt or a confirmation is a read
//! inside a suffix, and magit's transient has already exited by the time
//! one runs - so aborting it lands in the buffer, which is what replacing
//! already does.

mod support;

use support::{TestDriver, init_repo, new_driver};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn title(app: &App) -> Option<&'static str> {
    match app.view().modal {
        Some(ModalView::Transient { title, .. }) => Some(title),
        _ => None,
    }
}

fn quit(driver: &mut TestDriver, app: &mut App) {
    driver.press(app, Key::new(KeyCode::Esc));
}

/// `?` then `P` then quit comes back to `?`.
#[test]
fn quitting_a_popup_opened_from_the_dispatch_popup_returns_to_it() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('?'));
    assert_eq!(title(&app), Some("Transient and dwim commands"));
    assert_eq!(app.suspended_popups(), 0);

    driver.press(&mut app, Key::char('P'));
    assert_eq!(title(&app), Some("Push"));
    assert_eq!(app.suspended_popups(), 1, "`?` is suspended, not gone");

    quit(&mut driver, &mut app);
    assert_eq!(
        title(&app),
        Some("Transient and dwim commands"),
        "back to `?`"
    );
    assert_eq!(app.suspended_popups(), 0);

    quit(&mut driver, &mut app);
    assert!(app.view().modal.is_none(), "and then to the buffer");
}

/// Depth is not assumed to be one. `?` `P` `C` walks back out one level at
/// a time, which is `transient-quit-one` rather than a quit-all.
#[test]
fn quitting_walks_out_one_level_at_a_time() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('?'));
    driver.press(&mut app, Key::char('P'));
    driver.press(&mut app, Key::char('C'));
    assert_eq!(title(&app), Some("Configure branch"));
    assert_eq!(app.suspended_popups(), 2);

    quit(&mut driver, &mut app);
    assert_eq!(title(&app), Some("Push"));
    quit(&mut driver, &mut app);
    assert_eq!(title(&app), Some("Transient and dwim commands"));
    quit(&mut driver, &mut app);
    assert!(app.view().modal.is_none());
}

/// The three `C` rows that reach `magit-branch-configure` get it without
/// changes of their own - they were the instances that shipped with the
/// divergence.
#[test]
fn the_branch_configure_rows_return_to_the_popup_that_opened_them() {
    let repo = init_repo();
    for (key, parent) in [('P', "Push"), ('f', "Fetch"), ('F', "Pull")] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        driver.press(&mut app, Key::char(key));
        assert_eq!(title(&app), Some(parent));

        driver.press(&mut app, Key::char('C'));
        assert_eq!(title(&app), Some("Configure branch"), "from {parent}");

        quit(&mut driver, &mut app);
        assert_eq!(title(&app), Some(parent), "back to {parent}");
    }
}

/// A popup opened straight from the buffer suspends nothing, and quitting
/// it goes to the buffer.
#[test]
fn a_popup_opened_from_the_buffer_has_nothing_behind_it() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('P'));
    assert_eq!(title(&app), Some("Push"));
    assert_eq!(app.suspended_popups(), 0);

    quit(&mut driver, &mut app);
    assert!(app.view().modal.is_none());
}

/// **Running a row ends the whole chain**, where quitting walks it. That
/// is transient's split too: `transient--do-exit` for a suffix that acts,
/// `transient-quit-one` for `q`. Without it the popup a row was invoked
/// from would reappear behind the work it just did.
#[test]
fn running_a_row_leaves_no_suspended_popup_behind() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('?'));
    driver.press(&mut app, Key::char('P'));
    assert_eq!(app.suspended_popups(), 1);

    // `p` pushes to the push-remote: a row that runs rather than opening
    // anything. It fails here - there is no remote - which is beside the
    // point; the popup chain is over either way.
    driver.press(&mut app, Key::char('p'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert_eq!(
        app.suspended_popups(),
        0,
        "and `?` did not reappear behind the push"
    );
}

/// A read opened by a row does not go on the stack. magit's transient has
/// already exited by the time a suffix reads, so there is nothing there to
/// return to.
///
/// **What this deliberately does not assert** is where aborting the read
/// lands. wagit returns to the popup, because it models these as steps
/// *inside* the transient rather than as a suffix's interactive spec -
/// which may or may not match magit, and was not checked here. This
/// ticket is about transients stacking; that is a separate question and
/// asserting it either way from this test would be recording a guess.
#[test]
fn a_read_opened_by_a_row_does_not_stack_the_popup() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('b'));
    assert_eq!(title(&app), Some("Branch"));

    // `c` reads a name and a starting point.
    driver.press(&mut app, Key::char('c'));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "a read, not a transient"
    );
    assert_eq!(app.suspended_popups(), 0, "nothing suspended behind a read");

    quit(&mut driver, &mut app);
    assert_eq!(
        app.suspended_popups(),
        0,
        "and aborting it leaves nothing suspended either"
    );
}
