//! `magit-log--get-value` / `magit-diff--get-value` - which arguments the
//! `l` and `d` prefixes open holding, and `L`/`D`'s `s` row that writes
//! one of the answers.
//!
//! ```elisp
//! (cond-let
//!   ((and (memq use-buffer-args '(always selected current))
//!         (eq major-mode mode))
//!    (list magit-buffer-log-args magit-buffer-log-files))          ; 1
//!   ([_(memq use-buffer-args '(always selected))]
//!    [buffer (magit-get-mode-buffer mode nil (eq use-buffer-args 'selected))]
//!    (list (buffer-local-value 'magit-buffer-log-args buffer) ...)) ; 2
//!   ((plist-member (symbol-plist mode) 'magit-log-current-arguments)
//!    (list (get mode 'magit-log-current-arguments) nil))            ; 3
//!   ([elt (assq (intern (format "magit-log:%s" mode)) transient-values)]
//!    (list (cdr elt) nil))                                          ; 4
//!   ((list (get mode 'magit-log-default-arguments) nil)))           ; 5
//! ```
//!
//! Both prefixes pass `'prefix`, so the gate is
//! `magit-prefix-use-buffer-arguments` - **`'selected` by default**
//! (magit-mode.el:211), and the reference machine's Doom does not override it.
//!
//! **Clauses 1 and 2 collapse into one here, and that is the single-pane
//! model rather than a simplification.** Clause 2 asks
//! `magit-get-mode-buffer mode nil t`, whose FRAME argument `t` means
//! "only consider buffers displayed in some live window on the selected
//! frame" (magit-mode.el). Emacs can show the log buffer in one window
//! while point sits in another, which is the state clause 2 exists for;
//! wagit has one pane, so "displayed" and "is the showing buffer" are the
//! same condition, and clause 1 has already answered it. There is
//! deliberately no wagit equivalent of a *parked* buffer satisfying
//! clause 2: under `'selected` a parked buffer is not displayed, so magit
//! would decline it too.
//!
//! **Clause 4 is absent because wagit writes no configuration**, which is
//! the `w` row it reads back. Clause 5 is the table's own `DEFAULTS`.
//!
//! **`transient-init-value`'s second half is unreachable, not skipped.**
//! `magit-log-prefix`'s own init also sets `files` from
//! `(magit-file-relative-name)` when the command is not
//! `magit-dispatch` - `l` on a file row pre-filling the `--` limit. That
//! reader takes no FILE and resolves to `(magit-buffer-file-name)` or
//! dired's `default-directory`, so it needs a **file-visiting or dired
//! buffer** and is nil inside any magit-mode buffer; the clause fires
//! only from `magit-file-mode`'s own bindings. wagit has no
//! file-visiting buffer of any kind, so this is structurally
//! unreachable - the same category as the `magit-wip-mode` rows removed
//! in issue #10, not a deferral. The `(not (eq transient-current-command
//! 'magit-dispatch))` guard is moot for the same reason, which is why
//! `?` `l` and `l` are correctly identical here.
//!
//! **`eq`, not `derived-mode-p`.** Both clause 1 and `magit-get-mode-buffer`
//! test `(eq major-mode mode)`, and `magit-revision-mode`/`magit-stash-mode`
//! merely *derive* from `magit-diff-mode` - so a revision or a stash does
//! not hand its arguments to `d`. wagit's one `Buffer::Diff` covers all
//! three, which is why the check is on `DiffSubject::Plain` rather than on
//! the buffer.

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

/// The value a value-carrying option currently holds.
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

/// A repository with two commits, so a log has something to draw.
fn repo() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "second"]);
    repo
}

/// Opens `l`, turns `-d` (`--decorate`, on by default) off, and runs the
/// log - leaving a log buffer whose arguments differ from the defaults in
/// one visible way.
fn log_without_decorations(driver: &mut TestDriver, app: &mut App, _repo: &std::path::Path) {
    app.open_log_menu();
    assert!(switch_on(app, "-d"), "`--decorate` is a default");
    driver.press(app, key('-'));
    driver.press(app, key('d'));
    assert!(!switch_on(app, "-d"));
    driver.press(app, key('l'));
}

/// Clause 1: the log buffer is showing, so `l` opens holding *its*
/// arguments rather than resetting to the defaults.
#[test]
fn the_log_prefix_reuses_the_showing_log_buffers_arguments() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    log_without_decorations(&mut driver, &mut app, repo.path());

    app.open_log_menu();

    assert!(
        !switch_on(&app, "-d"),
        "`magit-prefix-use-buffer-arguments` is `selected`, and the log \
         buffer is what is displayed"
    );
}

/// Clause 2 has no wagit form: a *parked* log buffer is not displayed, so
/// under `'selected` magit would not offer its arguments either. Opening
/// `l` from the status buffer therefore falls through to the defaults.
///
/// This is the test that would fail if clause 1 were widened to "a log
/// buffer exists", which is `'always` rather than the configured
/// `'selected`.
#[test]
fn a_parked_log_buffer_does_not_hand_its_arguments_to_the_prefix() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    log_without_decorations(&mut driver, &mut app, repo.path());
    // `q` is `magit-mode-bury-buffer` - the log buffer still exists, and
    // is no longer displayed.
    driver.press(&mut app, key('q'));

    app.open_log_menu();

    assert!(
        switch_on(&app, "-d"),
        "an undisplayed buffer is skipped under `selected`"
    );
}

/// Clause 3: `L s` (`transient-set-and-exit`) makes the popup's arguments
/// the session default, which a later `l` picks up once no log buffer is
/// displayed to outrank it.
///
/// The `q` is what makes this clause 3 rather than clause 1 - with the log
/// buffer still showing, its own arguments answer first and the assertion
/// would hold whether `s` had done anything or not.
#[test]
fn set_defaults_is_read_back_by_a_later_prefix() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open the log");
    app.open_log_refresh();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('s'));

    driver.press(&mut app, key('q'));
    app.open_log_menu();

    assert!(
        !switch_on(&app, "-d"),
        "`(put 'magit-log-mode 'magit-log-current-arguments args)`"
    );
}

/// Clause 1 outranks clause 3: with a log buffer showing, its own
/// arguments win over the session default, whatever `s` last wrote.
///
/// **The only test that pins the cascade's *order*.** Every other one
/// here arranges for exactly one clause to be able to fire, so reversing
/// the two leaves them all green - a mutation swapping them survived
/// until this existed.
#[test]
fn the_showing_buffer_outranks_the_session_default() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open the log");

    // The session default: `-d` off.
    app.open_log_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('s'));

    // The showing buffer: `-d` back on, through `g`, which writes the
    // buffer's arguments and leaves the session default alone.
    app.open_log_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('g'));

    app.open_log_menu();

    assert!(
        switch_on(&app, "-d"),
        "the buffer's own arguments answer first"
    );

    // ...and the session default really was the other way, or the
    // assertion above would hold with clause 3 never consulted at all.
    driver.press(&mut app, Key::new(KeyCode::Esc));
    driver.press(&mut app, key('q'));
    app.open_log_menu();
    assert!(
        !switch_on(&app, "-d"),
        "with no buffer displayed, clause 3 answers"
    );
}

/// `magit-log--set-value` ends with `(setq magit-buffer-log-args args)`
/// and `(magit-refresh)`, so `s` is `g` plus the session default - it
/// applies to the buffer on screen as well as to later ones.
#[test]
fn set_defaults_also_applies_to_the_buffer_it_was_pressed_in() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open the log");
    app.open_log_refresh();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('s'));

    // Straight back into `L`, which reads the *buffer's* arguments
    // unconditionally (`magit-log-refresh-prefix`'s own
    // `transient-init-value`) - so this sees what `s` wrote to it.
    app.open_log_refresh();
    assert!(!switch_on(&app, "-d"), "the showing buffer was updated too");
}

/// `transient-set-and-exit` is `transient--do-exit`: the popup closes,
/// unlike the `:transient t` margin rows beside it.
#[test]
fn set_defaults_closes_the_popup() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open the log");
    app.open_log_refresh();

    driver.press(&mut app, key('s'));

    assert!(app.view().modal.is_none(), "`transient--do-exit`");
}

/// The same cascade for `magit-diff`, whose clause 1 is a *plain* diff
/// buffer.
#[test]
fn the_diff_prefix_reuses_the_showing_diff_buffers_arguments() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("f.txt"), "a\nb\n").expect("write");

    // `d w`, a plain worktree diff - `magit-diff-mode`, the mode the
    // cascade names.
    app.open_diff_transient();
    assert!(switch_on(&app, "-s"), "`--stat` is a mode default");
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('w'));

    app.open_diff_transient();

    assert!(!switch_on(&app, "-s"), "the plain diff buffer is showing");
}

/// A revision buffer is `magit-revision-mode`, which merely *derives*
/// from `magit-diff-mode` - and the cascade tests `eq`, so it does not
/// answer clause 1. Opening `d` there falls through to the defaults.
#[test]
fn a_revision_buffer_does_not_hand_its_arguments_to_the_diff_prefix() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Onto the commit, then `RET` - `magit-show-commit`, a revision
    // buffer rather than a plain diff.
    driver.press(&mut app, key('n'));
    while !matches!(
        app.nodes().get(app.view().selected.unwrap_or(0)),
        Some(wagit_view::node::Node::Commit { .. })
    ) {
        driver.press(&mut app, key('n'));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // `D` edits the revision buffer's own arguments, which is a different
    // question from what `d` opens holding.
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));

    // The setup has to have worked, or the assertion below holds for the
    // wrong reason: `D` reads the buffer's own arguments unconditionally,
    // so this is what says the revision buffer really is carrying `-s`
    // off for `d`'s cascade to decline.
    app.open_diff_refresh();
    assert!(
        !switch_on(&app, "-s"),
        "the revision buffer's own arguments changed"
    );
    driver.press(&mut app, Key::new(KeyCode::Esc));

    app.open_diff_transient();

    assert!(
        switch_on(&app, "-s"),
        "`(eq major-mode 'magit-diff-mode)` is false in a revision buffer"
    );
}

/// `D s` writes `magit-diff-mode`'s own session default.
#[test]
fn the_diff_popups_set_defaults_is_read_back_by_a_later_prefix() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("f.txt"), "a\nb\n").expect("write");

    app.open_diff_transient();
    driver.press(&mut app, key('w'));
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('s'));

    driver.press(&mut app, key('q'));
    app.open_diff_transient();

    assert!(!switch_on(&app, "-s"), "the session default was read back");
}
/// `D`'s `g` must not drop the buffer's path filter - and it did, for as
/// long as `D` has existed.
///
/// `magit-diff-refresh`'s own `transient-init-value` puts the buffer's
/// files into the prefix's value as `("--" ,@files)`, and its `g` reads
/// them straight back. wagit's `diff_actions::options_from` - the same
/// function - simply had no `--` arm, so `args_from` saw an unset option
/// and produced an empty limit. Found by reading it while `d`'s own
/// clause 1 started going through it.
///
/// **Both files have to be tracked and modified.** The first cut left the
/// second one untracked, so it was absent from a worktree diff whether
/// the limit applied or not, and the test passed against the bug.
#[test]
fn refreshing_a_diff_buffer_keeps_its_path_filter() {
    let repo = repo();
    // Both files tracked and both modified, so an unlimited worktree diff
    // really does list two - otherwise the assertion below holds whether
    // the limit applied or not.
    std::fs::write(repo.path().join("g.txt"), "z\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add g"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("f.txt"), "a\nb\n").expect("write");
    std::fs::write(repo.path().join("g.txt"), "z\nz2\n").expect("write");

    // `d -- f.txt w` - a worktree diff limited to one file.
    app.open_diff_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    for c in "f.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('w'));

    let before = files_shown(&app);
    assert_eq!(before, vec!["f.txt".to_string()], "the limit applied");

    // `D g` - a plain refresh, which must not drop it.
    app.open_diff_refresh();
    driver.press(&mut app, key('g'));

    assert_eq!(files_shown(&app), before, "`g` kept the path filter");
}

fn files_shown(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            wagit_view::node::Node::File { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// `magit:--` is defined once (magit-diff.el) and referenced by both the
/// log and diff prefixes, so a comma separates paths in both. wagit's log
/// popup split on whitespace instead, which turns `f.txt, g.txt` into
/// `["f.txt,", "g.txt"]` - a path no repository has.
#[test]
fn the_log_popups_file_limit_splits_on_commas_like_the_diff_popups() {
    let repo = repo();
    std::fs::write(repo.path().join("g.txt"), "z\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add g"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log_menu();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    // Magit's own prompt spells the separator out - `"Limit to file,s: "`.
    for c in "f.txt, g.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('l'));

    // **The assertion has to be about the *first* path.** Split on
    // whitespace the two paths become `f.txt,` and `g.txt` - the second
    // is still correct, so `add g` survives either way and asserting on
    // it proves nothing. `second` touches `f.txt` alone, and only a
    // comma split leaves a pathspec that matches it.
    let summaries: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            wagit_view::node::Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect();
    assert!(
        summaries.iter().any(|s| s == "second"),
        "`f.txt`'s own commit survives the limit: {summaries:?}"
    );
    assert!(
        summaries.iter().any(|s| s == "add g"),
        "and so does `g.txt`'s: {summaries:?}"
    );
}

/// Clause 3 carries **no** path filter, where clause 1 does - which is
/// also the sharpest thing that tells the two apart.
///
/// `magit-log-prefix` overrides `transient-prefix-value` to split its
/// value into `(seq-filter #'atom args)` and `(cdr (assoc "--" args))`,
/// and only the first half reaches `magit-log--set-value`. Clause 3's own
/// arm spells the consequence out: `(list (get mode
/// 'magit-log-current-arguments) nil)` - **files nil**.
///
/// Storing the transient value verbatim was a bug this pass introduced
/// and an arch-review caught: it only became reachable once
/// `options_from` learned to write `--` at all.
#[test]
fn the_session_default_carries_no_path_filter_where_the_buffer_does() {
    let repo = repo();
    std::fs::write(repo.path().join("g.txt"), "z\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add g"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log().expect("open the log");
    app.open_log_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    for c in "f.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('s'));

    // Clause 1: the buffer keeps what `s` applied to it.
    app.open_log_menu();
    assert_eq!(
        switch_value(&app, "--"),
        Some("f.txt".to_string()),
        "the showing buffer's own arguments include its files"
    );
    driver.press(&mut app, Key::new(KeyCode::Esc));

    // Clause 3: the session default does not.
    driver.press(&mut app, key('q'));
    app.open_log_menu();
    assert_eq!(
        switch_value(&app, "--"),
        None,
        "`(list (get mode 'magit-log-current-arguments) nil)`"
    );
}

/// `D`'s `s` in a **revision** buffer does not reach `d`'s cascade.
///
/// The mode `magit-diff--set-value` resolves is `(or (oref obj
/// major-mode) major-mode)` and `magit-diff-refresh-prefix` leaves that
/// slot nil, so from a revision buffer it writes `magit-revision-mode`'s
/// property - a symbol `magit-diff`'s own `transient-init-value` never
/// reads, since it asks for `magit-diff-mode` and nothing else.
///
/// **This was named `..._writes_nothing_...` and said wagit had nowhere
/// to write it**, which was true when written and false one commit
/// later: #106 gave every mode its own entry, and `RET` on a commit
/// reads `magit-revision-mode`'s back. What the test pins is unchanged -
/// the write does not reach *this* popup - so only the name and the
/// rationale were wrong, and the name is the half that gets believed.
///
/// Untested until an arch-review pointed at it: the neighbouring revision
/// test presses `-`,`s` (the `--stat` chord) and then `g`, never the `s`
/// row, so deleting the mode gate left the whole workspace green.
#[test]
fn the_diff_popups_set_defaults_does_not_reach_the_diff_prefixs_cascade() {
    let repo = repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('n'));
    while !matches!(
        app.nodes().get(app.view().selected.unwrap_or(0)),
        Some(Node::Commit { .. })
    ) {
        driver.press(&mut app, key('n'));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // `D`, `-s` off, then the `s` row.
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('s'));

    driver.press(&mut app, key('q'));
    app.open_diff_transient();

    assert!(
        switch_on(&app, "-s"),
        "a revision buffer writes `magit-revision-mode`'s property, which \
         `magit-diff`'s cascade never reads"
    );
}

/// `d`'s clause 1 carries the showing buffer's path filter, where clause
/// 3 does not - the other half of
/// `the_session_default_carries_no_path_filter_where_the_buffer_does`,
/// and the only thing pinning that the new `--` arm in
/// `diff_actions::options_from` is read by the prefix as well as by `D`.
#[test]
fn the_diff_prefix_carries_the_showing_buffers_path_filter() {
    let repo = repo();
    std::fs::write(repo.path().join("g.txt"), "z\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add g"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("f.txt"), "a\nb\n").expect("write");

    app.open_diff_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    for c in "f.txt".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('w'));

    app.open_diff_transient();

    assert_eq!(switch_value(&app, "--"), Some("f.txt".to_string()));
}

/// Re-pointing the session at another repository keeps the session
/// defaults, and that is parity rather than an oversight: `(put mode
/// 'magit-log-current-arguments args)` is on the symbol's plist, global
/// to the Emacs session, where every *buffer* is per repository.
///
/// `App::reopen` resets a dozen fields and reads as exhaustive, so
/// without this a later "for consistency" line clearing them would
/// diverge with nothing failing.
#[test]
fn re_pointing_the_session_keeps_the_argument_defaults() {
    let first = repo();
    let second = repo();
    let repo = first;
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log().expect("open the log");
    app.open_log_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('s'));

    let service: Box<dyn GitService> =
        Box::new(Repository::open(second.path()).expect("open the other repo"));
    app.reopen(service).expect("re-point the session");

    app.open_log_menu();
    assert!(
        !switch_on(&app, "-d"),
        "a symbol's plist is session-global, not per repository"
    );
}
