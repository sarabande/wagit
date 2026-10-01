//! `l`'s `-p` and `-s` with `--graph` on, which is magit's default.
//!
//! Both append lines to git's output that magit walks as **body text**
//! rather than washing into sections - `magit-log-wash-rev`'s washing
//! branch is guarded by `(looking-at "^\\(---\\|\n\s\\|\ndiff\\)")`, and
//! graph columns push those lines off the line start so `^diff` never
//! matches. Dumped rather than reasoned: a real magit log buffer with
//! `--patch` on reports `children: 0` and `content: nil` for a commit, and
//! shows the patch raw, `diff --git` and `index` lines included.
//!
//! Turning the graph off is the other case, and a different ticket (#88).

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

/// One commit that replaces a line, so the patch has a removed line, an
/// added line and a context line - the three shapes whose first character
/// the graph class would eat.
fn one_change() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f"), "keep\nold\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add f"]);
    std::fs::write(repo.path().join("f"), "keep\nnew\n").expect("write");
    run(repo.path(), &["commit", "-qam", "change f"]);
    repo
}

fn body(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::HeaderLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn log_with(repo: &std::path::Path, args: LogArgs) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    app.open_log_with(args, false).expect("open the log");
    (app, driver)
}

/// **A removed line keeps its `-`.** The graph class contains `-`, `.`,
/// `o`, `<`, `>` and space, so splitting a body line by that class eats
/// the sign of every removed line and the leading space of every context
/// line. Body lines are split at the *heading's* graph width instead,
/// which is the knowledge magit has by never re-parsing the graph below a
/// heading.
#[test]
fn a_patch_keeps_the_signs_the_graph_class_would_eat() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(
        repo.path(),
        LogArgs {
            patch: true,
            ..LogArgs::default()
        },
    );

    let body = body(&app);
    assert!(
        body.iter().any(|line| line == "-old"),
        "the removed line kept its sign: {body:?}"
    );
    assert!(
        body.iter().any(|line| line == "+new"),
        "and the added one: {body:?}"
    );
    assert!(
        body.iter().any(|line| line == " keep"),
        "and the context line its leading space: {body:?}"
    );
}

/// magit shows the patch **raw**, `diff --git` and `index` lines included,
/// because with a graph nothing washes it.
#[test]
fn the_patch_is_shown_raw_rather_than_washed() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(
        repo.path(),
        LogArgs {
            patch: true,
            ..LogArgs::default()
        },
    );

    let body = body(&app);
    assert!(
        body.iter().any(|line| line.starts_with("diff --git")),
        "{body:?}"
    );
    assert!(body.iter().any(|line| line.starts_with("@@ ")), "{body:?}");
    // And *only* the patch: the two switches are separate arguments, so
    // `-p` alone must not quietly bring `--stat` along.
    assert!(
        !body.iter().any(|line| line.contains("file changed")),
        "no diffstat without `-s`: {body:?}"
    );
}

/// `-s` is the same mechanism with a diffstat instead of a patch.
#[test]
fn the_diffstat_appears_under_the_commit() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(
        repo.path(),
        LogArgs {
            stat: true,
            ..LogArgs::default()
        },
    );

    let body = body(&app);
    assert!(
        body.iter().any(|line| line.contains("1 file changed")),
        "{body:?}"
    );
    assert!(
        !body.iter().any(|line| line.starts_with("diff --git")),
        "a diffstat, not a patch: {body:?}"
    );
}

/// Off by default, and nothing is appended.
#[test]
fn without_the_switches_no_diff_is_drawn() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(repo.path(), LogArgs::default());

    assert!(body(&app).is_empty(), "{:?}", body(&app));
}

/// **The commit stays a leaf**, which is what the `--graph` case buys and
/// the thing this could plausibly have broken. Checked against a real
/// magit buffer before being built: `children: 0`, `content: nil`, and
/// `magit-section-toggle` changes nothing.
#[test]
fn a_commit_with_a_patch_under_it_is_still_a_leaf() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(
        repo.path(),
        LogArgs {
            patch: true,
            ..LogArgs::default()
        },
    );
    let before = body(&app);

    driver.press(&mut app, Key::new(KeyCode::Tab));

    assert_eq!(body(&app), before, "TAB folded something away");
}

/// And `n` steps commit to commit over the patch, as it does over
/// `++header`'s block.
#[test]
fn section_navigation_steps_over_the_patch() {
    let repo = one_change();
    let (mut app, mut driver) = log_with(
        repo.path(),
        LogArgs {
            patch: true,
            ..LogArgs::default()
        },
    );

    let summary_at = |app: &App| match &app.nodes()[app.selected().expect("a cursor")] {
        Node::Commit { summary, .. } => summary.clone(),
        other => panic!("cursor landed on {other:?}"),
    };
    assert_eq!(summary_at(&app), "change f");

    driver.press(&mut app, Key::char('n'));
    assert_eq!(summary_at(&app), "add f", "over the patch, not into it");
}

/// Both rows run from the popup.
#[test]
fn the_switches_run_from_the_log_popup() {
    let repo = one_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('p'));
    driver.press(&mut app, Key::char('l'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(
        body(&app).iter().any(|line| line == "-old"),
        "{:?}",
        body(&app)
    );
}
