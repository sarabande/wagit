//! The tag popup's Arguments group, which was dimmed four switches deep
//! for one reason: `magit-tag-create` runs through
//! `magit-run-git-with-editor`.
//!
//! * `-e --edit` and `-a --annotate` open an editor for the tag message;
//! * `-s --sign` and `-u --local-user=` want gpg's passphrase prompt.
//!
//! All four wanted the terminal, and none of them could have it. The
//! module comment said so, and added that turning `-a` into a "type the
//! message here" step "would be wagit's own flow wearing magit's key,
//! which is exactly what the standing rule forbids". Handing the terminal
//! over is not that: it is what `magit-run-git-with-editor` does.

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

fn switches(app: &App) -> Vec<(&'static str, bool)> {
    let Some(ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    switches.iter().map(|s| (s.chord, s.supported)).collect()
}

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn the_whole_arguments_group_is_offered_now() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_tag_transient();

    assert_eq!(
        switches(&app),
        vec![
            ("-f", true),
            ("-e", true),
            ("-a", true),
            ("-s", true),
            ("-u", true)
        ],
        "all five, where four were inert for want of a terminal"
    );
}

/// `-a` makes a real annotated tag - a tag *object* with a message, not
/// the lightweight ref `git tag` writes by default.
#[test]
fn annotate_creates_a_tag_object_with_the_editors_message() {
    let repo = init_repo();
    run(
        repo.path(),
        &[
            "config",
            "core.editor",
            "sh -c 'printf %s \"annotated by the editor\" > \"$1\"' --",
        ],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_tag_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('a'));
    driver.press(&mut app, key('t'));
    answer(&mut driver, &mut app, "v1.0");
    answer(&mut driver, &mut app, "HEAD");

    assert_eq!(
        git(repo.path(), &["cat-file", "-t", "v1.0"]),
        "tag",
        "an annotated tag is an object, not just a ref"
    );
    assert_eq!(
        git(
            repo.path(),
            &["tag", "-l", "--format=%(contents:subject)", "v1.0"]
        ),
        "annotated by the editor"
    );
}

/// Without it, the lightweight tag wagit always made - and no editor runs.
#[test]
fn a_plain_tag_is_still_a_plain_ref_and_asks_no_editor() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_tag_transient();
    driver.press(&mut app, key('t'));
    // Both answers before looking: with two steps, checking after the
    // first sees no job either way - which is how an earlier version of
    // this assertion passed while the row asked for the terminal
    // unconditionally.
    for text in ["v0.1", "HEAD"] {
        for c in text.chars() {
            driver.press(&mut app, key(c));
        }
        driver.press(&mut app, Key::new(KeyCode::Enter));
    }

    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "no message and no signature, so nothing to ask on the terminal"
    );
    // The driver already ran it; what is left to claim is the slot.
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "an ordinary worker job",
    );

    assert_eq!(
        git(repo.path(), &["cat-file", "-t", "v0.1"]),
        "commit",
        "a lightweight tag points straight at the commit"
    );
}

/// `-e` alone does the same for a tag that would otherwise carry no
/// message: `git tag --edit` implies an object to put one in.
#[test]
fn the_edit_switch_alone_also_needs_the_terminal() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_tag_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('e'));
    driver.press(&mut app, key('t'));
    answer(&mut driver, &mut app, "v2.0");
    driver.press(&mut app, key('H'));
    driver.press(&mut app, key('E'));
    driver.press(&mut app, key('A'));
    driver.press(&mut app, key('D'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "not a worker job"
    );
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "`--edit` opens one, so it wants the screen"
    );
}
