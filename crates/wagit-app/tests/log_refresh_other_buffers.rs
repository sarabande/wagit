//! `L` (`magit-log-refresh`) in the status and log-select buffers -
//! issue #166. `magit-mode-map` binds `L` to this command everywhere;
//! four mode maps override it with `magit-margin-settings` (#159), and
//! everywhere else - the log buffer, the status buffer, and the
//! log-select buffer - it is this one.
//!
//! Its own `[Margin]` group carries no `:if` at all in real Magit, so all
//! four rows (`L`/`l`/`d`/`x`) are *listed* everywhere; only `x` is dim in
//! the status buffer, which has no per-buffer shortstat state to carry
//! it. `[Refresh] s` is dim outside the log buffer for the matching
//! reason (it writes a log-mode-only cascade clause), and `[Toggle] b`'s
//! whole group is *absent* outside the log buffer, matching magit's own
//! `:if-mode magit-log-mode` on it.
//!
//! The reduced `[Arguments]` group real Magit draws outside the log
//! buffer (`-n`, order, `-g`, `-c`, `-d`; #168) is live over log-select,
//! which edits its own `LogArgs`, and listed dim over the status buffer,
//! whose commit sections cannot yet take graph/colour/decoration/order/
//! limit parameters.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn modal_of(app: &App) -> ModalView<'_> {
    app.view().modal.expect("a modal is open")
}

fn action_rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let ModalView::Transient { groups, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

fn margin_visible(app: &App) -> bool {
    app.view().margin.is_some()
}

fn margin_style(app: &App) -> Option<wagit_view::MarginStyle> {
    app.view().margin.map(|m| m.style)
}

fn margin_details(app: &App) -> Option<bool> {
    app.view().margin.map(|m| m.details)
}

#[test]
fn the_status_buffers_l_lists_margin_everywhere_and_dims_arguments_and_shortstat() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('L'));

    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, _, on)| (*k, *on))
            .collect::<Vec<_>>(),
        vec![
            ("g", true),
            ("s", false),
            ("w", false),
            ("L", true),
            ("l", true),
            ("d", true),
            ("x", false),
        ],
        "the [Toggle] group (`b`) is absent entirely, matching magit's \
         own :if-mode on the whole group"
    );
}

#[test]
fn pressing_capital_l_toggles_the_status_margins_own_visibility() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    assert!(margin_visible(&app), "on by default (Doom's own config)");

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));

    assert!(!margin_visible(&app), "toggled off");
}

#[test]
fn pressing_lowercase_l_cycles_the_status_margins_style() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let before = margin_style(&app);

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('l'));

    assert_ne!(margin_style(&app), before, "the style advanced");
}

#[test]
fn pressing_d_toggles_the_status_margins_details() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let before = margin_details(&app);

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('d'));

    assert_ne!(margin_details(&app), before, "details toggled");
}

/// The margin change is `:transient t` in magit - the popup stays open,
/// so a second row can be pressed without reopening it.
#[test]
fn the_margin_rows_leave_the_popup_open() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));

    assert!(app.view().modal.is_some(), "still open after toggling");
}

/// `g` here is just `(magit-refresh)` under another name - it must not
/// crash (no log buffer has ever been opened) and must not silently
/// re-point the session into the log buffer, which the old
/// `Buffer::Log`-only implementation would have done via `open_log_with`.
#[test]
fn pressing_g_in_the_status_buffer_refreshes_without_switching_buffers() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('g'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(
        matches!(app.view().header, wagit_view::Header::Status { .. }),
        "still the status buffer, not silently switched to the log"
    );
}

/// The status margin persists across an ordinary buffer visit and back -
/// there is no "re-open" of the status buffer to lose it to in the first
/// place, unlike the other four buffers' own carry-over question.
#[test]
fn the_status_margin_survives_visiting_another_buffer_and_returning() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));
    assert!(!margin_visible(&app), "toggled off");

    // `l l` then `q` back to status.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('q'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Status { .. }),
        "back in status"
    );

    assert!(!margin_visible(&app), "still off");
}

/// `App::reopen` resets buffer-specific state along with everything else
/// it resets - a different repository's status buffer is a different
/// buffer in magit, not this one carried over.
#[test]
fn reopening_the_session_resets_the_status_margin() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));
    assert!(!margin_visible(&app), "toggled off");

    let other: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("reopen"));
    app.reopen(other).expect("reopen");

    assert!(margin_visible(&app), "back to the default for a fresh open");
}

/// `r k` opens the rebase popup's `LogSelectBuffer` (#121) - `L` there
/// edits the same `LogBuffer` the log-select buffer already carries for
/// rendering (`magit-log-select-margin`, probed byte-identical to
/// `magit-log-margin`).
fn open_log_select(app: &mut App, driver: &mut TestDriver) {
    driver.press(app, key('r'));
    driver.press(app, key('k'));
    assert!(app.view().modal.is_none(), "a buffer, not a modal");
}

#[test]
fn the_log_selects_l_lists_the_full_margin_group_live() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_log_select(&mut app, &mut driver);

    driver.press(&mut app, key('L'));

    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, _, on)| (*k, *on))
            .collect::<Vec<_>>(),
        vec![
            ("g", true),
            ("s", false),
            ("w", false),
            ("L", true),
            ("l", true),
            ("d", true),
            ("x", true),
        ],
        "the log-select buffer carries a real LogBuffer, so `x` lives too"
    );
}

#[test]
fn pressing_capital_l_toggles_the_log_selects_own_margin() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_log_select(&mut app, &mut driver);
    assert!(margin_visible(&app), "on by default");

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));

    assert!(!margin_visible(&app), "toggled off");
}

/// `x` fills shortstat numbers onto the entries already held and rebuilds
/// - the same mechanism the log buffer's own `x` uses, reused rather than
///   reimplemented.
#[test]
fn pressing_x_toggles_the_log_selects_shortstat_margin() {
    let repo = init_repo();
    for n in 1..=3 {
        std::fs::write(repo.path().join(format!("f{n}.txt")), "x").unwrap();
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-qm", &format!("c{n}")]);
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_log_select(&mut app, &mut driver);

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('x'));

    let shortstat_shown = app.view().margin.expect("a margin is drawn").shortstat;
    assert!(shortstat_shown, "the shortstat style is on");
}

/// `g` re-reads the log-select buffer's own candidates without touching
/// the pending pick (`tag`/`usage`/`options`/`return_to`), which
/// `refresh_buffer(Buffer::LogSelect)` already leaves alone (#165's own
/// finding, reused here).
#[test]
fn pressing_g_in_the_log_select_buffer_keeps_the_pick_alive() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_log_select(&mut app, &mut driver);

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('g'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { .. }),
        "still the selection buffer"
    );

    // The pick still works after the refresh.
    driver.press(&mut app, key('.'));
    assert!(
        !matches!(
            app.view().header,
            wagit_view::Header::Log { subject } if subject.starts_with("Type")
        ),
        "the pick ran and the selection is gone"
    );
}

fn switches(app: &App) -> Vec<(&'static str, &'static str, bool)> {
    let ModalView::Transient { switches, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    switches
        .iter()
        .map(|s| (s.group, s.chord, s.supported))
        .collect()
}

fn switch_on(app: &App, chord: &str) -> bool {
    let ModalView::Transient { switches, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    switches
        .iter()
        .find(|s| s.chord == chord)
        .expect("switch")
        .on
}

const REDUCED: [&str; 5] = ["-n", "-o", "-g", "-c", "-d"];

#[test]
fn the_status_buffers_l_lists_the_reduced_arguments_group_dim() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('L'));

    assert_eq!(
        switches(&app),
        REDUCED.map(|c| ("Arguments", c, false)).to_vec(),
        "listed under its own heading, none of it runnable"
    );
    let before = switch_on(&app, "-g");
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('g'));
    assert_eq!(switch_on(&app, "-g"), before, "a dim switch is inert");
}

#[test]
fn the_log_selects_l_lists_the_reduced_arguments_group_live() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_log_select(&mut app, &mut driver);

    driver.press(&mut app, key('L'));

    assert_eq!(
        switches(&app),
        REDUCED.map(|c| ("Arguments", c, true)).to_vec(),
        "only these five - the full log-buffer groups stay absent"
    );
}

/// `L g` applies the popup's arguments to the selection's own
/// `magit-buffer-log-args`, so a reopened `L` reads them back. The `q`
/// control proves it is the refresh that writes them, not the toggle.
#[test]
fn the_log_selects_arguments_are_applied_by_g_and_not_by_cancelling() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_log_select(&mut app, &mut driver);
    driver.press(&mut app, key('L'));
    let initial = switch_on(&app, "-d");

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('d'));
    assert_ne!(switch_on(&app, "-d"), initial, "toggled in the popup");
    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert!(app.view().modal.is_none(), "Esc closes the popup");
    driver.press(&mut app, key('L'));
    assert_eq!(switch_on(&app, "-d"), initial, "cancelled: nothing applied");

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('g'));
    assert!(app.view().modal.is_none(), "g closes the popup");
    driver.press(&mut app, key('L'));
    assert_ne!(switch_on(&app, "-d"), initial, "applied by the refresh");
}
