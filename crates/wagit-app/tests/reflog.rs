//! The reflog buffer - magit's `magit-reflog-mode`, opened by the log
//! popup's `r`, `O` and `H`.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;
use wagit_view::{Header, ModalView};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn header(app: &App) -> Option<String> {
    match app.view().header {
        Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

/// `(action, summary)` per row, in the order the buffer shows them.
fn rows(app: &App) -> Vec<(String, String)> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Reflog {
                action, summary, ..
            } => Some((action.clone(), summary.clone())),
            _ => None,
        })
        .collect()
}

/// A repo whose HEAD reflog has one of each interesting action.
fn repo_with_history() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").expect("write");
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    repo
}

/// `l r` is `magit-reflog-current`: the checked-out branch's own log,
/// headed `Reflog for <ref>` as magit heads it.
#[test]
fn l_r_opens_the_current_branchs_reflog() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));

    assert_eq!(header(&app).as_deref(), Some("Reflog for main"));
    assert!(app.view().modal.is_none(), "the popup closed");
    // The *branch's* log, which is not HEAD's: a checkout moves HEAD and
    // leaves `refs/heads/main` where it was, so those rows are absent here
    // and present under `l H`. That difference is the whole of what
    // separates the two rows.
    assert_eq!(
        rows(&app),
        vec![
            ("commit".to_string(), "second commit".into()),
            ("initial".to_string(), "initial commit".into()),
        ]
    );
}

/// The rows are numbered from zero, which is what magit prints in place of
/// git's `HEAD@{N}` selector.
#[test]
fn the_rows_are_numbered_from_zero() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));

    let numbers: Vec<usize> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Reflog { index, .. } => Some(*index),
            _ => None,
        })
        .collect();
    assert_eq!(numbers, vec![0, 1]);
}

/// `l H` is `magit-reflog-head`, which names `HEAD` whatever is checked
/// out - the header is where that shows.
#[test]
fn l_h_opens_heads_reflog_by_name() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('H'));

    assert_eq!(header(&app).as_deref(), Some("Reflog for HEAD"));
    // HEAD's log records the checkouts a branch's own log never sees.
    assert_eq!(
        rows(&app)
            .first()
            .map(|(action, summary)| (action.as_str().to_string(), summary.as_str().to_string())),
        Some((
            "checkout".to_string(),
            "moving from topic to main".to_string()
        ))
    );
}

/// `l O` is `magit-reflog-other`, which reads a ref first with
/// `magit-read-local-branch-or-ref` - REQUIRE-MATCH `t`, so a name git has
/// no ref for cannot answer it.
#[test]
fn l_o_reads_a_ref_and_refuses_one_that_does_not_exist() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('O'));
    // `magit-read-local-branch-or-ref` has a DEF, so the editor opens
    // holding the current branch rather than empty.
    while matches!(app.view().modal, Some(ModalView::Input { typed, .. }) if !typed.is_empty()) {
        driver.press(&mut app, Key::new(wagit_app::KeyCode::Backspace));
    }
    for c in "no-such-ref".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(wagit_app::KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "still asking: the reflog of a ref git has not got is not a thing"
    );

    for _ in 0.."no-such-ref".len() {
        driver.press(&mut app, Key::new(wagit_app::KeyCode::Backspace));
    }
    for c in "topic".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(wagit_app::KeyCode::Enter));

    assert_eq!(header(&app).as_deref(), Some("Reflog for topic"));
    assert_eq!(
        rows(&app),
        vec![("branch".to_string(), "Created from HEAD".into())],
        "a branch's own log starts where it was created"
    );
}

/// A reflog row is a `commit` section in magit, so `RET` opens the commit
/// - the same binding a log row has.
#[test]
fn ret_on_a_reflog_row_opens_the_commit() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    let row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Reflog { .. }))
        .expect("a reflog row");
    app.select(row);
    app.visit().expect("RET");

    assert!(
        matches!(app.view().header, Header::Revision { .. }),
        "the revision buffer, as `magit-show-commit` opens it"
    );
}

/// `q` is `magit-mode-bury-buffer` here as everywhere else.
#[test]
fn q_buries_the_reflog_back_to_the_status_buffer() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('q'));

    assert!(matches!(app.view().header, Header::Status(_)));
}
