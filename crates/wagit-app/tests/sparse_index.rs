//! What a *session* does when the index turns sparse underneath it.
//!
//! `wagit-git`'s own suite pins the refusal and its remedy. These two pin
//! the reasons the check sits where it does, neither of which is visible
//! from that crate: it lives on the status read rather than at open so a
//! repository sparsified mid-session is explained too, and its error
//! carries no `failed to open repository:` prefix because it is shown in
//! the status row, not only as the binary's parting line. Both were
//! mutation-proved to survive their own justification before these
//! existed.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

/// Makes the *already open* repository's index sparse, the way another
/// terminal would.
fn sparsify(repo: &std::path::Path) {
    std::fs::create_dir_all(repo.join("inside")).unwrap();
    std::fs::create_dir_all(repo.join("outside")).unwrap();
    std::fs::write(repo.join("inside/kept.txt"), "kept\n").unwrap();
    std::fs::write(repo.join("outside/gone.txt"), "gone\n").unwrap();
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "two directories"]);
    run(
        repo,
        &["sparse-checkout", "init", "--cone", "--sparse-index"],
    );
    run(repo, &["sparse-checkout", "set", "inside"]);
}

fn status_text(app: &App) -> String {
    match app.view().status {
        wagit_view::StatusLine::Error(text) => text.to_string(),
        wagit_view::StatusLine::Message(text) => panic!("expected an error, got a message: {text}"),
        _ => panic!("expected the status row to carry an error"),
    }
}

/// A session that started against an ordinary repository and had the
/// index sparsified underneath it explains itself on the next `g`, rather
/// than showing gix's "Cannot diff indices that contain sparse entries".
///
/// This is the whole reason the check is on the status read instead of
/// `Repository::open` - and moving it to open would leave this path
/// showing gix's text again with `wagit-git`'s suite still green.
#[test]
fn a_repository_sparsified_mid_session_explains_itself_on_refresh() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    sparsify(repo.path());

    driver.press(&mut app, Key::char('g'));

    let message = status_text(&app);
    assert!(
        message.contains("git sparse-checkout reapply --no-sparse-index"),
        "the status row has to carry the remedy: {message}"
    );
    assert!(
        !message.contains("Cannot diff indices"),
        "gix's own wording should not reach the status row: {message}"
    );
}

/// The row is a `Paragraph` with no wrapping, and `status_height` grows it
/// only for newline-separated lines - so a single long message is
/// *truncated*, and the command, sitting at the far end of it, is what
/// gets cut. It has to stand on its own line, short enough to survive any
/// terminal.
///
/// The prefix assertion belongs here too: `GitError::Unsupported` exists
/// to render bare, and "failed to open repository" would be doubly wrong
/// on a session that opened the repository just fine.
#[test]
fn the_remedy_stands_on_its_own_line_and_carries_no_error_prefix() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    sparsify(repo.path());

    driver.press(&mut app, Key::char('g'));
    let message = status_text(&app);

    assert!(
        message
            .lines()
            .any(|line| line.trim() == "git sparse-checkout reapply --no-sparse-index"),
        "the command needs a line to itself, or a narrow terminal cuts it: {message:?}"
    );
    assert!(
        !message.contains("failed to open repository"),
        "this is not an open failure, and the session proves it: {message}"
    );
}
