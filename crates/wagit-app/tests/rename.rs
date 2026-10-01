//! `R`, `magit-file-rename` - `git mv` for a tracked file, a plain
//! filesystem rename for an untracked one. The source is resolved from
//! point (no picker, no free-text source question - the same directness
//! `K` already has); only the destination is a bare prompt, and its
//! wording names the file being moved, which the step builds from what
//! the prompt was opened on.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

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
        _ => None,
    }
}

fn tracked_files(repo: &std::path::Path) -> Vec<String> {
    String::from_utf8(
        std::process::Command::new("git")
            .args(["ls-files"])
            .current_dir(repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .lines()
    .map(str::to_string)
    .collect()
}

fn file_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::File { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no File node for {path}"))
}

fn hunk_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::Hunk { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no Hunk node for {path}"))
}

/// `R`'s prompt names the file it resolved from point, worded by the step
/// itself from what the prompt was opened on.
#[test]
fn r_opens_a_bare_prompt_naming_the_file_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('R'));

    assert_eq!(
        prompt(&app).as_deref(),
        Some("Move committed.txt to destination (enter to confirm, esc to cancel):")
    );
    assert!(
        !matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "a transient here would be a widget magit does not draw"
    );
}

/// A tracked file goes through `git mv` - checked by its new name showing
/// up tracked and its old name not existing at all, rather than an
/// untracked add-plus-delete.
#[test]
fn rename_on_a_tracked_file_uses_git_mv() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    driver.press(&mut app, key('R'));
    type_text(&mut driver, &mut app, "renamed.txt");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(!repo.path().join("committed.txt").exists());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("renamed.txt")).unwrap(),
        "changed\n"
    );
    assert!(tracked_files(repo.path()).contains(&"renamed.txt".to_string()));
    assert!(app.view().modal.is_none(), "the prompt closed");
}

/// An untracked file falls back to a plain filesystem rename - neither
/// name is ever tracked, matching `magit-file-rename`'s own
/// `(if (magit-file-tracked-p file) (magit-call-git "mv" ...) (rename-file
/// ...))` branch.
#[test]
fn rename_on_an_untracked_file_uses_a_plain_filesystem_rename() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "new.txt"));
    driver.press(&mut app, key('R'));
    type_text(&mut driver, &mut app, "moved.txt");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(!repo.path().join("new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("moved.txt")).unwrap(),
        "brand new\n"
    );
    let tracked = tracked_files(repo.path());
    assert!(!tracked.contains(&"new.txt".to_string()));
    assert!(
        !tracked.contains(&"moved.txt".to_string()),
        "still untracked - a plain rename, not `git add` in disguise"
    );
}

/// Magit's own `dstfile` computation: a destination *ending in a slash*
/// moves the file into that directory, keeping its own basename, rather
/// than becoming that literal path. This is `directory-name-p` - a pure
/// string test, checked against a real `emacs -Q --batch` rather than
/// assumed - so the trailing slash is load-bearing, not merely accepted.
/// `git mv` already does this natively for a tracked file - this
/// specifically drives the *untracked* branch (a plain filesystem rename,
/// which POSIX `rename(2)` does not do for a directory target on its
/// own), the one case wagit's own `resolve_rename_destination` is
/// actually responsible for.
#[test]
fn renaming_an_untracked_file_into_an_existing_directory_keeps_the_original_basename() {
    let repo = init_repo();
    std::fs::create_dir(repo.path().join("sub")).unwrap();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "new.txt"));
    driver.press(&mut app, key('R'));
    type_text(&mut driver, &mut app, "sub/");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(!repo.path().join("new.txt").exists());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("sub/new.txt")).unwrap(),
        "brand new\n"
    );
}

/// A destination naming an existing directory *without* a trailing slash
/// is a **literal** path, not shorthand for moving into it - Magit's own
/// `directory-name-p` never looks at the filesystem to decide. Real Magit
/// then refuses with "sub already exists" (`file-exists-p`) before ever
/// running `mv`/`rename-file`; wagit surfaces the same refusal as a
/// failed command rather than silently guessing what was meant.
#[test]
fn renaming_onto_a_directory_name_with_no_trailing_slash_refuses_rather_than_guessing() {
    let repo = init_repo();
    std::fs::create_dir(repo.path().join("sub")).unwrap();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "new.txt"));
    driver.press(&mut app, key('R'));
    type_text(&mut driver, &mut app, "sub");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        repo.path().join("new.txt").exists(),
        "nothing moved - the bare directory name is a literal, existing path"
    );
    assert!(!repo.path().join("sub/new.txt").exists());
}

/// Magit's own guard (`file-exists-p dstfile`) refuses a destination that
/// already names a file, for both branches - but it matters most on the
/// untracked one, where nothing else would catch it: `git mv` refuses an
/// existing destination on its own, but POSIX `rename(2)` silently
/// replaces one. Without this check an untracked rename onto an existing
/// name would clobber that file's content with no warning at all.
#[test]
fn renaming_onto_an_existing_file_refuses_rather_than_clobbering_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("keep.txt"), "do not lose this\n").unwrap();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "new.txt"));
    driver.press(&mut app, key('R'));
    type_text(&mut driver, &mut app, "keep.txt");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        std::fs::read_to_string(repo.path().join("keep.txt")).unwrap(),
        "do not lose this\n",
        "the existing file must survive untouched"
    );
    assert!(repo.path().join("new.txt").exists(), "nothing moved");
}

/// `R` is bound in the base keymap Magit shares across every buffer, not
/// `magit-status-mode-map` alone, so it acts on a revision buffer's file
/// row too - the real working-tree file, not something scoped to the
/// commit shown.
#[test]
fn rename_works_from_the_revision_buffer_too() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(matches!(
        app.view().header,
        wagit_view::Header::Revision { .. }
    ));
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('R'));
    type_text(&mut driver, &mut app, "renamed.txt");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(!repo.path().join("committed.txt").exists());
    assert!(repo.path().join("renamed.txt").exists());
}

/// Real Magit's own default (`magit-section-value-if '(file submodule)`)
/// matches only the section at point, with no walk up to an enclosing
/// file - the same restriction `K`'s own fix pinned. wagit has no
/// completing-read to hand that "no default" case to, so it declines.
#[test]
fn rename_does_nothing_from_a_hunk_row() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('R'));

    assert!(
        app.view().modal.is_none(),
        "no default to prefill the destination with, so no prompt opens"
    );
}

/// No file at point - a section header, say - is a silent no-op.
#[test]
fn rename_does_nothing_without_a_file_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(0); // the "Staged changes" section header

    driver.press(&mut app, key('R'));

    assert!(app.view().modal.is_none());
    assert!(repo.path().join("committed.txt").exists());
}

/// An empty answer (Enter with nothing typed) renames nothing.
#[test]
fn rename_does_nothing_on_an_empty_destination() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    driver.press(&mut app, key('R'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(repo.path().join("committed.txt").exists());
}
