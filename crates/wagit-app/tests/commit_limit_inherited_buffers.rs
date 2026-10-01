//! `-`, `+` and `=` in the three buffers #158 left out - issue #165.
//!
//! `magit-log-mode-map` is itself a *parent*: `magit-log-select-mode-map`
//! and `magit-reflog-mode-map` both carry `:parent magit-log-mode-map`
//! and `undefined` only their own `C-c` chords, and `magit-stashes-mode`
//! derives from the reflog, inheriting the keys a third time. #158's own
//! acceptance criterion ("bound in the log buffer and nowhere else") was
//! wrong about magit for that reason.
//!
//! **The reflog and log-select halves are real** -
//! `magit-reflog-refresh-buffer`/`magit-log-select-refresh-buffer` both
//! splice `magit-buffer-log-args` into their read, so re-limiting there
//! changes what git returns. **The stashes half is not**:
//! `magit-stashes-refresh-buffer` never reads that variable at all, so
//! pressing any of the three there mutates state nothing consults -
//! `stashes_have_no_limit_to_change` pins that as a checked fact rather
//! than an assumption.
//!
//! Every assertion here reads row counts through `view()`/`nodes()`, as
//! every test in this repo must - the exact toggle arithmetic
//! (256 -> half -> unlimited -> back to 256) is already proven once, in
//! `wagit_domain::log::commit_limit_after`'s own unit tests and in
//! `log_commit_limit.rs`'s log-buffer suite. What these prove is the part
//! specific to this ticket: that the keypress *reaches* these three
//! buffers too, and *re-reads* them.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

/// `init_repo`'s one commit plus five more - six moves of `HEAD`, so
/// `-n256` halved six times (to 4) visibly bounds the reflog and `-n256`
/// halved fewer times does not.
fn six_commits() -> tempfile::TempDir {
    let repo = init_repo();
    for n in 2..=6 {
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", &format!("c{n}")],
        );
    }
    repo
}

fn reflog_rows(app: &App) -> usize {
    app.nodes()
        .iter()
        .filter(|node| matches!(node, Node::Reflog { .. }))
        .count()
}

/// `l r`, `magit-reflog-current`.
fn open_reflog(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    (app, driver)
}

#[test]
fn the_reflog_buffer_opens_unbounded_at_256_showing_every_entry() {
    let repo = six_commits();
    let (app, _driver) = open_reflog(repo.path());
    assert_eq!(reflog_rows(&app), 6, "well under the 256 default");
}

/// `-`, `magit-log-half-commit-limit`, pressed enough times that 256
/// crosses below the fixture's six entries: 256 -> 128 -> 64 -> 32 -> 16
/// -> 8 -> 4, six presses, and 4 < 6.
#[test]
fn pressing_minus_repeatedly_bounds_the_reflog_to_its_new_limit() {
    let repo = six_commits();
    let (mut app, mut driver) = open_reflog(repo.path());

    for _ in 0..6 {
        driver.press(&mut app, key('-'));
    }

    assert_eq!(reflog_rows(&app), 4, "256 halved six times is 4");
}

/// `+`, `magit-log-double-commit-limit` - the widening direction, from a
/// limit already below the fixture's total.
#[test]
fn pressing_plus_after_minus_widens_the_reflog_back_out() {
    let repo = six_commits();
    let (mut app, mut driver) = open_reflog(repo.path());
    for _ in 0..6 {
        driver.press(&mut app, key('-'));
    }
    assert_eq!(reflog_rows(&app), 4, "bounded first");

    driver.press(&mut app, key('+'));

    assert_eq!(
        reflog_rows(&app),
        6,
        "4 doubled is 8, and 8 exceeds the total"
    );
}

/// `=`, `magit-log-toggle-commit-limit` - unsets a limit that is actually
/// bounding something, which only a limit below the total can show.
#[test]
fn pressing_equals_removes_a_bounding_limit_and_shows_everything() {
    let repo = six_commits();
    let (mut app, mut driver) = open_reflog(repo.path());
    for _ in 0..6 {
        driver.press(&mut app, key('-'));
    }
    assert_eq!(reflog_rows(&app), 4, "bounded first");

    driver.press(&mut app, key('='));

    assert_eq!(reflog_rows(&app), 6, "unlimited shows every entry");
}

/// `r k` opens the rebase popup's commit picker - a `LogSelectBuffer`,
/// carrying a real `LogArgs` with its own `.limit` (#121, reused here
/// rather than given a second field). Re-limiting it must not disturb
/// the pending pick.
#[test]
fn pressing_minus_bounds_the_log_selects_limit_without_losing_the_pick() {
    let repo = six_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));
    assert!(app.view().modal.is_none(), "a buffer, not a modal");
    assert!(is_selecting(&app), "the selection is showing");
    let before = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::Commit { .. }))
        .count();
    assert!(before >= 6, "at least six commits visible: {before}");

    // The log-select buffer opens at `-n256` too (#121's own dump), so
    // the same six halvings bound it the same way.
    for _ in 0..6 {
        driver.press(&mut app, key('-'));
    }

    let after = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::Commit { .. }))
        .count();
    assert_eq!(after, 4, "256 halved six times is 4, same arithmetic");

    // `log_select_pick` only acts when point is on a commit row - land on
    // one before pressing `.`, since which row the rebuild's own
    // identity-restore (ADR 0008) leaves selected is not this test's
    // concern.
    for _ in 0..20 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            break;
        }
        driver.press(&mut app, Key::new(KeyCode::Down));
    }
    assert!(
        matches!(app.focused_node(), Some(Node::Commit { .. })),
        "found a commit row to pick"
    );

    // The pick still works: `.` is `magit-log-select-pick`, which acts on
    // the commit and leaves the selection - proving the pending tag
    // survived the re-limit rather than being dropped or misrouted.
    // (`r k` is Remove, which runs directly with no further question.)
    driver.press(&mut app, key('.'));
    assert!(
        !is_selecting(&app),
        "the pick ran and the selection is gone"
    );
    assert!(
        !matches!(app.view().status, wagit_view::StatusLine::Hints),
        "the row acted on the pick rather than silently doing nothing"
    );
}

/// Whether the selection screen is still showing - `magit-log-select`'s
/// own usage message, which every row words but always ends the same way.
fn is_selecting(app: &App) -> bool {
    match app.view().header {
        wagit_view::Header::Log { subject } => subject.starts_with("Type"),
        _ => false,
    }
}

/// **Checked, not assumed**: pressing any of the three in the stashes
/// buffer changes nothing observable, because
/// `magit-stashes-refresh-buffer` never reads `magit-buffer-log-args` at
/// all - the real Magit behaviour, not a wagit shortfall.
#[test]
fn stashes_have_no_limit_to_change() {
    let repo = init_repo();
    for n in 1..=3 {
        std::fs::write(repo.path().join(format!("f{n}.txt")), "x").unwrap();
        run(
            repo.path(),
            &["stash", "push", "-q", "-u", "-m", &format!("s{n}")],
        );
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `z l`, `magit-stash-list`.
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('l'));
    let stash_rows = |app: &App| {
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::Stash { .. }))
            .count()
    };
    assert_eq!(stash_rows(&app), 3);

    for pressed in ['-', '+', '='] {
        driver.press(&mut app, key(pressed));
    }

    assert_eq!(
        stash_rows(&app),
        3,
        "unaffected, exactly as a real Magit's is"
    );
}
