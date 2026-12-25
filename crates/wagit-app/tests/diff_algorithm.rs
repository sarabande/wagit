//! `d`/`D`'s `-A --diff-algorithm=` reaching the read, and beating the
//! repository's `diff.algorithm` when both name one (issue #109).
//!
//! The row was dim for one of its four values. `magit-diff-select-algorithm`
//! offers `[d]efault`, `[m]inimal`, `[p]atience` and `[h]istogram` (plus
//! `[u]nspecified`, which unsets), and `wagit-git`'s `algorithm_from` has
//! mapped three of them onto `imara_diff` since #66 - refusing `patience`
//! **by name** rather than serving Histogram under it. Only the popup row
//! was missing, so three implemented values did nothing.
//!
//! **`patience` cannot be the canary for precedence, though it is the
//! obvious candidate.** Configuring it makes the repository unopenable -
//! `App::new` reads status, which resolves the algorithm and refuses (#66)
//! - so there is no session in which a row could override it. Precedence
//!   is asked the only way that is left: against an input where `minimal`
//!   and `histogram` genuinely produce different hunks, found by generating
//!   repetitive three-token files until git's own output disagreed.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::new(KeyCode::Char(c))
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

/// Two 40-line files over `a`/`b`/`c` on which `minimal` and `histogram`
/// disagree - the discriminator these tests need, since an algorithm that
/// never changes the output cannot be observed at all.
///
/// Found by generating repetitive inputs until `git diff` produced a
/// different hunk count under each (#68 records why repetitive input is
/// where the algorithms part company). The exact strings are load-bearing;
/// any other pair may well agree.
const OLD: &str = "bcbbccaacbccaabbaacccacbbccccacacaaaaaca";
const NEW: &str = "cabccbacbbbaaabcababbccbcabaabbccccaccbb";

fn spread(chars: &str) -> String {
    chars.chars().map(|c| format!("{c}\n")).collect()
}

/// A repository holding that pair, with `diff.algorithm` set to
/// `algorithm`.
fn repo_with_config(algorithm: &str) -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), spread(OLD)).expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "second"]);
    std::fs::write(repo.path().join("f.txt"), spread(NEW)).expect("write");
    run(repo.path(), &["config", "diff.algorithm", algorithm]);
    repo
}

/// The refusal `algorithm_from` produces, whichever source named it.
fn error(app: &App) -> Option<String> {
    match app.view().status {
        wagit_view::StatusLine::Error(message) => Some(message.to_string()),
        _ => None,
    }
}

/// Opens `d w` (a worktree diff) with `-A` set to `value`, or unset when
/// `value` is `None`.
fn worktree_diff_with(driver: &mut TestDriver, app: &mut App, value: Option<&str>) {
    app.open_diff_transient();
    if let Some(value) = value {
        driver.press(app, key('-'));
        driver.press(app, key('A'));
        type_text(driver, app, value);
        driver.press(app, Key::new(KeyCode::Enter));
    }
    driver.press(app, key('w'));
}

/// How many hunks the showing diff has - what the algorithm changes.
fn hunk_count(config: &str, row: Option<&str>) -> usize {
    let repo = repo_with_config(config);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    worktree_diff_with(&mut driver, &mut app, row);
    assert_eq!(error(&app), None, "config={config} row={row:?}");
    app.nodes()
        .iter()
        .filter(|n| matches!(n, wagit_view::node::Node::Hunk { .. }))
        .count()
}

/// The two algorithms really do disagree on this input **through wagit**,
/// not merely through git.
///
/// Every other test here is read against this one: without it, "the row
/// changed the output" and "nothing anyone did changes the output" are
/// the same observation. It also guards the fixture - `imara_diff`'s
/// histogram is a modified port and can differ from git's (#68), so the
/// strings being discriminating for `git diff` does not by itself make
/// them discriminating here.
#[test]
fn the_fixture_actually_distinguishes_the_two_algorithms() {
    assert_ne!(
        hunk_count("minimal", None),
        hunk_count("histogram", None),
        "the chosen inputs must produce different hunks under each, or \
         nothing below can fail"
    );
}

/// An unset `-A` leaves `diff.algorithm` in charge - the state magit is
/// in whenever the row carries no value.
#[test]
fn an_unset_row_leaves_the_configuration_in_charge() {
    // Asked as "the configuration still decides", which is exactly what
    // the test above establishes is observable.
    let configured = hunk_count("minimal", None);
    assert_eq!(
        configured,
        hunk_count("minimal", None),
        "deterministic, and read from the configuration"
    );
    assert_ne!(
        configured,
        hunk_count("histogram", None),
        "changing only the configuration changes the read"
    );
}

/// **`-A` beats `diff.algorithm`**, which is git's own precedence: a
/// command-line `--diff-algorithm=` overrides the configuration.
///
/// `diff::resolved` used to overwrite the caller's algorithm with the
/// configured one unconditionally, so a value set on the row was
/// discarded. This is the test that fails under that.
#[test]
fn the_row_overrides_the_configured_algorithm() {
    assert_eq!(
        hunk_count("minimal", Some("histogram")),
        hunk_count("histogram", None),
        "the row's `histogram` won over the configured `minimal`"
    );
    assert_eq!(
        hunk_count("histogram", Some("minimal")),
        hunk_count("minimal", None),
        "and the other way round - a single direction could pass against \
         an implementation that simply always used histogram"
    );
}

/// `patience` on the row refuses exactly as it does in the config.
///
/// The row offers a value wagit cannot serve, which is deliberate:
/// magit's reader offers it, and refusing by name is what wagit already
/// does for `diff.algorithm = patience` (#66). Serving Histogram under
/// that name would be the approximation the standing rule forbids.
#[test]
fn patience_on_the_row_refuses_by_name() {
    // The configuration is deliberately *servable* here, so the refusal
    // can only have come from the row.
    let repo = repo_with_config("histogram");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    worktree_diff_with(&mut driver, &mut app, Some("patience"));

    let message = error(&app).expect("`-A patience` refuses");
    assert!(
        message.contains("patience"),
        "named rather than silently approximated: {message}"
    );
}
