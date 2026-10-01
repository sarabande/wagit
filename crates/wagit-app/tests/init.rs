//! `I`, magit's `magit-init` - a plain command rather than a transient, so
//! it opens a bare prompt and then re-points the session at the new
//! repository, as magit's own last act is `magit-status-setup-buffer`.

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

fn key(c: char) -> Key {
    Key::char(c)
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

fn prompt(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) => Some(prompt.to_string()),
        Some(ModalView::Confirm { prompt }) => Some(prompt.to_string()),
        _ => None,
    }
}

/// `I` reads a directory and nothing else - magit shows no popup here,
/// because `magit-init` is not a transient.
#[test]
fn i_opens_a_bare_prompt_rather_than_a_popup() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('I'));

    assert_eq!(prompt(&app).as_deref(), Some("Create repository in"));
    assert!(
        !matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "a transient here would be a widget magit does not draw"
    );
}

/// A directory outside any repository is initialised outright, and the
/// session re-points at it.
#[test]
fn initialising_a_fresh_directory_repoints_the_session() {
    let repo = init_repo();
    let elsewhere = tempfile::TempDir::new().expect("temp dir");
    let target = elsewhere.path().join("brand-new");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(driver.last_reopen(), Some(target.as_path()));
    assert!(target.join(".git").is_dir(), "git init actually ran");
    assert!(app.view().modal.is_none(), "the prompt closed");
}

/// Magit asks before creating a repository *inside* an existing one, and
/// asks a different question about re-initialising the root of one. Both
/// are its own wording, two spaces after the period included.
#[test]
fn initialising_inside_a_repository_asks_first() {
    let repo = init_repo();
    let inner = repo.path().join("inner");
    std::fs::create_dir(&inner).expect("create dir");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, inner.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let asked = prompt(&app).expect("a confirmation");
    assert!(
        asked.starts_with(&format!(
            "{} is a repository.  Create another in",
            repo_root(&repo)
        )),
        "{asked}"
    );
    assert!(
        !inner.join(".git").is_dir(),
        "nothing ran before the answer"
    );

    driver.press(&mut app, key('y'));
    assert!(inner.join(".git").is_dir());
    assert_eq!(driver.last_reopen(), Some(inner.as_path()));
}

/// The root of an existing repository gets magit's other question.
#[test]
fn reinitialising_a_repository_root_asks_the_other_question() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, &repo_root(&repo));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        prompt(&app),
        Some(format!(
            "Reinitialize existing repository {}? (y or n)",
            repo_root(&repo)
        ))
    );
}

/// Declining leaves the repository alone, as `user-error "Abort"` does.
#[test]
fn declining_the_confirmation_creates_nothing() {
    let repo = init_repo();
    let inner = repo.path().join("inner");
    std::fs::create_dir(&inner).expect("create dir");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, inner.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('n'));

    assert!(app.view().modal.is_none());
    assert!(!inner.join(".git").is_dir());
    assert!(driver.last_reopen().is_none());
}

/// Esc abandons the prompt, and an empty answer is not a directory.
#[test]
fn an_abandoned_or_empty_prompt_does_nothing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('I'));
    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert!(app.view().modal.is_none());

    driver.press(&mut app, key('I'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(app.view().modal.is_none());
    assert!(driver.last_reopen().is_none());
}

/// `git init` is a write, so it shows in the `$` process buffer - unlike
/// the `rev-parse` probe that decides whether to ask first.
#[test]
fn init_is_recorded_in_the_process_buffer() {
    let repo = init_repo();
    let elsewhere = tempfile::TempDir::new().expect("temp dir");
    let target = elsewhere.path().join("recorded");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('I'));
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // Read from the repository the init was *issued* in, not through `$`.
    // `I` re-points the session at the new repository - magit's own last
    // act - so by now `$` is the new one's process buffer, and empty. The
    // log is scoped per repository, so the entry stays with the one that
    // ran the command.
    let issuing: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open repo"));
    let commands: Vec<String> = issuing
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .collect();
    assert!(
        commands.iter().any(|c| c.starts_with("git init ")),
        "{commands:?}"
    );
    assert!(
        !commands.iter().any(|c| c.contains("rev-parse")),
        "the toplevel probe stays out: {commands:?}"
    );
}

fn repo_root(repo: &tempfile::TempDir) -> String {
    // macOS and some Linux setups hand back a symlinked temp path; git
    // reports the resolved one, which is what the prompt has to match.
    std::fs::canonicalize(repo.path())
        .expect("canonicalize")
        .to_str()
        .expect("utf-8 path")
        .to_string()
}
