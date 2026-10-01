//! `m p`, `magit-merge-preview`: what merging a revision into the current
//! branch would produce.
//!
//! A diff buffer, as magit's `magit-merge-preview-mode` derives from
//! `magit-diff-mode` - and deliberately a *less capable* one: `D` refuses
//! there, and its arguments are `("--no-ext-diff")` rather than the diff
//! popup's, so it opens with no diffstat.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;
use wagit_view::{Header, StatusLine};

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

/// The file rows as their headings read: kind, status and path.
fn files(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::File {
                path,
                old_path,
                merge_status,
                ..
            } => Some(format!(
                "{} {path}{}",
                merge_status.map_or("?", |status| status.word()),
                old_path
                    .as_ref()
                    .map_or(String::new(), |old| format!(" <- {old}"))
            )),
            _ => None,
        })
        .collect()
}

fn added_lines(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::DiffLine { kind, text, .. } if *kind == wagit_view::node::LineKind::Add => {
                Some(text.clone())
            }
            _ => None,
        })
        .collect()
}

/// `main` and `topic` change the same line differently, and `topic` adds a
/// file - so a preview has one conflicted file and one clean addition.
fn repo_with_a_conflict() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\nb\nc\n").expect("write");
    run(repo.path(), &["add", "f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);

    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("f.txt"), "a\nb\nTHEIRS\nc\n").expect("write");
    std::fs::write(repo.path().join("added.txt"), "new on topic\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "on topic"]);

    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("f.txt"), "a\nb\nOURS\nc\n").expect("write");
    run(repo.path(), &["commit", "-q", "-am", "on main"]);
    repo
}

fn open_preview(driver: &mut TestDriver, app: &mut App, rev: &str) {
    driver.press(app, key('m'));
    driver.press(app, key('p'));
    for c in rev.chars() {
        driver.press(app, key(c));
    }
    driver.press(app, Key::new(KeyCode::Enter));
}

/// The buffer magit renders, dumped from a real
/// `magit-merge-preview-mode`:
///
/// ```text
/// new file   added.txt (added in remote)
/// @@ -0,0 +1 @@
/// +new on topic
/// changed    f.txt (changed in both)
/// ```
///
/// Note `changed`, which no ordinary diff buffer says - merge-tree's
/// status words are magit's own for this buffer.
#[test]
fn m_p_shows_what_the_merge_would_produce() {
    let repo = repo_with_a_conflict();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");

    assert!(app.view().modal.is_none(), "the popup closed");
    assert_eq!(
        files(&app),
        vec!["new file added.txt".to_string(), "changed f.txt".into()]
    );
}

/// magit's header line, and the one diff-mode buffer that sets one.
#[test]
fn the_header_names_both_sides() {
    let repo = repo_with_a_conflict();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");

    assert_eq!(
        header(&app).as_deref(),
        Some("Preview merge of topic into main")
    );
}

/// The conflict markers arrive as ordinary *added* lines, which is how
/// magit's washer leaves them here - unlike the combined diff of a file
/// that is actually conflicted, where it paints the three sides.
#[test]
fn the_conflict_markers_are_ordinary_added_lines() {
    let repo = repo_with_a_conflict();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");

    // Which markers appear depends on the reader's own
    // `merge.conflictStyle` - a diff3 setting adds a `|||||||` base
    // section - so this asserts what they *are* rather than which ones
    // git chose to write.
    let added = added_lines(&app);
    assert!(added.contains(&"<<<<<<< .our".to_string()), "{added:?}");
    assert!(added.contains(&">>>>>>> .their".to_string()), "{added:?}");
    assert!(added.contains(&"THEIRS".to_string()), "{added:?}");
    assert!(
        !app.nodes().iter().any(|node| matches!(
            node,
            Node::DiffLine {
                kind: wagit_view::node::LineKind::OurHeading,
                ..
            }
        )),
        "no conflict painting in this buffer"
    );
}

/// `magit-merge-preview-mode`'s own `magit-diff-default-arguments` is
/// `("--no-ext-diff")` alone, where every other diff buffer's carries
/// `--stat` - so this one opens with no diffstat block.
#[test]
fn the_preview_has_no_diffstat() {
    let repo = repo_with_a_conflict();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");

    assert!(
        !app.nodes()
            .iter()
            .any(|node| matches!(node, Node::DiffStatFile { .. })),
        "no diffstat rows"
    );
}

/// `g` re-runs the read - against the merge base each time, which is what
/// makes a preview taken before a commit differ from one taken after.
#[test]
fn g_re_runs_the_preview() {
    let repo = repo_with_a_conflict();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");
    run(repo.path(), &["checkout", "-q", "topic"]);
    std::fs::write(repo.path().join("later.txt"), "later\n").expect("write");
    run(repo.path(), &["add", "later.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "later on topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    driver.press(&mut app, key('g'));

    assert!(
        files(&app).contains(&"new file later.txt".to_string()),
        "the new commit is in the preview: {:?}",
        files(&app)
    );
}

/// `magit-diff-refresh` opens with a `user-error` in this mode: the
/// preview buffer is a diff buffer that refuses that one command.
#[test]
fn d_refuses_in_the_preview_buffer() {
    let repo = repo_with_a_conflict();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");
    driver.press(&mut app, key('D'));

    assert!(app.view().modal.is_none(), "no popup opened");
    assert!(
        matches!(app.view().status, StatusLine::Error(text)
            if text.contains("Cannot use magit-diff-refresh")),
        "magit's own refusal"
    );
}

/// `q` buries back to where it was opened from, as every diff buffer does.
#[test]
fn q_buries_the_preview() {
    let repo = repo_with_a_conflict();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");
    driver.press(&mut app, key('q'));

    assert!(matches!(app.view().header, Header::Status(_)));
}

/// A merge with nothing to resolve still opens: every file comes back
/// `merged`, which is the one status magit gives no parenthesised suffix.
#[test]
fn a_clean_merge_previews_as_merged() {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("other.txt"), "theirs\n").expect("write");
    run(repo.path(), &["add", "other.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "on topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_preview(&mut driver, &mut app, "topic");

    assert_eq!(files(&app), vec!["new file other.txt".to_string()]);
}
