//! `L` outside the log buffer is `magit-margin-settings`, not
//! `magit-log-refresh` (#159).
//!
//! ```elisp
//! (transient-define-prefix magit-margin-settings ()
//!   "Change what information is displayed in the right margin."
//!   ["Margin"
//!    (magit-toggle-margin)             ; L  Toggle visibility
//!    (magit-cycle-margin-style)        ; l  Cycle style
//!    (magit-toggle-margin-details)     ; d  Toggle details
//!    (magit-refs-set-show-commit-count)]) ; v  :if-derived magit-refs-mode
//! ```
//!
//! **Which buffers, probed rather than read off a layout dump.** `L` is
//! `magit-log-refresh` in `magit-mode-map`, and three maps override it -
//! `magit-refs-mode-map`, `magit-cherry-mode-map`,
//! `magit-reflog-mode-map`. A fourth reaches it by **inheritance**:
//! `magit-stashes-mode` derives from the reflog, so its own map binds
//! nothing and `L` there is still `magit-margin-settings`. That is the
//! category #165 was filed for, and a parent-unset keymap dump cannot see
//! it - the first probe for this ticket reported the stashes buffer as
//! having no `L` at all, because `define-derived-mode` sets a child map's
//! parent when the *mode function runs* and nothing had entered the mode.
//!
//! Every one of the four has a margin (`magit--right-margin-option`
//! answers for all of them), so `magit-toggle-margin`'s own `user-error`
//! "Magit margin isn't supported in this buffer" is unreachable here - `L`
//! never opens this popup in a buffer without one.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::{Margin, ModalView};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::new(KeyCode::Char(c))
}

/// The margin the renderer is actually handed - `None` when the buffer
/// draws none at all, which for the refs buffer is the starting state.
fn margin(app: &App) -> Option<Margin> {
    app.view().margin
}

fn transient_title(app: &App) -> Option<&'static str> {
    match app.view().modal? {
        ModalView::Transient { title, .. } => Some(title),
        _ => None,
    }
}

/// The refs buffer, showing. `y y` is `magit-show-refs-head`.
fn refs_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    (app, driver)
}

fn repo_with_history() -> tempfile::TempDir {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "second"],
    );
    repo
}

/// **What this pins is the state, not the drawing.** Turning the refs
/// margin on makes `View::margin` `Some`, and that is this layer's whole
/// contract - but `Row::Ref` carries no author or date and `wagit-render`
/// never calls `append_margin` for one, so nothing appears on a branch or
/// tag row yet. magit does draw there (`magit-make-margin-overlay` at
/// magit-refs.el:624/640/654); #167 carries it. #159 is what made the
/// state reachable at all, which is why the gap surfaced now.
///
/// `magit-refs-margin`'s `INIT` ships nil - and under the reference
/// configuration it is the only buffer that starts without a margin, so
/// `L` is the only way to get one. That makes it the sharpest subject for
/// this row: the toggle shows up as the margin appearing at all, rather
/// than as a column changing width.
#[test]
fn l_in_the_refs_buffer_opens_the_margin_popup_and_toggles_the_margin_on() {
    let repo = repo_with_history();
    let (mut app, mut driver) = refs_buffer(repo.path());
    assert_eq!(margin(&app), None, "the refs buffer opens with no margin");

    driver.press(&mut app, key('L'));
    assert_eq!(
        transient_title(&app),
        Some("Margin"),
        "`L` opened the popup"
    );

    driver.press(&mut app, key('L'));
    let shown = margin(&app).expect("its `L` row turned the margin on");
    // `(nil age ... nil 18)`: once shown, ages, and **no** author - the
    // AUTHOR field is independent of INIT, so turning the margin on must
    // not turn the column on with it.
    assert!(!shown.details, "and without the author column");
    assert_eq!(shown.style, wagit_view::MarginStyle::Age);
}

/// A transient's rows as `(key, help)`, flattened across its columns.
fn rows(app: &App) -> Vec<(&'static str, String)> {
    let Some(ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(key, help, _)| (key, help.to_string()))
        .collect()
}

/// The membership checked against **magit's prefix**, not against wagit's
/// existing `[Margin]` group - the two overlap in three rows and differ at
/// both ends. `magit-log-refresh` carries `x` "Toggle shortstat", which
/// this has not; this carries `v`, which that has not.
#[test]
fn the_popup_lists_magits_four_rows_and_not_the_log_popups_shortstat() {
    let repo = repo_with_history();
    let (mut app, mut driver) = refs_buffer(repo.path());
    driver.press(&mut app, key('L'));

    assert_eq!(
        rows(&app),
        vec![
            ("L", "Toggle visibility".to_string()),
            ("l", "Cycle style".to_string()),
            ("d", "Toggle details".to_string()),
            ("v", "Change verbosity".to_string()),
        ]
    );
}

/// `v` is `:if-derived 'magit-refs-mode` (magit-refs.el:420), so it is
/// **absent** rather than dimmed outside the refs buffer - the same call
/// the `y` popup's own `r` row already makes.
#[test]
fn the_verbosity_row_is_listed_only_in_the_refs_buffer() {
    let repo = repo_with_history();

    let (mut app, mut driver) = refs_buffer(repo.path());
    driver.press(&mut app, key('L'));
    assert!(
        rows(&app).iter().any(|(key, _)| *key == "v"),
        "listed in the refs buffer"
    );

    let topic = repo_with_topic();
    let (mut app, mut driver) = cherry_buffer(topic.path());
    driver.press(&mut app, key('L'));
    assert_eq!(
        rows(&app),
        vec![
            ("L", "Toggle visibility".to_string()),
            ("l", "Cycle style".to_string()),
            ("d", "Toggle details".to_string()),
        ],
        "and absent everywhere else"
    );
}

/// The cherry buffer, showing. `Y` reads **two** branches - head then
/// upstream - and the second picker excludes the first, so this needs a
/// repository with two branches rather than `repo_with_history`'s one.
fn cherry_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('Y'));
    for c in "topic".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    for c in "main".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    (app, driver)
}

/// `main` plus a `topic` ahead of it, so `Y` has two branches to read.
fn repo_with_topic() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "on topic"],
    );
    run(repo.path(), &["checkout", "-q", "main"]);
    repo
}

/// The reflog buffer, showing. `l r` is `magit-reflog-current`.
fn reflog_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    (app, driver)
}

/// The stashes buffer, showing. `z l` is `magit-stash-list`.
fn stashes_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('l'));
    (app, driver)
}

/// A repository with one stash, so `z l` has a row to draw.
fn repo_with_a_stash() -> tempfile::TempDir {
    let repo = repo_with_history();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "wip"]);
    repo
}

/// **The stashes buffer reaches this popup by inheritance alone.**
/// `magit-stashes-mode-map` binds no `L` of its own; the mode derives from
/// `magit-reflog-mode`, whose map binds it. That is the category #165 was
/// filed for, and the reason it is pinned here rather than assumed: a
/// keymap dump taken with parents unset - which is how map #157 was
/// charted - reports this buffer as having no `L` at all.
#[test]
fn l_reaches_the_popup_in_the_stashes_buffer_by_inheritance() {
    let repo = repo_with_a_stash();
    let (mut app, mut driver) = stashes_buffer(repo.path());

    driver.press(&mut app, key('L'));

    assert_eq!(transient_title(&app), Some("Margin"));

    // And the row reaches this buffer's **own** margin. Asserting the
    // popup opened is not enough: a review mutated `margin_for`'s
    // `Buffer::Stashes` arm back to a constant and it survived the whole
    // workspace, because nothing here had ever *changed* this buffer's
    // margin - only read it.
    assert!(margin(&app).is_some(), "the stashes buffer draws one");
    driver.press(&mut app, key('L'));
    assert_eq!(margin(&app), None, "and `L` turned this buffer's off");
}

/// The same for the cherry buffer, and for the same reason: its arm in
/// `margin_for` was a surviving mutant while the only cherry test read the
/// popup's *rows* rather than its effect.
#[test]
fn l_toggles_the_cherry_buffers_own_margin() {
    let repo = repo_with_topic();
    let (mut app, mut driver) = cherry_buffer(repo.path());
    let shown = margin(&app).expect("`magit-cherry-margin` ships shown");
    // **The author column too** - `(t age ... t 18)`, the one non-log
    // buffer that shows it. Asserting only visibility left this default
    // unpinned, and a mutation of it survived for exactly that reason.
    assert!(shown.details, "and with the author");
    assert_eq!(shown.style, wagit_view::MarginStyle::Age);

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));

    assert_eq!(margin(&app), None);
}

/// Each row edits **the buffer it was opened from**, which is magit's
/// `magit--right-margin-config` being buffer-local.
///
/// The reflog and the stashes buffer make the sharpest pair: their margin
/// defaults are byte-identical (`magit-stashes-margin` *is*
/// `magit-reflog-margin`), so one shared piece of state would be invisible
/// in every assertion about defaults and show up only here.
#[test]
fn a_row_edits_only_the_margin_of_the_buffer_it_was_opened_from() {
    let repo = repo_with_a_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Turn the reflog's margin off.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    assert!(margin(&app).is_some(), "the reflog opens with a margin");
    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));
    assert_eq!(margin(&app), None, "and `L` turned it off");

    // The stashes buffer, whose default is the same value, still has one.
    driver.press(&mut app, Key::new(KeyCode::Esc));
    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('l'));
    assert!(
        margin(&app).is_some(),
        "the stashes buffer keeps its own margin"
    );
}

/// `l` cycles `age` -> `age-abbreviated` -> the date format -> back.
#[test]
fn the_cycle_row_walks_the_three_styles_and_wraps() {
    let repo = repo_with_history();
    let (mut app, mut driver) = reflog_buffer(repo.path());
    driver.press(&mut app, key('L'));

    let seen: Vec<wagit_view::MarginStyle> = (0..4)
        .map(|_| {
            driver.press(&mut app, key('l'));
            margin(&app).expect("the reflog draws a margin").style
        })
        .collect();

    use wagit_view::MarginStyle::*;
    assert_eq!(seen, vec![Abbreviated, Date, Age, Abbreviated]);
}

/// `d` flips `AUTHOR`, which decides whether the author column *exists* -
/// the reflog ships it off, so this turns it on.
#[test]
fn the_details_row_flips_the_author_column() {
    let repo = repo_with_history();
    let (mut app, mut driver) = reflog_buffer(repo.path());
    assert!(
        !margin(&app).expect("a margin").details,
        "`magit-reflog-margin`'s AUTHOR ships nil"
    );

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('d'));

    assert!(margin(&app).expect("a margin").details, "`d` turned it on");
}

/// Every row is `:transient t`, so the popup stays open.
///
/// Pressing the **same** row twice without closing in between is what
/// distinguishes "stays open" from "closes, and the next press reopens it
/// identically" - a press-then-reopen sequence passes either way.
#[test]
fn a_row_leaves_the_popup_open() {
    let repo = repo_with_history();
    let (mut app, mut driver) = reflog_buffer(repo.path());
    driver.press(&mut app, key('L'));

    driver.press(&mut app, key('d'));
    assert_eq!(transient_title(&app), Some("Margin"), "still showing");

    driver.press(&mut app, key('d'));
    assert!(
        !margin(&app).expect("a margin").details,
        "the second press landed on the same popup and flipped it back"
    );
}

/// `L` in the log buffer is still `magit-log-refresh` - the override is
/// per buffer, and `magit-log-mode-map` does not carry one.
#[test]
fn l_in_the_log_buffer_still_opens_the_log_refresh_popup() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));

    driver.press(&mut app, key('L'));

    assert_eq!(transient_title(&app), Some("Log refresh"));
}

/// `v` is the same command the `y` popup's `r` row runs, so it opens the
/// same `magit-read-char-case` - three answers, no default.
///
/// **It is `:transient nil`** (magit-refs.el:419) where the other three
/// rows are `:transient t`, so answering it leaves no popup behind rather
/// than returning to the margin one. That asymmetry is invisible in the
/// layout and is the reason this row is not simply the other three's
/// shape with a different tag.
#[test]
fn the_verbosity_row_asks_magits_question_and_does_not_come_back() {
    let repo = repo_with_history();
    let (mut app, mut driver) = refs_buffer(repo.path());
    driver.press(&mut app, key('L'));

    driver.press(&mut app, key('v'));

    let Some(ModalView::Confirm { prompt }) = app.view().modal else {
        panic!("`v` did not ask: {:?}", app.view().modal.is_some());
    };
    assert_eq!(
        prompt,
        "Show commit counts for [a]ll refs, [b]ranches only, [n]othing"
    );

    driver.press(&mut app, key('n'));
    assert!(
        app.view().modal.is_none(),
        "`:transient nil` - the margin popup does not return"
    );
}

/// **The margin survives re-opening the buffer**, because
/// `magit--right-margin-config` carries `(put ... 'permanent-local t)`
/// (magit-margin.el:57).
///
/// `magit-refs-setup-buffer` goes through `magit-setup-buffer-internal`,
/// which **reuses** the buffer and re-runs its major mode, and
/// `define-derived-mode` begins with `kill-all-local-variables` - so every
/// buffer-local *without* that `put` is wiped and this one is not. The log
/// buffer has honoured that since the shortstat margin landed
/// (`open_log_with` carries `log.margin` across); the four buffers this
/// ticket added it to did not, each constructing a fresh default.
///
/// The refs buffer is where it bites hardest: its margin starts hidden, so
/// `L` `L` is the *only* way to get one, and re-opening threw it away
/// again. `open_refs_buffer` already carries `counts` over for precisely
/// this reason, three lines from where the margin was being reset.
#[test]
fn the_margin_survives_re_opening_the_buffer() {
    let repo = repo_with_history();
    let (mut app, mut driver) = refs_buffer(repo.path());

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));
    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert!(margin(&app).is_some(), "turned on");

    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    assert!(
        margin(&app).is_some(),
        "and still on after `magit-refs-setup-buffer` reused the buffer"
    );
}

/// The same for the reflog, in the other direction - turned *off* and
/// staying off. A carry-over written as "start visible if it was visible"
/// rather than "keep the value" would pass the refs test and fail this.
#[test]
fn the_margin_survives_re_opening_in_the_off_direction_too() {
    let repo = repo_with_history();
    let (mut app, mut driver) = reflog_buffer(repo.path());

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));
    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert_eq!(margin(&app), None, "turned off");

    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));

    assert_eq!(margin(&app), None, "and still off after a re-read");
}
