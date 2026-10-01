//! `r i`/`r m`/`r w`/`r k` - the four rows that were dimmed because they
//! rewrite the rebase todo.
//!
//! ```elisp
//! (magit-rebase-interactive-1 commit args MESSAGE
//!   &optional editor delay-edit-confirm noassert confirm exact)
//! ```
//!
//! What separates them here is the last two arguments. `editor` decides
//! whether the todo is rewritten (`m`/`w`/`k`) or handed over (`i`), and
//! `confirm` decides whether the row asks which commit even when point is
//! on one - which only `k` does, because dropping a commit is the one of
//! the four that cannot be undone by finishing the rebase.
//!
//! Whether git then does the right thing is answered a layer down, in
//! `wagit-git/tests/rebase_todo.rs`: the rewriter this layer names is
//! wagit's own binary, which under `cargo test` is the test harness, so an
//! app test can prove which invocation a row *builds* but not what it does.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::driver::{Driver, DryRunner, Ran, SyncRunner};
use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;
use wagit_view::{ModalView, StatusLine};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let Some(ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

/// Whether `magit-log-select`'s buffer is showing - what `k` opens now
/// that the selection is a buffer rather than a picker (#121).
fn selecting(app: &App) -> bool {
    // Every row words its own question (`magit-log-select`'s MSG), so the
    // shared part is the abort clause the comma branch appends.
    matches!(
        app.view().header,
        wagit_view::Header::Log { subject } if subject.starts_with("Type . on a commit")
    )
}

/// The candidates the open picker offers, or `None` when no question was
/// asked at all.
fn picker(app: &App) -> Option<Vec<String>> {
    match app.view().modal {
        Some(ModalView::Input {
            candidates: Some(list),
            ..
        }) => Some(list.matches.iter().map(|m| m.to_string()).collect()),
        _ => None,
    }
}

fn commit(repo: &std::path::Path, name: &str) {
    std::fs::write(repo.join(format!("{name}.txt")), format!("{name}\n")).expect("write");
    run(repo, &["add", "."]);
    run(repo, &["commit", "-q", "-m", name]);
}

/// Three commits past the fixture's own, so the status buffer has "Recent
/// commits" rows to stand on.
fn with_history() -> tempfile::TempDir {
    let repo = init_repo();
    for name in ["one", "two", "three"] {
        commit(repo.path(), name);
    }
    repo
}

/// Moves point onto the first commit row of the status buffer.
fn to_commit<R: SyncRunner>(driver: &mut Driver<R>, app: &mut App) {
    for _ in 0..60 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            return;
        }
        driver.press(app, key('n'));
    }
    panic!("no commit row in the status buffer");
}

/// The `[Rebase]` group's four rewriting rows, which were dim.
#[test]
fn the_four_rows_that_rewrite_the_todo_run_now() {
    let repo = with_history();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();

    let live: Vec<_> = rows(&app)
        .into_iter()
        .filter(|(k, ..)| ["i", "m", "w", "k"].contains(k))
        .collect();
    assert_eq!(
        live,
        vec![
            ("i", "interactively".to_string(), true),
            ("m", "to modify a commit".to_string(), true),
            ("w", "to reword a commit".to_string(), true),
            ("k", "to remove a commit".to_string(), true),
        ]
    );
}

/// `magit-rebase-interactive-1`'s `confirm` argument, which only
/// `magit-rebase-remove-commit` passes: it takes the `magit-log-select`
/// branch unconditionally, where the other three reach it only with no
/// commit at point.
#[test]
fn only_removing_asks_which_commit_when_point_is_already_on_one() {
    let repo = with_history();

    for row in ['i', 'm', 'w'] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        to_commit(&mut driver, &mut app);
        app.open_rebase_transient();
        driver.press(&mut app, key(row));
        assert_eq!(picker(&app), None, "`{row}` should ask nothing");
    }

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('k'));
    // It asks through `magit-log-select`'s *buffer* now, not a picker
    // (#121) - the question is the same one, `confirm` being non-nil for
    // this row alone, and only how it is put has changed.
    assert!(selecting(&app), "`k` confirms even with a commit at point");
    assert!(
        picker(&app).is_none(),
        "and does it as a buffer, not the single-select picker"
    );
}

/// The other half of the same rule: with point on nothing in particular,
/// all four ask - magit's `(if (and commit (not confirm)) <run> <select>)`
/// falling through on the first half rather than the second.
#[test]
fn every_row_asks_when_point_is_on_no_commit() {
    let repo = with_history();

    // All four ask through `magit-log-select`'s buffer now (#121, #122);
    // the picker they used to open is gone.
    for row in ['i', 'm', 'w', 'k'] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        app.open_rebase_transient();
        driver.press(&mut app, key(row));
        assert!(selecting(&app), "`{row}` should have asked which commit");
        assert!(
            picker(&app).is_none(),
            "`{row}` asks as a buffer, not the single-select picker"
        );
    }
}

/// **Which slot a row hands itself back through, and why the four differ.**
/// `edit` and `noop` stop or drop a commit and need no message written, so
/// they are ordinary worker jobs with `GIT_EDITOR=true` still pinned.
/// `reword` exists to open a message editor, and `i` hands over the todo
/// itself - both need the screen.
#[test]
fn only_the_rows_that_open_an_editor_take_the_terminal() {
    let repo = with_history();

    for (row, wants_terminal) in [('m', false), ('k', false), ('w', true), ('i', true)] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        to_commit(&mut driver, &mut app);
        app.open_rebase_transient();
        driver.press(&mut app, key(row));
        // `k` asks first; answering is what produces the job. It asks
        // through the selection buffer now, where `.` picks (#121), and
        // the other three through the picker, where Enter submits.
        if selecting(&app) {
            driver.press(&mut app, key('.'));
        } else if picker(&app).is_some() {
            driver.press(&mut app, Key::new(KeyCode::Enter));
        }

        assert_eq!(
            matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
            wants_terminal,
            "`{row}` in the wrong slot"
        );
        assert_eq!(
            matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
            !wants_terminal,
            "`{row}` in the wrong slot"
        );
    }
}

/// While a rebase is under way the whole `[Rebase]` group is gone -
/// `:if-not magit-rebase-in-progress-p`, the same shape the popup's
/// switches already take.
#[test]
fn the_rewriting_rows_are_gone_mid_rebase() {
    let repo = with_history();
    run(repo.path(), &["checkout", "-q", "-b", "side", "HEAD~2"]);
    std::fs::write(repo.path().join("two.txt"), "conflicting\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "conflicts"]);
    let out = std::process::Command::new("git")
        .args(["rebase", "main"])
        .current_dir(repo.path())
        .env("GIT_EDITOR", "true")
        .output()
        .expect("rebase");
    assert!(!out.status.success(), "the rebase should have stopped");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();

    assert!(
        !rows(&app)
            .iter()
            .any(|(k, help, _)| *k == "m" && help == "to modify a commit"),
        "no todo to rewrite while one is already running"
    );
}

// -- `magit-rebase-interactive-assert` ------------------------------------

/// The confirmation on screen, or `None` when nothing is being asked.
fn asking(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => Some(prompt.to_string()),
        _ => None,
    }
}

/// A merge inside the range about to be replayed, and a commit below it to
/// rebase from.
fn with_a_merge() -> tempfile::TempDir {
    let repo = with_history();
    run(repo.path(), &["checkout", "-q", "-b", "side", "HEAD~1"]);
    commit(repo.path(), "on side");
    run(repo.path(), &["checkout", "-q", "main"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "-m", "merged", "side"],
    );
    repo
}

/// `(magit-git-lines "rev-list" "--merges" (concat since "..HEAD"))` -
/// magit's own three-way question, asked before git is run.
#[test]
fn a_merge_in_the_rebase_range_is_asked_about_before_anything_runs() {
    let repo = with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('m'));

    assert_eq!(
        asking(&app).as_deref(),
        Some("Proceed despite merge in rebase range? [c]ontinue, [s]elect other, or [a]bort"),
        "magit's wording and its three answers"
    );
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "and nothing has run yet"
    );
    assert!(!matches!(
        driver.runner().ran().last(),
        Some(Ran::Terminal(_))
    ));
}

/// Records routing and runs nothing. These two tests discarded their jobs
/// outright before the driver existed; running a reword for real hands the
/// terminal to an editor that never returns under `cargo test`.
fn dry_driver() -> Driver<DryRunner> {
    Driver::new(DryRunner::new())
}

/// `(?c "[c]ontinue" since)` - the rebase goes ahead with the commit it
/// already had.
#[test]
fn continuing_past_the_merge_starts_the_rebase() {
    let repo = with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('c'));

    assert_eq!(asking(&app), None, "the question is done with");
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "and `m` is a worker row"
    );
}

/// `(?a "[a]bort" (user-error "Quit"))`. An *offered* answer, not the
/// modal's cancel key: `Modal::Confirm` ignores anything it was not given,
/// so without its own tag `a` would sit there doing nothing.
#[test]
fn aborting_the_merge_question_quits_in_magits_words() {
    let repo = with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));

    assert_eq!(asking(&app), None, "the modal closed");
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "and nothing ran"
    );
    match app.view().status {
        StatusLine::Error(text) => assert_eq!(
            text, "Quit",
            "magit raises `user-error`, so this reads as an error rather \
             than a silent close"
        ),
        _ => panic!("expected magit's `Quit` in the status row"),
    }
}

/// `(?s "[s]elect other" nil)` - back to the same **selection buffer**
/// the row itself opens, and the question starts again against whatever
/// is chosen there. `magit-rebase-interactive-1` re-enters itself with a
/// nil commit, so magit lands in the buffer it opened the first time.
#[test]
fn selecting_another_commit_reopens_the_selection() {
    let repo = with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('s'));

    assert!(selecting(&app), "the commits to choose between again");
    assert!(
        picker(&app).is_none(),
        "as the buffer, not a second notion of the same question"
    );
    assert!(!matches!(
        driver.runner().ran().last(),
        Some(Ran::Background(_))
    ));
}

/// A repository whose `origin/master` already holds the commit, which is
/// the whole of `magit-list-publishing-branches` at magit's default
/// `magit-published-branches`.
/// Both handles are returned, and both have to be held: the bare remote
/// must outlive the test, and `mem::forget`ing it - which is what this did
/// first - buys that by leaking the directory for the run's whole life.
fn published() -> (tempfile::TempDir, tempfile::TempDir) {
    let repo = with_history();
    let remote = publish(repo.path());
    (repo, remote)
}

/// Pushes `main` to a fresh bare `origin/master` and hands the remote's
/// handle back, which the caller has to hold for as long as the repo.
fn publish(repo: &std::path::Path) -> tempfile::TempDir {
    let remote = tempfile::TempDir::new().expect("bare");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo,
        &["remote", "add", "origin", &remote.path().to_string_lossy()],
    );
    run(repo, &["push", "-q", "origin", "main:master"]);
    remote
}

/// Both facts at once, which is the only way to see the two questions in
/// one invocation.
fn published_with_a_merge() -> (tempfile::TempDir, tempfile::TempDir) {
    let repo = with_a_merge();
    let remote = publish(repo.path());
    (repo, remote)
}

/// `w` passes no `delay-edit-confirm`, so it asks as soon as the commit
/// has been published at all.
#[test]
fn rewording_a_published_commit_asks_first() {
    let (repo, _remote) = published();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('w'));

    assert_eq!(
        asking(&app).as_deref(),
        Some(
            "Some of these commits have already been published to origin/master. \
             Do you really want to modify them?"
        ),
        "magit's own wording, with the branch named"
    );
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "nothing has run yet"
    );
}

/// **`delay-edit-confirm`, which `i` and `m` pass and `w` and `k` do
/// not.** Magit's own comment: you may have stopped at a published commit
/// merely to add new commits *after* it, which modifies nothing published.
/// Point is on `origin/master`'s own tip here, so `m` goes straight
/// through where `w` above did not.
#[test]
fn modifying_the_published_tip_does_not_ask_because_nothing_is_modified_yet() {
    let (repo, _remote) = published();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('m'));

    assert_eq!(asking(&app), None, "`m` delays the confirmation");
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "it went straight to the rebase"
    );
}

// -- `r r`, `magit-rebase-continue`'s preamble ----------------------------

/// A conflicted rebase of a *published* branch, stopped mid-flight. That
/// is the only state `r r`'s own assert can be reached from: it needs
/// `.git/rebase-merge` to exist and its `orig-head` to be published.
fn mid_rebase_of_published() -> (tempfile::TempDir, tempfile::TempDir) {
    let (repo, remote) = published();
    stop_a_conflicted_rebase(repo.path());
    (repo, remote)
}

/// Stops a rebase of `main` on a conflict, leaving `.git/rebase-merge`
/// behind with `main`'s published tip as its `orig-head`. Split out so the
/// memo tests can reach the same state on a repository they have already
/// driven the popup against.
fn stop_a_conflicted_rebase(repo: &std::path::Path) {
    run(repo, &["checkout", "-q", "-b", "side", "HEAD~2"]);
    std::fs::write(repo.join("two.txt"), "conflicting\n").expect("write");
    run(repo, &["add", "."]);
    run(repo, &["commit", "-q", "-m", "conflicts"]);
    run(repo, &["checkout", "-q", "main"]);
    let out = std::process::Command::new("git")
        .args(["rebase", "side"])
        .current_dir(repo)
        .env("GIT_EDITOR", "true")
        .output()
        .expect("rebase");
    assert!(!out.status.success(), "the rebase should have stopped");
}

/// `((magit-anything-unstaged-p t) (user-error "Cannot continue rebase
/// with unstaged changes"))` - an arm of the `cond`, so it wins outright.
///
/// A conflict leaves the path on both sides of the status read, so the
/// unresolved state *is* the unstaged one; this is what `r r` meets when
/// pressed too early. Asserted on the status row and on no job being
/// handed out, because a refusal that still ran `--continue` would look
/// the same from the worktree.
#[test]
fn continuing_with_unstaged_changes_is_refused_in_magits_words() {
    let (repo, _remote) = mid_rebase_of_published();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('r'));

    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "the refusal happens before any git runs"
    );
    match app.view().status {
        StatusLine::Error(text) => assert_eq!(text, "Cannot continue rebase with unstaged changes"),
        _ => panic!("expected magit's refusal in the status row"),
    }
}

/// The whole `when`: nothing unstaged, something staged, `.git/rebase-merge`
/// there, and the orig-head already on `origin/master`.
///
/// Singular wording, and a different question from the four rows' plural
/// one - `magit-commit-amend-assert`, not `magit-rebase-interactive-assert`.
#[test]
fn continuing_over_a_published_commit_asks_first() {
    let (repo, _remote) = mid_rebase_of_published();
    run(repo.path(), &["add", "two.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('r'));

    assert_eq!(
        asking(&app).as_deref(),
        Some(
            "This commit has already been published to origin/master. Do you really want to modify it?"
        ),
        "magit's own wording, singular where the rewriting rows are plural"
    );
    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "and nothing runs while the question is up"
    );
}

/// Answering it runs `--continue`, and there is no second question behind
/// it - unlike the rewriting rows' ladder.
#[test]
fn answering_the_amend_question_continues() {
    let (repo, _remote) = mid_rebase_of_published();
    run(repo.path(), &["add", "two.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_rebase_transient();
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('y'));

    assert_eq!(asking(&app), None, "nothing left to ask");
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "the rebase resumed"
    );
}

/// `(not (member (magit-toplevel) magit--rebase-public-edit-confirmed))` -
/// the memo `magit-rebase-interactive-assert` sets when its *own*
/// published question is answered, read here so the same repository is not
/// asked twice about the same rebase.
///
/// Driven through the popup rather than by setting the flag, since what is
/// being pinned is that the two asserts are wired to each other at all.
#[test]
fn a_published_question_already_answered_is_not_asked_again_by_continue() {
    let (repo, _remote) = published();
    let mut app = new_app(repo.path());
    let mut driver = dry_driver();
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('w'));
    assert!(asking(&app).is_some(), "the rewriting row asked first");
    driver.press(&mut app, key('y'));

    // Now a rebase of that same published branch stops, with the conflict
    // resolved and staged - every guard the assert has, passed.
    stop_a_conflicted_rebase(repo.path());
    run(repo.path(), &["add", "two.txt"]);

    app.open_rebase_transient();
    driver.press(&mut app, key('r'));

    assert_eq!(
        asking(&app),
        None,
        "this repository answered the published question already"
    );
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "so it continues straight away"
    );
}

/// The other half of the memo, and the half no mutation could see until
/// this test existed: `magit-rebase-interactive-assert` opens by
/// *deleting* the worktree from the list, so a later invocation owes the
/// question again however the previous one ended.
///
/// The intervening row has to be one that asks *nothing*, or it would just
/// set the memo again and prove nothing. `m` on the published tip is that
/// row - `delay-edit-confirm`, pinned by
/// `modifying_the_published_tip_does_not_ask_because_nothing_is_modified_yet`
/// above - and its job is dropped rather than run, so the repository is
/// where the previous step left it.
#[test]
fn a_later_rebase_invocation_re_arms_the_question_for_continue() {
    let (repo, _remote) = published();
    let mut app = new_app(repo.path());
    let mut driver = dry_driver();
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('y'));

    // A second invocation, which asks nothing - and clears the memo.
    app.open_rebase_transient();
    driver.press(&mut app, key('m'));
    assert_eq!(asking(&app), None, "`m` on the tip asks nothing");

    stop_a_conflicted_rebase(repo.path());
    run(repo.path(), &["add", "two.txt"]);

    app.open_rebase_transient();
    driver.press(&mut app, key('r'));

    assert_eq!(
        asking(&app).as_deref(),
        Some(
            "This commit has already been published to origin/master. Do you really want to modify it?"
        ),
        "the later invocation re-armed it, so `r r` asks its own question"
    );
}

/// **Both questions, one invocation, magit's order.** Published first
/// (`when` ...), the merge one after (`if` ...), and each `settled` flag
/// is what stops the answered one being asked again on re-entry.
///
/// No test reached both before, so the ordering and both flags were
/// unpinned: a version that asked the merge question first, or reopened
/// the published one forever, passed everything.
#[test]
fn both_questions_are_asked_once_each_in_magits_order() {
    let (repo, _remote) = published_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('w'));

    assert_eq!(
        asking(&app).as_deref(),
        Some(
            "Some of these commits have already been published to origin/master. \
             Do you really want to modify them?"
        ),
        "the published question comes first"
    );
    driver.press(&mut app, key('y'));

    assert_eq!(
        asking(&app).as_deref(),
        Some("Proceed despite merge in rebase range? [c]ontinue, [s]elect other, or [a]bort"),
        "then the merge one, rather than the published one again"
    );
    driver.press(&mut app, key('c'));

    assert_eq!(asking(&app), None, "and neither is asked twice");
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "`w` opens a message editor, so it goes out through the terminal"
    );
}

/// The commit `[s]elect other` comes back with starts the assert over.
/// Nothing else reaches that path: `selecting_another_commit_reopens_the_selection`
/// stops at the buffer.
#[test]
fn the_commit_chosen_from_the_selection_is_asked_about_again() {
    let repo = with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app);
    app.open_rebase_transient();
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('s'));
    assert!(selecting(&app), "the selection opened");

    driver.press(&mut app, key('.'));

    assert!(!selecting(&app), "the selection is answered and closed");
    assert_eq!(
        asking(&app).as_deref(),
        Some("Proceed despite merge in rebase range? [c]ontinue, [s]elect other, or [a]bort"),
        "and the assert runs again against what came back"
    );
}
