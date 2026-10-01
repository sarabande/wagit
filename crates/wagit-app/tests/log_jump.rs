//! `j` in the log buffer is `magit-log-move-to-revision` (#161).
//!
//! ```elisp
//! (defun magit-log-move-to-revision (commit)
//!   (interactive
//!     (list (magit-completing-read
//!            "In log, jump to"
//!            (magit-list-refnames nil t)
//!            nil 'any nil 'magit-revision-history
//!            (or (and$ (magit-commit-at-point) (magit-rev-fixup-target $))
//!                (magit-get-current-branch)))))
//!   (with-current-buffer
//!       (cond ((derived-mode-p 'magit-log-mode) (current-buffer))
//!             ((and$ (magit-get-mode-buffer 'magit-log-mode)
//!                    (pop-to-buffer-same-window $)))
//!             ((apply #'magit-log-all-branches (magit-log-arguments))))
//!     (unless (magit-log-goto-commit-section (magit-rev-abbrev commit))
//!       (user-error "%s isn't visible in the current log buffer" commit))))
//! ```
//!
//! **`j` is five commands across the buffers, and this is one of them.**
//! Probed with each mode entered in a real buffer: `magit-status-jump` in
//! status, `magit-log-move-to-revision` in log/log-select/reflog/stashes,
//! `magit-jump-to-diffstat-or-diff` in diff/stash, `magit-revision-jump` in
//! the revision buffer, and `magit-status-quick` inherited from
//! `magit-mode-map` in refs/cherry/process.
//!
//! **Two inheritance relations are in play and they disagree**, which is
//! the whole reason this command reaches four buffers but behaves two
//! ways. *Keymap parentage* gives `j` to log-select, reflog and stashes
//! (their maps parent off `magit-log-mode-map`). *Mode derivation*
//! decides which arm of the `cond` fires - and `magit-reflog-mode` derives
//! from `magit-mode`, not `magit-log-mode`. So:
//!
//! - log, log-select: `derived-mode-p` is true, arm 1, point moves here.
//! - reflog, stashes: false, so arm 2 or 3 - `j` **leaves the buffer** for
//!   the log buffer, creating an all-branches one if none exists.
//!
//! Checking only keymap parentage - the lesson of the ticket filed the day
//! before - would have said all four behave alike, which is exactly wrong.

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

/// The open question and the answers it offers.
fn prompt(app: &App) -> Option<(String, Vec<String>, String)> {
    match app.view().modal? {
        ModalView::Input {
            prompt,
            candidates,
            typed,
        } => Some((
            prompt.to_string(),
            candidates
                .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
                .unwrap_or_default(),
            typed.to_string(),
        )),
        _ => None,
    }
}

/// Commit summaries in the showing buffer, in order.
fn summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

/// The summary of the commit row point is on.
fn point_summary(app: &App) -> Option<String> {
    match app.focused_node()? {
        Node::Commit { summary, .. } => Some(summary.clone()),
        _ => None,
    }
}

fn log_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    (app, driver)
}

/// Three commits and a tag, so there is something to jump *to* that point
/// is not already on.
fn repo_with_history() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1"]);
    for n in ["second", "third"] {
        run(repo.path(), &["commit", "-q", "--allow-empty", "-m", n]);
    }
    repo
}

/// `magit-completing-read "In log, jump to" (magit-list-refnames nil t)`:
/// every ref, **plus** the special refnames that exist.
///
/// `include-special` is `t` here, and its list is the closed set
/// `magit-special-refnames` - not the `_HEAD` filename glob that
/// `magit-read-starting-point` uses. The two overlap and are different
/// readers; `HEAD` itself is in this one and cannot be in that one.
#[test]
fn j_in_the_log_buffer_reads_a_revision_over_refs_and_special_names() {
    let repo = repo_with_history();
    let (mut app, mut driver) = log_buffer(repo.path());

    driver.press(&mut app, key('j'));

    let (question, _, typed) = prompt(&app).expect("a picker");
    assert_eq!(question, "In log, jump to");
    // The DEF, and the editor opens holding it - so the candidate list
    // arrives already filtered by it, exactly as magit's minibuffer does.
    assert_eq!(typed, "main", "the DEF is the current branch");

    // Cleared, the whole offered set shows.
    for _ in 0..typed.len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    let (_, candidates, _) = prompt(&app).expect("still open");
    assert!(candidates.contains(&"main".to_string()), "{candidates:?}");
    assert!(candidates.contains(&"v1".to_string()), "the tag too");
    assert!(
        candidates.contains(&"HEAD".to_string()),
        "`include-special` is t: {candidates:?}"
    );
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

/// Clears the prefill, then answers `rev`.
fn answer(driver: &mut TestDriver, app: &mut App, rev: &str) {
    let (_, _, typed) = prompt(app).expect("a picker");
    for _ in 0..typed.chars().count() {
        driver.press(app, Key::new(KeyCode::Backspace));
    }
    type_text(driver, app, rev);
    driver.press(app, Key::new(KeyCode::Enter));
}

/// Arm 1: in a log buffer, point moves to the commit.
#[test]
fn answering_moves_point_to_that_commit() {
    let repo = repo_with_history();
    let (mut app, mut driver) = log_buffer(repo.path());
    assert_eq!(
        summaries(&app),
        vec![
            "third".to_string(),
            "second".to_string(),
            "initial commit".to_string()
        ]
    );
    assert_eq!(
        point_summary(&app).as_deref(),
        Some("third"),
        "newest first"
    );

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "v1");

    assert!(app.view().modal.is_none(), "answered");
    assert_eq!(
        point_summary(&app).as_deref(),
        Some("initial commit"),
        "`v1` tags the first commit, and point is on it"
    );
}

/// `magit-completing-read`'s REQUIRE-MATCH is `'any`, so a revision the
/// list never offered is a valid answer - which is what makes the
/// not-visible case ordinary rather than exotic.
#[test]
fn a_revision_the_list_never_offered_is_still_a_valid_answer() {
    let repo = repo_with_history();
    let (mut app, mut driver) = log_buffer(repo.path());

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "HEAD~2");

    assert_eq!(
        point_summary(&app).as_deref(),
        Some("initial commit"),
        "a raw rev spec resolves and moves point"
    );
}

/// "If the chosen reference or commit isn't being displayed in the current
/// log buffer, then inform the user about that and do nothing else."
///
/// magit's `user-error`, wagit's status row - and **"do nothing else" is
/// literal**: point stays where it was.
#[test]
fn a_commit_the_buffer_does_not_show_informs_and_moves_nothing() {
    let repo = repo_with_history();
    // A commit that exists but is off this branch, so the log cannot show
    // it however far it scrolls.
    run(repo.path(), &["checkout", "-q", "-b", "side", "HEAD~1"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "on side"],
    );
    run(repo.path(), &["checkout", "-q", "main"]);

    let (mut app, mut driver) = log_buffer(repo.path());
    let before = point_summary(&app);

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "side");

    // magit's `user-error "%s isn't visible in the current log buffer"`,
    // which is wagit's status row - the same place every `user-error`
    // lands here.
    match app.view().status {
        wagit_view::StatusLine::Error(text) => assert_eq!(
            text, "side isn't visible in the current log buffer",
            "magit's own wording, naming what was asked for"
        ),
        _ => panic!("expected the complaint on the status row"),
    }
    assert_eq!(point_summary(&app), before, "do nothing else");
    assert!(
        !summaries(&app).contains(&"on side".to_string()),
        "and it really was not on screen"
    );
}

/// The header's subject line.
///
/// **`Header::Log` is not enough to tell the buffers apart**: the reflog
/// buffer renders the same variant (`app/view.rs`), so a
/// `matches!(.., Header::Log { .. })` helper reports true in both and a
/// test asserting "left the reflog" passes before anything is written.
/// The subject is what differs - magit heads the reflog `Reflog for
/// <ref>`.
fn header_subject(app: &App) -> Option<String> {
    match app.view().header {
        wagit_view::Header::Log { subject, .. } => Some(subject.to_string()),
        _ => None,
    }
}

fn showing_reflog(app: &App) -> bool {
    header_subject(app).is_some_and(|s| s.starts_with("Reflog for"))
}

fn showing_log(app: &App) -> bool {
    header_subject(app).is_some_and(|s| !s.starts_with("Reflog for"))
}

/// **Arm 2: from the reflog, `j` leaves the buffer for a parked log.**
///
/// The reflog's map inherits `j` from `magit-log-mode-map`, but
/// `magit-reflog-mode` derives from `magit-mode` - so `derived-mode-p
/// 'magit-log-mode` is false, arm 1 does not fire, and
/// `magit-get-mode-buffer` (called with **no FRAME argument**, so a parked
/// buffer counts) finds the log and `pop-to-buffer-same-window`s it.
#[test]
fn j_in_the_reflog_moves_to_the_parked_log_buffer() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Open the log, then bury it: `Some`, but not showing.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('q'));
    // Now the reflog.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    assert!(showing_reflog(&app), "standing in the reflog");

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "v1");

    assert!(showing_log(&app), "`j` left the reflog for the log buffer");
    assert_eq!(point_summary(&app).as_deref(), Some("initial commit"));
}

/// **Arm 3: with no log buffer at all, `j` creates one - of *all
/// branches*, not the current one.**
///
/// `magit-log-all-branches` passes `("--branches" "--remotes")`, so a
/// commit that no `magit-log-current` would ever show is reachable. That
/// is the observable difference between arm 3 and "just open a log".
#[test]
fn j_with_no_log_buffer_opens_one_over_all_branches() {
    let repo = repo_with_history();
    run(repo.path(), &["checkout", "-q", "-b", "side", "HEAD~1"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "on side"],
    );
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // Straight to the reflog - no log buffer has ever been opened.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "side");

    assert!(showing_log(&app), "a log buffer was created");
    assert!(
        summaries(&app).contains(&"on side".to_string()),
        "and it is an all-branches log, so the side commit is in it: {:?}",
        summaries(&app)
    );
    assert_eq!(
        point_summary(&app).as_deref(),
        Some("on side"),
        "with point on what was asked for"
    );
}

/// `j` in the status buffer is still `magit-status-jump` - its own map
/// binds it, so the log family's inheritance never reaches there.
#[test]
fn j_in_the_status_buffer_still_opens_the_jump_popup() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('j'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "the jump-to-section popup, not a revision prompt"
    );
}

/// The DEF is **not the commit at point** - it is
/// `(or (and$ (magit-commit-at-point) (magit-rev-fixup-target $))
/// (magit-get-current-branch))`.
///
/// `magit-rev-fixup-target` answers nil for an ordinary commit, so the
/// `and$` collapses and the default is the current *branch*. Only on a
/// `squash!`/`fixup!`/`amend!` commit is it a commit - and then it is the
/// commit being fixed up, resolved through git's own
/// `<rev>^{/^<subject>}`, not the fixup itself.
#[test]
fn the_default_is_the_fixup_target_on_a_fixup_row_and_the_branch_otherwise() {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "Add the widget"],
    );
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "unrelated"],
    );
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "fixup! Add the widget",
        ],
    );
    let target = String::from_utf8(
        std::process::Command::new("git")
            .args(["rev-parse", "--short", "HEAD^{/^Add the widget}"])
            .current_dir(repo.path())
            .output()
            .expect("git")
            .stdout,
    )
    .expect("utf8");
    let target = target.trim().to_string();

    let (mut app, mut driver) = log_buffer(repo.path());
    // Point opens on the newest commit, which is the `fixup!` one.
    assert_eq!(
        point_summary(&app).as_deref(),
        Some("fixup! Add the widget")
    );

    driver.press(&mut app, key('j'));
    let (_, _, typed) = prompt(&app).expect("a picker");
    // **Equality, not a two-way prefix hedge.** The first version of this
    // wrote `typed.starts_with(&target) || target.starts_with(&typed)`,
    // which is satisfied by an *empty* prefill - `target.starts_with("")`
    // is true - so a mutation dropping the default entirely survived it.
    // magit returns `%h` here, so wagit does too and the value is exact.
    assert_eq!(
        typed, target,
        "the commit being fixed up, abbreviated as magit abbreviates it - \
         not the fixup itself and not the branch"
    );
    driver.press(&mut app, Key::new(KeyCode::Esc));

    // An ordinary row: the `and$` collapses, so the branch.
    driver.press(&mut app, key('n'));
    assert_eq!(point_summary(&app).as_deref(), Some("unrelated"));
    driver.press(&mut app, key('j'));
    let (_, _, typed) = prompt(&app).expect("a picker");
    assert_eq!(typed, "main", "an ordinary commit gives the current branch");
}

/// **Arm 2 is not arm 3, and only a *restricted* parked buffer tells them
/// apart.**
///
/// Both arms end with a log buffer showing, so a test that merely asserts
/// "a log is showing" passes under either - mutation-confirmed: breaking
/// arm 2 so it falls through to arm 3 survived every other test here.
///
/// The difference is *which* log. Arm 2 takes the buffer you already had,
/// with its own arguments; arm 3 builds a fresh all-branches one. So park
/// a log limited to a single commit and jump to an older one: arm 2
/// switches to it and reports the commit is not visible, where arm 3 would
/// have built a buffer that shows it.
#[test]
fn arm_two_reuses_the_parked_buffers_own_arguments_rather_than_rebuilding() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // A log showing exactly one commit, then parked.
    app.open_log_with(
        wagit_domain::types::LogArgs {
            limit: Some(1),
            ..wagit_domain::types::LogArgs::default()
        },
        false,
    )
    .expect("open the log");
    assert_eq!(summaries(&app), vec!["third".to_string()]);
    driver.press(&mut app, key('q'));

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    assert!(showing_reflog(&app), "standing in the reflog");

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "v1");

    assert!(showing_log(&app), "arm 2 switched to the parked buffer");
    assert_eq!(
        summaries(&app),
        vec!["third".to_string()],
        "its own `-n1`, not a fresh all-branches log"
    );
    match app.view().status {
        wagit_view::StatusLine::Error(text) => assert_eq!(
            text, "v1 isn't visible in the current log buffer",
            "and the complaint is about the buffer you were taken to"
        ),
        _ => panic!("expected the complaint"),
    }
}

/// Arm 3's arguments are `(magit-log-arguments)`, **not the mode
/// defaults** - so a session default written by `L … s` is honoured by
/// the log this creates.
///
/// Clauses 1 and 2 of `magit-log--get-value` collapse here by
/// construction: this arm is only reached when no log buffer exists, so
/// there is neither a showing nor a displayed one to read. Clause 3 is
/// what is live, and it was being dropped.
#[test]
fn arm_three_honours_the_session_log_arguments() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // `L` over a log buffer, `-n` set to 1, then `s` - clause 3's write.
    app.open_log_with(
        wagit_domain::types::LogArgs {
            limit: Some(1),
            ..wagit_domain::types::LogArgs::default()
        },
        false,
    )
    .expect("open the log");
    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('q'));

    // Drop the buffer so arm 3 is the one that fires, then jump from the
    // reflog. Re-pointing the session at the same repository is the only
    // route to "no log buffer" once one has been opened - and the session
    // default survives it, being on the symbol's plist in magit.
    app.reopen(Box::new(Repository::open(repo.path()).expect("open")))
        .expect("reopen");
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "main");

    assert!(showing_log(&app), "arm 3 built one");
    assert_eq!(
        summaries(&app),
        vec!["third".to_string()],
        "with the session's own `-n1`, not the mode default's 256"
    );
}

/// The DEF fires in the **reflog** too, which is where a first cut got it
/// wrong.
///
/// `magit-commit-at-point` answers on a reflog row - magit makes each one
/// a `commit` section - so `magit-rev-fixup-target` runs there as much as
/// in the log. Reading the *row's* summary would not do: a reflog row's
/// text is what is left of `%gs` after the action column is split off, so
/// `reset: moving to HEAD~1` reads as a subject that is not one. magit
/// asks git (`magit-rev-format "%s"`), and so does wagit.
#[test]
fn the_fixup_default_fires_in_the_reflog_as_well() {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "Add the widget"],
    );
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "fixup! Add the widget",
        ],
    );
    let target = String::from_utf8(
        std::process::Command::new("git")
            .args([
                "log",
                "--no-walk",
                "--format=%h",
                "HEAD^{/^Add the widget}",
                "--",
            ])
            .current_dir(repo.path())
            .output()
            .expect("git")
            .stdout,
    )
    .expect("utf8")
    .trim()
    .to_string();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    assert!(showing_reflog(&app), "in the reflog");

    driver.press(&mut app, key('j'));
    let (_, _, typed) = prompt(&app).expect("a picker");
    assert_eq!(
        typed, target,
        "the commit the newest reflog entry's commit fixes up"
    );
}

/// **The buffer switch happens before the revision resolves**, which is
/// magit's order: `with-current-buffer (cond ...)` runs the whole `cond`
/// first, and `magit-rev-abbrev` is evaluated inside it.
///
/// So a revision that does not resolve still moves you - and in arm 3
/// still *creates* a log buffer. Tidier code would resolve first and leave
/// you where you were; that is not what magit does, and the difference is
/// observable on a typo.
#[test]
fn an_unresolvable_revision_still_takes_you_to_the_log_buffer() {
    let repo = repo_with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('r'));
    assert!(showing_reflog(&app), "in the reflog");

    driver.press(&mut app, key('j'));
    answer(&mut driver, &mut app, "no-such-revision");

    assert!(
        showing_log(&app),
        "arm 3 ran before the rev was resolved, as magit's does"
    );
}
