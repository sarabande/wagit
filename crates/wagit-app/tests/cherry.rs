//! `Y`, magit's `magit-cherry`: a plain command that reads two branches
//! and opens a sixth buffer showing what one has that the other does not.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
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

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

fn prompt(app: &App) -> Option<(String, Vec<String>)> {
    match app.view().modal {
        Some(ModalView::Input {
            prompt, candidates, ..
        }) => Some((
            prompt.to_string(),
            candidates
                .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
                .unwrap_or_default(),
        )),
        _ => None,
    }
}

fn typed(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
        _ => None,
    }
}

fn summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Cherry { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

/// `main` plus a `topic` two commits ahead of it.
fn repo_with_topic() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    for n in ["one", "two"] {
        std::fs::write(repo.path().join(format!("{n}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-q", "-m", n]);
    }
    run(repo.path(), &["checkout", "-q", "main"]);
    repo
}

/// Two questions, both pickers - magit's `magit-read-branch` then
/// `magit-read-other-branch`, whose `exclude` argument drops the head from
/// the second list.
#[test]
fn y_reads_two_branches_and_the_second_excludes_the_first() {
    let repo = repo_with_topic();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('Y'));

    let (question, candidates) = prompt(&app).expect("a picker");
    assert_eq!(question, "Cherry head");
    assert!(candidates.contains(&"topic".to_string()), "{candidates:?}");
    assert!(candidates.contains(&"main".to_string()));

    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let (question, candidates) = prompt(&app).expect("a second picker");
    assert_eq!(question, "Cherry upstream");
    assert!(
        !candidates.contains(&"topic".to_string()),
        "the head is excluded: {candidates:?}"
    );

    // No transient is drawn: magit's `magit-cherry` is a plain command.
    assert!(!matches!(
        app.view().modal,
        Some(ModalView::Transient { .. })
    ));
}

/// A bare prompt honours REQUIRE-MATCH exactly as a popup's step does -
/// the same `Step`s run through both. `magit-read-branch` passes `t`, so a
/// name that is no branch cannot answer the question, and the prompt stays
/// on it rather than carrying the text into `git cherry`.
#[test]
fn y_refuses_a_head_that_is_not_a_branch() {
    let repo = repo_with_topic();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('Y'));

    type_text(&mut driver, &mut app, "no-such-branch");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let (question, _) = prompt(&app).expect("still asking");
    assert_eq!(
        question, "Cherry head",
        "the first question, not the second"
    );
    assert_eq!(
        typed(&app).as_deref(),
        Some("no-such-branch"),
        "and what was typed is still there to fix"
    );
}

/// The second question opens prefilled with the head's upstream, which is
/// magit's own default answer there.
#[test]
fn the_upstream_question_is_prefilled_from_the_heads_upstream() {
    let repo = repo_with_topic();
    let remote = tempfile::TempDir::new().expect("temp dir");
    run(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["push", "-q", "-u", "origin", "topic"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('Y'));
    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(typed(&app).as_deref(), Some("origin/topic"));
}

/// The buffer itself: two header lines and one counted section, newest
/// commit first - `magit-log-wash-log` reverses git's output for the
/// `cherry` style.
#[test]
fn the_cherry_buffer_lists_what_the_head_has_and_the_upstream_does_not() {
    let repo = repo_with_topic();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('Y'));
    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    type_text(&mut driver, &mut app, "main");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let Header::Cherry {
        head,
        upstream,
        head_summary,
        ..
    } = app.view().header
    else {
        panic!("the cherry buffer heads with Head:/Upstream:");
    };
    assert_eq!((head, upstream), ("topic", "main"));
    assert_eq!(head_summary, "two");

    let titles: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::SectionHeader { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(titles, vec!["Cherry commits (2)".to_string()]);
    assert_eq!(
        summaries(&app),
        vec!["two".to_string(), "one".to_string()],
        "newest first"
    );
}

/// `magit-cherry-margin` is `(t age … t 18)` - shown, spelled out, with
/// the author. That is the log buffer's configuration, not the refs
/// buffer's, whose INIT is nil and which therefore shows no margin at all
/// on the very same kind of row.
#[test]
fn the_cherry_buffer_shows_a_margin_where_the_refs_buffer_does_not() {
    let repo = repo_with_topic();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('Y'));
    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    type_text(&mut driver, &mut app, "main");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        app.view().margin,
        Some(wagit_view::Margin {
            style: wagit_view::MarginStyle::Age,
            details: true,
            author_width: 18,
            shortstat: false,
        })
    );
    // The rows carry what it needs.
    let authored = app.nodes().iter().any(|node| match node {
        Node::Cherry { author, date, .. } => !author.is_empty() && *date > 0,
        _ => false,
    });
    assert!(authored, "a cherry row carries its author and date");

    // The refs buffer draws none, on the same kind of row.
    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    assert_eq!(app.view().margin, None);
}

/// `RET` on a cherry opens it in the revision buffer, and `q` buries back
/// to status - `magit-cherry-mode-map` binds `q` to
/// `magit-log-bury-buffer`.
#[test]
fn ret_shows_a_cherry_and_q_buries_the_buffer() {
    let repo = repo_with_topic();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('Y'));
    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    type_text(&mut driver, &mut app, "main");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    driver.press(&mut app, key('n'));
    assert!(matches!(app.focused_node(), Some(Node::Cherry { .. })));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    let Header::Revision { sha, .. } = app.view().header else {
        panic!("RET opens the revision buffer");
    };
    assert!(!sha.is_empty());

    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('q'));
    assert!(matches!(app.view().header, Header::Status(_)));
}

/// `g` re-runs the read against the two branches the buffer holds.
#[test]
fn g_re_reads_the_cherries() {
    let repo = repo_with_topic();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('Y'));
    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    type_text(&mut driver, &mut app, "main");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(summaries(&app).len(), 2);

    run(repo.path(), &["checkout", "-q", "topic"]);
    std::fs::write(repo.path().join("three.txt"), "x\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "three"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    driver.press(&mut app, key('g'));
    assert_eq!(
        summaries(&app),
        vec!["three".to_string(), "two".to_string(), "one".to_string()]
    );
}

/// Esc abandons the prompt at either step, and nothing opens.
#[test]
fn esc_abandons_the_prompt() {
    let repo = repo_with_topic();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('Y'));
    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert!(app.view().modal.is_none());
    assert!(matches!(app.view().header, Header::Status(_)));

    driver.press(&mut app, key('Y'));
    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert!(app.view().modal.is_none());
    assert!(matches!(app.view().header, Header::Status(_)));
}
