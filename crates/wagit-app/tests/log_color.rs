//! `l`'s `-c`, `--color` - the switch that makes **git** colour the graph
//! lanes, which magit turns into faces with `ansi-color` and wagit parses
//! into `GraphArt`.
//!
//! ```elisp
//! (defun magit-log--maybe-drop-color-graph (args limit)
//!   (cond ((not (member "--color" args)) ...)
//!         ((cond ((not (member "--graph" args)) t)
//!                ((not magit-log-color-graph-limit) nil)
//!                ((not limit) (message "Dropping --color because -n isn't set ...")
//!                ((> limit magit-log-color-graph-limit)
//!                 (message "Dropping --color because -n is larger than %s" ...)))
//!          (setq args (remove "--color" args)) ...)
//!         ...))
//! ```
//!
//! So `--color` survives only alongside `--graph`, with `-n` set, at a
//! count of at most 256. magit's own default `-n256` survives by one:
//! `(> limit 256)` is false at exactly 256.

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

/// A merge, so the graph has more than one lane to colour.
fn merged() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("t"), "t\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "on topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("m"), "m\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "on main"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "topic", "-m", "merge"],
    );
    repo
}

fn coloured_runs(app: &App) -> Vec<(String, Option<u8>)> {
    app.nodes()
        .iter()
        .flat_map(|node| match node {
            Node::Commit { graph, .. } | Node::GraphLine { graph } => graph.runs(),
            _ => Vec::new(),
        })
        .map(|(text, colour)| (text, colour.map(|c| c.ansi)))
        .collect()
}

fn log_with(repo: &std::path::Path, args: LogArgs) -> App {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    app.open_log_with(args, false).expect("open the log");
    app
}

/// Without the switch every lane is one uncoloured run - which is what the
/// buffer has always drawn, and Doom's own `magit-log-graph` face.
#[test]
fn without_the_switch_the_graph_carries_no_colours() {
    let repo = merged();
    let app = log_with(repo.path(), LogArgs::default());

    assert!(
        coloured_runs(&app)
            .iter()
            .all(|(_, colour)| colour.is_none()),
        "{:?}",
        coloured_runs(&app)
    );
}

/// With it on, git's own lane colours arrive.
#[test]
fn with_the_switch_the_lanes_carry_gits_colours() {
    let repo = merged();
    let app = log_with(
        repo.path(),
        LogArgs {
            color: true,
            ..LogArgs::default()
        },
    );

    let coloured: Vec<u8> = coloured_runs(&app)
        .into_iter()
        .filter_map(|(_, colour)| colour)
        .collect();
    assert!(
        coloured.contains(&31) && coloured.contains(&32),
        "git's first two lane colours, red and green: {:?}",
        coloured_runs(&app)
    );
}

/// **`--color` is dropped past 256 commits**, because magit drops it
/// there: `ansi-color` is "just too slow", and a coloured graph where
/// magit shows a plain one would be wagit's own behaviour rather than
/// parity - even though wagit parses the escapes and has no such cost.
#[test]
fn the_switch_is_dropped_past_magits_colour_limit() {
    let repo = merged();

    let at_the_limit = log_with(
        repo.path(),
        LogArgs {
            color: true,
            limit: Some(256),
            ..LogArgs::default()
        },
    );
    assert!(
        coloured_runs(&at_the_limit)
            .iter()
            .any(|(_, colour)| colour.is_some()),
        "256 survives by one - `(> limit 256)` is false"
    );

    let past_it = log_with(
        repo.path(),
        LogArgs {
            color: true,
            limit: Some(257),
            ..LogArgs::default()
        },
    );
    assert!(
        coloured_runs(&past_it)
            .iter()
            .all(|(_, colour)| colour.is_none()),
        "257 does not: {:?}",
        coloured_runs(&past_it)
    );
}

/// **An unset `-n` drops it too, and that is a separate arm** rather than
/// a large number: `magit-log--maybe-drop-color-graph` (magit-log.el:1189)
/// tests `((not limit) ...)` *before* `((> limit ...))`, with its own
/// message. Reading only the second arm gives the opposite answer - "no
/// limit set, so no limit exceeded, so keep the flag" - which is what this
/// code said while `LogArgs::limit` could not express unlimited at all.
///
/// wagit drops silently where magit says why, consistently with the
/// over-the-limit arm beside it, which has always dropped silently too.
#[test]
fn the_switch_is_dropped_when_the_limit_is_unset_entirely() {
    let repo = merged();

    let unlimited = log_with(
        repo.path(),
        LogArgs {
            color: true,
            limit: None,
            ..LogArgs::default()
        },
    );
    assert!(
        coloured_runs(&unlimited)
            .iter()
            .all(|(_, colour)| colour.is_none()),
        "an unlimited log is not coloured: {:?}",
        coloured_runs(&unlimited)
    );
}

/// And dropped without `--graph`, which is the first arm of magit's cond -
/// there are no lanes to colour.
#[test]
fn the_switch_is_dropped_without_the_graph() {
    let repo = merged();
    let app = log_with(
        repo.path(),
        LogArgs {
            color: true,
            graph: false,
            ..LogArgs::default()
        },
    );

    assert!(
        coloured_runs(&app)
            .iter()
            .all(|(_, colour)| colour.is_none()),
        "{:?}",
        coloured_runs(&app)
    );
}

/// The row is live, and toggling it re-reads the buffer.
#[test]
fn the_colour_switch_runs_from_the_log_popup() {
    let repo = merged();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('c'));
    driver.press(&mut app, Key::char('l'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(
        coloured_runs(&app)
            .iter()
            .any(|(_, colour)| colour.is_some()),
        "{:?}",
        coloured_runs(&app)
    );
    let _ = KeyCode::Esc;
}
