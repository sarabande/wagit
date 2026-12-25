//! `magit-diff--get-value`'s **per-mode** arms - the arguments a diff
//! buffer opened by `RET` reads with, as against the ones the `d` prefix
//! opens holding (issue #105, `prefix_arguments.rs`).
//!
//! `magit-diff-arguments` takes a mode, and magit calls it with three:
//!
//! ```elisp
//! (defun magit-diff-arguments (&optional mode)
//!   (if (memq transient-current-command '(magit-diff magit-diff-refresh))
//!       (transient-args transient-current-command)
//!     (magit-diff--get-value (or mode 'magit-diff-mode) 'direct)))
//! ```
//!
//! - `magit-show-commit--arguments` passes `'magit-revision-mode`
//!   (magit-diff.el:1534) - `RET` on a commit.
//! - `magit-stash-show` passes `'magit-stash-mode` (magit-stash.el:606) -
//!   `RET` on a stash.
//! - `magit-diff-unstaged`/`-staged`/`-working-tree`/`-range`/`-dwim`
//!   pass none, so `'magit-diff-mode`.
//!
//! Each mode reads and writes **its own** `magit-diff-current-arguments`
//! property, so the three are independent argument sets. The gate here is
//! `'direct` - `magit-direct-use-buffer-arguments`, a *different*
//! variable from the `'prefix` one, though it also defaults to
//! `'selected`.
//!
//! **The clause-5 defaults differ per mode, and that is where the
//! behaviour is easiest to get wrong:**
//!
//! | mode | `magit-diff-default-arguments` |
//! |---|---|
//! | `magit-diff-mode` (magit-diff.el:2346) | `("--stat" "--no-ext-diff")` |
//! | `magit-revision-mode` (magit-diff.el:2984) | `("--stat" "--no-ext-diff")` |
//! | `magit-stash-mode` (magit-stash.el:618) | `("--no-ext-diff")` |
//! | `magit-merge-preview-mode` (magit-diff.el:3341) | `("--no-ext-diff")` |
//!
//! So a stash buffer has **no diffstat**, and twice over: its mode
//! default omits `--stat`, and `magit-stash-show` additionally does
//! `(delete "--stat" args)` on whatever the cascade returned.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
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

/// Whether the open transient has `chord` toggled on.
fn switch_on(app: &App, chord: &str) -> bool {
    let Some(ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("no transient is open");
    };
    switches
        .iter()
        .find(|s| s.chord == chord)
        .unwrap_or_else(|| panic!("no {chord} switch"))
        .on
}

fn switch_value(app: &App, chord: &str) -> Option<String> {
    let Some(ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("no transient is open");
    };
    switches
        .iter()
        .find(|s| s.chord == chord)
        .unwrap_or_else(|| panic!("no {chord} switch"))
        .value
        .clone()
}

/// The arguments the showing diff buffer was read with, read back through
/// `D` - which `transient-init-value` fills from `magit-buffer-diff-args`
/// unconditionally, so it is the buffer's own set rather than a cascade.
fn diff_buffer_has_stat(driver: &mut TestDriver, app: &mut App) -> bool {
    app.open_diff_refresh();
    let on = switch_on(app, "-s");
    driver.press(app, Key::new(KeyCode::Esc));
    on
}

/// Moves point onto the first row `matches` accepts.
fn select<F: Fn(&Node) -> bool>(driver: &mut TestDriver, app: &mut App, matches: F) {
    for _ in 0..200 {
        if app
            .view()
            .selected
            .and_then(|i| app.nodes().get(i))
            .is_some_and(&matches)
        {
            return;
        }
        driver.press(app, key('n'));
    }
    panic!("no matching row");
}

/// Opens the status buffer's Stashes section if it is not already open.
///
/// The fold survives `q` back from a stash buffer, so a second `TAB`
/// would shut it again - which is what made the first cut of
/// `a_stash_visit_strips_a_stat_written_into_its_own_default` fail
/// looking for rows it had just hidden.
fn expand_stashes(driver: &mut TestDriver, app: &mut App, _repo: &std::path::Path) {
    if app.nodes().iter().any(|n| matches!(n, Node::Stash { .. })) {
        return;
    }
    select(driver, app, |n| {
        matches!(n, Node::SectionHeader { kind, .. }
                 if *kind == wagit_view::node::SectionKind::Stashes)
    });
    driver.press(app, Key::new(KeyCode::Tab));
}

fn repo() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "second"]);
    repo
}

/// A repository with one stash to press `RET` on.
fn repo_with_a_stash() -> tempfile::TempDir {
    let repo = repo();
    std::fs::write(repo.path().join("f.txt"), "a\nstashed\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "work"]);
    repo
}

/// `magit-stash-mode`'s clause 5 is `("--no-ext-diff")` - no `--stat` -
/// and `magit-stash-show` deletes `--stat` from whatever the cascade
/// returned besides. So a stash buffer opens with the diffstat off, where
/// wagit opened every diff buffer with `DiffArgs::default()`.
#[test]
fn a_stash_opens_without_a_diffstat() {
    let repo = repo_with_a_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // The Stashes section is collapsed in a fresh status buffer, so its
    // rows do not exist until it is opened.
    expand_stashes(&mut driver, &mut app, repo.path());
    select(&mut driver, &mut app, |n| matches!(n, Node::Stash { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !diff_buffer_has_stat(&mut driver, &mut app),
        "`magit-stash-mode`'s default omits `--stat`, and \
         `magit-stash-show` deletes it again"
    );
}

/// `magit-revision-mode`'s clause 5 *does* carry `--stat`, so a commit
/// opens with one - the control that keeps the test above from passing
/// against "no diff buffer ever has a diffstat".
#[test]
fn a_commit_opens_with_a_diffstat() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        diff_buffer_has_stat(&mut driver, &mut app),
        "`magit-revision-mode`'s default is `(\"--stat\" \"--no-ext-diff\")`"
    );
}

/// Clause 3, keyed by mode: `D s` in a revision buffer writes
/// `magit-revision-mode`'s property, and a later `RET` on a **different**
/// commit reads it back.
///
/// The second commit is what makes this clause 3 rather than clause 1 -
/// reopening the same commit would find the buffer's own arguments
/// waiting whether the property had been written or not.
#[test]
fn set_defaults_in_a_revision_buffer_reaches_the_next_commit_visited() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // `D`, `-s` off, `s`.
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('s'));

    // Back to the status buffer, then onto the *other* commit.
    driver.press(&mut app, key('q'));
    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, key('n'));
    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !diff_buffer_has_stat(&mut driver, &mut app),
        "`(get 'magit-revision-mode 'magit-diff-current-arguments)`"
    );
}

/// The three properties are **separate symbols**. A default written from
/// a plain diff buffer is `magit-diff-mode`'s, and
/// `magit-show-commit--arguments` never reads it.
#[test]
fn the_diff_modes_default_does_not_reach_a_commit_visit() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("f.txt"), "a\nb\n").expect("write");

    // `d w`, then `D -s s` - `magit-diff-mode`'s own property.
    app.open_diff_transient();
    driver.press(&mut app, key('w'));
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('q'));

    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        diff_buffer_has_stat(&mut driver, &mut app),
        "a revision buffer reads `magit-revision-mode`'s property, not \
         `magit-diff-mode`'s"
    );
}

/// ...and the same default *does* reach the commands that ask for
/// `magit-diff-mode`: `magit-diff-unstaged` takes a bare
/// `(magit-diff-arguments)`, so `RET` on the Unstaged header consults it.
#[test]
fn the_diff_modes_default_reaches_a_section_visit() {
    let repo = repo();
    // Before `App::new`: the status buffer is built from a snapshot taken
    // at construction, so a change made after it is not in the outline.
    std::fs::write(repo.path().join("f.txt"), "a\nb\n").expect("write");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_diff_transient();
    driver.press(&mut app, key('w'));
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('q'));

    select(&mut driver, &mut app, |n| {
        matches!(n, Node::SectionHeader { kind, .. }
                 if *kind == wagit_view::node::SectionKind::Unstaged)
    });
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !diff_buffer_has_stat(&mut driver, &mut app),
        "`magit-diff-unstaged` is `(interactive (magit-diff-arguments))`"
    );
}

/// `magit-show-commit--arguments`' second half: from a **log buffer**,
/// the revision buffer inherits the log's own file limit rather than the
/// cascade's.
///
/// ```elisp
/// (list args (if (derived-mode-p 'magit-log-mode)
///                (and (or magit-revision-filter-files-on-follow
///                         (not (member "--follow" magit-buffer-log-args)))
///                     magit-buffer-log-files)
///              diff-files))
/// ```
#[test]
fn visiting_a_commit_from_a_limited_log_inherits_the_logs_files() {
    let repo = repo();
    std::fs::write(repo.path().join("g.txt"), "z\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add g"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // `l -- f.txt l`, a log limited to one file.
    app.open_log_menu();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    for c in "f.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('l'));

    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    app.open_diff_refresh();
    assert_eq!(
        switch_value(&app, "--"),
        Some("f.txt".to_string()),
        "the log buffer's files carry into the revision buffer"
    );
}

/// `--follow` drops them, because `magit-revision-filter-files-on-follow`
/// defaults to nil - a `--follow` log's file list means "trace this path
/// through renames", which is not a filter to hand on.
#[test]
fn a_follow_log_does_not_hand_its_files_to_the_revision_buffer() {
    let repo = repo();
    std::fs::write(repo.path().join("g.txt"), "z\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add g"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log_menu();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    for c in "f.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    // `-f`, `--follow`.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('l'));

    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    app.open_diff_refresh();
    assert_eq!(
        switch_value(&app, "--"),
        None,
        "`magit-revision-filter-files-on-follow` is nil"
    );
}

/// Outside a log buffer the clause takes `diff-files` - the cascade's own
/// answer - rather than reaching for a log that is not showing.
#[test]
fn visiting_a_commit_from_the_status_buffer_takes_no_files() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    select(&mut driver, &mut app, |n| matches!(n, Node::Commit { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    app.open_diff_refresh();
    assert_eq!(switch_value(&app, "--"), None);
}

/// `RET` on a stash buffer's own heading opens a revision that **does**
/// carry a diffstat, though the stash it was opened from does not.
///
/// Those headings look like the status buffer's and are not:
/// `magit-stash-insert-section` (magit-stash.el:642) wraps each block in
/// `(magit-insert-section (commit rev) ...)` valued `stash@{0}`/`^2`/
/// `^3`, and `magit-commit-section-map` remaps `magit-visit-thing` to
/// `magit-show-commit` - so the row runs the same command a commit row
/// runs, and `magit-show-commit--arguments` passes `'magit-revision-mode`
/// (magit-diff.el:1534). That mode's clause-5 default carries `--stat`,
/// where `magit-stash-mode`'s omits it.
///
/// **So the two buffers disagree, and the disagreement is the point.**
/// `a_stash_opens_without_a_diffstat` above pins the stash's side; this
/// pins that stepping out of it through one of its own headings picks up
/// the revision mode's arguments rather than inheriting the stash's.
/// An implementation carrying the source buffer's arguments across would
/// pass every test in `stash_sections.rs` and fail only here.
///
/// The binding itself - which of the three revs each heading names - is
/// `stash_sections.rs`'s subject (#107); this file's is the arguments.
#[test]
fn a_stash_heading_opens_its_revision_with_the_revision_modes_arguments() {
    let repo = repo_with_a_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    expand_stashes(&mut driver, &mut app, repo.path());
    select(&mut driver, &mut app, |n| matches!(n, Node::Stash { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(
        !diff_buffer_has_stat(&mut driver, &mut app),
        "the stash buffer itself opens without one - the control"
    );

    select(&mut driver, &mut app, |n| {
        matches!(n, Node::SectionHeader { kind, .. }
                 if *kind == wagit_view::node::SectionKind::Unstaged)
    });
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        matches!(app.view().header, wagit_view::Header::Revision { .. }),
        "`magit-commit-section-map` remaps `RET` here to `magit-show-commit`"
    );
    assert!(
        diff_buffer_has_stat(&mut driver, &mut app),
        "`magit-show-commit--arguments` passes `'magit-revision-mode`, \
         whose default carries `--stat` - it does not inherit the stash's"
    );
}

/// `d t` "Show stash" strips `--stat` too.
///
/// `magit-stash-show`'s `(delete "--stat" args)` lives in its
/// **interactive spec** (magit-stash.el:601), so it runs on every
/// interactive invocation - including as the `d t` suffix, where
/// `magit-diff-arguments` has already short-circuited to
/// `(transient-args 'magit-diff)`. The deletion is a property of the
/// *command*, not of the cascade, and the command is reached both ways.
///
/// wagit applied it only on the `RET` route, so `d t` opened carrying
/// the popup's `-s` - which is on by default.
#[test]
fn the_show_stash_row_strips_the_diffstat_like_the_visit_does() {
    let repo = repo_with_a_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_diff_transient();
    assert!(
        switch_on(&app, "-s"),
        "`--stat` is one of the popup's defaults"
    );
    driver.press(&mut app, key('t'));
    // The row reads which stash to show.
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !diff_buffer_has_stat(&mut driver, &mut app),
        "`magit-stash-show`'s own `(delete \"--stat\" args)`"
    );
}

/// `d c` "Show commit" pressed in a log buffer inherits the log's file
/// limit, **overriding the popup's own `--`**.
///
/// The transient short-circuit lives *inside* `magit-diff-arguments`
/// (magit-diff.el:1011); `magit-show-commit--arguments`' log-files `if`
/// wraps it. So the clause applies on the popup route as well as on
/// `RET`, and wagit implemented it only on the latter - diverging in
/// both directions at once, keeping a `--` magit discards and dropping
/// the limit magit imposes.
#[test]
fn the_show_commit_row_inherits_the_logs_files_over_its_own() {
    let repo = repo();
    std::fs::write(repo.path().join("g.txt"), "z\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add g"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // A log limited to `f.txt`.
    app.open_log_menu();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    for c in "f.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('l'));

    // `d c` from inside it, with the popup carrying a *different* limit -
    // which magit discards in favour of the log's.
    app.open_diff_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    for c in "g.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('c'));
    // `Match::NonEmpty` - an empty answer is refused, so the revision is
    // typed rather than confirmed off an empty line.
    for c in "main".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    app.open_diff_refresh();
    assert_eq!(
        switch_value(&app, "--"),
        Some("f.txt".to_string()),
        "`magit-buffer-log-files` wins over the popup's own `--`"
    );
}

/// The `--stat` deletion is individually load-bearing, and this is the
/// test that says so.
///
/// The commit that introduced it recorded the deletion and
/// `magit-stash-mode`'s own `--stat`-less default as masking each other,
/// so that only their conjunction was catchable. Half true: **clause 5 is
/// only reached when nothing has been written**, so the mode default is
/// indeed uncatchable alone - but writing `magit-stash-mode`'s property
/// with `--stat` *on* skips clause 5 entirely and leaves the deletion as
/// the only thing standing between the popup and a diffstat.
///
/// Which is also the only test of clause 3 keyed to `DiffMode::Stash`.
#[test]
fn a_stash_visit_strips_a_stat_written_into_its_own_default() {
    let repo = repo_with_a_stash();
    // A second stash, so the visit below is not the buffer whose own
    // arguments clause 1 would answer with.
    std::fs::write(repo.path().join("f.txt"), "a\nmore\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "later"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    expand_stashes(&mut driver, &mut app, repo.path());
    select(&mut driver, &mut app, |n| matches!(n, Node::Stash { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // `D`, `-s` **on**, `s` - `magit-stash-mode`'s property now carries
    // `--stat`, which clause 3 will hand straight back.
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('s'));
    assert!(
        diff_buffer_has_stat(&mut driver, &mut app),
        "the buffer itself took the switch, so the property did too"
    );

    // The *other* stash, where clause 3 answers and clause 5 never runs.
    driver.press(&mut app, key('q'));
    expand_stashes(&mut driver, &mut app, repo.path());
    select(&mut driver, &mut app, |n| matches!(n, Node::Stash { .. }));
    driver.press(&mut app, key('n'));
    select(&mut driver, &mut app, |n| matches!(n, Node::Stash { .. }));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !diff_buffer_has_stat(&mut driver, &mut app),
        "`magit-stash-show` deletes `--stat` from whatever reached it"
    );
}
