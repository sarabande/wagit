//! The rebase popup's `-i`, and `e` Edit - the two of its five
//! editor-blocked entries that need only the terminal, no synthesised todo
//! list.
//!
//! `-i` is an ordinary argument (`("-i" "Interactive" ("-i"
//! "--interactive"))`), so it turns the three "Rebase onto" rows and `s`
//! into editor rows the same way `-e` does in the sequencer popups: git
//! opens the todo in whatever sequence editor the user has.
//!
//! `e` in the in-progress Actions group is `magit-rebase-edit`, which is
//! `git rebase --edit-todo` and nothing else - it reopens the todo of a
//! rebase already underway.
//!
//! `i`/`m`/`w`/`k` are not here: those rewrite the todo before git reads
//! it, which is a different piece of work.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::driver::Ran;
use wagit_app::{App, Key};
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

fn switches(app: &App) -> Vec<(&'static str, bool, bool)> {
    let Some(ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    switches
        .iter()
        .map(|s| (s.chord, s.supported, s.on))
        .collect()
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

/// A branch with two commits on top of `main`, which is what an upstream
/// rebase has to replay.
fn ahead_of_upstream() -> tempfile::TempDir {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("bare");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", &remote.path().to_string_lossy()],
    );
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    for name in ["one", "two"] {
        std::fs::write(repo.path().join(format!("{name}.txt")), "x\n").unwrap();
        run(repo.path(), &["add", "."]);
        run(repo.path(), &["commit", "-q", "-m", name]);
    }
    std::mem::forget(remote);
    repo
}

#[test]
fn the_interactive_switch_is_offered_now() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();

    assert_eq!(
        switches(&app).into_iter().find(|(c, ..)| *c == "-i"),
        Some(("-i", true, false)),
        "an ordinary argument, offered and off"
    );
}

/// With `-i` off the row is an ordinary worker job; with it on, git opens
/// the todo list and the row needs the screen. Same row, same keypress.
#[test]
fn the_interactive_switch_decides_whether_the_row_needs_the_terminal() {
    let repo = ahead_of_upstream();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('u'));
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "no `-i`, no editor"
    );
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "an ordinary worker job"
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('u'));
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "`-i` opens a todo list, so not a worker"
    );
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "it wants the terminal"
    );
}

/// And `--interactive` reaches git's argv rather than merely changing
/// where the row runs.
///
/// Asserted against the process log, not against the result: a rebase onto
/// the upstream replays the same two commits either way, so the *outcome*
/// cannot tell the two apart - a first version of this test passed before
/// the switch existed.
#[test]
fn the_interactive_switch_reaches_the_rebase() {
    let repo = ahead_of_upstream();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('u'));

    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open repo"));
    let rebase = service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .find(|command| command.starts_with("git rebase"))
        .expect("a rebase ran");
    assert!(rebase.contains("--interactive"), "{rebase}");

    // The test repo pins `core.editor=true`, so the todo is accepted
    // unchanged and the rebase runs to completion.
    assert_eq!(
        git(repo.path(), &["log", "--format=%s", "-2"]).replace('\n', " "),
        "two one",
        "an interactive rebase that accepted its own todo"
    );
}

/// `e` Edit, in the in-progress Actions group: `git rebase --edit-todo`,
/// which reopens the todo of a rebase already underway.
#[test]
fn edit_todo_is_offered_only_while_a_rebase_is_underway() {
    let repo = ahead_of_upstream();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    assert!(
        !rows(&app)
            .iter()
            .any(|(k, help, _)| *k == "e" && help == "Edit"),
        "nothing to edit the todo of yet"
    );

    // Stop mid-rebase: `two` conflicts with what upstream now holds.
    run(repo.path(), &["checkout", "-q", "-b", "side", "HEAD~2"]);
    std::fs::write(repo.path().join("one.txt"), "conflicting\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "conflicts"]);
    let out = std::process::Command::new("git")
        .args(["rebase", "main"])
        .current_dir(repo.path())
        .env("GIT_EDITOR", "true")
        .output()
        .expect("rebase");
    assert!(!out.status.success(), "the rebase should have stopped");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    let row = rows(&app)
        .into_iter()
        .find(|(k, help, _)| *k == "e" && help == "Edit")
        .expect("an `e` Edit row while rebasing");
    assert!(row.2, "and it runs - it is `rebase --edit-todo`");
}

/// **The todo really is the user's to edit.** The non-interactive path
/// pins `GIT_SEQUENCE_EDITOR=true`, because `--autosquash` implies an
/// interactive rebase whose generated todo only needs accepting. Carrying
/// that pin into `-i` would make the switch silently accept a list it never
/// showed - which no assertion about the *result* can catch, since a rebase
/// that accepts its todo replays exactly what it would have anyway.
///
/// So the repository names a sequence editor that changes the todo, and
/// the test asks whether the change happened. `sequence.editor` rather than
/// the environment: it beats the `core.editor` the fixture pins, and races
/// with nothing.
#[test]
fn an_interactive_rebase_uses_the_sequence_editor_it_is_given() {
    let repo = ahead_of_upstream();
    // Keep only the first line of the todo - one `pick`, so the second
    // commit is dropped.
    run(
        repo.path(),
        &[
            "config",
            "sequence.editor",
            "sh -c 'head -n 1 \"$1\" > \"$1.keep\" && mv \"$1.keep\" \"$1\"' --",
        ],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('u'));

    assert_eq!(
        git(repo.path(), &["log", "--format=%s", "main"])
            .lines()
            .collect::<Vec<_>>(),
        vec!["one", "initial commit"],
        "the editor dropped `two`, so git was really asking it"
    );
}

/// And pressing it really reopens the todo, rather than merely being
/// pressable: the sequence editor the repository names gets to change what
/// is left to do.
#[test]
fn edit_todo_reopens_the_list_of_a_rebase_in_progress() {
    let repo = ahead_of_upstream();
    run(repo.path(), &["checkout", "-q", "-b", "side", "HEAD~2"]);
    // *Two* commits to replay, the first of which conflicts - so when the
    // rebase stops there is still an entry in the todo. With only one, the
    // remaining todo is empty already and emptying it proves nothing.
    std::fs::write(repo.path().join("one.txt"), "conflicting\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "conflicts"]);
    std::fs::write(repo.path().join("later.txt"), "later\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "later"]);
    let out = std::process::Command::new("git")
        .args(["rebase", "main"])
        .current_dir(repo.path())
        .env("GIT_EDITOR", "true")
        .output()
        .expect("rebase");
    assert!(!out.status.success(), "the rebase should have stopped");
    let before = std::fs::read_to_string(repo.path().join(".git/rebase-merge/git-rebase-todo"))
        .unwrap_or_default();
    assert!(
        !before.trim().is_empty(),
        "there has to be something left to edit: {before:?}"
    );

    // A sequence editor that empties the remaining todo.
    run(
        repo.path(),
        &["config", "sequence.editor", "sh -c ': > \"$1\"' --"],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('e'));
    // The slot matters: `--edit-todo` always opens an editor, so it must
    // never be handed to a worker.
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "not a worker job"
    );
    // The driver already ran it; what is left to claim is the slot.
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "handed back for the terminal",
    );

    let todo = std::fs::read_to_string(repo.path().join(".git/rebase-merge/git-rebase-todo"))
        .unwrap_or_default();
    assert!(
        todo.trim().is_empty(),
        "the editor emptied it, so `--edit-todo` really opened it: {todo:?}"
    );
}
