//! The revision buffer - magit's `RET` on a commit, which opens the full
//! account of it: refs and hash, author and committer, where it sits among
//! branches and tags, the whole message, then the diff.
//!
//! Every expectation was read off a real Doom Magit revision buffer,
//! dumped as plain text rather than recalled. `RET` and `TAB` used to do
//! the same thing on a commit row; in magit they don't, and now they
//! don't here either.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::Header;
use wagit_view::node::{Node, SectionKind};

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
        Node::RevisionField { label, value, .. } if *label == wanted => Some(value.clone()),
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
fn to_first_commit(driver: &mut TestDriver, app: &mut App) {
    for _ in 0..40 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            return;
        }
        driver.press(app, key('n'));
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
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(showing_revision(&app));
    assert!(app.view().refine_hunks, "magit refines by default");

    driver.press(&mut app, key('D'));
    assert!(app.view().modal.is_some(), "the diff refresh popup opened");
    driver.press(&mut app, key('t'));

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

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    let wide = context_rows(&app);
    assert_eq!(wide, 6, "git's default three lines either side");

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('U'));
    driver.press(&mut app, Key::new(KeyCode::Backspace));
    driver.press(&mut app, key('1'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('g'));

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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('D'));

    assert!(app.view().modal.is_none());
}

#[test]
fn enter_on_a_log_commit_opens_the_revision_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    driver.press(&mut app, Key::new(KeyCode::Enter));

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

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));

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

/// `Precedes:` carries the distance in parentheses exactly as `Follows:`
/// does - `magit-insert-revision-headers` formats both `"%s (%s)"`
/// (magit-diff.el:3241) - and wagit printed the bare tag until #149.
///
/// **The count is not `describe --contains`'s `~N`.** This fixture has a
/// merge between the commit and the tag, which is the shape where the two
/// candidate readers disagree: `describe --contains` says `v2.0~1` and
/// magit says `2`, having counted the merged-in commit that a first-parent
/// distance cannot see. Dumped from a live Magit 4.6.0 rather than
/// reasoned from the elisp - `(magit-get-next-tag rev t)` => `("v2.0" 2)`.
/// So a version reading the suffix renders `v2.0 (1)` and fails here.
///
/// **Which row this opens is the whole test, and the first cut opened the
/// wrong one.** `--graph` implies `--topo-order`, so the log reads `Merge`,
/// `feature work`, `main work` - one `n` lands on `feature work`, whose
/// `describe --contains` is `v2.0^2`. Suffix `2`, magit `2`: identical, so
/// that version passed under the very mutation it names. Only `main work`
/// (`v2.0~1`) separates the two readers, which is why the commit opened is
/// asserted rather than assumed - a later change to the log's order would
/// otherwise make this silently vacuous again.
#[test]
fn the_precedes_line_carries_the_distance_magit_counts() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("feature.txt"), "f\n").unwrap();
    run(repo.path(), &["add", "feature.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "feature work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("main.txt"), "m\n").unwrap();
    run(repo.path(), &["add", "main.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "main work"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "feature", "-m", "Merge"],
    );
    run(repo.path(), &["tag", "v2.0"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    // Past the merge and past `feature work`, onto `main work`. The merge
    // itself *is* v2.0 and has no `Precedes:` line at all.
    driver.press(&mut app, Key::new(KeyCode::Char('n')));
    driver.press(&mut app, Key::new(KeyCode::Char('n')));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        message(&app),
        vec!["main work"],
        "the row that separates the two readers - see the doc above"
    );
    assert_eq!(
        field(&app, "Precedes:").as_deref(),
        Some("v2.0 (2)"),
        "the tag and the commits in it that are not in this rev"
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

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let parents: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::RevisionField {
                label: "Parent:",
                value,
                ..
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
    let mut driver = new_driver(repo.path());
    to_first_commit(&mut driver, &mut app);

    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(showing_revision(&app));
}

/// `q` is `magit-mode-bury-buffer` all the way down: the revision buffer
/// returns to whichever buffer opened it, not always to status.
#[test]
fn q_returns_to_the_buffer_that_opened_the_revision() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(showing_revision(&app));
    driver.press(&mut app, Key::char('q'));
    assert!(
        matches!(app.view().header, Header::Log { .. }),
        "back to the log"
    );

    to_first_commit(&mut driver, &mut app);
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(showing_revision(&app));
    driver.press(&mut app, Key::char('q'));
    assert!(
        matches!(app.view().header, Header::Log { .. }),
        "and back to the log again"
    );
}

// ---- the diff popup (`d`), magit's magit-diff ----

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
/// order, thirteen switches in three columns. **All eight run.** `p` was
/// dim for having "no equivalent in a gix tree diff", which was true of
/// the tree walk and beside the point - `--no-index` is not a tree diff.
/// Six of the thirteen *switches* stay dim, which is a different list and
/// a real one: gix has no `--diff-algorithm`, `--diff-merges`,
/// `--function-context` and so on.
#[test]
fn the_diff_popup_matches_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));

    let rows = action_keys(&app);
    assert_eq!(
        rows.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        vec!["d", "r", "p", "u", "s", "w", "c", "t"],
        "magit's own order"
    );
    let live: Vec<&str> = rows.iter().filter(|(_, on)| *on).map(|(k, _)| *k).collect();
    assert_eq!(
        live,
        vec!["d", "r", "p", "u", "s", "w", "c", "t"],
        "every action row runs; `p` was the last dim one"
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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('s'));
    assert!(matches!(app.view().header, Header::Log { subject } if subject == "Staged changes"));
    assert!(kinds(&app).contains(&"file"), "{:?}", kinds(&app));

    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('u'));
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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    assert!(
        matches!(app.view().header, Header::Log { subject } if subject == "Changes from HEAD to working tree")
    );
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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('r'));
    assert!(
        input_prompt(&app).contains("range"),
        "{}",
        input_prompt(&app)
    );

    for c in "HEAD~1..HEAD".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        matches!(app.view().header, Header::Log { subject } if subject == "Changes in HEAD~1..HEAD")
    );
    assert!(kinds(&app).contains(&"file"), "{:?}", kinds(&app));
}

/// `d c` reaches the same revision buffer `RET` does - magit lists Show
/// commit in the diff popup for exactly that reason.
#[test]
fn show_commit_from_the_diff_popup_opens_the_revision_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('c'));
    for c in "HEAD".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, key_code(KeyCode::Enter));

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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('u'));
    assert!(matches!(app.view().header, Header::Log { .. }));
    driver.press(&mut app, key('q'));
    assert!(
        matches!(app.view().header, Header::Status(_)),
        "back to status"
    );
}

/// Opens the revision buffer on HEAD.
fn show_head(driver: &mut TestDriver, app: &mut App) {
    let row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(row);
    driver.press(app, Key::new(KeyCode::Enter));
    assert!(showing_revision(app));
}

/// `RET` on the commit whose summary is `summary`, rather than on whichever
/// one happens to be first. A header line's presence depends on where the
/// commit sits among the tags and branches, so a test about those lines has
/// to name the commit it means.
fn show_commit(driver: &mut TestDriver, app: &mut App, summary: &str) {
    let row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Commit { summary: s, .. } if s == summary))
        .unwrap_or_else(|| panic!("no commit row summarised {summary:?}"));
    app.select(row);
    driver.press(app, Key::new(KeyCode::Enter));
    assert!(showing_revision(app));
}

/// A repository whose *middle* commit carries every kind of header line
/// that opens a section of its own: a `Parent:`, a `Contained:`, and a
/// tag line in each direction.
///
/// `Merged:` is deliberately absent - it needs a branch already merged
/// *into* the commit, which the middle of a linear history never has.
/// [`point_on_contained_is_restored_to_merged_as_magits_own_ident_lookup_is`]
/// builds the one fixture that has both.
fn repo_with_a_tagged_middle_commit() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "the middle commit"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nAGAIN\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "the last commit"]);
    run(repo.path(), &["tag", "v2.0"]);
    repo
}

/// Put point on the header line labelled `label`.
fn select_field(app: &mut App, label: &str) {
    let row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::RevisionField { label: l, .. } if *l == label))
        .unwrap_or_else(|| panic!("no {label:?} header row"));
    app.select(row);
}

/// The label of the header line point is on, if it is on one at all.
fn focused_field(app: &App) -> Option<&'static str> {
    match app.focused_node() {
        Some(Node::RevisionField { label, .. }) => Some(label),
        _ => None,
    }
}

/// The *value* of the header line point is on - what distinguishes a
/// merge's two `Parent:` rows, which share a label.
fn focused_value(app: &App) -> Option<String> {
    match app.focused_node() {
        Some(Node::RevisionField { value, .. }) => Some(value.clone()),
        _ => None,
    }
}

/// The next `count` rows `n` stops on, named the way the dump names them:
/// a header line by its own label, everything else by its kind.
fn stops(app: &mut App, count: usize) -> Vec<String> {
    (0..count)
        .map(|_| {
            app.move_next();
            match app.focused_node() {
                Some(Node::RevisionField { label, .. }) => (*label).to_string(),
                Some(Node::MessageLine { .. }) => "message".to_string(),
                Some(Node::SectionHeader { .. }) => "diffstat".to_string(),
                Some(Node::DiffStatFile { .. }) => "stat".to_string(),
                Some(Node::File { .. }) => "file".to_string(),
                Some(Node::Hunk { .. }) => "hunk".to_string(),
                other => panic!("unexpected stop: {other:?}"),
            }
        })
        .collect()
}

/// The message is **one section**, as magit's `(commit-message)` is - so a
/// long one is one press of `n`, not one press per line.
///
/// Regression: every `RevisionField` and `MessageLine` used to be its own
/// stop, so a commit with a thirty-line message took forty presses of `n`
/// to reach the first file. That reads as `n` not being bound at all.
///
/// **This test used to claim the headers were one section too, and they
/// are not** (#148). `(headers)` covers the whole block, but the lines
/// below the blank are child sections inside it and `n` stops on each -
/// so the old expectation of "headers -> message -> diffstat -> file" was
/// three stops short. The identity lines really are one stop between them,
/// which is the half of the old claim that survived the dump.
#[test]
fn n_treats_the_message_as_one_stop_however_many_lines_it_has() {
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

    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

    assert_eq!(
        message(&app).len(),
        5,
        "the fixture's whole point is a message longer than one line"
    );

    // A revision buffer opens on its changed files; these walks start at the top.
    app.select(0);

    assert_eq!(
        stops(&mut app, 8),
        vec![
            "Parent:",
            "Merged:",
            "Contained:",
            "message",
            "diffstat",
            "stat",
            "file",
            "hunk"
        ],
        "the five-line message is one stop; the diffstat's own line is a \
         stop too, being a section (#143); and each header line that opens \
         a section is a stop of its own (#148)"
    );
}

/// **A header line that opens its own section is its own `n` stop**, and
/// `magit-insert-revision-headers` opens one for `Parent:`, `Merged:`,
/// `Contained:`, `Follows:` and `Precedes:` - never for `Author:`,
/// `AuthorDate:`, `Commit:` or `CommitDate:`, which are body text of the
/// enclosing `(headers)` section.
///
/// Walked with `magit-section-forward` through a real Magit 4.6.0 revision
/// buffer rather than recalled (#148). The dumped idents name three
/// different section types, which is what settles that these are sections
/// at all: `(commit . <sha>)` for a parent, `(related-refs)` for the two
/// ref lines, `(tag . <name>)` for the two tag lines.
#[test]
fn n_stops_on_each_header_line_that_opens_its_own_section() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // The *middle* commit: the only one carrying a tag line in both
    // directions, so all four of this fixture's section-opening lines are
    // on screen at once.
    show_commit(&mut driver, &mut app, "the middle commit");

    assert_eq!(
        fields(&app),
        vec![
            "Author:",
            "AuthorDate:",
            "Commit:",
            "CommitDate:",
            "Parent:",
            "Contained:",
            "Follows:",
            "Precedes:"
        ],
        "the fixture has to put every kind of header line on screen for the \
         walk below to say anything"
    );

    app.select(0);
    assert_eq!(
        stops(&mut app, 9),
        vec![
            "Parent:",
            "Contained:",
            "Follows:",
            "Precedes:",
            "message",
            "diffstat",
            "stat",
            "file",
            "hunk"
        ],
        "point starts on the `(headers)` section - which is where the four \
         identity lines live - and every line below it that opens a section \
         of its own is a stop"
    );
}

/// `p` walks back through every header child **and onto `(headers)`
/// itself**, which is the half of the walk `n` cannot show: `n` from an
/// expanded `(headers)` goes to its first child and never returns to it.
///
/// That asymmetry is the whole reason wagit's single pre-#148 stop was
/// *correct* rather than spurious, so the ticket's "it stops where magit
/// does not" was half wrong - and it is asserted here rather than left to
/// a doc comment. Dumped from Magit 4.6.0 with `magit-section-backward`,
/// which walked `commit-message` -> `Precedes:` -> `Follows:` ->
/// `Contained:` -> `Parent:` -> `headers` and then refused to go further.
#[test]
fn p_walks_back_through_the_header_children_and_onto_the_headers_row() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    // Down to the message, then back up the way the dump came back up.
    let first_message = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::MessageLine { .. }))
        .expect("a message row");
    app.select(first_message);

    let mut back = Vec::new();
    for _ in 0..5 {
        app.move_prev();
        back.push(focused_field(&app).unwrap_or("<not a header row>"));
    }

    assert_eq!(
        back,
        vec!["Precedes:", "Follows:", "Contained:", "Parent:", "Author:"],
        "`p` stops on each child and then on the row standing in for \
         `(headers)`, which is where magit's own backward walk ends"
    );

    // And stops there rather than wrapping, as magit's `p` raises at the
    // first section instead of jumping to the last.
    let at_top = app.view().selected;
    app.move_prev();
    assert_eq!(
        app.view().selected,
        at_top,
        "`p` at the first stop is a no-op"
    );
}

/// `M-n`/`M-p` step between the header children, and wagit gets that from
/// `move_sibling`'s fallthrough rather than from a `SiblingScope` of its
/// own (#133): the children are consecutive `n` stops, so "the next stop"
/// and "the next sibling" coincide.
///
/// **The coincidence is what makes the `None` in `sibling_scope` correct,
/// so it is pinned here.** It holds at both ends too, which is the part
/// that had to be dumped rather than assumed: magit's `M-n` from the last
/// child leaves the group for `commit-message`, and its `M-p` from the
/// first lands on `headers` - exactly the neighbouring `n` stops. Were a
/// child ever to stop being an `n` stop, or a non-child row to appear
/// between them, this arm would need a real scope and nothing else would
/// say so.
#[test]
fn sibling_motion_steps_between_the_header_children_and_leaves_at_the_ends() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    select_field(&mut app, "Parent:");
    let mut forward = Vec::new();
    for _ in 0..4 {
        driver.press(&mut app, Key::alt(KeyCode::Char('n')));
        forward.push(focused_field(&app).unwrap_or("<left the block>"));
    }
    assert_eq!(
        forward,
        vec!["Contained:", "Follows:", "Precedes:", "<left the block>"],
        "M-n steps child to child and then out of the group, as magit's \
         does when the last child has no next sibling"
    );

    select_field(&mut app, "Parent:");
    driver.press(&mut app, Key::alt(KeyCode::Char('p')));
    assert_eq!(
        focused_field(&app),
        Some("Author:"),
        "M-p from the first child lands on `(headers)`, which is magit's \
         own answer there"
    );
}

/// A row `n` can stop on has to be nameable, or point drifts off it the
/// next time the buffer is re-read - ADR 0008, which admits identity for
/// exactly the rows `navigable_stops` admits and no others.
///
/// Before #148 every header line shared the one `Headers` identity, so
/// this restored point to `Author:` whichever line it started on. That was
/// invisible while only `Author:` was a stop, and became reachable the
/// moment the other lines became stops too.
#[test]
fn point_stays_on_the_header_line_it_was_on_when_the_buffer_is_re_read() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    // `Precedes:` rather than the first of them: restoring to the top of
    // the block is the bug, so a test standing on the top row cannot fail.
    select_field(&mut app, "Precedes:");
    driver.press(&mut app, Key::char('g'));

    assert_eq!(
        focused_field(&app),
        Some("Precedes:"),
        "`g` re-reads the buffer, and point comes back to the row it was on"
    );
}

/// A merge's two `Parent:` rows are **different rows**, and point comes
/// back to the one it was on.
///
/// Magit tells them apart by the commit each names - `(magit-insert-section
/// (commit parent))`, so the dumped idents are `(commit . <sha>)` twice
/// with different shas - which is the whole reason
/// [`wagit_view::node::RevisionSection::Commit`] carries a value at all.
///
/// Written because the payload was a **surviving mutant**: replacing the
/// sha with a constant, so both rows shared one identity, left all 1733
/// tests green. Every other line in the block is separated by its label or
/// its tag name, so this is the only pair a constant would collide.
#[test]
fn point_stays_on_the_second_parent_of_a_merge_rather_than_the_first() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("feature.txt"), "f\n").unwrap();
    run(repo.path(), &["add", "feature.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "feature work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "feature", "-m", "the merge"],
    );

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the merge");

    let parents: Vec<usize> = app
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, n)| {
            matches!(
                n,
                Node::RevisionField {
                    label: "Parent:",
                    ..
                }
            )
        })
        .map(|(i, _)| i)
        .collect();
    assert_eq!(parents.len(), 2, "a merge lists both parents");

    // The *second*: restoring to the first row of a colliding pair is the
    // bug, so standing on the first cannot fail.
    app.select(parents[1]);
    let second = focused_value(&app).expect("a Parent: row");

    driver.press(&mut app, Key::char('g'));

    assert_eq!(
        focused_value(&app).as_deref(),
        Some(second.as_str()),
        "the two `Parent:` rows are told apart by the commit each names"
    );
}

/// **`Merged:` and `Contained:` are one identity, and point on the second
/// is restored to the first.** That is magit's behaviour, reproduced
/// rather than improved on.
///
/// Both lines are `related-refs` sections whose ident carries no value, so
/// the two are indistinguishable to magit itself. Not inferred from that:
/// the lookup was run in a live Magit 4.6.0, taking `Contained:`'s own
/// ident and asking `magit-get-section` for it the way
/// `magit-section-goto-successor--same` does after a rebuild -
///
/// ```text
/// point was on   : |Contained:  main other|
/// its ident      : ((related-refs) (headers) (commitbuf))
/// ident resolves : |Merged:     topic|
/// same section?  : NO - it found the other one
/// ```
///
/// Pinned so that giving these two rows separate identities has to be a
/// deliberate divergence rather than a silent one: it would put point
/// somewhere magit does not.
#[test]
fn point_on_contained_is_restored_to_merged_as_magits_own_ident_lookup_is() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "a second commit"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

    assert_eq!(
        fields(&app)
            .into_iter()
            .filter(|f| matches!(*f, "Merged:" | "Contained:"))
            .collect::<Vec<_>>(),
        vec!["Merged:", "Contained:"],
        "the collision needs both lines present to be observable at all"
    );

    select_field(&mut app, "Contained:");
    driver.press(&mut app, Key::char('g'));

    assert_eq!(
        focused_field(&app),
        Some("Merged:"),
        "both lines ident as `(related-refs)` carrying nothing, so the \
         lookup finds the first of them - as magit's own does"
    );
}

/// `^` from a header line goes to the `(headers)` section it is a child
/// of, and `TAB` there does nothing at all.
///
/// Both dumped from Magit 4.6.0 (#148) rather than reasoned about.
/// `magit-section-up` from each of `Parent:`, `Contained:`, `Follows:` and
/// `Precedes:` landed on `[headers]` every time; and `magit-section-toggle`
/// on each of them left the buffer with **no invisible overlay** - which is
/// the check that distinguishes inert from folding, since `magit-section-hide`
/// flips the `hidden` slot either way and only creates an overlay
/// `(when-let ((beg (oref section content))))`. These rows have no content,
/// so they are the leaf-without-content half of the rule #143 settled.
///
/// wagit's stand-in for `(headers)` is the first of the four identity
/// lines: magit's own heading for that section is the refs-and-hash line,
/// which wagit draws as the buffer header rather than as a row.
#[test]
fn caret_from_a_header_line_goes_to_the_headers_section_and_tab_is_inert() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    for child in ["Parent:", "Contained:", "Follows:", "Precedes:"] {
        select_field(&mut app, child);
        driver.press(&mut app, key('^'));
        assert_eq!(
            focused_field(&app),
            Some("Author:"),
            "`^` from {child} lands on the `(headers)` section it belongs to"
        );
    }

    // A row count rather than a fold flag: these rows carry no fold state
    // to read, so the only way to see TAB doing nothing is that nothing
    // appeared or vanished.
    select_field(&mut app, "Contained:");
    let before = app.nodes().len();
    driver.press(&mut app, key_code(KeyCode::Tab));
    assert_eq!(
        app.nodes().len(),
        before,
        "a header line is a leaf with no content, so `TAB` there is inert"
    );
    assert_eq!(
        focused_field(&app),
        Some("Contained:"),
        "and it does not move point either"
    );
}

/// **A diffstat line is a section of its own**, nested under the
/// `(diffstat)` one - ident `((file . "a.txt") (diffstat) (commitbuf))`,
/// dumped from Magit 4.6.0, where walking `magit-section-forward` stops on
/// each of them.
///
/// This test asserted the opposite, on the recorded claim that
/// `magit-diff-wash-diffstat` inserts the lines *inside* that section
/// rather than opening a child per file. It does open a child per file.
#[test]
fn diffstat_lines_are_their_own_navigation_stops() {
    let repo = init_repo();
    std::fs::write(repo.path().join("a.txt"), "a\n").unwrap();
    std::fs::write(repo.path().join("b.txt"), "b\n").unwrap();
    run(repo.path(), &["add", "a.txt", "b.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "two files"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

    let stat_rows = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::DiffStatFile { .. }))
        .count();
    assert_eq!(stat_rows, 2, "one stat line per file");

    // Walking the whole buffer stops on each of them exactly once.
    app.select(0);
    let mut stopped = 0;
    for _ in 0..40 {
        app.move_next();
        if matches!(app.focused_node(), Some(Node::DiffStatFile { .. })) {
            stopped += 1;
        }
    }
    assert_eq!(stopped, stat_rows, "`n` stops on every stat line");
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

    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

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

/// **`TAB` on the revision buffer's own `(diffstat)` heading still folds
/// through the global `collapsed_sections` set, not the log buffer's
/// per-sha one** (#89) - a revision buffer draws no `Node::Commit` row for
/// `enclosing_log_commit_sha` to find, which is what keeps the two paths
/// apart. Regression test for the log buffer's own diffstat-fold arm,
/// which is guarded on finding one.
#[test]
fn tab_on_the_revision_buffers_diffstat_heading_still_folds_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("a.txt"), "a\n").unwrap();
    std::fs::write(repo.path().join("b.txt"), "b\n").unwrap();
    run(repo.path(), &["add", "a.txt", "b.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "two files"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

    let diffstat_row = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::DiffStat,
                    ..
                }
            )
        })
        .expect("a diffstat heading");
    app.select(diffstat_row);

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert!(
        !app.nodes()
            .iter()
            .any(|n| matches!(n, Node::DiffStatFile { .. })),
        "the diffstat's own file lines folded away"
    );

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::DiffStatFile { .. }))
            .count(),
        2,
        "reopened"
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

    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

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

    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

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

/// **`d p` diffs two files that need not be in any repository.**
///
/// `magit-diff-paths` is `git diff --no-index -- <a> <b>` with `nil` for
/// the diff arguments, so this buffer is the one that opens *without* a
/// diffstat - `--stat` is in the mode's defaults, and those are exactly
/// what the nil `args` keeps out.
#[test]
fn d_p_diffs_two_files_on_disk() {
    let repo = init_repo();
    std::fs::write(repo.path().join("left.txt"), "one\ntwo\nthree\n").expect("write");
    std::fs::write(repo.path().join("right.txt"), "one\nTWO\nthree\n").expect("write");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('p'));
    assert_eq!(input_prompt(&app), "First file");
    for c in "left.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(input_prompt(&app), "Second file");
    for c in "right.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(app.view().modal.is_none(), "the buffer opened");
    let lines: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::DiffLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        lines.iter().any(|line| line.contains("two"))
            && lines.iter().any(|line| line.contains("TWO")),
        "both sides of the changed line are shown: {lines:?}"
    );
    assert!(
        !app.nodes()
            .iter()
            .any(|node| matches!(node, Node::DiffStatFile { .. })),
        "and no diffstat, because magit passes nil for this buffer's args"
    );
}

/// The answers are `expand-file-name`d against the worktree, which is what
/// `default-directory` is in every magit buffer - not against whatever
/// directory wagit happens to have been launched from.
///
/// Proven by giving one side an *absolute* path and the other a relative
/// one and getting the same diff: a resolver that used the process cwd
/// would fail to read the relative side at all, since the test harness
/// runs from the crate root.
#[test]
fn d_p_resolves_a_relative_path_against_the_worktree() {
    let repo = init_repo();
    std::fs::write(repo.path().join("left.txt"), "same\n").expect("write");
    std::fs::write(repo.path().join("right.txt"), "different\n").expect("write");
    let absolute = repo.path().join("left.txt").display().to_string();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('p'));
    for c in absolute.chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    for c in "right.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let lines: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::DiffLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        lines.iter().any(|line| line.contains("different")),
        "the relative side was read from the worktree: {lines:?}"
    );
}

// ---- `=g` --show-signature (#74) ----

/// A commit signed with a throwaway ed25519 key, verified through a
/// `gpg.program` wrapper script that points gpg at a scratch keyring -
/// set per *repository* (`git config gpg.program`/`user.signingkey`),
/// never through the process environment. `support::init_repo`'s own doc
/// comment already flags `std::env::set_var` as a race with sibling
/// tests spawning git; gpg's `GNUPGHOME` is exactly that kind of
/// process-wide state, and the wrapper sets it only for the one gpg
/// process it execs - the same reasoning `wagit-git/tests/
/// revision_usecases.rs`'s copy of this fixture uses (kept file-local
/// rather than shared, matching how this repo already keeps `tests/
/// support/mod.rs` a per-crate copy rather than a cross-crate one).
fn signed_repo() -> tempfile::TempDir {
    let repo = init_repo();
    let keyhome = repo.path().join(".gpg-test-home");
    std::fs::create_dir(&keyhome).expect("create gpg homedir");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&keyhome, std::fs::Permissions::from_mode(0o700))
            .expect("chmod gpg homedir");
    }
    let batch = repo.path().join("genkey.batch");
    std::fs::write(
        &batch,
        "%no-protection\n\
         Key-Type: EDDSA\n\
         Key-Curve: ed25519\n\
         Key-Usage: sign\n\
         Name-Real: Wagit Test\n\
         Name-Email: wagit-test@example.com\n\
         Expire-Date: 0\n\
         %commit\n",
    )
    .expect("write gpg batch file");
    let status = std::process::Command::new("gpg")
        .env("GNUPGHOME", &keyhome)
        .args(["--batch", "--generate-key", batch.to_str().unwrap()])
        .status()
        .expect("run gpg --generate-key");
    assert!(status.success(), "gpg --generate-key failed");

    let listing = std::process::Command::new("gpg")
        .env("GNUPGHOME", &keyhome)
        .args(["--list-secret-keys", "--with-colons"])
        .output()
        .expect("list secret keys");
    // A `fpr` record is `fpr:::::::::<fingerprint>:` - the fingerprint is
    // the last non-empty field, not the first one after the prefix.
    let fingerprint = String::from_utf8_lossy(&listing.stdout)
        .lines()
        .find_map(|line| line.strip_prefix("fpr:"))
        .and_then(|rest| rest.rsplit(':').find(|field| !field.is_empty()))
        .expect("a fingerprint in gpg's --with-colons output")
        .to_string();

    let wrapper = repo.path().join("gpg-wrapper.sh");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\nexec env GNUPGHOME=\"{}\" gpg \"$@\"\n",
            keyhome.display()
        ),
    )
    .expect("write gpg wrapper");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755))
            .expect("chmod gpg wrapper");
    }

    run(
        repo.path(),
        &["config", "gpg.program", wrapper.to_str().unwrap()],
    );
    run(repo.path(), &["config", "user.signingkey", &fingerprint]);
    std::fs::write(repo.path().join("f"), "x\n").unwrap();
    run(repo.path(), &["add", "f"]);
    run(repo.path(), &["commit", "-q", "-S", "-m", "signed commit"]);
    repo
}

fn signature_heading(app: &App) -> Option<String> {
    app.nodes().iter().find_map(|n| match n {
        Node::SectionHeader {
            kind: SectionKind::Signature { .. },
            title,
        } => Some(title.clone()),
        _ => None,
    })
}

/// The core of #74: `D`'s `=g` reaches a real signature verification, and
/// the whole path (popup switch -> `DiffArgs` -> `commit_detail` ->
/// `signature::parse`) is exercised end to end rather than at any one
/// layer alone.
#[test]
fn show_signature_reaches_the_revision_buffers_own_signature_section() {
    let repo = signed_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);
    assert_eq!(
        signature_heading(&app),
        None,
        "not asked for yet - =g starts off"
    );

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('='));
    driver.press(&mut app, key('g'));
    driver.press(&mut app, key('g')); // `[Refresh] g`

    let heading = signature_heading(&app).expect("a signature section");
    assert!(heading.starts_with("gpg: Good signature from"), "{heading}");
}

/// **Folded by default** - checked against a real Doom Magit revision
/// buffer, where every other section here starts expanded and this one
/// alone reports `hidden: t`. The raw `gpg:` lines (`Node::Output`) stay
/// out of the row list until `TAB` opens it.
#[test]
fn the_signature_section_starts_folded() {
    let repo = signed_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);
    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('='));
    driver.press(&mut app, key('g'));
    driver.press(&mut app, key('g'));

    assert!(
        !app.nodes().iter().any(|n| matches!(n, Node::Output { .. })),
        "the gpg lines are hidden until TAB: {:?}",
        app.nodes()
    );

    let heading_row = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::Signature { .. },
                    ..
                }
            )
        })
        .expect("a signature heading");
    app.select(heading_row);
    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert!(
        app.nodes()
            .iter()
            .any(|n| matches!(n, Node::Output { text } if text.starts_with("gpg: Signature made"))),
        "TAB opens it: {:?}",
        app.nodes()
    );

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert!(
        !app.nodes().iter().any(|n| matches!(n, Node::Output { .. })),
        "and folds it back: {:?}",
        app.nodes()
    );
}

/// `^` on a revision buffer's diffstat heading does **nothing**, even with
/// a `(signature)` section drawn directly above it.
///
/// A diffstat's parent depends on the buffer: a *stash* buffer draws one
/// inside each of its three `commit` sections, so `^` there walks up to
/// that heading (#107, `stash_sections.rs`); a revision buffer draws one
/// at the buffer root, whose parent is the root itself - magit's "No
/// parent section", a silent no-op here.
///
/// **This is the control for that rule, and the only test that can be.**
/// `Outline::enclosing_stash_section` takes the nearest heading above the
/// diffstat and then checks it is one of a stash's three kinds; without
/// that check the rule reads "any heading above a diffstat is its
/// parent", which is wrong exactly here. `=g` is what makes it reachable
/// at all - `revision_heading` ends with the signature block and the
/// diffstat follows it, so a signed commit is the one configuration where
/// a non-stash heading sits directly above a diffstat. Unsigned, there is
/// no heading above it and the missing check cannot be observed.
#[test]
fn caret_on_a_revision_buffers_diffstat_has_no_parent_to_walk_to() {
    let repo = signed_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);
    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('='));
    driver.press(&mut app, key('g'));
    driver.press(&mut app, key('g')); // `[Refresh] g`

    let diffstat = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::DiffStat,
                    ..
                }
            )
        })
        .expect("a diffstat heading");
    // The setup has to have worked, and *existence* is not the fact this
    // depends on: the signature heading must be **above** the diffstat,
    // since that is the row a missing guard would walk into. If it ever
    // moved below, the guard mutation would stop being observable and
    // this test would go vacuous while still passing an existence check.
    let signature = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::Signature { .. },
                    ..
                }
            )
        })
        .expect("a signature heading");
    assert!(
        signature < diffstat,
        "the signature section (row {signature}) sits above the diffstat \
         (row {diffstat}) - that is what puts a non-stash heading in the \
         walk's way"
    );
    app.select(0);
    while app.view().selected != Some(diffstat) {
        let before = app.view().selected;
        driver.press(&mut app, key('n'));
        assert_ne!(app.view().selected, before, "point stopped moving");
    }

    driver.press(&mut app, key('^'));

    assert_eq!(
        app.view().selected,
        Some(diffstat),
        "a revision buffer's diffstat sits at the root - `^` has nowhere \
         to go, and must not walk into the signature section above it"
    );
}

/// `TAB` on a revision buffer's file row folds its hunks.
///
/// **A pre-existing bug, found while reviewing #107 rather than caused by
/// it** - the revision buffer's rows are built exactly as before; only
/// `Outline::enclosing_section_kind` changed. A revision buffer draws its
/// `(diffstat)` above its files, and that header was answering every
/// positional section question below it: the builder writes a file's fold
/// key as `(None, path)` (those files sit at the buffer root), while
/// `toggle` resolved `(Some(DiffStat), path)`. The two never matched, so
/// `TAB` silently did nothing here.
///
/// Fixed by making a `(diffstat)` heading transparent to that walk, which
/// is what magit's own tree says: the diffstat is the files' *sibling*,
/// not their parent.
#[test]
fn tab_on_a_revision_buffers_file_row_folds_its_hunks() {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\nb\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "second"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);
    assert!(
        app.nodes().iter().any(|n| matches!(
            n,
            Node::SectionHeader {
                kind: SectionKind::DiffStat,
                ..
            }
        )),
        "a revision buffer opens with a diffstat - the row in the way"
    );

    let hunks = |app: &App| {
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::Hunk { .. }))
            .count()
    };
    let before = hunks(&app);
    assert!(before > 0, "the file shows its hunks to begin with");

    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { .. }))
        .expect("a file row");
    app.select(file);
    driver.press(&mut app, key_code(KeyCode::Tab));

    assert!(
        hunks(&app) < before,
        "`TAB` folded the file's hunks away: {before} -> {}",
        hunks(&app)
    );
}

/// The same fold, with a `(signature)` section above the diffstat.
///
/// `enclosing_section_kind` skips `Signature` as well as `DiffStat`, and
/// this is what makes that half falsifiable: with `=g` on, the signature
/// heading is the *next* header the walk reaches once the diffstat is
/// skipped, so skipping only the diffstat leaves a file's fold key
/// `(Some(Signature), path)` where the builder wrote `(None, path)` - and
/// `TAB` goes dead again, exactly as it did for the diffstat alone.
///
/// The unsigned twin above cannot cover this: with no signature section
/// there is no second header for the walk to land on.
#[test]
fn tab_folds_a_revision_file_row_with_a_signature_section_above_it() {
    let repo = signed_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);
    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('='));
    driver.press(&mut app, key('g'));
    driver.press(&mut app, key('g')); // `[Refresh] g`
    assert!(
        signature_heading(&app).is_some(),
        "the signature section is what puts a second header in the walk"
    );

    let hunks = |app: &App| {
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::Hunk { .. }))
            .count()
    };
    let before = hunks(&app);
    assert!(before > 0, "the file shows its hunks to begin with");

    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { .. }))
        .expect("a file row");
    app.select(file);
    driver.press(&mut app, key_code(KeyCode::Tab));

    assert!(
        hunks(&app) < before,
        "`TAB` folded the file's hunks away: {before} -> {}",
        hunks(&app)
    );
}

/// `TAB` on an identity line folds the whole header block, and any of the
/// four folds it - each resolves to `(headers)`, being its body text.
///
/// Dumped from Magit 4.6.0 (#150): `magit-section-toggle` from `Author:`,
/// `AuthorDate:`, `Commit:` and `CommitDate:` each produced exactly one
/// invisible overlay, where the same call on a `Parent:` row produced
/// none - that row being a child section with no content of its own.
///
/// **wagit keeps the first identity line visible where magit keeps its
/// hash line**, and that is a stated divergence rather than an accident.
/// magit's `(headers)` heading *is* the refs-and-hash line, which wagit
/// draws as `View::header` rather than as a row - so folding every row of
/// the block would leave nothing to press `TAB` on to get it back. The
/// first identity line stands in as the anchor, exactly as it already
/// does for `^` and `p` (#148). One line more than magit shows.
#[test]
fn tab_on_an_identity_line_folds_the_header_block() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    assert_eq!(
        fields(&app).len(),
        8,
        "the block starts open, with every line the fixture reaches"
    );

    select_field(&mut app, "CommitDate:");
    driver.press(&mut app, key_code(KeyCode::Tab));

    assert_eq!(
        fields(&app),
        vec!["Author:"],
        "folded to its anchor: any identity line folds the block, and the \
         children go with it"
    );
    assert!(
        !message(&app).is_empty(),
        "the message is a different section and is untouched"
    );
    assert!(
        kinds(&app).contains(&"file"),
        "and so is the diff: {:?}",
        kinds(&app)
    );

    // And back again, from the anchor that is still there to press.
    driver.press(&mut app, key_code(KeyCode::Tab));
    assert_eq!(fields(&app).len(), 8, "TAB again puts the block back");
}

/// `TAB` on a *child* line stays inert, where `TAB` on an identity line
/// folds the block.
///
/// The child rows are `content: nil` and `magit-section-hide` only builds
/// an overlay `(when-let ((beg (oref section content))))` - dumped, and
/// the same leaf-without-content rule #143 settled for a diffstat row.
/// Both halves are asserted together because the interesting claim is the
/// *difference*: an implementation that folded from any header row at all
/// would pass a test that only pressed one of them.
#[test]
fn tab_on_a_header_child_is_inert_where_an_identity_line_folds() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    for child in ["Parent:", "Contained:", "Follows:", "Precedes:"] {
        select_field(&mut app, child);
        driver.press(&mut app, key_code(KeyCode::Tab));
        assert_eq!(
            fields(&app).len(),
            8,
            "`TAB` on {child} folded something, and magit's is inert there"
        );
    }

    select_field(&mut app, "Author:");
    driver.press(&mut app, key_code(KeyCode::Tab));
    assert_eq!(
        fields(&app),
        vec!["Author:"],
        "the control: an identity line does fold it"
    );
}

/// With the block folded, `n` from its anchor goes straight to the
/// message - the children are gone, so there is nothing between them.
///
/// Dumped: with `(headers)` hidden, `magit-section-forward` from it
/// reaches `commit-message`, then `diffstat`, then the diffstat's file
/// rows. Folding a section removes its children from the walk, which is
/// magit's generic behaviour rather than anything specific to this block.
#[test]
fn n_skips_the_folded_header_blocks_children() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    select_field(&mut app, "Author:");
    driver.press(&mut app, key_code(KeyCode::Tab));

    assert_eq!(
        stops(&mut app, 4),
        vec!["message", "diffstat", "stat", "file"],
        "no header child is a stop while the block is folded"
    );
}

/// Plain `1` from a header child folds `(headers)` and **leaves every
/// other root section shown**.
///
/// Dumped per level on a fresh buffer (#150), the first attempt having
/// run `M-1` and `1` on the same buffer and read the former's state back
/// as the latter's:
///
/// ```text
/// after `1`: headers=HID commit-message=shown diffstat=shown file=shown
/// after `2`: headers=shown commit-message=shown diffstat=shown file=shown
/// ```
///
/// which is what `magit-section-show-level`'s walk predicts: a `Parent:`
/// row's ident is 3 long, so `i` is 2 - one above the level - and the walk
/// stops at its parent and hides that.
///
/// Asserted per section rather than as "something folded", because
/// collapsing the whole buffer would satisfy the weaker claim.
#[test]
fn level_1_from_a_header_child_folds_only_the_header_block() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    select_field(&mut app, "Parent:");
    driver.press(&mut app, key('1'));

    assert_eq!(
        fields(&app),
        vec!["Author:"],
        "`1` folded the block its parent chain reaches"
    );
    assert!(!message(&app).is_empty(), "the message is still shown");
    assert!(
        kinds(&app).contains(&"file"),
        "and so are the files: {:?}",
        kinds(&app)
    );
    assert!(
        kinds(&app).contains(&"hunk"),
        "`1` reached only depth 1, so nothing deeper was touched"
    );
}

/// `2` from a header child leaves the buffer fully shown - that row sits
/// *at* depth 2, so magit hides the row itself, which has no content to
/// hide. Dumped alongside `1` above; it is the control that makes the
/// level number mean something rather than "any digit folds the block".
#[test]
fn level_2_from_a_header_child_folds_nothing() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    select_field(&mut app, "Parent:");
    driver.press(&mut app, key('2'));

    assert_eq!(
        fields(&app).len(),
        8,
        "the block is still open: a header child is itself depth 2, and \
         hiding it hides nothing"
    );
}

/// `M-1` folds the header block too, and `M-2` puts it back.
///
/// The `-all` family walks every node by depth rather than from point, so
/// this falls out of `set_folded` gaining its arm rather than needing one
/// of its own - but it is asserted because "falls out" is a claim about
/// `depth_of`, which has to put an identity line at depth 1 and a child at
/// depth 2 for it to hold.
///
/// Dumped: `M-1` reports `headers=hidden`, `M-2` reports `headers=shown`.
#[test]
fn the_all_level_commands_fold_and_unfold_the_header_block() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    driver.press(&mut app, Key::alt(KeyCode::Char('1')));
    assert_eq!(
        fields(&app),
        vec!["Author:"],
        "level 1 reaches the block, which sits at depth 1"
    );

    driver.press(&mut app, Key::alt(KeyCode::Char('2')));
    assert_eq!(
        fields(&app).len(),
        8,
        "level 2 is deeper than the block, so it is unfolded again"
    );
}

/// After `1` folds the block, point is on the row that survived it rather
/// than stranded where the row it was on used to be.
///
/// **Two honest notes about what this does and does not pin.**
///
/// It does not distinguish `current_section` answering with the block's
/// anchor from it answering with the row itself: all four identity lines
/// sit at depth 1 *and* share one `RowAnchor::Headers` (#148), so both
/// answers fold the same section and land point in the same place. That
/// is an equivalent mutant, recorded here rather than tested around -
/// `headers_row` is kept because it says what the row *is*, and would
/// stay right if those lines ever stopped sharing an anchor.
///
/// Nor does it pin `show_level_at`'s own final re-select, magit's
/// `(magit-section-goto s)`: deleting that call breaks nothing in the
/// whole workspace, because `rebuild` restores point by identity anyway
/// (ADR 0008). That gap predates #150 and belongs to the level commands
/// rather than to this block.
///
/// What it does pin is the user-visible outcome - fold the block from a
/// row inside it, and point is somewhere sensible afterwards.
#[test]
fn folding_the_block_by_level_leaves_point_on_its_anchor() {
    let repo = repo_with_a_tagged_middle_commit();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "the middle commit");

    select_field(&mut app, "CommitDate:");
    driver.press(&mut app, key('1'));

    assert_eq!(
        fields(&app),
        vec!["Author:"],
        "the block folded, taking the row point was on with it"
    );
    assert_eq!(
        focused_field(&app),
        Some("Author:"),
        "and point followed the section it folded, rather than being \
         stranded where that row used to be"
    );
}

/// A level command **reopens** a folded header block, where `1` leaves it
/// folded.
///
/// Dumped from a buffer folded first, one fresh buffer per level (#150):
///
/// ```text
/// folded    : headers=HID   commit-message=shown diffstat=shown file=shown
/// after `1` : headers=HID   ...
/// after `2` : headers=shown ...
/// after `3` : headers=shown ...
/// after `4` : headers=shown ...
/// ```
///
/// which is `magit-section-show-level`'s other branch: the block is depth
/// 1, so any level above that takes `i < level` and calls
/// `magit-section-show-children`. Its children carry no fold state of
/// their own, so there is nothing to recurse into or re-hide - which is
/// why 2, 3 and 4 all simply reopen it.
///
/// Found by review rather than by me: `show_children_at` matched only
/// `SectionHeader` and `File`, so plain `2` could fold the block through
/// `set_folded` but never unfold it, while `M-2` could. An asymmetry this
/// change created.
#[test]
fn a_level_command_reopens_a_folded_header_block() {
    let repo = repo_with_a_tagged_middle_commit();

    for (level, reopens) in [('1', false), ('2', true), ('3', true), ('4', true)] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        show_commit(&mut driver, &mut app, "the middle commit");

        select_field(&mut app, "Author:");
        driver.press(&mut app, key_code(KeyCode::Tab));
        assert_eq!(fields(&app), vec!["Author:"], "folded to start with");

        driver.press(&mut app, key(level));

        if reopens {
            assert_eq!(
                fields(&app).len(),
                8,
                "`{level}` is deeper than the block, so it reopens it"
            );
        } else {
            assert_eq!(
                fields(&app),
                vec!["Author:"],
                "`{level}` is the block's own level, so it stays folded"
            );
        }
    }
}

/// `RET` on a `Parent:` row opens **that parent's** revision buffer, and
/// on a merge each of the two rows opens its own.
///
/// A `Parent:` line is a `commit` section (#148), and
/// `magit-commit-section-map` remaps `magit-visit-thing` to
/// `magit-show-commit` - dumped by asking `key-binding` at point in a
/// live Magit 4.6.0 revision buffer, which reported exactly that where
/// the ref lines reported the unremapped placeholder.
///
/// The merge is the fixture because one parent cannot tell "opens the
/// parent" from "opens the first parent", nor from "reopens the commit
/// you were already on" if that commit happens to be reachable.
#[test]
fn enter_on_a_parent_row_opens_that_parents_revision_buffer() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("feature.txt"), "f\n").unwrap();
    run(repo.path(), &["add", "feature.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "the feature work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "on main\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "the main work"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "feature", "-m", "the merge"],
    );

    for (nth, expected) in [(0, "the main work"), (1, "the feature work")] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        show_commit(&mut driver, &mut app, "the merge");

        let parents: Vec<usize> = app
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, n)| {
                matches!(
                    n,
                    Node::RevisionField {
                        label: "Parent:",
                        ..
                    }
                )
            })
            .map(|(i, _)| i)
            .collect();
        assert_eq!(parents.len(), 2, "a merge lists both parents");

        app.select(parents[nth]);
        driver.press(&mut app, Key::new(KeyCode::Enter));

        assert!(showing_revision(&app), "still a revision buffer");
        assert_eq!(
            message(&app),
            vec![expected.to_string()],
            "parent row {nth} opened the wrong commit"
        );
    }
}

/// `RET` on `Follows:` or `Precedes:` opens that **tag's** revision
/// buffer.
///
/// Those lines are `tag` sections (#148) and `magit-tag-section-map`
/// remaps `magit-visit-thing` to `magit-visit-ref` - dumped. What
/// `magit-visit-ref` does here is settled by its *first* clause, which is
/// not the one the ticket for this assumed:
///
/// ```elisp
/// ((not (and (derived-mode-p 'magit-refs-mode)
///            (magit-section-match '(branch tag)) ...))
///  (call-interactively #'magit-show-commit))
/// ```
///
/// A revision buffer is not `magit-refs-mode`, so that clause fires
/// unconditionally - `magit-visit-ref` here is *always* `magit-show-commit`
/// and never consults `magit-visit-ref-behavior` at all. `magit-show-commit`
/// then resolves the thing at point through
/// `magit-branch-or-commit-at-point`, whose `tag` arm returns the tag name.
#[test]
fn enter_on_a_tag_row_opens_that_tags_revision_buffer() {
    let repo = repo_with_a_tagged_middle_commit();

    // `Follows: v1.0` names the initial commit, `Precedes: v2.0` the last
    // one - two different commits, so neither can pass by accident.
    for (label, expected) in [
        ("Follows:", "initial commit"),
        ("Precedes:", "the last commit"),
    ] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        show_commit(&mut driver, &mut app, "the middle commit");

        select_field(&mut app, label);
        driver.press(&mut app, Key::new(KeyCode::Enter));

        assert!(showing_revision(&app), "still a revision buffer");
        assert_eq!(
            message(&app),
            vec![expected.to_string()],
            "`RET` on {label} opened the wrong commit"
        );
    }
}

/// `RET` on the ref lines and the identity lines does nothing.
///
/// Their `RET` is the unremapped `magit-visit-thing` - the placeholder
/// magit leaves where a section binds no visit command - which the
/// `key-binding` dump reported for `Merged:`, `Contained:` and `Author:`
/// where it reported real commands for `Parent:` and `Follows:`.
///
/// This is the criterion that keeps `available_actions` offering both
/// visit ids on the *kind* from turning into "any header line visits
/// something": the narrowing is `ContextProvider`'s, read off `section`.
#[test]
fn enter_on_a_ref_or_identity_header_line_does_nothing() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "a second commit"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_commit(&mut driver, &mut app, "a second commit");

    // This fixture reaches both ref lines; the identity lines are always
    // there.
    for label in ["Merged:", "Contained:", "Author:", "CommitDate:"] {
        select_field(&mut app, label);
        driver.press(&mut app, Key::new(KeyCode::Enter));

        assert_eq!(
            message(&app),
            vec!["a second commit".to_string()],
            "`RET` on {label} opened something, and magit's is inert there"
        );
        assert_eq!(
            focused_field(&app),
            Some(label),
            "and it did not move point either"
        );
    }
}

#[test]
fn a_revision_buffer_opens_on_its_first_changed_file() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "change a file"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

    assert!(matches!(
        app.focused_node(),
        Some(Node::DiffStatFile { .. })
    ));
}

#[test]
fn enter_on_a_diffstat_entry_jumps_to_that_files_diff() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "change a file"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    show_head(&mut driver, &mut app);

    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(matches!(app.focused_node(), Some(Node::File { .. })));
}
