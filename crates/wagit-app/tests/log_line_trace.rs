//! `l -L` through the popup (#78): the switch reaching a real log buffer,
//! and the header sentence's third clause.
//!
//! `wagit-git/tests/log_line_trace.rs` covers what git is asked and how
//! its output is structured. This covers the half that only the session
//! can show - that the popup's value gets there at all, and what the
//! buffer's heading then says.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::Header;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn header(app: &App) -> Option<String> {
    match app.view().header {
        Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, Key::char(c));
    }
}

fn enter(driver: &mut TestDriver, app: &mut App) {
    driver.press(app, Key::new(KeyCode::Enter));
}

/// One file, four commits, one of them outside the traced range.
fn traced_file() -> tempfile::TempDir {
    let repo = init_repo();
    let path = repo.path().join("f.txt");
    std::fs::write(&path, "aaa\nbbb\nccc\nddd\neee\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "c1 add the file"]);
    for (from, to, message) in [
        ("ccc\n", "ccc-v2\n", "c2 touches line 3"),
        ("eee\n", "eee-v2\n", "c3 touches line 5, outside the range"),
        ("bbb\n", "bbb-v2\n", "c4 touches line 2"),
    ] {
        let text = std::fs::read_to_string(&path).expect("read");
        std::fs::write(&path, text.replace(from, to)).expect("write");
        run(repo.path(), &["commit", "-q", "-am", message]);
    }
    repo
}

/// Opens `l`, optionally sets `-L`, then runs `l l` (the current branch's
/// log).
fn log_with_trace(repo: &std::path::Path, trace: Option<&str>) -> App {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, Key::char('l'));
    if let Some(trace) = trace {
        driver.press(&mut app, Key::char('-'));
        driver.press(&mut app, Key::char('L'));
        type_text(&mut driver, &mut app, trace);
        enter(&mut driver, &mut app);
    }
    driver.press(&mut app, Key::char('l'));
    assert!(app.view().modal.is_none(), "the popup closed");
    app
}

/// **The header sentence's third clause**, which had nothing to print
/// while `-L` was dim - `log_buffer::header_line_sentence`'s own doc said
/// so. Magit's is `(seq-some (##and (string-prefix-p "-L" %) (concat " "
/// %)) args)`: the whole argument, `-L` prefix included, which wagit has
/// to put back since it stores only what follows the prefix.
#[test]
fn the_header_sentence_names_the_traced_range() {
    let repo = traced_file();

    assert_eq!(
        header(&log_with_trace(repo.path(), None)).as_deref(),
        Some("Commits in main"),
        "without the switch, the sentence is unchanged"
    );
    assert_eq!(
        header(&log_with_trace(repo.path(), Some("2,3:f.txt"))).as_deref(),
        Some("Commits in main -L2,3:f.txt"),
        "the `-L` prefix is part of what magit prints here"
    );
}

/// The switch reaches the read, which the header assertion above cannot
/// show on its own: a value that only decorated the heading would pass
/// that and leave the buffer listing every commit.
///
/// Counted by *rows* rather than by parsing them, since the traced log's
/// commits also carry diff rows - the point is only that the two buffers
/// differ, and in which direction the commit list moved.
#[test]
fn the_switch_narrows_the_log_to_the_traced_range() {
    let repo = traced_file();

    let plain = log_with_trace(repo.path(), None);
    let traced = log_with_trace(repo.path(), Some("2,3:f.txt"));

    let commits = |app: &App| {
        app.view()
            .rows
            .iter()
            .filter(|row| format!("{row:?}").contains("touches line"))
            .count()
    };

    assert_eq!(
        commits(&plain),
        3,
        "a plain log lists all three 'touches line' commits"
    );
    assert_eq!(
        commits(&traced),
        2,
        "the one touching line 5 is outside the range"
    );
}
