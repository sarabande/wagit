//! `l`'s `-p` with `--graph` **off** (#88): a commit's diff washes into
//! real `file`/`hunk` sections rather than #87's flat body rows, and the
//! commit becomes foldable - the one configuration where a real Magit log
//! commit is not a leaf.
//!
//! Checked against a real Doom Magit log buffer
//! (`magit-log-setup-buffer` with `("-n3" "--decorate" "--patch")`, no
//! `--graph`): `children: 1, child types: (file)`, every section
//! `hidden: nil` (expanded) by default. Also checked, and this is where
//! the ticket's own stated acceptance criterion turned out to be wrong:
//! **`n`/`p` do *not* step commit to commit here** - `magit-section-
//! forward` is a plain pre-order tree walk, and pressing it from the top
//! of a real such buffer lands on the *first commit's file*, not on the
//! second commit. That is the same "the ticket's premise was wrong"
//! shape this repository has hit before (#83, #84): a log commit's file
//! and hunk children are ordinary navigation stops, exactly like any
//! other section's.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_domain::types::LogArgs;
use wagit_git::Repository;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn log_with(repo: &std::path::Path, args: LogArgs) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    app.open_log_with(args, false).expect("open the log");
    (app, driver)
}

/// `limit` excludes `init_repo`'s own seed commit ("initial commit",
/// touching `committed.txt`), which every fixture here otherwise inherits
/// and which would otherwise show up as a third, untested commit in the
/// listing.
fn ungraphed_patch(limit: usize) -> LogArgs {
    LogArgs {
        graph: false,
        patch: true,
        limit: Some(limit),
        ..LogArgs::default()
    }
}

/// One commit that replaces a line, so the diff has a removed line, an
/// added line and a context line - the same fixture #87's tests use, kept
/// identical so the two tickets' tests are directly comparable.
fn one_change() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f"), "keep\nold\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add f"]);
    std::fs::write(repo.path().join("f"), "keep\nnew\n").expect("write");
    run(repo.path(), &["commit", "-qam", "change f"]);
    repo
}

fn kinds(app: &App) -> Vec<&'static str> {
    app.nodes()
        .iter()
        .map(|n| match n {
            Node::Commit { .. } => "commit",
            Node::File { .. } => "file",
            Node::Hunk { .. } => "hunk",
            Node::DiffLine { .. } => "diff_line",
            Node::HeaderLine { .. } => "header_line",
            Node::LogLimitReached => "log_limit_reached",
            _ => "other",
        })
        .collect()
}

fn diff_line_texts(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::DiffLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The core of #88: real file and hunk sections, not flat text.
#[test]
fn a_commits_diff_renders_as_file_and_hunk_sections() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(2));

    assert!(
        app.nodes()
            .iter()
            .any(|n| matches!(n, Node::File { path, .. } if path == "f")),
        "{:?}",
        kinds(&app)
    );
    assert!(
        app.nodes().iter().any(|n| matches!(n, Node::Hunk { .. })),
        "{:?}",
        kinds(&app)
    );
    assert!(
        !app.nodes()
            .iter()
            .any(|n| matches!(n, Node::HeaderLine { .. })),
        "no flat body rows once it's structured: {:?}",
        kinds(&app)
    );
}

/// The identical hazard #87's own parser exists to avoid (a graph-class
/// split eating a removed line's sign), checked again here because this
/// is a wholly separate parser (`log_diff::parse`) reading the same kind
/// of text.
#[test]
fn removed_and_added_signs_and_context_leading_space_survive() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(2));

    let texts = diff_line_texts(&app);
    assert!(texts.contains(&"old".to_string()), "{texts:?}");
    assert!(texts.contains(&"new".to_string()), "{texts:?}");
    assert!(texts.contains(&"keep".to_string()), "{texts:?}");
}

/// A commit touching more than one file gets one `File` section per file,
/// each with its own hunks - the case this parser exists for.
#[test]
fn a_commit_touching_two_files_gets_two_file_sections() {
    let repo = init_repo();
    std::fs::write(repo.path().join("a.txt"), "a\n").expect("write");
    std::fs::write(repo.path().join("b.txt"), "b\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add a and b"]);

    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(1));

    let paths: Vec<&str> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::File { path, .. } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(paths, vec!["a.txt", "b.txt"], "{:?}", kinds(&app));
}

/// **A commit with no changes stays a leaf even under `--graph` off**
/// (an empty commit's diff is genuinely empty, not merely un-fetched) -
/// `TAB` there has nothing to fold, same as #87's own `--graph`-on leaf.
#[test]
fn an_empty_commit_stays_a_leaf_even_with_graph_off_and_patch_on() {
    let repo = init_repo();
    run(repo.path(), &["commit", "--allow-empty", "-qm", "empty"]);

    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(1));
    let before = kinds(&app);
    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(kinds(&app), before, "TAB on an empty commit is inert");
}

/// **`TAB` on the commit folds its whole file list away, and a second
/// `TAB` reopens it** - `magit-section-toggle`'s own shape: the commit's
/// `hidden` slot covers all of its own children uniformly. One commit
/// only (rather than `one_change`'s two), since both of those touch the
/// same path and a blanket "no file anywhere" assertion could not tell
/// "this commit folded" from "the other one's file happens to still be
/// there too" - the same trap `tab_on_a_file_folds_only_that_files_hunks`
/// hit first.
#[test]
fn tab_on_the_commit_folds_and_reopens_its_files() {
    let repo = init_repo();
    std::fs::write(repo.path().join("f"), "a\nb\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add f"]);

    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(1));
    // `-n1` over one commit is exactly at its limit, so the "Type + to
    // show more history" row (#164) trails every listing in this test.
    assert_eq!(
        kinds(&app),
        vec![
            "commit",
            "file",
            "hunk",
            "diff_line",
            "diff_line",
            "log_limit_reached"
        ],
        "starts expanded"
    );

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        kinds(&app),
        vec!["commit", "log_limit_reached"],
        "folded to a bare row"
    );

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        kinds(&app),
        vec![
            "commit",
            "file",
            "hunk",
            "diff_line",
            "diff_line",
            "log_limit_reached"
        ],
        "reopened"
    );
}

/// **A fold survives `g` (`App::refresh`)** - one of #88's own acceptance
/// criteria. `the log buffer's own re-read` re-reads `entries` in place rather than
/// reopening the buffer (`open_log_with` would reset the whole `Outline`,
/// fold state included), and `App::refresh` rebuilds from the *existing*
/// `FoldState` afterwards - the same mechanism every other buffer's own
/// fold state already survives a refresh through, `collapsed_log_diffs`
/// costs nothing extra to keep working here.
#[test]
fn a_folded_commit_stays_folded_across_a_refresh() {
    let repo = init_repo();
    std::fs::write(repo.path().join("f"), "a\nb\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add f"]);

    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(1));
    driver.press(&mut app, Key::new(KeyCode::Tab));
    // `-n1` over one commit is exactly at its limit (#164).
    assert_eq!(
        kinds(&app),
        vec!["commit", "log_limit_reached"],
        "folded before the refresh"
    );

    app.refresh().expect("refresh");
    assert_eq!(
        kinds(&app),
        vec!["commit", "log_limit_reached"],
        "still folded after `g` re-read the same commit"
    );
}

/// **`TAB` on a file within an expanded commit folds only that file's own
/// hunks**, leaving the file row and its sibling files' hunks alone -
/// nested folding, exactly as a working-tree section's files already
/// have.
#[test]
fn tab_on_a_file_folds_only_that_files_hunks() {
    let repo = init_repo();
    std::fs::write(repo.path().join("a.txt"), "a\n").expect("write");
    std::fs::write(repo.path().join("b.txt"), "b\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add a and b"]);

    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(1));
    let a_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "a.txt"))
        .expect("a.txt's file row");
    app.select(a_row);

    let hunk_paths = |app: &App| -> Vec<String> {
        app.nodes()
            .iter()
            .filter_map(|n| match n {
                Node::Hunk { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect()
    };

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        hunk_paths(&app),
        vec!["b.txt"],
        "only a.txt's hunk folded away: {:?}",
        kinds(&app)
    );
    assert!(
        kinds(&app).contains(&"file"),
        "the file row itself stays: {:?}",
        kinds(&app)
    );

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        hunk_paths(&app),
        vec!["a.txt", "b.txt"],
        "reopened: {:?}",
        kinds(&app)
    );
}

/// **Two commits touching the same path fold independently** - the
/// collision `FoldState::collapsed_log_files`'s `(sha, path)` key exists
/// to prevent. Without it, folding one commit's `f` would fold the
/// other's too.
#[test]
fn two_commits_touching_the_same_path_fold_independently() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(2));
    let first_file_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "f"))
        .expect("a file row");
    app.select(first_file_row);
    driver.press(&mut app, Key::new(KeyCode::Tab));

    let hunks_remaining = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::Hunk { .. }))
        .count();
    assert_eq!(
        hunks_remaining,
        1,
        "only the first commit's hunk folded, the second's stayed: {:?}",
        kinds(&app)
    );
}

/// **`--graph` on keeps #87's behaviour untouched**, even with `-p` also
/// on: the commit stays a leaf. This is #87's own regression, re-run here
/// as the thing #88's new `Node::Commit` fold arm must not break.
#[test]
fn graph_on_still_leaves_the_commit_a_leaf() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(
        repo.path(),
        LogArgs {
            patch: true,
            ..LogArgs::default()
        },
    );
    let before = kinds(&app);
    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        kinds(&app),
        before,
        "TAB is inert under --graph: {:?}",
        before
    );
}

/// **`n` steps into an expanded commit's files and hunks - it does not
/// skip commit to commit.** Checked against a real Magit buffer with
/// `magit-section-forward`, not assumed: from the buffer's own start it
/// lands on the *first commit's file*, not the second commit. The
/// ticket's stated acceptance criterion ("n/p still step commit to
/// commit") does not hold in this configuration - `Outline::
/// navigable_stops` already treats `File`/`Hunk` the same generic way it
/// treats every other section, and that turns out to be the behaviour to
/// match, not one to work around.
#[test]
fn n_steps_into_an_expanded_commits_files_and_hunks() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(2));

    let stop_kind = |app: &App| match &app.nodes()[app.selected().expect("a cursor")] {
        Node::Commit { .. } => "commit",
        Node::File { .. } => "file",
        Node::Hunk { .. } => "hunk",
        other => panic!("landed on {other:?}"),
    };
    assert_eq!(stop_kind(&app), "commit", "starts on the newest commit");

    driver.press(&mut app, Key::char('n'));
    assert_eq!(stop_kind(&app), "file", "into the file, not past it");

    driver.press(&mut app, Key::char('n'));
    assert_eq!(stop_kind(&app), "hunk", "then the hunk");

    driver.press(&mut app, Key::char('n'));
    assert_eq!(stop_kind(&app), "commit", "and only then the next commit");
}

/// **A folded commit's files are not navigation stops** - `n` from it
/// goes straight to the next commit, since there is nothing shown to step
/// into.
#[test]
fn n_skips_a_folded_commits_files_entirely() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch(2));
    driver.press(&mut app, Key::new(KeyCode::Tab)); // fold the first (newest) commit

    driver.press(&mut app, Key::char('n'));
    match &app.nodes()[app.selected().expect("a cursor")] {
        Node::Commit { summary, .. } => assert_eq!(summary, "add f"),
        other => panic!("expected the second commit, landed on {other:?}"),
    }
}

/// Both switches reach the log buffer from the popup: `-g` off, `-p` on.
#[test]
fn the_popup_reaches_the_graph_off_patch_on_combination() {
    let repo = one_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('g')); // graph starts on; this turns it off
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('p'));
    driver.press(&mut app, Key::char('l'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(
        app.nodes()
            .iter()
            .any(|n| matches!(n, Node::File { path, .. } if path == "f")),
        "{:?}",
        kinds(&app)
    );
}
