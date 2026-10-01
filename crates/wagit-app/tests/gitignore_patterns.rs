//! What `i`'s pattern prompt completes over, and what it opens holding.
//!
//! ```elisp
//! (defun magit-gitignore-read-pattern (&optional directory)
//!   (let ((choices (magit--gitignore-patterns directory))
//!         (default (magit-current-file)))
//!     (when default
//!       (when directory
//!         (setq default (substring default (length (file-relative-name
//!                                                   directory (magit-toplevel))))))
//!       (setq default (concat "/" default))
//!       (unless (member default choices)
//!         (setq default (concat "*." (file-name-extension default)))
//!         (unless (member default choices)
//!           (setq default nil))))
//!     (magit-completing-read "File or pattern to ignore"
//!                            choices nil 'any nil nil default)))
//! ```
//!
//! Two things wagit did not have: the `choices`, and the fall-through.
//! `/path` is offered only when it is *among* those choices - failing that
//! `*.<ext>`, failing that nothing at all. Since the choices are built from
//! untracked files, that means a **tracked** file under point gets the
//! extension glob or an empty prompt, never its own path: you do not
//! usually gitignore something git is already tracking.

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

fn typed(app: &App) -> String {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => typed.to_string(),
        _ => panic!("no input modal"),
    }
}

fn candidates(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Input { candidates, .. }) => candidates
            .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
            .unwrap_or_default(),
        _ => panic!("no input modal"),
    }
}

/// Puts point on the status row for `path`.
fn to_file(driver: &mut TestDriver, app: &mut App, path: &str) {
    for _ in 0..60 {
        if matches!(app.focused_node(), Some(Node::File { path: p, .. }) if p == path) {
            return;
        }
        driver.press(app, key('n'));
    }
    panic!("no row for {path}");
}

/// `magit--gitignore-patterns`: `*.<ext>` globs plain, then every untracked
/// file, untracked-only directory and per-directory glob with a `/` in
/// front, all sorted.
#[test]
fn the_prompt_completes_over_magits_own_pattern_list() {
    let repo = init_repo();
    std::fs::write(repo.path().join("junk.log"), "noise\n").unwrap();
    std::fs::create_dir_all(repo.path().join("build")).unwrap();
    std::fs::write(repo.path().join("build/out.o"), "obj\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_gitignore_transient();
    driver.press(&mut app, key('t'));

    let offered = candidates(&app);
    assert!(offered.contains(&"*.log".to_string()), "{offered:?}");
    assert!(offered.contains(&"/junk.log".to_string()), "{offered:?}");
    assert!(
        offered.contains(&"/build/".to_string()),
        "a directory holding only untracked files, listed as one: {offered:?}"
    );
    assert!(
        offered.contains(&"/build/*.o".to_string()),
        "and the per-directory glob: {offered:?}"
    );
    assert_eq!(
        offered
            .clone()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect::<Vec<_>>(),
        offered,
        "sorted, as magit sorts them"
    );
}

/// The first arm: the file at point is untracked, so `/path` is among the
/// choices and is what the prompt opens holding.
#[test]
fn an_untracked_file_at_point_prefills_its_own_path() {
    let repo = init_repo();
    std::fs::write(repo.path().join("junk.log"), "noise\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    to_file(&mut driver, &mut app, "junk.log");
    app.open_gitignore_transient();
    driver.press(&mut app, key('t'));

    assert_eq!(typed(&app), "/junk.log");
}

/// The second arm. A *tracked* file's path is never among the choices, so
/// magit falls back to the extension glob - which is there only because
/// some untracked file shares the extension.
#[test]
fn a_tracked_file_at_point_falls_back_to_the_extension_glob() {
    let repo = init_repo();
    std::fs::write(repo.path().join("notes.log"), "notes\n").unwrap();
    run(repo.path(), &["add", "notes.log"]);
    run(repo.path(), &["commit", "-q", "-m", "track notes.log"]);
    std::fs::write(repo.path().join("notes.log"), "changed\n").unwrap();
    // An untracked file of the same extension, which is what puts `*.log`
    // among the choices at all.
    std::fs::write(repo.path().join("other.log"), "noise\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    to_file(&mut driver, &mut app, "notes.log");
    app.open_gitignore_transient();
    driver.press(&mut app, key('t'));

    assert_eq!(
        typed(&app),
        "*.log",
        "`/notes.log` is not among the choices, so the glob is"
    );
}

/// The third arm: neither is offered, so nothing is - magit sets DEF to
/// nil rather than proposing a pattern it did not derive from anything.
#[test]
fn a_tracked_file_with_no_matching_glob_prefills_nothing() {
    let repo = init_repo();
    std::fs::write(repo.path().join("notes.txt"), "notes\n").unwrap();
    run(repo.path(), &["add", "notes.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "track notes.txt"]);
    std::fs::write(repo.path().join("notes.txt"), "changed\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    to_file(&mut driver, &mut app, "notes.txt");
    app.open_gitignore_transient();
    driver.press(&mut app, key('t'));

    assert_eq!(
        typed(&app),
        "",
        "no untracked `.txt` anywhere, so `*.txt` is not a choice either"
    );
}

/// `i s` passes its directory through, so both the choices and the
/// fall-through are computed relative to the file the rule goes into.
#[test]
fn the_subdir_rows_choices_are_relative_to_the_directory_chosen() {
    let repo = init_repo();
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    std::fs::write(repo.path().join("src/tracked.txt"), "tracked\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "add src"]);
    std::fs::write(repo.path().join("src/junk.log"), "noise\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    to_file(&mut driver, &mut app, "src/junk.log");
    app.open_gitignore_transient();
    driver.press(&mut app, key('s'));
    driver.press(&mut app, Key::new(KeyCode::Enter)); // accept `src`

    assert_eq!(
        typed(&app),
        "/junk.log",
        "relative to `src/.gitignore`, not to the worktree root"
    );
    let offered = candidates(&app);
    assert!(
        offered.contains(&"/junk.log".to_string()),
        "and so are the choices: {offered:?}"
    );
    assert!(
        !offered.contains(&"/src/junk.log".to_string()),
        "the directory prefix is stripped, not kept: {offered:?}"
    );
}
