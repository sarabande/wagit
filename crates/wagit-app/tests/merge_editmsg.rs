//! `m e`, `magit-merge-editmsg` - the first row that hands wagit's terminal
//! to an editor.
//!
//! ```elisp
//! (defun magit-merge-editmsg (rev &optional args)
//!   "\(git merge --edit --no-ff [ARGS] REV)"
//!   (interactive (list (magit-read-other-branches-or-commits "Merge")
//!                      (magit-merge-arguments)))
//!   (magit-merge-assert)
//!   (cl-pushnew "--no-ff" args :test #'equal)
//!   (magit-run-git-with-editor "merge" "--edit" (delete "--ff-only" args) rev))
//! ```
//!
//! The row was dimmed as long as `GIT_EDITOR=true` was pinned for every
//! command wagit ran. It is not pinned for a command run *through the
//! terminal*, and a row saying so hands itself back through a second slot -
//! the session cannot run it on a worker, because an editor needs the
//! screen the composition root owns.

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

fn rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let Some(ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn diverged() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("topic.txt"), "topic\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "on topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("main.txt"), "main\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "on main"]);
    repo
}

/// The row runs, where it used to be the merge popup's one dimmed entry.
#[test]
fn the_edit_message_row_is_no_longer_dimmed() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_merge_transient();

    let row = rows(&app)
        .into_iter()
        .find(|(k, ..)| *k == "e")
        .expect("an `e` row");
    assert_eq!(row.1, "Merge and edit message");
    assert!(row.2, "the editor wall is what dimmed it");
}

/// **It hands itself back through the terminal slot, not the worker one.**
/// That distinction is the whole mechanism: a worker thread has nowhere to
/// put an editor, so the session gives the screen up instead.
#[test]
fn the_edit_message_row_asks_for_the_terminal_rather_than_a_worker() {
    let repo = diverged();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_merge_transient();
    driver.press(&mut app, key('e'));
    answer(&mut driver, &mut app, "topic");

    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "not a worker job - an editor cannot run on one"
    );
    // The driver gives up the screen, runs it on this thread and takes the
    // screen back - the composition root's own sequence.
    assert_eq!(
        driver.runner().ran().last(),
        Some(&Ran::Terminal("Merge")),
        "handed back for the terminal"
    );

    assert!(
        git(repo.path(), &["log", "--format=%s", "-1"]).starts_with("Merge branch"),
        "the merge happened; the editor accepted git's message"
    );
}

/// `--no-ff` goes on and `--ff-only` comes off, whatever the popup's
/// switches say - a fast-forward writes no commit, so there would be no
/// message to edit. Magit does not ask; it rewrites the arguments.
#[test]
fn editing_the_message_forces_a_merge_commit() {
    let repo = init_repo();
    // `topic` is strictly ahead, so this *would* fast-forward.
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("topic.txt"), "topic\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "on topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_merge_transient();
    // `-f`, `--ff-only`, which magit deletes from the arguments here.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('e'));
    answer(&mut driver, &mut app, "topic");

    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "terminal job: {:?}",
        driver.runner().ran()
    );

    assert_eq!(
        git(repo.path(), &["rev-list", "--count", "--merges", "HEAD"]),
        "1",
        "a merge commit, not the fast-forward `-f` asked for"
    );
}
