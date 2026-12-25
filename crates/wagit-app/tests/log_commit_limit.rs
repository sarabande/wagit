//! `-`, `+` and `=` in the log buffer - magit's three
//! `magit-log-set-commit-limit` callers, bound in `magit-log-mode-map`
//! itself (magit-log.el:1107-1109) and so live in that buffer alone.
//!
//! ```elisp
//! (defun magit-log-set-commit-limit (fn)
//!   (let* ((val magit-buffer-log-args)
//!          (arg (seq-find (##string-match "^-n\\([0-9]+\\)?$" %) val))
//!          (num (and arg (string-to-number (match-str 1 arg))))
//!          (num (if num (funcall fn num 2) 256)))
//!     (setq val (remove arg val))
//!     (setq magit-buffer-log-args
//!           (if (and num (> num 0))
//!               (cons (format "-n%d" num) val)
//!             val)))
//!   (magit-refresh))
//! ```
//!
//! The arithmetic itself is `wagit_domain::log::commit_limit_after`, unit
//! tested against a table **probed** from the real function rather than
//! read off the source - three of its six rows contradict the obvious
//! reading. What these drive is the other half: that a keypress reaches
//! it, that the buffer visibly re-reads, and that it re-reads the way
//! `magit-refresh` does rather than the way `magit-log` does.
//!
//! **`(magit-refresh)`, not a buffer setup.** The function assigns
//! `magit-buffer-log-args` and refreshes, re-running no major mode - `L
//! g`'s shape, so the shortstat margin survives a keypress here where it
//! would not survive `l`.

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

fn key(c: char) -> Key {
    Key::new(KeyCode::Char(c))
}

/// Six commits - `init_repo`'s own plus five - so a limit of four can be
/// halved twice and doubled once and land somewhere different each time.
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

fn log_with(repo: &std::path::Path, args: LogArgs) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let driver = new_driver(repo);
    app.open_log_with(args, false).expect("open the log");
    (app, driver)
}

fn limited_to(repo: &std::path::Path, limit: usize) -> (App, TestDriver) {
    log_with(
        repo,
        LogArgs {
            limit: Some(limit),
            ..LogArgs::default()
        },
    )
}

/// Which buffer is showing, asked through `view()` as every test here
/// must - `App::buffer` is crate-internal.
fn showing_log(app: &App) -> bool {
    matches!(app.view().header, wagit_view::Header::Log { .. })
}

/// How many commit rows the buffer is drawing - the observable the
/// limit controls, read through `view()` rather than off `LogArgs`, so a
/// change that edits the arguments without re-reading fails.
fn commit_rows(app: &App) -> usize {
    app.nodes()
        .iter()
        .filter(|node| matches!(node, Node::Commit { .. }))
        .count()
}

/// `-`, `magit-log-half-commit-limit`.
#[test]
fn pressing_minus_halves_the_limit_and_the_buffer_re_reads() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);
    assert_eq!(commit_rows(&app), 4, "the buffer opened at its limit");

    driver.press(&mut app, key('-'));

    assert_eq!(commit_rows(&app), 2, "halved, and re-read against it");
}

/// `+`, `magit-log-double-commit-limit`.
#[test]
fn pressing_plus_doubles_the_limit_and_the_buffer_re_reads() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 2);
    assert_eq!(commit_rows(&app), 2, "the buffer opened at its limit");

    driver.press(&mut app, key('+'));

    assert_eq!(commit_rows(&app), 4, "doubled, and re-read against it");
}

/// What `L` shows for `-n`, which is where a limited log and an unlimited
/// one become tellable apart from outside: `options_from` leaves the value
/// option unset for [`None`], so the popup draws no value at all.
///
/// Opening `L` to read it and closing it again is also the round trip
/// `L g` performs, so a state this cannot express is one the next refresh
/// would quietly lose.
fn limit_shown_by_the_refresh_popup(app: &mut App, driver: &mut TestDriver) -> Option<String> {
    app.open_log_refresh();
    let value = limit_shown_by_the_open_popup(app);
    driver.press(app, Key::new(KeyCode::Esc));
    value
}

/// The same read against a popup that is *already* open.
fn limit_shown_by_the_open_popup(app: &App) -> Option<String> {
    let Some(wagit_view::ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("no transient is open");
    };
    switches
        .iter()
        .find(|switch| switch.chord == "-n")
        .expect("the `L` popup has an `-n` row")
        .value
        .clone()
}

/// `=`, `magit-log-toggle-commit-limit` - a *toggle*, so it needs a press
/// each way. The second press is the one that matters: `-` also reaches an
/// unlimited log (from `-n1`), and only `=` comes back from one.
///
/// It comes back at magit's own hardcoded 256 rather than at the 4 the
/// buffer was opened with - the function keeps no memory of the limit it
/// removed, which is the `FALLBACK_LIMIT` half of the arithmetic.
#[test]
fn pressing_equals_removes_the_limit_and_puts_it_back_at_256() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);

    driver.press(&mut app, key('='));
    assert_eq!(commit_rows(&app), 6, "unlimited shows every commit");
    assert_eq!(
        limit_shown_by_the_refresh_popup(&mut app, &mut driver),
        None,
        "and `L` draws `-n` with no value"
    );

    driver.press(&mut app, key('='));
    assert_eq!(
        limit_shown_by_the_refresh_popup(&mut app, &mut driver),
        Some("256".to_string()),
        "back on at 256, not at the 4 it was opened with"
    );
}

/// All three are bound in `magit-log-mode-map`, so they do nothing in the
/// status buffer.
///
/// **Pressed over a *parked* log buffer**, which is the case that tells an
/// implementation apart from a broken one. With no log ever opened, losing
/// the `Buffer::Log` gate panics on `App::log`'s own expect and any
/// assertion at all catches it; with one parked, the ungated version
/// happily rewrites its arguments and re-points the session *into* it -
/// so the status buffer would vanish under a keypress magit gives no
/// meaning to.
#[test]
fn the_three_keys_do_nothing_outside_the_log_buffer() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);

    // Park it: `q` is `magit-log-bury-buffer`, back to status.
    driver.press(&mut app, key('q'));
    assert!(!showing_log(&app), "back in the status buffer");

    for pressed in ['-', '+', '='] {
        driver.press(&mut app, key(pressed));
        assert!(
            !showing_log(&app),
            "`{pressed}` in the status buffer left it showing"
        );
    }
}

/// `-` inside an open popup is still a switch chord, not a halving.
///
/// Checked rather than assumed: `-` and `=` are the prefixes for two of
/// the three chord families a transient reads, and #155 found a chord
/// prefix silently swallowing a row. It happens to be safe in this
/// direction - `Transient::handle_key` runs before the keymap is
/// consulted at all, so an open popup takes the key first - but "the
/// layer above wins" is a fact about the dispatch order rather than about
/// these keys, and nothing else pins it.
///
/// What `-n` *does* here is unset itself, not open an editor: a value
/// option that already holds a value is cleared on the next press without
/// reading at all, which is `transient-infix-read`'s own behaviour
/// (transient.el:3983). That it changes the popup's own state and leaves
/// the buffer alone is the whole assertion - a `-` that had leaked
/// through to the keymap would have re-read the log at half the limit.
#[test]
fn a_dash_inside_an_open_popup_is_a_switch_chord_not_a_halving() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);

    driver.press(&mut app, key('L'));
    assert_eq!(
        limit_shown_by_the_open_popup(&app),
        Some("4".to_string()),
        "the popup opened holding the buffer's own limit"
    );

    driver.press(&mut app, key('-'));
    assert_eq!(
        commit_rows(&app),
        4,
        "the half-typed chord did not reach the keymap"
    );

    driver.press(&mut app, key('n'));
    assert_eq!(
        limit_shown_by_the_open_popup(&app),
        None,
        "`-n` unset itself, so the whole chord was the popup's"
    );
    assert_eq!(commit_rows(&app), 4, "and the buffer was never re-read");
}

/// An unlimited log survives `L g`, which is the round trip that would
/// quietly undo `=`.
///
/// `L`'s `g` rebuilds `LogArgs` from the popup's own options, so the limit
/// makes two crossings a row count cannot see: `options_from` must leave
/// `-n` unset, and `args_from` must read an unset `-n` back as unlimited
/// rather than as the mode's 256. It defaulted to 256 on that second
/// crossing for as long as the field was a plain `usize` - which is
/// exactly how an unrepresentable state hides, by looking like a sensible
/// default at every boundary.
#[test]
fn an_unlimited_log_survives_the_refresh_popups_own_g() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);

    driver.press(&mut app, key('='));
    assert_eq!(commit_rows(&app), 6, "unlimited");

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('g'));

    assert!(showing_log(&app), "`L g` left the log showing");
    assert_eq!(
        limit_shown_by_the_refresh_popup(&mut app, &mut driver),
        None,
        "still unlimited after the refresh, not silently back at 256"
    );
}

/// An unlimited log survives `l` as well, by the other cascade.
///
/// `L` is seeded from the buffer unconditionally; `l` is seeded from
/// `magit-log--get-value`'s clause 1 - the showing buffer's own arguments
/// - and falls through to the mode defaults when there is no such buffer.
///   So the same unset `-n` has to cross a *second* pair of boundaries, and
///   the popup builder applies `DEFAULT_VALUES` (`-n256`) before
///   `with_options`, which is exactly the order that would put the limit
///   back if the two were swapped.
#[test]
fn an_unlimited_log_survives_the_log_popups_own_cascade() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);

    driver.press(&mut app, key('='));

    driver.press(&mut app, key('l'));
    assert_eq!(
        limit_shown_by_the_open_popup(&app),
        None,
        "`l` inherited the showing buffer's unset `-n`, not the mode's 256"
    );

    // `l l` is `magit-log-current`; `l` alone only opens the popup.
    driver.press(&mut app, key('l'));
    assert!(showing_log(&app), "`l l` re-read the log");
    assert_eq!(commit_rows(&app), 6, "and it is still unlimited");
}

/// Whether the margin is drawing shortstats - the one piece of margin
/// state on the far side of magit's `permanent-local` line, and so the
/// only thing that tells a `magit-refresh` from a `magit-log-setup-buffer`
/// from outside.
fn margin_is_shortstat(app: &App) -> bool {
    app.view()
        .margin
        .expect("the log buffer draws a margin")
        .shortstat
}

/// **The re-read is `(magit-refresh)`, which is `L g`'s call and not
/// `l`'s.** `magit-log-set-commit-limit` assigns `magit-buffer-log-args`
/// and refreshes; it never re-runs the major mode, so
/// `magit-log-margin-show-shortstat` - the one margin field that is *not*
/// `permanent-local` (magit-log.el:1670) - survives the keypress.
///
/// Row counts cannot see this: both `open_log_with` arms re-read and both
/// honour the new limit. Passing `false` there is a silent divergence that
/// only the margin reveals.
#[test]
fn the_re_read_keeps_the_shortstat_margin_as_magit_refresh_does() {
    let repo = six_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);

    // `L x`, `magit-toggle-log-margin-style`; the row is `:transient t`,
    // so the popup stays open and Esc is what closes it.
    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('x'));
    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert!(margin_is_shortstat(&app), "the shortstat margin is on");

    driver.press(&mut app, key('-'));

    assert_eq!(commit_rows(&app), 2, "the limit was halved");
    assert!(
        margin_is_shortstat(&app),
        "and the shortstat margin survived it"
    );
}
