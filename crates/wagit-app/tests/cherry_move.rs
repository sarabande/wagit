//! `A h`/`A d`/`A n`/`A s` - the cherry-move family.
//!
//! Four argument sets over one function, `magit--cherry-move`:
//!
//! ```text
//! row         src                    dst                  start-point  checkout-dst
//! h Harvest   the containing branch  the current branch   -            t
//! d Donate    current (or HEAD)      an existing branch   -            nil
//! n Spinout   current                a new branch         read         nil
//! s Spinoff   current                a new branch         read         t
//! ```
//!
//! The sequence is the same for all four: create `dst` if it is not a
//! branch, check it out unless it already is the current one, cherry-pick,
//! then - for every row that has a `src` - remove the commits from `src`.
//!
//! **The ticket said "Harvest stops here"; the source says otherwise.**
//! `magit--cherry-move`'s early exit is `(if (not src) ...)`, and harvest
//! passes `src` - it is nil only in the degenerate case where *no branch
//! contains the commit*, so there is nothing to remove it from. Harvest's
//! own docstring is explicit: "Remove the COMMITS from BRANCH and stay on
//! the current branch."
//!
//! Removal takes one of two shapes, and which one is not a preference:
//!
//! * the commit **is** `src`'s tip - `update-ref -m "reset: moving to
//!   <keep>" refs/heads/<src> <keep> <tip>`, a compare-and-swap, hence the
//!   old value;
//! * otherwise - a rebase that drops it. Magit drives `rebase -i` with a
//!   perl-filtered `GIT_SEQUENCE_EDITOR`; `rebase --onto <keep> <tip>` is
//!   the same edit without an editor, which is why these rows are portable
//!   at all (#25).
//!
//! `keep` is `<first commit>^` and `tip` is the last. wagit has no region,
//! so "the commits" is always one and the two collapse to `<rev>^`/`<rev>`.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use std::ops::Not;
use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

use wagit_view::{ModalView, StatusLine};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn enter() -> Key {
    Key::new(KeyCode::Enter)
}

/// Type an answer into the open editor and accept it. The editor may open
/// prefilled (a starting point defaults), so clear it first.
fn answer(driver: &mut TestDriver, app: &mut App, text: &str) {
    while typed(app).is_some_and(|t| !t.is_empty()) {
        driver.press(app, Key::new(KeyCode::Backspace));
    }
    for c in text.chars() {
        driver.press(app, key(c));
    }
    driver.press(app, enter());
}

fn prompt_text(app: &App) -> String {
    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) => prompt
            .trim_end_matches(" (enter to confirm, esc to cancel):")
            .to_string(),
        _ => panic!("no input modal"),
    }
}

fn typed(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
        _ => None,
    }
}

fn action_rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let Some(ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// The subject lines a ref carries, newest first.
fn log(cwd: &std::path::Path, rev: &str) -> Vec<String> {
    git(cwd, &["log", "--format=%s", rev])
        .lines()
        .map(str::to_string)
        .collect()
}

fn head(cwd: &std::path::Path) -> String {
    git(cwd, &["rev-parse", "--abbrev-ref", "HEAD"])
}

fn commit(repo: &std::path::Path, name: &str) {
    std::fs::write(repo.join(format!("{name}.txt")), format!("{name}\n")).expect("write");
    run(repo, &["add", "."]);
    run(repo, &["commit", "-q", "-m", name]);
}

/// `main` at "initial commit", `topic` one commit further on. The commit
/// on `topic` is *not* reachable from `main`, which is the only shape
/// harvest accepts.
fn topic_ahead() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    commit(repo.path(), "cherry");
    run(repo.path(), &["checkout", "-q", "main"]);
    repo
}

/// `A h`: take the commit off `topic` and onto the branch we are standing
/// on, leaving `topic` without it and leaving us where we were.
#[test]
fn harvest_takes_the_commit_off_the_other_branch_and_stays_put() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('h'));
    answer(&mut driver, &mut app, "topic");

    assert_eq!(
        head(repo.path()),
        "main",
        "harvest stays on the current branch"
    );
    assert_eq!(
        log(repo.path(), "main"),
        vec!["cherry", "initial commit"],
        "the commit landed here"
    );
    assert_eq!(
        log(repo.path(), "topic"),
        vec!["initial commit"],
        "and was removed from the branch it came from - harvest does not \
         stop at the cherry-pick"
    );
}

/// `magit--cherry-move-read-args` refuses a harvest of anything already
/// reachable from HEAD: there would be nothing to move.
#[test]
fn harvest_refuses_a_commit_already_reachable_from_head() {
    let repo = init_repo();
    commit(repo.path(), "mine");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('h'));
    answer(&mut driver, &mut app, "main");

    match app.view().status {
        StatusLine::Error(text) => assert_eq!(
            text, "Cannot harvest cherries that are reachable from HEAD",
            "magit's own wording"
        ),
        _ => panic!("expected magit's refusal in the status row"),
    }
    assert_eq!(
        log(repo.path(), "main"),
        vec!["mine", "initial commit"],
        "and nothing ran"
    );
}

/// The mirror guard on the three "away" rows: they move a commit *off*
/// the current branch, so it has to be on it.
///
/// **Both answers are given before the refusal lands, and magit refuses
/// after the first.** `magit--cherry-move-read-args` checks between
/// reading the commit and reading the destination; a wagit `Step` has no
/// validation hook, so the sequence runs to the end and the guard fires at
/// submit. Same wording, same outcome, one extra question - see the note
/// on `wagit_domain::cherry::guard`.
#[test]
fn donate_refuses_a_commit_not_reachable_from_head() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('d'));
    answer(&mut driver, &mut app, "topic");
    answer(&mut driver, &mut app, "topic");

    match app.view().status {
        StatusLine::Error(text) => assert_eq!(
            text,
            "Cannot donate cherries that are not reachable from HEAD"
        ),
        _ => panic!("expected magit's refusal in the status row"),
    }
}

/// `A d`: push the commit onto an existing branch and stay where you are.
#[test]
fn donate_moves_the_commit_to_an_existing_branch_and_stays_put() {
    let repo = init_repo();
    run(repo.path(), &["branch", "shelf"]);
    commit(repo.path(), "gift");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('d'));
    answer(&mut driver, &mut app, "main");
    answer(&mut driver, &mut app, "shelf");

    assert_eq!(
        head(repo.path()),
        "main",
        "donate stays on the source branch"
    );
    assert_eq!(
        log(repo.path(), "shelf"),
        vec!["gift", "initial commit"],
        "the commit is on the branch it was donated to"
    );
    assert_eq!(
        log(repo.path(), "main"),
        vec!["initial commit"],
        "and off the one it came from"
    );
}

/// `A n`: same move, onto a branch that does not exist yet - created at a
/// starting point the row reads, and left unchecked-out.
#[test]
fn spinout_moves_the_commit_onto_a_new_branch_and_stays_put() {
    let repo = init_repo();
    commit(repo.path(), "spun");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('n'));
    answer(&mut driver, &mut app, "main");
    // `magit-branch-read-args` reads the starting point first.
    answer(&mut driver, &mut app, "main^");
    answer(&mut driver, &mut app, "sidebranch");

    assert_eq!(head(repo.path()), "main", "spinout stays put");
    assert_eq!(
        log(repo.path(), "sidebranch"),
        vec!["spun", "initial commit"],
        "the new branch carries the commit"
    );
    assert_eq!(log(repo.path(), "main"), vec!["initial commit"]);
}

/// `A s`: spinout, but it checks the new branch out. The one flag that
/// separates the two rows.
#[test]
fn spinoff_moves_the_commit_onto_a_new_branch_and_checks_it_out() {
    let repo = init_repo();
    commit(repo.path(), "spun");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('s'));
    answer(&mut driver, &mut app, "main");
    answer(&mut driver, &mut app, "main^");
    answer(&mut driver, &mut app, "sidebranch");

    assert_eq!(
        head(repo.path()),
        "sidebranch",
        "spinoff is spinout that checks the new branch out"
    );
    assert_eq!(
        log(repo.path(), "sidebranch"),
        vec!["spun", "initial commit"]
    );
    assert_eq!(log(repo.path(), "main"), vec!["initial commit"]);
}

/// The second removal shape. When the commit is *not* the source branch's
/// tip its ref cannot simply be walked back - the commits after it have to
/// be replayed without it, which is the rebase magit drives through a
/// perl-filtered `GIT_SEQUENCE_EDITOR` and wagit does with `--onto`.
#[test]
fn donating_a_commit_below_the_tip_replays_the_rest_without_it() {
    let repo = init_repo();
    run(repo.path(), &["branch", "shelf"]);
    commit(repo.path(), "middle");
    commit(repo.path(), "latest");
    let middle = git(repo.path(), &["rev-parse", "HEAD~1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('d'));
    answer(&mut driver, &mut app, &middle);
    answer(&mut driver, &mut app, "shelf");

    assert_eq!(head(repo.path()), "main");
    assert_eq!(
        log(repo.path(), "shelf"),
        vec!["middle", "initial commit"],
        "the donated commit"
    );
    assert_eq!(
        log(repo.path(), "main"),
        vec!["latest", "initial commit"],
        "`latest` survives, replayed onto the commit before `middle`"
    );
}

/// Harvest's second read, and the only conditional question in the family.
/// With two branches holding the commit, magit asks which to take it off -
/// `(pcase (length branches) (0 nil) (1 (car branches)) (_ (completing-read
/// ...)))`.
#[test]
fn harvest_asks_which_branch_when_more_than_one_holds_the_commit() {
    let repo = topic_ahead();
    // A second branch at topic's tip, so two contain the cherry.
    run(repo.path(), &["branch", "also", "topic"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('h'));
    answer(&mut driver, &mut app, "topic");

    let offered = match app.view().modal {
        Some(ModalView::Input {
            prompt, candidates, ..
        }) => {
            assert!(
                prompt.starts_with("Remove 1 cherry from branch"),
                "magit's own wording: {prompt:?}"
            );
            candidates
                .map(|c| c.matches.iter().map(|m| m.to_string()).collect::<Vec<_>>())
                .unwrap_or_default()
        }
        _ => panic!("two branches hold the cherry, so magit asks which"),
    };
    assert_eq!(
        offered.len(),
        2,
        "the branches containing it, and only those: {offered:?}"
    );

    answer(&mut driver, &mut app, "also");

    assert_eq!(head(repo.path()), "main");
    assert_eq!(log(repo.path(), "main"), vec!["cherry", "initial commit"]);
    assert_eq!(
        log(repo.path(), "also"),
        vec!["initial commit"],
        "the branch that was named is the one rewound"
    );
    assert_eq!(
        log(repo.path(), "topic"),
        vec!["cherry", "initial commit"],
        "and the one that was not is untouched"
    );
}

/// With exactly one branch holding it there is nothing to choose, so magit
/// takes it - `(1 (car branches))`. No second question at all.
#[test]
fn harvest_does_not_ask_when_only_one_branch_holds_the_commit() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('h'));
    answer(&mut driver, &mut app, "topic");

    assert!(
        app.view().modal.is_none(),
        "one containing branch is not a choice"
    );
}

/// `magit--cherry-move-read-args` takes ALLOW-DETACHED from one row only.
/// Donate can move a commit off a detached HEAD; the other three name a
/// branch they cannot resolve and refuse.
#[test]
fn only_donate_works_from_a_detached_head() {
    let repo = init_repo();
    run(repo.path(), &["branch", "shelf"]);
    commit(repo.path(), "loose");
    run(repo.path(), &["checkout", "-q", "--detach"]);
    let detached = git(repo.path(), &["rev-parse", "HEAD"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('s'));
    answer(&mut driver, &mut app, &detached);
    answer(&mut driver, &mut app, "HEAD");
    answer(&mut driver, &mut app, "spun");
    match app.view().status {
        StatusLine::Error(text) => assert_eq!(
            text, "Cannot spinoff cherries while HEAD is detached",
            "magit interpolates the verb, unconjugated"
        ),
        _ => panic!("spinoff has no ALLOW-DETACHED"),
    }

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('d'));
    answer(&mut driver, &mut app, &detached);
    answer(&mut driver, &mut app, "shelf");
    assert_eq!(
        log(repo.path(), "shelf"),
        vec!["loose", "initial commit"],
        "donate is the one row that takes ALLOW-DETACHED"
    );
    // Asserting only the destination hid two bugs at once: a fabricated
    // `refs/heads/<sha>` that git refused, and the checkout that had
    // already happened by then leaving HEAD on the destination.
    assert!(
        matches!(app.view().status, StatusLine::Error(_)).not(),
        "and it does so without an error"
    );
    assert_eq!(
        git(repo.path(), &["rev-parse", "HEAD"]),
        detached,
        "back on the detached HEAD it started from - donate stays put"
    );
    assert_eq!(
        git(repo.path(), &["branch", "--format=%(refname:short)"])
            .lines()
            // `git branch` lists the detached HEAD itself as
            // `(HEAD detached at ...)`, which is not a branch.
            .filter(|name| !name.starts_with('('))
            .collect::<Vec<_>>(),
        vec!["main", "shelf"],
        "and invents no branch named after a revision"
    );
}

/// **What the detached case cannot do, and why that is not a gap.**
/// Checking `dst` out is the first thing `magit--cherry-move` does, and it
/// ends the detached HEAD the removal step would have walked back - so
/// there is nothing left to remove the commit from. Magit reaches the same
/// point and issues a malformed `update-ref`, its `magit-ref-fullname`
/// having returned nil; wagit skips the write instead.
#[test]
fn donating_from_a_detached_head_copies_rather_than_moves() {
    let repo = init_repo();
    run(repo.path(), &["branch", "shelf"]);
    commit(repo.path(), "loose");
    let before = git(repo.path(), &["rev-parse", "HEAD"]);
    run(repo.path(), &["checkout", "-q", "--detach"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('d'));
    answer(&mut driver, &mut app, &before);
    answer(&mut driver, &mut app, "shelf");

    assert_eq!(
        log(repo.path(), "shelf"),
        vec!["loose", "initial commit"],
        "the commit arrives"
    );
    assert_eq!(
        git(repo.path(), &["rev-parse", "HEAD"]),
        before,
        "and the detached HEAD still holds it - a copy, not a move"
    );
}

/// Why `update-ref -m` rather than `branch --force`: the reason is
/// observable. It is what the reflog buffer prints in its action column,
/// and `--force` would have written "branch: Reset to ..." there instead.
/// Same argument as `magit--branch-spinoff`'s.
///
/// **It records the expression, not the commit.** `(format "reset: moving
/// to %s" keep)` interpolates `keep` itself - `(concat (car commits) "^")`
/// - so answering `main` writes `main^` into the reflog, where
/// `magit--branch-spinoff` writes a resolved sha because its `base` came
/// back from `merge-base` already resolved. Reproduced rather than
/// improved on: the reflog is read by eye, and this is what magit puts
/// there.
#[test]
fn rewinding_the_source_branch_writes_magits_reflog_reason() {
    let repo = init_repo();
    run(repo.path(), &["branch", "shelf"]);
    commit(repo.path(), "gift");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('d'));
    answer(&mut driver, &mut app, "main");
    answer(&mut driver, &mut app, "shelf");

    assert_eq!(
        git(repo.path(), &["reflog", "--format=%gs", "-1", "main"]),
        "reset: moving to main^",
        "magit's own wording, over the revision the row was given"
    );
}

/// `magit--cherry-move` hands its `args` to `magit--cherry-pick`, so these
/// rows *do* honour the popup's switches - unlike `m` Squash right beside
/// them, whose command takes none.
#[test]
fn the_cherry_move_rows_pass_the_popups_switches_to_the_pick() {
    let repo = topic_ahead();
    let cherry = git(repo.path(), &["rev-parse", "topic"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    // `-x`, "Reference cherry in commit message".
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('x'));
    driver.press(&mut app, key('h'));
    answer(&mut driver, &mut app, "topic");

    let body = git(repo.path(), &["log", "--format=%B", "-1", "main"]);
    assert!(
        body.contains(&format!("(cherry picked from commit {cherry})")),
        "`-x` reached the cherry-pick: {body:?}"
    );
}

/// The whole point of the ticket: the five rows that carried
/// `unimplemented_row!` all run.
///
/// `A` and `a` are the two still dimmed here, and for an unrelated reason
/// that predates this work: they take their commit from *point* rather
/// than reading one, so they are dim in a buffer with no commit under the
/// cursor. That is the `Ctx`-at-point limitation of #47, not a cherry-move
/// row - which is exactly why this asserts the five by name rather than
/// asserting the dimmed set is empty.
#[test]
fn the_cherry_move_rows_all_run() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();

    let rows = action_rows(&app);
    for key in ["h", "m", "d", "n", "s"] {
        let row = rows
            .iter()
            .find(|(k, _, _)| *k == key)
            .unwrap_or_else(|| panic!("no `{key}` row"));
        assert!(row.2, "`A {key}` ({}) is still dimmed", row.1);
    }
}

/// `magit--cherry-spinoff-read-args` passes a **second** argument the
/// branch popup's own create rows pass as nil:
///
/// ```elisp
/// (magit-branch-read-args (format "Create branch from %s cherries" (length commits))
///                         (magit-get-upstream-branch))
/// ```
///
/// which `magit-read-starting-point` threads into `(or default
/// (magit--default-starting-point))`. Reusing `create_steps` verbatim
/// dropped it, so the starting point defaulted to the current branch where
/// magit defaults to its upstream. `magit-read-starting-point` also
/// appends `" starting at"` to whatever prompt it is handed - the branch
/// popup's callers bake that into their string, and this one must not.
#[test]
fn the_spin_rows_start_at_the_upstream_and_say_so() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("bare");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", &remote.path().to_string_lossy()],
    );
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    commit(repo.path(), "spun");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('n'));
    driver.press(&mut app, enter()); // accept the cherry

    assert_eq!(
        prompt_text(&app),
        "Create branch from 1 cherries starting at",
        "`magit-read-starting-point` appends the suffix itself"
    );
    assert_eq!(
        typed(&app).as_deref(),
        Some("origin/main"),
        "DEFAULT-START is `(magit-get-upstream-branch)`, not the current branch"
    );
}

/// **Where `magit-rev-equal` and `magit-rev-eq` disagree, and why wagit
/// takes the arm magit does not.**
///
/// `magit--cherry-move` branches on `(magit-rev-equal tip src)`, which is
/// `git diff --quiet A B` - a *tree* comparison, not an id one. Here
/// `topic`'s tip is an empty commit on top of the harvested one, so the
/// trees match and the ids do not, and magit takes its walk-back arm:
///
/// ```text
/// update-ref refs/heads/topic <cherry>^ <cherry>
/// fatal: cannot lock ref 'refs/heads/topic': is at 15a0865… but expected 37fcd3b…
/// ```
///
/// The third argument is a compare-and-swap against `tip`, and `topic` is
/// not at `tip` - which is what "different id" means. Checked against real
/// git: magit's own command cannot succeed in the one case its predicate
/// admits and `magit-rev-eq` would not. So wagit compares ids and replays
/// instead, the same call `cherry_move` already makes where magit hands a
/// nil refname to `update-ref`.
#[test]
fn a_source_whose_tip_only_matches_the_commits_tree_is_replayed_rather_than_walked_back() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    commit(repo.path(), "cherry");
    let cherry = git(repo.path(), &["rev-parse", "HEAD"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "empty on top"],
    );
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('h'));
    answer(&mut driver, &mut app, &cherry);

    assert_eq!(
        log(repo.path(), "main"),
        vec!["cherry", "initial commit"],
        "the harvest itself is unaffected"
    );
    assert_eq!(
        log(repo.path(), "topic"),
        vec!["empty on top", "initial commit"],
        "the commit really left `topic` - where magit's update-ref would \
         have been refused and left all three commits in place"
    );
}
