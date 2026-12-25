//! `magit-log-select`, the eleventh buffer - issue #121.
//!
//! `r k` (`magit-rebase-remove-commit`) asked which commit through the
//! single-select picker every other reading row uses. Magit opens a *log
//! buffer* you navigate and pick from, and `magit-log-select-mode-map`
//! **parents `magit-log-mode-map`** - so every log binding is live while
//! you choose. A whole keymap's worth of bindings that do nothing is not a
//! rendering difference, which is why #113 decided to build this.
//!
//! **Probed rather than read**, per the ticket's own instruction. Against
//! Doom's own magit, in a scratch repository:
//!
//!     major-mode:            magit-log-select-mode
//!     derives from log-mode: magit-log-mode
//!     buffer-log-args:       ("--graph" "-n256" "--decorate")
//!     buffer-log-revisions:  "main"
//!     margin config:         (t age magit-log-margin-width t 18)
//!       RET      -> magit-show-commit
//!       TAB      -> magit-section-toggle
//!       n        -> magit-section-forward
//!       .        -> magit-log-select-pick
//!       e        -> magit-log-select-pick
//!       q        -> magit-log-select-quit
//!
//! That settles the question #121 opened with - **a buffer, not a modal**.
//! A modal cannot host the log keymap, which is the whole point; and the
//! pending action is buffer-local in magit (`magit-log-select-pick-function`),
//! so it rides on the buffer here too, as a dispatch tag.
//!
//! **Three divergences, each forced by wagit's one global keymap and each
//! stated.** `C-c C-c`/`C-c C-k` are magit's *advertised* bindings and
//! cannot be bound: wagit has no top-level chording, which #142 settled -
//! so the usage message names the keys that do work, naming a key that
//! does nothing being the "reads as bound, behaves as unbound" failure the
//! standing rule exists to prevent. `e`, magit's second pick key, is not
//! bound either: it belongs to `magit-ediff-dwim` at top level, and
//! claiming it would make `?` report a bound key as dim. Initial point is
//! #122's, not this slice's - magit puts it on `magit-commit-at-point` and
//! otherwise walks forward over `squash!`/`fixup!`/`amend!`, which the
//! probe confirmed.

mod support;

use support::{init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

/// Three commits on top of the fixture's one, so there is something older
/// than HEAD to pick.
fn repo_with_commits() -> tempfile::TempDir {
    let repo = init_repo();
    for name in ["one", "two", "three"] {
        std::fs::write(repo.path().join(name), format!("{name}\n")).unwrap();
        run(repo.path(), &["add", name]);
        run(
            repo.path(),
            &["commit", "-q", "-m", &format!("commit {name}")],
        );
    }
    repo
}

fn header_subject(app: &App) -> Option<String> {
    match app.view().header {
        wagit_view::Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

/// Whether a selection is showing. Every row words its own question, so
/// the shared part is the opening `magit-log-select` builds around `%p`.
fn is_selecting(app: &App) -> bool {
    header_subject(app).is_some_and(|s| s.starts_with("Type . on a commit"))
}

fn row_summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            wagit_view::Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

/// Opens `r k`'s selection, **asserting it really opened**.
///
/// The precondition lives here rather than in each test because without
/// it three of them passed against the old picker: `row_summaries` reads
/// `Node::Commit`, and the *status* buffer behind an open modal has commit
/// rows of its own, while `is_none_or` on a header that is not `Log` at
/// all is vacuously true. Asserting no modal is open, and that the header
/// is the selection's, is what makes "the selection ended" mean something
/// in the tests below.
fn open_select(repo: &std::path::Path) -> (App, support::TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));
    assert!(
        app.view().modal.is_none(),
        "a buffer, not a modal - that is the whole of #121"
    );
    assert_eq!(
        header_subject(&app).as_deref(),
        Some(USAGE),
        "the selection buffer is showing before the key under test"
    );
    (app, driver)
}

/// `magit-rebase-remove-commit` passes `"Type %p on a commit to remove
/// it,"`; the trailing comma makes `magit-log-select` append
/// `" or %q to abort"`. `%p`/`%q` are magit's *advertised* bindings
/// (`C-c C-c`/`C-c C-k`), which wagit cannot bind - so they are the keys
/// that do work here.
const USAGE: &str = "Type . on a commit to remove it, or q to abort";

/// **`r k` opens a log buffer rather than a picker**, headed by magit's
/// own usage message.
///
/// `magit-rebase-remove-commit` passes `"Type %p on a commit to remove
/// it,"`; the trailing comma makes `magit-log-select` append
/// `" or %q to abort"`. `%p`/`%q` are magit's *advertised* bindings
/// (`C-c C-c`/`C-c C-k`), which wagit cannot bind - so they are the keys
/// that do work here.
#[test]
fn r_k_opens_a_log_select_buffer_with_the_usage_message() {
    let repo = repo_with_commits();
    let (app, _driver) = open_select(repo.path());

    assert_eq!(header_subject(&app).as_deref(), Some(USAGE));
}

/// The rows are the *log buffer's*, not a list of strings - which is what
/// makes this a buffer rather than a picker wearing one.
#[test]
fn the_rows_are_the_logs_own_commits() {
    let repo = repo_with_commits();
    let (app, _driver) = open_select(repo.path());

    let summaries = row_summaries(&app);
    assert!(
        summaries.iter().any(|s| s == "commit three"),
        "the log's commits are the rows: {summaries:?}"
    );
    assert!(
        summaries.len() >= 4,
        "all of them, not just one: {summaries:?}"
    );
}

/// **The non-vacuity test the ticket names as sharpest.** A modal with two
/// bindings would pass every assertion above; only an ordinary log binding
/// still doing its ordinary thing, *while the selection is pending*,
/// distinguishes a buffer from a picker.
///
/// `RET` is `magit-show-commit` here - dumped, not assumed - so it opens
/// the candidate's revision buffer without picking it.
#[test]
fn ret_opens_a_candidates_revision_buffer_while_the_pick_is_pending() {
    let repo = repo_with_commits();
    let (mut app, mut driver) = open_select(repo.path());
    let head = head_sha(repo.path());

    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        matches!(app.view().header, wagit_view::Header::Revision { .. }),
        "RET opened the revision buffer, as `magit-show-commit` does"
    );
    // And it is the candidate's *own* revision, not some other commit -
    // the header carries the full hash, which is what distinguishes
    // "RET opened a revision buffer" from "RET opened the right one".
    assert!(
        matches!(
            app.view().header,
            wagit_view::Header::Revision { sha, .. } if sha == head
        ),
        "the revision buffer is the commit that was under point"
    );
}

/// Every git command wagit ran, from the `$` buffer's own log.
fn process_commands(repo: &std::path::Path) -> Vec<String> {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo).expect("open repo"));
    service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .collect()
}

fn head_sha(repo: &std::path::Path) -> String {
    String::from_utf8(
        std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string()
}

/// `.` picks the commit at point and acts on it. `magit-log-select-pick`
/// buries the buffer *then* calls the pick function, so the selection is
/// over before the command runs.
#[test]
fn pressing_dot_picks_the_commit_at_point() {
    let repo = repo_with_commits();
    let (mut app, mut driver) = open_select(repo.path());

    driver.press(&mut app, key('.'));

    assert_ne!(
        header_subject(&app).as_deref(),
        Some(USAGE),
        "the selection buffer is gone"
    );
    // `r k` asks its published/merge questions next, or runs - either way
    // it has left the selection behind rather than idling on hints.
    assert!(
        !matches!(app.view().status, wagit_view::StatusLine::Hints),
        "the row acted on the pick rather than doing nothing"
    );
}

/// **`e` is magit's second pick key and wagit does not bind it** - the one
/// place this slice knowingly parts from magit's keymap.
///
/// Magit's pair lives in `magit-log-select-mode-map`, a buffer-local map,
/// so `e` there costs nothing elsewhere. wagit has one global keymap and
/// `e` already belongs to `magit-ediff-dwim`'s row, permanently dim
/// because it needs Emacs. Binding `e` here made
/// `popups.rs::no_dispatch_row_is_dimmed_for_a_key_the_keymap_actually_binds`
/// fail, and correctly: `?` would have reported a bound key as
/// unavailable. `.` is unclaimed and does the whole job, the two being one
/// command in magit.
#[test]
fn e_does_not_pick_because_wagit_gives_that_key_to_ediff() {
    let repo = repo_with_commits();
    let (mut app, mut driver) = open_select(repo.path());

    driver.press(&mut app, key('e'));

    assert_eq!(
        header_subject(&app).as_deref(),
        Some(USAGE),
        "`e` is not bound here, so the selection is still waiting"
    );
}

/// **The pick is the commit *at point*, not the first one** - which is
/// what makes navigating the buffer worth anything.
///
/// A mutation taking the newest commit instead survived every other test
/// here, because none of them moved point before picking. `r k` on an
/// older commit is the ordinary case: removing the newest is what `HEAD~`
/// rebases are for.
#[test]
fn the_pick_is_the_commit_under_point() {
    let repo = repo_with_commits();
    let (mut app, mut driver) = open_select(repo.path());

    // Down one row, onto the commit below the newest.
    driver.press(&mut app, key('n'));
    let Some(wagit_view::Node::Commit { sha, .. }) =
        app.nodes().get(app.selected().expect("a selection"))
    else {
        panic!("point is on a commit row");
    };
    let under_point = sha.clone();
    assert_ne!(
        under_point,
        head_sha(repo.path()),
        "point moved off the newest commit, or this proves nothing"
    );

    driver.press(&mut app, key('.'));

    // The argv is the assertion: `r k` rebases from the picked commit, so
    // the process log names it. A resulting tree could not tell the two
    // apart as sharply - both removals leave three commits.
    //
    // The prefix length is capped at the sha's own length rather than a
    // bare `[..8]`, which panicked ("end byte index 8 is out of bounds
    // for string of length 7") the first time this ran anywhere but this
    // machine: `under_point` is however long gix abbreviates it to, and
    // that depends on `core.abbrev`, which `init_repo()` never pins.
    // This machine's own global config happens to set it to 12 - a
    // genuinely unrelated, already-documented quirk - so the
    // slice never ran short here, only on a host with git's own default
    // (7). The test's actual claim needs only a prefix match, not a
    // specific length, so capping is the fix rather than pinning a
    // config this test has no other reason to care about.
    let prefix = &under_point[..under_point.len().min(8)];
    let commands = process_commands(repo.path());
    assert!(
        commands.iter().any(|c| c.contains(prefix)),
        "the row acted on the commit under point ({}), not the newest: {commands:?}",
        prefix
    );
}

/// **`.` outside a selection does nothing.** It is bound globally because
/// wagit has one keymap, where magit binds it in
/// `magit-log-select-mode-map` alone - so the buffer gate stands in for
/// magit's map, and without it `.` would pick from whatever buffer is
/// showing.
#[test]
fn dot_does_nothing_outside_a_selection() {
    let repo = repo_with_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let before = head_sha(repo.path());

    // **Point must be on a commit row**, or this proves nothing: the
    // resolver matches `Node::Commit` before it reaches the gate, so on a
    // section header it no-ops whether the gate is there or not. A first
    // cut started at row 0 - a header - and survived deleting the gate.
    let commit_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, wagit_view::Node::Commit { .. }))
        .expect("the status buffer lists recent commits");
    app.select(commit_row);

    driver.press(&mut app, key('.'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "still the status buffer"
    );
    assert_eq!(head_sha(repo.path()), before, "and nothing ran");
    assert!(
        driver.runner().ran().is_empty(),
        "no job was dispatched by a key that is not bound here"
    );
}

/// **`q` returns where the selection was opened from, not to status.**
///
/// `magit-mode-bury-buffer` restores the *previous* buffer rather than a
/// fixed one, and `r` is bound globally here - so `r k` pressed in the log
/// buffer has to come back to the log. Both exits hardcoded `Status`
/// until a review caught it; `DiffBuffer` already carried a `return_to`
/// for this exact varies-by-origin reason.
#[test]
fn quitting_returns_to_the_buffer_the_selection_was_opened_from() {
    let repo = repo_with_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log().expect("open the log buffer");
    let log_subject = match app.view().header {
        wagit_view::Header::Log { subject } => subject.to_string(),
        _ => panic!("the log buffer is showing"),
    };

    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));
    assert_eq!(header_subject(&app).as_deref(), Some(USAGE));

    driver.press(&mut app, key('q'));

    assert_eq!(
        header_subject(&app).as_deref(),
        Some(log_subject.as_str()),
        "`q` came back to the log buffer, not to status"
    );
}

/// **The pick survives a visit** - go and look at a candidate's revision
/// buffer, come back, and the selection is still waiting.
///
/// That round trip is the affordance the whole buffer exists for, and a
/// picker cannot have it. The sharp `RET` test above proves the visit
/// happens; this proves the pick is still pending afterwards, which a
/// mutation clearing `log_select` on the way out would otherwise pass.
#[test]
fn the_pick_is_still_pending_after_visiting_a_candidate() {
    let repo = repo_with_commits();
    let (mut app, mut driver) = open_select(repo.path());

    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(matches!(
        app.view().header,
        wagit_view::Header::Revision { .. }
    ));
    driver.press(&mut app, key('q'));

    assert_eq!(
        header_subject(&app).as_deref(),
        Some(USAGE),
        "back on the still-pending selection"
    );

    // And it still picks.
    driver.press(&mut app, key('.'));
    assert_ne!(
        header_subject(&app).as_deref(),
        Some(USAGE),
        "the pick still works after the detour"
    );
}

/// The **pick** returns where the selection came from too, not only `q`.
///
/// `magit-log-select-pick` buries before it calls the pick function, and
/// `magit-mode-bury-buffer` restores the previous buffer - so a pick made
/// from a selection opened in the log buffer leaves you in the log. A
/// mutation landing in status instead survived until this existed; `q`'s
/// own test does not cover it, the two exits being separate code.
#[test]
fn picking_returns_to_the_buffer_the_selection_was_opened_from() {
    let repo = repo_with_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log().expect("open the log buffer");
    let log_subject = match app.view().header {
        wagit_view::Header::Log { subject } => subject.to_string(),
        _ => panic!("the log buffer is showing"),
    };

    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));
    assert_eq!(header_subject(&app).as_deref(), Some(USAGE));

    driver.press(&mut app, key('.'));

    assert_eq!(
        header_subject(&app).as_deref(),
        Some(log_subject.as_str()),
        "the pick left us in the log buffer, where the selection started"
    );
}

/// `q` aborts without acting on any commit - `magit-log-select-quit`,
/// which buries and calls the quit function if one was set. `r k` sets
/// none, so nothing happens beyond leaving.
#[test]
fn q_aborts_the_selection_without_running_anything() {
    let repo = repo_with_commits();
    let (mut app, mut driver) = open_select(repo.path());
    let before = head_sha(repo.path());

    driver.press(&mut app, key('q'));

    assert_ne!(
        header_subject(&app).as_deref(),
        Some(USAGE),
        "the selection is over"
    );
    assert_eq!(
        head_sha(repo.path()),
        before,
        "and no rebase ran - `q` is an abort, not a pick"
    );
}

// ---------------------------------------------------------------------
// #122: where point starts, and the three rows that reach the selection
// conditionally.
// ---------------------------------------------------------------------

/// A repo whose newest commit is a `fixup!` and whose next two are not,
/// so the autosquash walk has something to walk over *and* something to
/// stop on. Without a real commit below the fixups, "walked" and "gave
/// up" land in the same place.
fn repo_with_a_fixup_on_top() -> tempfile::TempDir {
    let repo = repo_with_commits();
    std::fs::write(repo.path().join("fixed"), "fixed\n").unwrap();
    run(repo.path(), &["add", "fixed"]);
    run(repo.path(), &["commit", "-q", "-m", "fixup! commit three"]);
    repo
}

/// The summary of the commit point is on.
fn selected_summary(app: &App) -> Option<String> {
    match app.nodes().get(app.selected()?) {
        Some(wagit_view::Node::Commit { summary, .. }) => Some(summary.clone()),
        _ => None,
    }
}

/// Puts point on the status buffer's row for `summary`, so the popup
/// opens with `magit-commit-at-point` answering.
fn point_on_commit(app: &mut App, summary: &str) {
    let index = app
        .nodes()
        .iter()
        .position(|n| matches!(n, wagit_view::Node::Commit { summary: s, .. } if s == summary))
        .unwrap_or_else(|| panic!("a row for {summary:?}"));
    app.select(index);
}

/// **Point starts on the commit that was at point**, which magit reads in
/// the *originating* buffer before the selection is set up:
/// `(unless initial (setq initial (magit-commit-at-point)))`, then
/// `magit-log-goto-commit-section` inside the new buffer.
#[test]
fn the_selection_opens_on_the_commit_that_was_at_point() {
    let repo = repo_with_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    point_on_commit(&mut app, "commit one");
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));

    assert_eq!(header_subject(&app).as_deref(), Some(USAGE));
    assert_eq!(
        selected_summary(&app).as_deref(),
        Some("commit one"),
        "point opened on the commit it was on, not the newest"
    );
}

/// **The autosquash skip**: with no commit at point, magit walks forward
/// over `squash!`/`fixup!`/`amend!` to the first real commit - an
/// affordance aimed at exactly the rebase rows that open this.
///
/// The fixture's newest commit is a `fixup!`, and point is deliberately
/// *not* on a commit when the popup opens, or the first rule fires and
/// the walk never runs.
#[test]
fn with_no_commit_at_point_the_selection_skips_autosquash_commits() {
    let repo = repo_with_a_fixup_on_top();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(0); // a section header, not a commit
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));

    assert_eq!(header_subject(&app).as_deref(), Some(USAGE));
    assert_eq!(
        selected_summary(&app).as_deref(),
        Some("commit three"),
        "the walk stepped over the fixup! onto the first real commit"
    );
}

/// The control: without a `fixup!` on top, the same entry leaves point on
/// the newest commit. Without this, "always select row 1" passes the test
/// above.
#[test]
fn with_no_autosquash_commits_point_stays_on_the_newest() {
    let repo = repo_with_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(0);
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));

    assert_eq!(
        selected_summary(&app).as_deref(),
        Some("commit three"),
        "nothing to skip, so point is on the newest commit"
    );
}

/// **The match is anchored.** magit's regexp is
/// `\`\(squash!\|fixup!\|amend!\)` - a summary that merely *mentions*
/// one is not an autosquash commit and is not walked over.
#[test]
fn a_summary_that_only_mentions_fixup_is_not_skipped() {
    let repo = repo_with_commits();
    std::fs::write(repo.path().join("notes"), "notes\n").unwrap();
    run(repo.path(), &["add", "notes"]);
    run(
        repo.path(),
        &["commit", "-q", "-m", "describe the fixup! convention"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(0);
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));

    assert_eq!(
        selected_summary(&app).as_deref(),
        Some("describe the fixup! convention"),
        "`fixup!` mid-summary is not an autosquash marker"
    );
}

/// **Each row words its own question**, and they are magit's own strings
/// (magit-sequence.el:754, :780, :790, :803). A single shared sentence
/// would tell you a commit is wanted without telling you what picking it
/// does - and all four were one arm plus a `None` fallback while only
/// `r k` reached the selection (#121).
///
/// All four end in a comma, so all four take `magit-log-select`'s
/// appending branch rather than replacing the sentence.
#[test]
fn each_rebase_row_asks_in_its_own_words() {
    let repo = repo_with_commits();
    for (row, wording) in [
        (
            'i',
            "Type . on a commit to rebase it and all commits above it, or q to abort",
        ),
        ('m', "Type . on a commit to edit it, or q to abort"),
        (
            'w',
            "Type . on a commit to reword its message, or q to abort",
        ),
        ('k', "Type . on a commit to remove it, or q to abort"),
    ] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        app.select(0); // no commit at point, so every row reaches the buffer
        driver.press(&mut app, key('r'));
        driver.press(&mut app, key(row));

        assert_eq!(
            header_subject(&app).as_deref(),
            Some(wording),
            "`r {row}` asks in magit's own words for that row"
        );
    }
}

/// **`i`/`m`/`w` run straight away when point is on a commit; `k` asks
/// anyway.** That is `confirm`, the one argument separating the four:
/// `(if (and commit (not confirm)) <run> (magit-log-select ...))`, and
/// only `magit-rebase-remove-commit` passes it non-nil.
#[test]
fn confirm_is_what_decides_whether_a_row_asks_at_all() {
    let repo = repo_with_commits();

    for row in ['i', 'm', 'w'] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        point_on_commit(&mut app, "commit two");
        driver.press(&mut app, key('r'));
        driver.press(&mut app, key(row));
        assert!(
            !is_selecting(&app),
            "`r {row}` acted on the commit at point without asking"
        );
    }

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    point_on_commit(&mut app, "commit two");
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));
    assert_eq!(
        header_subject(&app).as_deref(),
        Some("Type . on a commit to remove it, or q to abort"),
        "`r k` passes `confirm`, so it asks even with a commit at point"
    );
}

/// **When every listed commit is an autosquash commit, point ends on the
/// *oldest*** - magit's `while-let*` moves point as it goes and stops
/// when there is no next sibling, leaving it on the last section it
/// reached (magit-log.el:1818-1823).
///
/// A `find(..).unwrap_or(0)` gives the opposite end, and a review caught
/// exactly that. Nothing else in this file distinguishes them: every
/// other fixture has a real commit to stop on.
#[test]
fn a_log_of_nothing_but_autosquash_commits_ends_on_the_oldest() {
    let repo = init_repo();
    // **Every** listed commit has to be an autosquash one, the fixture's
    // own "initial commit" included. A first cut left that one real, so
    // the walk stopped on it by the ordinary rule and the test passed
    // against the bug.
    run(
        repo.path(),
        &["commit", "-q", "--amend", "-m", "fixup! base"],
    );
    for n in ["one", "two"] {
        std::fs::write(repo.path().join(n), format!("{n}\n")).unwrap();
        run(repo.path(), &["add", n]);
        run(repo.path(), &["commit", "-q", "-m", &format!("fixup! {n}")]);
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(0);
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));

    assert_eq!(
        selected_summary(&app).as_deref(),
        Some("fixup! base"),
        "the walk ran off the end onto the oldest, rather than \
         snapping back to the newest"
    );
}

/// **`[s]elect other` opens on the commit at point in the buffer it
/// returns to, not on the one already pending.**
///
/// `magit-rebase-interactive-assert` *returns nil* for that answer
/// (magit-sequence.el:732), so `magit-rebase-interactive-1`'s
/// `(if (and commit (not confirm)) ...)` falls through to
/// `magit-log-select` with **no** INITIAL - which then reads
/// `magit-commit-at-point` in whatever buffer is current. Passing the
/// pending commit instead would be wagit choosing a starting row magit
/// does not.
#[test]
fn selecting_other_opens_on_point_not_on_the_pending_commit() {
    // A merge in the rebase range, so the assert really asks - without
    // one this row runs straight through and the test proves nothing.
    let repo = repo_with_commits();
    run(repo.path(), &["checkout", "-q", "-b", "side", "HEAD~1"]);
    std::fs::write(repo.path().join("side.txt"), "side\n").unwrap();
    run(repo.path(), &["add", "side.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "on side"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "-m", "merged", "side"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Pick the oldest commit, so the pending commit and the status
    // buffer's point are different rows.
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('k'));
    let oldest = app
        .nodes()
        .iter()
        .rposition(|n| matches!(n, wagit_view::Node::Commit { .. }))
        .expect("a commit row");
    app.select(oldest);
    let pending = selected_summary(&app).expect("a commit");
    driver.press(&mut app, key('.'));

    assert!(
        matches!(
            app.view().modal,
            Some(wagit_view::ModalView::Confirm { .. })
        ),
        "the merge-in-range assert asked, which is what `[s]` answers"
    );
    driver.press(&mut app, key('s'));

    assert!(
        is_selecting(&app),
        "`[s]elect other` reopened the selection"
    );
    assert_ne!(
        selected_summary(&app).as_deref(),
        Some(pending.as_str()),
        "it opened on point in the buffer it returned to, not on the pending commit"
    );
}
