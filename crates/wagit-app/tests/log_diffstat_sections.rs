//! `l`'s `-s` (and `-p`+`-s` together) with `--graph` **off** (#89): a
//! commit's diffstat washes into a real `(diffstat)` section - the same
//! `SectionKind::DiffStat`/`Node::DiffStatFile` machinery the revision/
//! diff buffer's own diffstat block already uses - rather than staying
//! flat body text, and folds independently of `-p`'s own file sections.
//!
//! Checked against a real Doom Magit log buffer (`magit-log-setup-buffer`
//! with `("-n5" "--decorate" "--stat")`, and again with `("--patch"
//! "--stat")` both on): `commit -> diffstat -> file` with `-s` alone, and
//! `commit -> [diffstat -> file, file -> hunk]` (diffstat first, a
//! sibling of the `-p` file sections rather than nested under them) with
//! both on. `TAB` on the `(diffstat)` heading folds only its own file
//! lines, leaving the commit and any `-p` file sections open.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_domain::types::LogArgs;
use wagit_git::Repository;
use wagit_view::node::{Node, SectionKind};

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

/// `limit` excludes `init_repo`'s own seed commit, matching
/// `log_diff_sections.rs`'s own fixtures.
fn ungraphed_stat(limit: usize) -> LogArgs {
    LogArgs {
        graph: false,
        stat: true,
        limit: Some(limit),
        ..LogArgs::default()
    }
}

fn ungraphed_patch_and_stat(limit: usize) -> LogArgs {
    LogArgs {
        graph: false,
        patch: true,
        stat: true,
        limit: Some(limit),
        ..LogArgs::default()
    }
}

/// One commit that adds a two-line file - a known (added, removed) split
/// to assert the diffstat row against.
fn one_addition() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f"), "a\nb\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add f"]);
    repo
}

fn kinds(app: &App) -> Vec<&'static str> {
    app.nodes()
        .iter()
        .map(|n| match n {
            Node::Commit { .. } => "commit",
            Node::SectionHeader {
                kind: SectionKind::DiffStat,
                ..
            } => "diffstat",
            Node::DiffStatFile { .. } => "diffstat_file",
            Node::File { .. } => "file",
            Node::Hunk { .. } => "hunk",
            Node::DiffLine { .. } => "diff_line",
            Node::HeaderLine { .. } => "header_line",
            Node::LogLimitReached => "log_limit_reached",
            _ => "other",
        })
        .collect()
}

/// The core of #89: a real `(diffstat)` section, not flat text.
#[test]
fn stat_alone_renders_a_diffstat_section() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_stat(1));

    // `-n1` over one commit is exactly at its limit (#164).
    assert_eq!(
        kinds(&app),
        vec!["commit", "diffstat", "diffstat_file", "log_limit_reached"],
        "a diffstat section with one file row, no -p sections at all"
    );
}

/// The diffstat row itself carries the real counts, not git's own
/// pre-scaled bar text - `Node::DiffStatFile` carries exact numbers and
/// the renderer does its own scaling (see `commands::log_graph`'s
/// `--numstat` addition).
#[test]
fn the_diffstat_row_carries_the_files_real_added_and_removed_counts() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_stat(1));

    let row = app
        .nodes()
        .iter()
        .find_map(|n| match n {
            Node::DiffStatFile {
                path,
                added,
                removed,
            } => Some((path.clone(), *added, *removed)),
            _ => None,
        })
        .expect("a diffstat file row");
    assert_eq!(row, ("f".to_string(), 2, 0));
}

/// `-p` and `-s` together: the diffstat section comes *first*, and the
/// `-p` file/hunk sections follow as its siblings rather than its
/// children - the shape dumped from a real Magit buffer with both
/// switches on.
#[test]
fn patch_and_stat_together_draw_the_diffstat_before_the_file_sections() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch_and_stat(1));

    // `-n1` over one commit is exactly at its limit (#164).
    assert_eq!(
        kinds(&app),
        vec![
            "commit",
            "diffstat",
            "diffstat_file",
            "file",
            "hunk",
            "diff_line",
            "diff_line",
            "log_limit_reached"
        ]
    );
}

/// **`--graph` on is unchanged** (#87's own regression, re-run here for
/// `-s`): the diffstat stays flat text, and no `DiffStatFile`/`diffstat`
/// section node appears at all.
#[test]
fn graph_on_leaves_the_diffstat_as_flat_text() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(
        repo.path(),
        LogArgs {
            stat: true,
            limit: Some(1),
            ..LogArgs::default()
        },
    );

    assert!(
        !kinds(&app).contains(&"diffstat") && !kinds(&app).contains(&"diffstat_file"),
        "no structured diffstat under --graph: {:?}",
        kinds(&app)
    );
    assert!(
        app.nodes()
            .iter()
            .any(|n| matches!(n, Node::HeaderLine { text, .. } if text.contains("insertion"))),
        "the summary still shows up as flat text: {:?}",
        kinds(&app)
    );
    // `--numstat` is wagit's own internal addition to the git invocation
    // (see `commands::log_graph`'s doc comment), gated on `!args.graph`
    // for exactly this reason: with `--graph` on, nothing ever reads it,
    // so it must not be requested at all - real Magit's own flat
    // rendering here never shows a raw tab-separated numstat line, and
    // wagit mustn't invent one. A tab character is the tell: nothing a
    // real `--stat`/`--patch` block prints contains one.
    assert!(
        !app.nodes()
            .iter()
            .any(|n| matches!(n, Node::HeaderLine { text, .. } if text.contains('\t'))),
        "no leaked --numstat line under --graph: {:?}",
        app.nodes()
            .iter()
            .filter_map(|n| match n {
                Node::HeaderLine { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    );
}

/// **`TAB` on the `(diffstat)` heading folds only its own file lines**,
/// leaving the commit row and (with `-p` also on) its sibling file
/// sections alone - the fold-independence #89's acceptance criteria asks
/// for, checked against a real Magit section tree where the diffstat and
/// each `-p` file are three separate child sections under one commit.
#[test]
fn tab_on_the_diffstat_heading_folds_only_its_own_rows() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch_and_stat(1));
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
    // `-n1` over one commit is exactly at its limit (#164).
    assert_eq!(
        kinds(&app),
        vec![
            "commit",
            "diffstat",
            "file",
            "hunk",
            "diff_line",
            "diff_line",
            "log_limit_reached"
        ],
        "the diffstat's own file row folded away, everything else untouched"
    );

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        kinds(&app),
        vec![
            "commit",
            "diffstat",
            "diffstat_file",
            "file",
            "hunk",
            "diff_line",
            "diff_line",
            "log_limit_reached"
        ],
        "reopened"
    );
}

/// **`TAB` on the commit folds the diffstat and the file sections
/// together** - an ordinary section fold covers all of its children, the
/// same as #88's own file-only version of this test.
#[test]
fn tab_on_the_commit_folds_the_diffstat_and_files_together() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_patch_and_stat(1));
    // `-n1` over one commit is exactly at its limit (#164).
    assert_eq!(
        kinds(&app),
        vec![
            "commit",
            "diffstat",
            "diffstat_file",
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
            "diffstat",
            "diffstat_file",
            "file",
            "hunk",
            "diff_line",
            "diff_line",
            "log_limit_reached"
        ],
        "reopened"
    );
}

/// **Two commits' diffstats fold independently** - the collision a
/// per-sha `collapsed_log_diffstats` set exists to prevent, the same
/// class `two_commits_touching_the_same_path_fold_independently`
/// (`log_diff_sections.rs`) already pins for `-p`'s own files. Without a
/// per-sha key, folding the first commit's diffstat would fold every
/// commit's - a single-commit fixture cannot tell that mutation from the
/// correct behaviour, since the global `collapsed_sections` route happens
/// to produce an identical result there.
#[test]
fn two_commits_diffstats_fold_independently() {
    let repo = init_repo();
    for name in ["a", "b"] {
        std::fs::write(repo.path().join(name), "x\ny\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-qm", &format!("add {name}")]);
    }
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_stat(2));

    let first_diffstat = app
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
        .expect("the newest commit's diffstat heading");
    app.select(first_diffstat);
    driver.press(&mut app, Key::new(KeyCode::Tab));

    let remaining_files = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::DiffStatFile { .. }))
        .count();
    assert_eq!(
        remaining_files,
        1,
        "only the first commit's diffstat file row folded, the second's stayed: {:?}",
        kinds(&app)
    );
}

/// **`M-n`/`M-p` on a log commit's diffstat file row never reach another
/// commit's diffstat.** Without a commit-scoped `SiblingScope`, the generic
/// `Section(SectionKind::DiffStat)` route treats every commit's diffstat
/// file rows in the whole listing as one group, jumping straight into the
/// *next* commit's diffstat and skipping that commit's own heading (and,
/// with `-p` also on, its file/hunk sections) entirely - an arch-review
/// catch, and still the thing under test.
///
/// Each commit here has exactly one file, so there is no sibling within
/// the group and the motion falls through to plain section motion. That
/// cannot reach another commit's diffstat either, because a diffstat file
/// row is not a navigable stop - which is what the assertions check now.
/// They previously asserted a dead stop, from before sibling motion had
/// Magit's fall-through clause.
///
/// The reason once given on `SiblingScope::LogDiffStat` - that Magit sees
/// no siblings here at all - is wrong, and is corrected at that site.
/// What follows from the same dump and is *not* fixed here is that such a
/// row is a section in Magit rather than body text: #143.
#[test]
fn move_sibling_on_a_diffstat_file_never_lands_on_another_commits_diffstat() {
    let repo = init_repo();
    for name in ["a", "b"] {
        std::fs::write(repo.path().join(name), "x\ny\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-qm", &format!("add {name}")]);
    }
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_stat(2));

    let first_diffstat_file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::DiffStatFile { .. }))
        .expect("the newest commit's diffstat file row");
    app.select(first_diffstat_file);

    app.move_sibling(true);
    let forward = app.selected().expect("a row");
    assert!(
        forward > first_diffstat_file,
        "it moved forward - without this the assertion below is satisfied \
         by moving backward too, which a mutation confirmed"
    );
    assert!(
        !matches!(app.nodes()[forward], Node::DiffStatFile { .. }),
        "and never onto another commit's diffstat row"
    );
    assert!(
        matches!(app.nodes()[forward], Node::Commit { .. }),
        "the next commit's own heading is what sits between the two \
         diffstat blocks, and is where the fall-through stops"
    );

    app.select(first_diffstat_file);
    app.move_sibling(false);
    let backward = app.selected().expect("a row");
    assert!(
        backward < first_diffstat_file,
        "same going backward, direction pinned"
    );
    assert!(
        !matches!(app.nodes()[backward], Node::DiffStatFile { .. }),
        "and never onto another commit's diffstat row"
    );
}

/// **A commit with `-s` alone (no `-p`) is still foldable** - the
/// `Node::Commit` fold guard has to look at `diffstat` as well as `diff`,
/// or a commit whose only child is a diffstat section would never offer
/// `TAB` at all.
#[test]
fn tab_on_the_commit_folds_a_stat_only_diffstat_too() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_stat(1));

    // `-n1` over one commit is exactly at its limit (#164).
    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(kinds(&app), vec!["commit", "log_limit_reached"], "folded");

    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        kinds(&app),
        vec!["commit", "diffstat", "diffstat_file", "log_limit_reached"],
        "reopened"
    );
}

/// **A diffstat fold survives `g`** (`App::refresh`), the same acceptance
/// criterion #88 pinned for a commit's own file fold.
#[test]
fn a_folded_diffstat_stays_folded_across_a_refresh() {
    let repo = one_addition();
    let (mut app, mut driver) = log_with(repo.path(), ungraphed_stat(1));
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
    // `-n1` over one commit is exactly at its limit (#164).
    assert_eq!(
        kinds(&app),
        vec!["commit", "diffstat", "log_limit_reached"],
        "folded before the refresh"
    );

    app.refresh().expect("refresh");
    assert_eq!(
        kinds(&app),
        vec!["commit", "diffstat", "log_limit_reached"],
        "still folded after `g` re-read the same commit"
    );
}

/// Both switches reach the log buffer from the popup: `-g` off, `-s` on -
/// the same key sequence `log_diff_sections.rs`'s own popup test uses for
/// `-p`.
#[test]
fn the_popup_reaches_the_graph_off_stat_on_combination() {
    let repo = one_addition();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('g')); // graph starts on; this turns it off
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('l'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(kinds(&app).contains(&"diffstat"), "{:?}", kinds(&app));
}
