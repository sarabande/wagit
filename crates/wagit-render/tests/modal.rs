//! The popups whose *rendering* lives here: an open input step and a
//! confirmation both come out of `modal_view::lines`, so exercising them
//! needs `wagit-render`'s own code and not just `App`.
//!
//! Everything else this file used to hold - twenty-seven tests that only
//! drive `App` and assert on `view().modal` - moved to
//! `wagit-app/tests/popups.rs`. A test needing no `wagit-render` code has
//! no business making `wagit-app` a dev-dependency of the crate that
//! renders it.

mod support;

use support::{init_repo, run};
use wagit_app::App;
use wagit_app::{Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

/// A keypress plus the part the event loop plays afterwards: a popup row
/// comes back as work to do, and something has to dispatch it and hand the
/// result back. A no-op when the key produced no work.
fn press(app: &mut App, repo: &std::path::Path, key: Key) {
    app.handle_key(key);
    while let Some((job, label)) = app.take_job() {
        let service: Box<dyn GitService> = Box::new(Repository::open(repo).expect("open repo"));
        let result = job(service.as_ref());
        app.job_finished(label, result);
    }
}

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn key_code(code: KeyCode) -> Key {
    Key::new(code)
}

fn stash_count(repo: &std::path::Path) -> usize {
    let output = std::process::Command::new("git")
        .args(["stash", "list"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .count()
}

fn type_message(app: &mut App, message: &str) {
    for c in message.chars() {
        app.handle_key(key(c));
    }
}

/// The popup as the renderer receives it - through `App::view()`, the only
/// window presentation has into the session.
fn modal_of(app: &App) -> ModalView<'_> {
    app.view().modal.expect("a modal is open")
}

/// Flat text for the two popups that render as lines: the log view, and any
/// open input sub-step.
/// `modal_view::lines` returns styled `Line`s now that the log popup
/// renders its diff with the same faces as the status buffer; these tests
/// assert on text, so flatten each line's spans back to a `String`.
fn lines(app: &App) -> Vec<String> {
    wagit_render::modal_view::lines(&modal_of(app), &wagit_render::theme::default_theme())
        .expect("this modal renders as lines")
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
        .collect()
}

fn current_branch(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn head_message(repo: &std::path::Path) -> String {
    let o = std::process::Command::new("git")
        .args(["log", "-1", "--format=%B"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn commit_count(repo: &std::path::Path) -> usize {
    let o = std::process::Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}

#[test]
fn branch_transient_b_is_a_picker_that_lists_and_filters_branches() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature-one"]);
    run(repo.path(), &["branch", "feature-two"]);

    let mut app = new_app(repo.path());
    app.open_branch_transient();
    press(&mut app, repo.path(), key('b'));
    let l = lines(&app);
    assert!(l.iter().any(|l| l.contains("feature-one")));
    assert!(l.iter().any(|l| l.contains("feature-two")));
    assert!(l.iter().any(|l| l.contains("main")));

    type_message(&mut app, "feature-t");
    let l = lines(&app);
    assert!(l.iter().any(|l| l.contains("feature-two")));
    assert!(!l.iter().any(|l| l.contains("feature-one")));
    assert!(!l.iter().any(|l| l.contains("main")));

    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), "feature-two");
}

#[test]
fn branch_transient_b_falls_back_to_typed_text_when_nothing_matches() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1"]);

    let mut app = new_app(repo.path());
    app.open_branch_transient();
    press(&mut app, repo.path(), key('b'));
    type_message(&mut app, "v1"); // a tag, not a branch - absent from the picker's candidate list
    let l = lines(&app);
    assert!(
        !l.iter()
            .any(|line| line.starts_with('>') || line.starts_with("  main"))
    );

    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), ""); // detached HEAD at the tag
    let describe = std::process::Command::new("git")
        .args(["describe", "--tags", "--exact-match"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&describe.stdout).trim(), "v1");
}

/// End to end through the popup: `z` prompts for a message, Enter stashes.
/// Before this the Stash column was entirely dimmed - wagit could apply,
/// pop and drop stashes, but had no way to make one.
#[test]
fn stash_transient_z_prompts_for_a_message_and_creates_a_stash() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.open_stash_transient();
    press(&mut app, repo.path(), key('z'));

    // The switch/action grid gives way to the input step.
    assert!(
        lines(&app).iter().any(|l| l.contains("Stash message")),
        "prompt is shown: {:?}",
        lines(&app)
    );

    type_message(&mut app, "from the popup");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(
        app.view().modal.is_none(),
        "the popup closes once the command runs"
    );
    assert_eq!(stash_count(repo.path()), 1);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "the working tree is reverted, and the status buffer refreshed behind the popup"
    );
}

/// Dropping a stash is irreversible and had no test at all until now - the
/// `k` path was live but unexercised, so routing it through a confirmation
/// broke nothing and proved nothing.
#[test]
fn stash_transient_drop_asks_first_and_names_the_stash() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "my stash"]);

    let mut app = new_app(repo.path());
    let stashes_header = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::SectionHeader { .. }))
        .unwrap();
    app.select(stashes_header);
    app.toggle().expect("toggle");
    let stash_row = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::Stash { .. }))
        .unwrap();
    app.select(stash_row);

    app.open_stash_transient();
    press(&mut app, repo.path(), key('k'));

    let prompt = lines(&app).join(" ");
    assert!(
        prompt.contains("stash@{0}"),
        "the prompt names which stash: {prompt}"
    );
    assert_eq!(
        stash_count(repo.path()),
        1,
        "nothing dropped until answered"
    );

    press(&mut app, repo.path(), key('y'));
    assert!(app.view().modal.is_none());
    assert_eq!(stash_count(repo.path()), 0, "and now it is gone");
}

/// Magit's `c a` opens HEAD's existing message for editing. Starting blank
/// made "amend the staged changes, keep the message" inexpressible - and
/// submitting the blank field made git abort.
#[test]
fn amend_opens_with_heads_existing_message() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());
    app.open_commit_transient();
    press(&mut app, repo.path(), key('a'));

    assert!(
        lines(&app).iter().any(|l| l == "initial commit"),
        "prefilled: {:?}",
        lines(&app)
    );

    // Accepting it unchanged now amends instead of aborting.
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert!(
        app.view().modal.is_none(),
        "no error: {:?}",
        app.view().modal.is_some()
    );
    assert_eq!(head_message(repo.path()), "initial commit");
    assert_eq!(
        commit_count(repo.path()),
        1,
        "amended rather than adding a commit"
    );
}

#[test]
fn reword_also_opens_with_the_existing_message() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_commit_transient();
    press(&mut app, repo.path(), key('w'));
    assert!(
        lines(&app).iter().any(|l| l == "initial commit"),
        "prefilled: {:?}",
        lines(&app)
    );
}
