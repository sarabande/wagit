//! A log or reflog buffer that came back exactly at its `-n` limit gets
//! one more row: "Type + to show more history" - issue #164, made
//! portable only once #158 bound `+` for real.
//!
//! ```elisp
//! ;; magit-log.el:1403
//! (if (derived-mode-p 'magit-log-mode 'magit-reflog-mode)
//!     (when (eq magit-log-count (magit-log-get-commit-limit))
//!       (magit-insert-section (longer)
//!         (insert-text-button
//!          (substitute-command-keys
//!           (format "Type \\<%s>\\[%s] to show more history"
//!                   'magit-log-mode-map
//!                   'magit-log-double-commit-limit))
//!          ...)))
//!   (insert ?\n))
//! ```
//!
//! **`(longer)` is a real `n`/`p` stop**, unlike `--graph`'s fork/join
//! lines or `++header`'s body text - probed against a live Doom Magit
//! (`magit-section-forward` from the last commit lands on it, `content`
//! and `children` both nil). `Node::LogLimitReached` is a genuinely new
//! variant for this reason: reusing `Node::Output` (never a stop) would
//! have silently dropped the navigation half of the row.
//!
//! **`derived-mode-p 'magit-log-mode` catches log-select too**
//! (`magit-log-select-mode` derives from it), and `magit-log-select-
//! refresh-buffer` reaches the same `magit--insert-log` the log buffer
//! does - so all three buffers #165 gave a real `-n` to share this row.
//!
//! **The count is `magit-log-count`, a wash-time tally of commits
//! actually inserted - not `entries.len()`.** A `--graph` merge's
//! fork/join lines are rows but not commits, so counting raw entries
//! would make an under-the-limit log with a merge look like it had
//! reached its limit.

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
    Key::char(c)
}

/// Six commits beyond `init_repo`'s own initial one - seven total.
fn six_more_commits() -> tempfile::TempDir {
    let repo = init_repo();
    for n in 2..=7 {
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", &format!("c{n}")],
        );
    }
    repo
}

/// Five commits with a real merge - `init_repo`'s own commit, a feature
/// branch, a main-side commit, a `--no-ff` merge of the two, and one more
/// commit after it. `git log --graph --oneline` over this shape prints
/// **seven** lines (measured, not assumed): the five commit lines plus a
/// `|\` fork and a `|/` join, neither of which is a commit. That gap
/// between rows and commits is exactly what `magit-log-count` (a
/// wash-time tally) and a naive `entries.len()` would disagree about at
/// the limit boundary - see issue #171.
fn merge_repo_with_a_fork_and_join() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "feature work"],
    );
    run(repo.path(), &["checkout", "-q", "main"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "main work"],
    );
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "-m", "merge feature", "feature"],
    );
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "after merge"],
    );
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

fn has_hint(app: &App) -> bool {
    app.nodes()
        .iter()
        .any(|n| matches!(n, Node::LogLimitReached))
}

fn commit_rows(app: &App) -> usize {
    app.nodes()
        .iter()
        .filter(|n| matches!(n, Node::Commit { .. }))
        .count()
}

#[test]
fn the_hint_row_appears_exactly_at_the_limit() {
    let repo = six_more_commits();
    let (app, _driver) = limited_to(repo.path(), 4);

    assert_eq!(commit_rows(&app), 4, "at the limit");
    assert!(has_hint(&app), "so the hint row should be there");
}

#[test]
fn the_hint_row_is_absent_when_under_the_limit() {
    let repo = six_more_commits();
    let (app, _driver) = limited_to(repo.path(), 100);

    assert!(commit_rows(&app) < 100, "well under the limit");
    assert!(!has_hint(&app), "nothing more to show, so no hint");
}

/// #164's own issue text read the washer's `(insert ?\n)` else branch as
/// "a buffer under its limit gets a blank line" - a misreading its own
/// "worth checking rather than assuming" section flagged but never
/// settled. Probed against a real Doom Magit (`emacs --batch`, raw
/// buffer bytes): under the limit, a log buffer ends immediately after
/// the last commit's own trailing newline - no extra blank line at all.
///
/// The reason is the *outer* `if` in `magit-log-wash-log`
/// (magit-log.el:1403): it tests `(derived-mode-p 'magit-log-mode
/// 'magit-reflog-mode)`, not "at the limit". Inside a log/reflog buffer
/// (true), the *inner* `when` only ever adds the `(longer)` row, and
/// under the limit that `when` simply does nothing - no row, no blank
/// line, nothing. The bare `(insert ?\n)` is the *other* branch, reached
/// only when the wash is running outside log/reflog mode entirely - the
/// status buffer's own `magit--insert-log` sections (Recent commits,
/// Unpushed*, Unpulled*), which share this washer but are
/// `magit-status-mode`. Those sections already carry wagit's own
/// unconditional trailing `Node::Spacer` (`commit_section_nodes`,
/// predating #164 and this ticket entirely), so that spacing was never
/// missing - it just lives somewhere #164's own reading didn't look.
///
/// So there is nothing to fix here: `build_log_nodes` already reproduces
/// magit's real behaviour by construction (it only ever conditionally
/// pushes `Node::LogLimitReached`, never anything else). This test pins
/// that as a fact rather than an assumption, in both buffers the issue
/// named.
#[test]
fn nothing_trails_the_log_or_reflog_when_under_the_limit() {
    let repo = six_more_commits();

    let (app, _driver) = limited_to(repo.path(), 100);
    assert!(
        matches!(app.nodes().last(), Some(Node::Commit { .. })),
        "log: the oldest commit is the last row, nothing trails it"
    );

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    assert!(
        matches!(app.nodes().last(), Some(Node::Reflog { .. })),
        "reflog: the oldest entry is the last row, nothing trails it"
    );
}

#[test]
fn the_hint_row_is_absent_when_unlimited() {
    let repo = six_more_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);
    assert!(has_hint(&app), "bounded first");

    driver.press(&mut app, key('='));

    assert!(
        !has_hint(&app),
        "`=` unsets the limit - magit-log-get-commit-limit answers nil, \
         and (eq magit-log-count nil) is never true"
    );
}

/// Doubling past the limit removes the hint (the log is no longer *at*
/// its limit, having grown past what remains).
#[test]
fn doubling_the_limit_past_the_total_removes_the_hint() {
    let repo = six_more_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);
    assert!(has_hint(&app));

    driver.press(&mut app, key('+'));

    assert_eq!(commit_rows(&app), 7, "8 exceeds the total of 7");
    assert!(!has_hint(&app));
}

/// `n` (`magit-section-forward`, `move_next` - not the plain arrow keys'
/// `move_line`, which reaches every row regardless of whether it is a
/// stop) from the last commit lands on the hint row - it is a real stop,
/// not body text `n`/`p` step over.
#[test]
fn n_stops_on_the_hint_row() {
    let repo = six_more_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);
    // Clamped section-motion lands on the very last stop - the hint
    // itself, if it is one at all.
    for _ in 0..20 {
        driver.press(&mut app, key('n'));
    }
    assert!(
        matches!(app.focused_node(), Some(Node::LogLimitReached)),
        "clamped at the last stop: {:?}",
        app.focused_node()
    );

    // One step back is the last commit row - proving the hint is a real,
    // distinct stop rather than something `n`/`p` steps over.
    driver.press(&mut app, key('p'));
    assert!(
        matches!(app.focused_node(), Some(Node::Commit { .. })),
        "the stop immediately before the hint is a commit: {:?}",
        app.focused_node()
    );

    driver.press(&mut app, key('n'));

    assert!(
        matches!(app.focused_node(), Some(Node::LogLimitReached)),
        "landed on the hint row: {:?}",
        app.focused_node()
    );
}

/// `TAB` on the hint row does nothing - a leaf with no content, the same
/// shape a commit row or a diffstat file line already has.
#[test]
fn tab_on_the_hint_row_does_nothing() {
    let repo = six_more_commits();
    let (mut app, mut driver) = limited_to(repo.path(), 4);
    let before = app.nodes().len();
    for _ in 0..10 {
        driver.press(&mut app, Key::new(KeyCode::Down));
    }
    assert!(matches!(app.focused_node(), Some(Node::LogLimitReached)));

    driver.press(&mut app, Key::new(KeyCode::Tab));

    assert_eq!(app.nodes().len(), before, "nothing folded or unfolded");
}

/// The reflog buffer reaches the identical row - `derived-mode-p` lists
/// it by name alongside the log, and `magit-reflog-refresh-buffer`
/// splices `magit-buffer-log-args` (#165) into the same read.
#[test]
fn the_reflog_buffer_gets_the_hint_row_too() {
    let repo = six_more_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `l r`, `magit-reflog-current`.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    let total = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::Reflog { .. }))
        .count();
    assert!(total >= 7, "at least seven moves of HEAD: {total}");
    assert!(!has_hint(&app), "opens at -n256, well under the total");

    // Halve six times: 256 -> 128 -> 64 -> 32 -> 16 -> 8 -> 4, well under
    // the total but not yet an exact match - keep halving until it is.
    for _ in 0..6 {
        driver.press(&mut app, key('-'));
    }
    let bounded = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::Reflog { .. }))
        .count();
    assert_eq!(bounded, 4, "256 halved six times is 4");
    assert!(has_hint(&app), "the reflog is now exactly at its limit");
}

/// `r k`'s `LogSelectBuffer` carries a real `LogBuffer` (#121), and
/// `derived-mode-p 'magit-log-mode` catches it too - so the hint row
/// should show there on the identical condition.
#[test]
fn the_log_select_buffer_gets_the_hint_row_too() {
    let repo = six_more_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));
    assert!(app.view().modal.is_none(), "a buffer, not a modal");
    assert!(!has_hint(&app), "opens at -n256, well under the total");

    for _ in 0..6 {
        driver.press(&mut app, key('-'));
    }

    assert_eq!(commit_rows(&app), 4, "256 halved six times is 4");
    assert!(has_hint(&app));
}

/// #164 explicitly asked to confirm the graph-line-vs-commit distinction
/// "particularly with --graph on, where graph-only lines are rows but
/// not commits" - and the landed change implements it correctly in
/// `build_log_nodes` (counting `Node::Commit` rows, not raw entries), but
/// no fixture before this one put a `--graph` log's fork/join lines at
/// the limit boundary, so that specific claim was never actually
/// exercised by a test (issue #171).
///
/// `merge_repo_with_a_fork_and_join` has five commits and, with `--graph`
/// on, seven raw log rows (five commits plus a `|\` fork and a `|/`
/// join). At `-n5` the *commit* count equals the limit - the hint should
/// appear - while the raw *row* count (7) does not. A limit check
/// comparing against `entries.len()` would wrongly stay silent here,
/// which is exactly the divergence this fixture exists to expose.
#[test]
fn the_hint_tracks_commits_not_graph_rows_in_a_merge_log() {
    let repo = merge_repo_with_a_fork_and_join();
    let (app, _driver) = limited_to(repo.path(), 5);

    assert_eq!(commit_rows(&app), 5, "all five commits are shown");
    assert!(
        app.nodes().len() > 5,
        "the fork/join graph lines add rows beyond the five commits"
    );
    assert!(
        has_hint(&app),
        "commit count (5) equals the limit (5), even though the raw \
         row count does not - the hint must track commits, not rows"
    );
}
