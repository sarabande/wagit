//! `l o`, `magit-log-other`, and the default it reads with.
//!
//! ```elisp
//! (defun magit-log-other (revs args files)
//!   (interactive (magit-log-read-args t nil))
//!   ...)
//! ```
//!
//! whose reader hands `magit-completing-read` the DEF
//! `(or (magit-branch-or-commit-at-point) (magit-get-previous-branch))`.
//! Both halves were out of reach until `Step` could see the popup's `Ctx`
//! (#47): the first needs what the popup was opened *on*, and filling in
//! only the second would have put the *wrong* rev in the editor in exactly
//! the case where the first applies.
//!
//! `magit-get-previous-branch` walks `@{-1}`, `@{-2}`, ... until one
//! resolves to a branch that still exists and differs from the current
//! one.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

/// What the editor opens holding.
fn typed(app: &App) -> String {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => typed.to_string(),
        _ => panic!("no input modal open"),
    }
}

/// Moves point onto the `nth` commit row of the status buffer, under
/// "Recent commits" - newest first, as the section lists them.
fn to_commit(driver: &mut TestDriver, app: &mut App, nth: usize) {
    let mut seen = 0;
    for _ in 0..60 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            if seen == nth {
                return;
            }
            seen += 1;
        }
        driver.press(app, key('n'));
    }
    panic!("no commit row {nth} in the status buffer");
}

fn typed_after_log_other(
    driver: &mut TestDriver,
    app: &mut App,
    _repo: &std::path::Path,
) -> String {
    driver.press(app, key('l'));
    driver.press(app, key('o'));
    typed(app)
}

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn commit(repo: &std::path::Path, name: &str) {
    std::fs::write(repo.join(format!("{name}.txt")), format!("{name}\n")).expect("write");
    run(repo, &["add", "."]);
    run(repo, &["commit", "-q", "-m", name]);
}

/// The first half of the DEF, and the step magit applies to it.
///
/// `magit-branch-or-commit-at-point`'s `commit` arm is `(or
/// (magit-name-branch rev) rev)`, so a commit that *is* a branch's tip is
/// offered by that branch's name rather than as a hash - and only a commit
/// no branch points at comes through as one.
#[test]
fn log_other_names_the_branch_when_the_commit_at_point_is_its_tip() {
    let repo = init_repo();
    commit(repo.path(), "second");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app, 0);

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));

    assert_eq!(
        typed(&app),
        "main",
        "`magit-name-branch` names the tip rather than spelling out its hash"
    );
}

/// The same arm's other outcome: nothing points at this one, so
/// `magit-name-branch` returns nil and the revision itself is offered.
#[test]
fn log_other_offers_the_revision_when_no_branch_points_at_it() {
    let repo = init_repo();
    commit(repo.path(), "second");
    let older = git(repo.path(), &["rev-parse", "HEAD~1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app, 1);

    let offered = typed_after_log_other(&mut driver, &mut app, repo.path());
    assert!(
        !offered.is_empty() && older.starts_with(&offered),
        "the commit under point, as a revision: {offered:?} vs {older}"
    );
}

/// The second half, reached only when the first finds nothing.
/// `magit-get-previous-branch` reads `@{-1}`: the branch checked out
/// before this one, provided it still exists and is not the current one.
#[test]
fn log_other_falls_back_to_the_previously_checked_out_branch() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    commit(repo.path(), "on topic");
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    // Point left on the status buffer's first row, which is no commit.
    assert!(!matches!(app.focused_node(), Some(Node::Commit { .. })));

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));

    assert_eq!(
        typed(&app),
        "topic",
        "`@{{-1}}` - the branch checked out before this one"
    );
}

/// **A deleted branch ends the walk; it is not skipped past.** The
/// docstring says "still exists", which reads like a skip - but the check
/// is git's own: `magit-rev-verify "@{-1}"` fails outright once the branch
/// that entry names is gone (`fatal: ambiguous argument '@{-1}'`), the
/// `cond` falls through, and the `while` exits with `prev` nil. So the
/// reader offers nothing rather than reaching further back.
#[test]
fn a_deleted_previous_branch_ends_the_walk_rather_than_being_skipped() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "keeper"]);
    commit(repo.path(), "on keeper");
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["checkout", "-q", "-b", "goner"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["branch", "-D", "goner"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));

    assert_eq!(
        typed(&app),
        "",
        "`@{{-1}}` names `goner`, which git can no longer resolve - so the \
         walk stops there and never reaches `keeper` behind it"
    );
}

/// The `or`'s ordering, which is the whole reason neither half could be
/// filled in alone: with both available, what is at point wins. Filling in
/// only the previous branch would put the wrong rev in the editor in
/// exactly this case.
#[test]
fn the_commit_at_point_beats_the_previous_branch() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    commit(repo.path(), "on topic");
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app, 0);
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));

    assert_eq!(
        typed(&app),
        "main",
        "`topic` is what `magit-get-previous-branch` would have said, and \
         the at-point half comes first"
    );
}

/// The guard that keeps the walk going past the branch you are already on:
/// `(equal prev current)`.
///
/// Reaching it takes a detached checkout. `magit-rev-branch` runs on the
/// *resolved commit*, not on the `@{-N}` spec, so detaching at `main`'s tip
/// and coming back leaves `@{-1}` resolving to a commit `name-rev` calls
/// `main` - the branch we are standing on. Without the guard that is what
/// the editor would open holding, which is what plain `l l` already does.
#[test]
fn the_previous_branch_walks_past_the_branch_already_checked_out() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "--detach"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));

    assert_eq!(
        typed(&app),
        "",
        "every entry in this reflog resolves to `main`, so the walk finds \
         nothing to offer rather than offering the current branch"
    );
}

/// **The refs buffer's detached-HEAD row is a `Node::Ref` carrying no
/// name**, since a detached HEAD is no branch - `local.name` is nil there
/// and the row is built with `unwrap_or_default()`. So the branch arm of
/// `magit-branch-or-commit-at-point` has nothing to answer with, and the
/// DEF falls through to the previous branch behind it.
///
/// Without `ref_name_at_point`'s emptiness check the reader offers `""`
/// instead: a `Some` that beats the fallback and puts nothing in the
/// editor. The guard survived its own removal with the whole suite green
/// until this test existed.
#[test]
fn the_detached_head_row_names_no_branch_so_the_previous_one_is_offered() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "--detach", "HEAD"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('n'));
    assert!(
        matches!(app.focused_node(), Some(Node::Ref { name, .. }) if name.is_empty()),
        "expected the detached-HEAD row, got {:?}",
        app.focused_node()
    );

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));

    assert_eq!(
        typed(&app),
        "main",
        "the branch HEAD was detached from, not an empty name off the row"
    );
}
