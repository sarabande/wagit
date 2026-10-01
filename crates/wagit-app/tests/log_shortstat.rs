//! `L x`, `magit-toggle-log-margin-style` - the log margin's shortstat
//! style, which replaces the author and the age with `git show
//! --shortstat`'s three numbers.
//!
//! ```elisp
//! (transient-define-suffix magit-toggle-log-margin-style ()
//!   "Toggle between the regular and the shortstat margin style.
//! The shortstat style is experimental and rather slow."
//!   :description "Toggle shortstat"
//!   :key "x"
//!   :transient t
//!   (interactive)
//!   (setq magit-log-margin-show-shortstat
//!         (not magit-log-margin-show-shortstat))
//!   (magit-set-buffer-margins nil t))
//! ```
//!
//! Three facts here are magit's and none is guessable from the layout.
//!
//! **The read is per commit and cannot be batched.** Magit's formatter is
//! `(magit-git-string "show" "--format=" "--shortstat" rev)`, once per
//! row. `git log --shortstat` over the whole range would be one
//! subprocess instead of up to 256 - and prints **nothing** for a merge
//! commit, where `git show` prints a stat (measured against git 2.55). A
//! batched read would silently blank every merge row's margin, which is
//! the "approximately right" outcome the standing parity rule forbids.
//!
//! **The style overrides the other margin fields rather than joining
//! them.** `magit-log-format-margin` consults
//! `magit-log-margin-show-shortstat` *before* the style, and
//! `magit-log-margin-width` hard-returns 16 without reading AUTHOR or
//! STYLE at all - so this is not a fourth `MarginStyle`.
//!
//! **It does not survive re-opening the log, where the other three margin
//! toggles do.** `magit-setup-buffer-internal` reuses the buffer and
//! re-runs its major mode, and `define-derived-mode` begins with
//! `kill-all-local-variables`. `magit--right-margin-config` - which
//! `magit-toggle-margin`, `magit-cycle-margin-style` and
//! `magit-toggle-margin-details` all mutate - carries
//! `(put ... 'permanent-local t)` (magit-margin.el:57) and survives that;
//! `magit-log-margin-show-shortstat` (magit-log.el:1670) does not. `L g`
//! is on the other side of the line again: it assigns
//! `magit-buffer-log-args` and calls `magit-refresh`, re-running no mode.
//!
//! What the margin *looks like* is `wagit-render`'s own business and is
//! pinned there (`margin.rs`'s shortstat tests, against magit's
//! `"%5s %5s%4s"`). These drive `App` and read `view()`, which is where
//! the flag and the per-commit numbers become observable.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_domain::types::ShortStat;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::new(KeyCode::Char(c))
}

/// The log buffer, showing, with the `L` popup open over it - which is
/// the only place magit binds this row.
fn log_with_refresh_popup(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    app.open_log().expect("open the log");
    app.open_log_refresh();
    (app, driver)
}

/// Whether the margin is drawing shortstats - `Margin::shortstat`, the
/// resolved value the renderer actually receives.
fn margin_is_shortstat(app: &App) -> bool {
    app.view()
        .margin
        .expect("the log buffer draws a margin")
        .shortstat
}

fn margin_style(app: &App) -> wagit_view::MarginStyle {
    app.view()
        .margin
        .expect("the log buffer draws a margin")
        .style
}

/// The shortstat carried by the commit row whose summary is `summary`.
///
/// The outer `Option` is "the read was asked for one", the inner "git
/// reported one" - both are load-bearing, so this hands back the pair
/// rather than flattening it.
fn shortstat_of(app: &App, summary: &str) -> Option<Option<ShortStat>> {
    app.nodes()
        .iter()
        .find_map(|node| match node {
            Node::Commit {
                summary: s,
                shortstat,
                ..
            } if s == summary => Some(*shortstat),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no commit row for {summary:?}"))
}

/// Every commit row's summary, in order.
fn summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

/// A commit adding two lines and removing one, so its shortstat carries
/// both counts and they differ from each other - a fixture where a
/// transposed pair would be visible.
fn repo_with_a_mixed_commit() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\nb\nc\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "seed the file"]);
    std::fs::write(repo.path().join("f.txt"), "a\nB\nc\nd\n").expect("write");
    run(repo.path(), &["commit", "-qam", "two in one out"]);
    repo
}

/// The row runs at all - it shipped dimmed, and a row that stops being
/// dimmed is exactly the change nothing else here would catch.
#[test]
fn the_shortstat_row_is_no_longer_dimmed() {
    let repo = init_repo();
    let (mut app, mut driver) = log_with_refresh_popup(repo.path());

    let ModalView::Transient { groups, .. } = app.view().modal.expect("the popup is open") else {
        panic!("the log refresh popup is a transient");
    };
    let row = groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .find(|(k, ..)| *k == "x")
        .expect("magit lists `x` in the Margin group");

    assert_eq!(row.1, "Toggle shortstat");
    assert!(row.2, "the shortstat margin runs now");
}

/// Pressing it turns the margin over *and* resolves the numbers, which
/// are two separate things: the flag alone would leave every row with
/// nothing to draw.
#[test]
fn pressing_x_turns_the_margin_over_and_resolves_the_numbers() {
    let repo = repo_with_a_mixed_commit();
    let (mut app, mut driver) = log_with_refresh_popup(repo.path());

    assert!(!margin_is_shortstat(&app), "off to begin with");
    assert_eq!(
        shortstat_of(&app, "two in one out"),
        None,
        "nothing is read until the style asks for it"
    );

    driver.press(&mut app, key('x'));

    assert!(margin_is_shortstat(&app));
    assert_eq!(
        shortstat_of(&app, "two in one out"),
        Some(Some(ShortStat {
            files: 1,
            insertions: Some(2),
            deletions: Some(1),
        })),
        "the commit added two lines and removed one, in one file"
    );
}

/// A second press puts the ordinary margin back *and* drops the numbers
/// again, rather than leaving up to 256 shortstats on rows nothing will
/// draw. A test that presses once cannot tell a toggle from a one-way
/// switch.
#[test]
fn pressing_x_twice_restores_the_ordinary_margin_and_drops_the_numbers() {
    let repo = repo_with_a_mixed_commit();
    let (mut app, mut driver) = log_with_refresh_popup(repo.path());

    driver.press(&mut app, key('x'));
    driver.press(&mut app, key('x'));

    assert!(!margin_is_shortstat(&app));
    assert_eq!(shortstat_of(&app, "two in one out"), None);
}

/// `:transient t` - the popup stays open, like the three margin rows
/// above it. Pressing the row a second time *without* reopening is what
/// distinguishes "stays open" from "closes and happens to reopen".
#[test]
fn the_shortstat_row_leaves_the_popup_open() {
    let repo = repo_with_a_mixed_commit();
    let (mut app, mut driver) = log_with_refresh_popup(repo.path());

    driver.press(&mut app, key('x'));
    assert!(app.view().modal.is_some(), "a margin row is `:transient t`");
    // Reached only because the popup never closed.
    driver.press(&mut app, key('x'));
    assert!(app.view().modal.is_some());
    assert!(!margin_is_shortstat(&app), "and the second press landed");
}

/// `magit-set-buffer-margins` re-formats the margins of the sections
/// already washed; it does **not** re-run the log. So `x` must fill the
/// numbers onto the entries already held rather than re-reading - a
/// re-read would make it an implicit `g`, showing a commit magit's own
/// keypress would not.
///
/// `g` in the same popup is the control: it re-reads by design, so the
/// commit appears there. Without it this test would pass against an
/// implementation that had simply stopped working.
#[test]
fn pressing_x_does_not_pick_up_a_commit_made_since_the_buffer_opened() {
    let repo = repo_with_a_mixed_commit();
    let (mut app, mut driver) = log_with_refresh_popup(repo.path());

    std::fs::write(repo.path().join("later.txt"), "later\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(
        repo.path(),
        &["commit", "-qm", "made after the buffer opened"],
    );

    driver.press(&mut app, key('x'));

    assert!(
        !summaries(&app)
            .iter()
            .any(|s| s == "made after the buffer opened"),
        "`x` re-formats margins, it does not re-run the log: {:?}",
        summaries(&app)
    );
    // ...and the numbers still landed on the rows that were there.
    assert!(shortstat_of(&app, "two in one out").is_some_and(|s| s.is_some()));

    driver.press(&mut app, key('g'));

    assert!(
        summaries(&app)
            .iter()
            .any(|s| s == "made after the buffer opened"),
        "`g` does re-read: {:?}",
        summaries(&app)
    );
}

/// `L g` is `magit-refresh`, which re-runs no major mode - so the
/// shortstat margin survives it, where re-opening the log resets it.
#[test]
fn refreshing_from_the_popup_keeps_the_shortstat_margin() {
    let repo = repo_with_a_mixed_commit();
    let (mut app, mut driver) = log_with_refresh_popup(repo.path());

    driver.press(&mut app, key('x'));
    driver.press(&mut app, key('g'));

    assert!(
        margin_is_shortstat(&app),
        "`magit-log-refresh`'s own `g` re-runs no mode"
    );
    assert!(
        shortstat_of(&app, "two in one out").is_some_and(|s| s.is_some()),
        "and the re-read carried the numbers over with it"
    );
}

/// Re-opening the log resets the shortstat and *keeps* the style, which
/// is one assertion with two halves: the two settings live on opposite
/// sides of `kill-all-local-variables`, so a carry-over treating them
/// alike fails one way or the other.
#[test]
fn reopening_the_log_resets_the_shortstat_but_keeps_the_style() {
    let repo = repo_with_a_mixed_commit();
    let (mut app, mut driver) = log_with_refresh_popup(repo.path());

    // `l` cycles the style off its `age` default; `x` turns the
    // shortstat on.
    driver.press(&mut app, key('l'));
    let cycled = margin_style(&app);
    assert_ne!(
        cycled,
        wagit_view::MarginStyle::Age,
        "the cycle moved, or this proves nothing"
    );
    driver.press(&mut app, key('x'));
    assert!(margin_is_shortstat(&app));

    driver.press(&mut app, Key::new(KeyCode::Esc));
    app.open_log().expect("re-open the log");

    assert!(
        !margin_is_shortstat(&app),
        "a plain `defvar-local` does not survive the mode re-run"
    );
    assert_eq!(
        margin_style(&app),
        cycled,
        "`magit--right-margin-config` is `permanent-local` and does"
    );
}
