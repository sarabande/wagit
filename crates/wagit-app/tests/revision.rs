//! The revision buffer - magit's `RET` on a commit, which opens the full
//! account of it: refs and hash, author and committer, where it sits among
//! branches and tags, the whole message, then the diff.
//!
//! Every expectation was read off a real Doom Magit revision buffer,
//! dumped as plain text rather than recalled. `RET` and `TAB` used to do
//! the same thing on a commit row; in magit they don't, and now they
//! don't here either.

mod support;

use support::{init_repo, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::Header;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn showing_revision(app: &App) -> bool {
    matches!(app.view().header, Header::Revision { .. })
}

/// One header field's value, e.g. `Author:`.
fn field(app: &App, wanted: &str) -> Option<String> {
    app.nodes().iter().find_map(|node| match node {
        Node::RevisionField { label, value } if *label == wanted => Some(value.clone()),
        _ => None,
    })
}

fn fields(app: &App) -> Vec<&'static str> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::RevisionField { label, .. } => Some(*label),
            _ => None,
        })
        .collect()
}

fn message(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::MessageLine { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn kinds(app: &App) -> Vec<&'static str> {
    app.nodes().iter().map(node_kind).collect()
}

fn node_kind(node: &Node) -> &'static str {
    match node {
        Node::Commit { .. } => "commit",
        Node::File { .. } => "file",
        Node::Hunk { .. } => "hunk",
        Node::DiffLine { .. } => "line",
        Node::RevisionField { .. } => "field",
        Node::MessageLine { .. } => "message",
        Node::Spacer => "spacer",
        Node::Empty => "empty",
        _ => "other",
    }
}

/// Moves point onto the first commit row of the status buffer, under
/// "Recent commits".
fn to_first_commit(app: &mut App) {
    for _ in 0..40 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            return;
        }
        app.handle_key(key('n'));
    }
    panic!("no commit row found in the status buffer");
}

/// `D t` is `magit-diff-toggle-refine-hunk`. Without a prefix argument it
/// is a plain on/off toggle — the three-state form needs a prefix, which
/// wagit has no equivalent of.
///
/// It is a plain `defun` in magit's `[Toggle]` group rather than a
/// `:transient t` suffix, so it *closes* the popup — unlike the log
/// popup's margin rows, which stay open.
#[test]
fn d_t_toggles_hunk_refinement_and_closes_the_popup() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_log().expect("open_log");
    app.handle_key(Key::new(KeyCode::Enter));
    assert!(showing_revision(&app));
    assert!(app.view().refine_hunks, "magit refines by default");

    app.handle_key(key('D'));
    assert!(app.view().modal.is_some(), "the diff refresh popup opened");
    app.handle_key(key('t'));

    assert!(!app.view().refine_hunks);
    assert!(app.view().modal.is_none(), "a plain defun exits the prefix");
}

/// `D -U 1 g` is the whole point of buffer arguments: the showing diff is
/// re-read with fewer context lines. This is what `DiffQuery` bought - the
/// buffer holds the read that produced it, not just its result.
#[test]
fn d_re_reads_the_showing_diff_with_the_context_it_was_given() {
    let repo = init_repo();
    let lines: String = (1..=20).map(|n| format!("line{n}\n")).collect();
    std::fs::write(repo.path().join("wide.txt"), &lines).unwrap();
    run(repo.path(), &["add", "wide.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "twenty lines"]);
    std::fs::write(
        repo.path().join("wide.txt"),
        lines.replace("line10\n", "CHANGED\n"),
    )
    .unwrap();
    run(repo.path(), &["commit", "-q", "-am", "change the middle"]);

    let mut app = new_app(repo.path());
    app.open_log().expect("open_log");
    app.handle_key(Key::new(KeyCode::Enter));
    let wide = context_rows(&app);
    assert_eq!(wide, 6, "git's default three lines either side");

    app.handle_key(key('D'));
    app.handle_key(key('-'));
    app.handle_key(key('U'));
    app.handle_key(Key::new(KeyCode::Backspace));
    app.handle_key(key('1'));
    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('g'));

    assert!(showing_revision(&app), "still the same buffer");
    assert_eq!(context_rows(&app), 2);
}

/// How many unchanged diff lines the buffer is showing.
fn context_rows(app: &App) -> usize {
    app.nodes()
        .iter()
        .filter(|n| {
            matches!(
                n,
                Node::DiffLine {
                    kind: wagit_view::node::LineKind::Context,
                    ..
                }
            )
        })
        .count()
}

/// Magit binds `D` in `magit-mode-map`, but wagit binds it in the diff
/// buffer only - the same call `L` makes, and for the same reason: the
/// status buffer's own diff arguments are not parameterised here.
#[test]
fn d_does_nothing_outside_the_diff_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.handle_key(key('D'));

    assert!(app.view().modal.is_none());
}

#[test]
fn enter_on_a_log_commit_opens_the_revision_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_log().expect("open_log");

    app.handle_key(Key::new(KeyCode::Enter));

    assert!(
        showing_revision(&app),
        "a fourth buffer, as magit opens a fourth window"
    );
    assert_eq!(
        field(&app, "Author:").as_deref(),
        Some("Test <test@example.com>"),
        "{:?}",
        app.nodes().len()
    );
    assert!(field(&app, "AuthorDate:").is_some());
    assert_eq!(
        field(&app, "Commit:").as_deref(),
        Some("Test <test@example.com>")
    );
    assert!(field(&app, "CommitDate:").is_some());
    assert_eq!(
        message(&app),
        vec!["initial commit"],
        "the full message, then the diff"
    );
    assert!(kinds(&app).contains(&"file"), "{:?}", kinds(&app));
}

/// Magit shows `Parent:` once per parent and lists only the *local*
/// branches for `Merged:`/`Contained:`. An empty answer drops the line.
#[test]
fn the_header_lines_follow_magits_order_and_omit_the_empty_ones() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);

    let mut app = new_app(repo.path());
    app.open_log().expect("open_log");
    app.handle_key(Key::new(KeyCode::Enter));

    assert_eq!(
        fields(&app),
        vec![
            "Author:",
            "AuthorDate:",
            "Commit:",
            "CommitDate:",
            "Parent:",
            "Merged:",
            "Contained:",
            "Follows:"
        ],
        "magit's own order, with Precedes: absent because nothing later is tagged"
    );
    assert_eq!(field(&app, "Follows:").as_deref(), Some("v1.0 (1)"));
    assert!(
        field(&app, "Parent:").is_some_and(|parent| parent.ends_with("initial commit")),
        "the parent's summary rides along with its hash"
    );
}

/// A merge has two parents and no diff of its own - magit prints "(empty)".
#[test]
fn a_merge_shows_both_parents_and_an_empty_diff() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("feature.txt"), "f\n").unwrap();
    run(repo.path(), &["add", "feature.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "feature work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(
        repo.path(),
        &[
            "merge",
            "-q",
            "--no-ff",
            "feature",
            "-m",
            "Merge branch 'feature'",
        ],
    );

    let mut app = new_app(repo.path());
    app.open_log().expect("open_log");
    app.handle_key(Key::new(KeyCode::Enter));

    let parents: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::RevisionField {
                label: "Parent:",
                value,
            } => Some(value.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(parents.len(), 2, "{parents:?}");
    assert!(kinds(&app).contains(&"empty"), "{:?}", kinds(&app));
    assert!(
        !kinds(&app).contains(&"file"),
        "a merge's own diff has nothing in it"
    );
}

#[test]
fn enter_opens_the_revision_buffer_from_the_status_buffer_too() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    to_first_commit(&mut app);

    app.handle_key(Key::new(KeyCode::Enter));

    assert!(showing_revision(&app));
}

/// `q` is `magit-mode-bury-buffer` all the way down: the revision buffer
/// returns to whichever buffer opened it, not always to status.
#[test]
fn q_returns_to_the_buffer_that_opened_the_revision() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.open_log().expect("open_log");
    app.handle_key(Key::new(KeyCode::Enter));
    assert!(showing_revision(&app));
    app.handle_key(Key::char('q'));
    assert!(
        matches!(app.view().header, Header::Log { .. }),
        "back to the log"
    );

    to_first_commit(&mut app);
    app.handle_key(Key::new(KeyCode::Enter));
    assert!(showing_revision(&app));
    app.handle_key(Key::char('q'));
    assert!(
        matches!(app.view().header, Header::Log { .. }),
        "and back to the log again"
    );
}

// ---- the diff popup (`d`), magit's magit-diff ----

fn press(app: &mut App, key: Key) {
    app.handle_key(key);
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn input_prompt(app: &App) -> String {
    match app.view().modal {
        Some(wagit_view::ModalView::Input { prompt, .. }) => prompt.to_string(),
        _ => panic!("expected an input step"),
    }
}

fn key_code(code: KeyCode) -> Key {
    Key::new(code)
}

fn action_keys(app: &App) -> Vec<(&str, bool)> {
    let Some(wagit_view::ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("expected a transient");
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, _, on)| (k, on))
        .collect()
}

/// Ported from the dumped `magit-diff` layout: eight actions in magit's
/// order, thirteen switches in three columns. The rows wagit can't run are
/// listed in place and dimmed, as everywhere else.
#[test]
fn the_diff_popup_matches_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    press(&mut app, key('d'));

    let rows = action_keys(&app);
    assert_eq!(
        rows.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        vec!["d", "r", "p", "u", "s", "w", "c", "t"],
        "magit's own order"
    );
    let live: Vec<&str> = rows.iter().filter(|(_, on)| *on).map(|(k, _)| *k).collect();
    assert_eq!(
        live,
        vec!["r", "u", "s", "w", "c", "t"],
        "dwim and paths stay dimmed"
    );
}

#[test]
fn diff_unstaged_and_staged_show_what_the_status_buffer_holds() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nSTAGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nSTAGED\nWORKTREE\n",
    )
    .unwrap();
    let mut app = new_app(repo.path());

    press(&mut app, key('d'));
    press(&mut app, key('s'));
    assert!(matches!(app.view().header, Header::Log { subject } if subject == "Staged changes"));
    assert!(kinds(&app).contains(&"file"), "{:?}", kinds(&app));

    press(&mut app, key('q'));
    press(&mut app, key('d'));
    press(&mut app, key('u'));
    assert!(matches!(app.view().header, Header::Log { subject } if subject == "Unstaged changes"));
}

/// `d w` is the one that isn't just a status section: HEAD against the
/// worktree, so staged and unstaged change arrive as one diff.
#[test]
fn diff_worktree_combines_both_kinds_of_change() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nSTAGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nSTAGED\nWORKTREE\n",
    )
    .unwrap();
    let mut app = new_app(repo.path());

    press(&mut app, key('d'));
    press(&mut app, key('w'));

    assert!(matches!(app.view().header, Header::Log { subject } if subject == "Worktree"));
    let files = kinds(&app).iter().filter(|k| **k == "file").count();
    assert_eq!(files, 1, "one entry for the path, not one per section");
}

/// `d r` asks for a range and diffs it - a dispatch row that collects an
/// answer first, which is what `Command::DispatchSteps` is for.
#[test]
fn diff_range_asks_for_a_range_then_shows_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);
    let mut app = new_app(repo.path());

    press(&mut app, key('d'));
    press(&mut app, key('r'));
    assert!(
        input_prompt(&app).contains("range"),
        "{}",
        input_prompt(&app)
    );

    for c in "HEAD~1..HEAD".chars() {
        press(&mut app, key(c));
    }
    press(&mut app, key_code(KeyCode::Enter));

    assert!(matches!(app.view().header, Header::Log { subject } if subject == "HEAD~1..HEAD"));
    assert!(kinds(&app).contains(&"file"), "{:?}", kinds(&app));
}

/// `d c` reaches the same revision buffer `RET` does - magit lists Show
/// commit in the diff popup for exactly that reason.
#[test]
fn show_commit_from_the_diff_popup_opens_the_revision_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    press(&mut app, key('d'));
    press(&mut app, key('c'));
    for c in "HEAD".chars() {
        press(&mut app, key(c));
    }
    press(&mut app, key_code(KeyCode::Enter));

    assert!(
        showing_revision(&app),
        "the revision buffer, not a plain diff"
    );
    assert_eq!(
        field(&app, "Author:").as_deref(),
        Some("Test <test@example.com>")
    );
}

/// `q` buries a diff back to where it was opened from, like any other.
#[test]
fn q_returns_from_a_diff_buffer_to_the_status_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    let mut app = new_app(repo.path());

    press(&mut app, key('d'));
    press(&mut app, key('u'));
    assert!(matches!(app.view().header, Header::Log { .. }));
    press(&mut app, key('q'));
    assert!(
        matches!(app.view().header, Header::Status(_)),
        "back to status"
    );
}

/// Opens the revision buffer on HEAD.
fn show_head(app: &mut App) {
    let row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(row);
    app.handle_key(Key::new(KeyCode::Enter));
    assert!(showing_revision(app));
}

/// The headers and the message are **one section each**, as magit's
/// `(headers)` and `(commit-message)` sections are - so `n` goes headers ->
/// message -> diffstat -> file, not line by line.
///
/// Regression: every `RevisionField` and `MessageLine` used to be its own
/// stop, so a commit with a thirty-line message took forty presses of `n`
/// to reach the first file. That reads as `n` not being bound at all.
#[test]
fn n_moves_between_sections_not_between_header_and_message_lines() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "-am",
            "a subject\n\nA body paragraph.\nSpanning several lines.\nAnd a third.",
        ],
    );

    let mut app = new_app(repo.path());
    show_head(&mut app);

    let mut kinds = Vec::new();
    for _ in 0..4 {
        app.move_next();
        kinds.push(match app.focused_node() {
            Some(Node::RevisionField { .. }) => "headers",
            Some(Node::MessageLine { .. }) => "message",
            Some(Node::SectionHeader { .. }) => "diffstat",
            Some(Node::File { .. }) => "file",
            Some(Node::Hunk { .. }) => "hunk",
            other => panic!("unexpected stop: {other:?}"),
        });
    }
    assert_eq!(kinds, vec!["message", "diffstat", "file", "hunk"]);
}

/// A diffstat line is body text of the one `(diffstat)` section, not a
/// section of its own - `magit-diff-wash-diffstat` inserts those lines
/// inside that section rather than opening a child per file.
#[test]
fn diffstat_lines_are_not_their_own_navigation_stops() {
    let repo = init_repo();
    std::fs::write(repo.path().join("a.txt"), "a\n").unwrap();
    std::fs::write(repo.path().join("b.txt"), "b\n").unwrap();
    run(repo.path(), &["add", "a.txt", "b.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "two files"]);

    let mut app = new_app(repo.path());
    show_head(&mut app);

    let stat_rows = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::DiffStatFile { .. }))
        .count();
    assert_eq!(stat_rows, 2, "one stat line per file");

    // Walking the whole buffer must never land on one of them.
    for _ in 0..40 {
        app.move_next();
        assert!(
            !matches!(app.focused_node(), Some(Node::DiffStatFile { .. })),
            "n stopped on a diffstat line"
        );
    }
}

/// The summary is git's own wording, and it heads the section - magit
/// hoists it there from the *end* of `git diff --stat`'s output.
/// `--stat` is in `magit-revision-mode`'s default diff arguments, which is
/// why every revision buffer opens with one.
#[test]
fn the_diffstat_summary_reads_like_gits_own() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("added.txt"), "one\ntwo\n").unwrap();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "a change"]);

    let mut app = new_app(repo.path());
    show_head(&mut app);

    let summary = app
        .nodes()
        .iter()
        .find_map(|n| match n {
            Node::SectionHeader { title, .. } if title.contains("changed") => Some(title.clone()),
            _ => None,
        })
        .expect("a diffstat heading");
    assert_eq!(summary, "2 files changed, 3 insertions(+), 1 deletion(-)");

    let stats: Vec<(String, usize, usize)> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::DiffStatFile {
                path,
                added,
                removed,
            } => Some((path.clone(), *added, *removed)),
            _ => None,
        })
        .collect();
    assert_eq!(
        stats,
        vec![
            ("added.txt".to_string(), 2, 0),
            ("committed.txt".to_string(), 1, 1),
        ]
    );
}

/// The `\ No newline at end of file` rows are not changes, and git does
/// not count them: a real `git show --stat` over this exact commit reads
/// "1 insertion(+), 1 deletion(-)", not two of each. The diffstat reaches
/// them through a wildcard arm, so nothing but this says they stay
/// uncounted.
#[test]
fn the_no_newline_marker_is_not_counted_as_a_changed_line() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nline3").unwrap();
    run(
        repo.path(),
        &["commit", "-q", "-am", "drop the trailing newline"],
    );
    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nCHANGED").unwrap();
    run(
        repo.path(),
        &["commit", "-q", "-am", "change the last line"],
    );

    let mut app = new_app(repo.path());
    show_head(&mut app);

    let summary = app
        .nodes()
        .iter()
        .find_map(|n| match n {
            Node::SectionHeader { title, .. } if title.contains("changed") => Some(title.clone()),
            _ => None,
        })
        .expect("a diffstat heading");
    assert_eq!(summary, "1 file changed, 1 insertion(+), 1 deletion(-)");
}

/// Singular where git is singular: "1 file changed, 1 insertion(+)", and a
/// zero half omitted entirely.
#[test]
fn the_summary_uses_gits_singular_forms_and_omits_a_zero_half() {
    let repo = init_repo();
    std::fs::write(repo.path().join("one.txt"), "only\n").unwrap();
    run(repo.path(), &["add", "one.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "one line"]);

    let mut app = new_app(repo.path());
    show_head(&mut app);

    let summary = app
        .nodes()
        .iter()
        .find_map(|n| match n {
            Node::SectionHeader { title, .. } if title.contains("changed") => Some(title.clone()),
            _ => None,
        })
        .expect("a diffstat heading");
    assert_eq!(summary, "1 file changed, 1 insertion(+)");
}
