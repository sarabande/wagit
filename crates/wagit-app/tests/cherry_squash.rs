//! `A m` Squash, and the two things it revealed about `m s`.
//!
//! The cherry-pick popup's `m` is not a cherry-pick command at all - it is
//! `magit-merge-squash`, the *merge* popup's `s`, listed a second time
//! under `[Apply here]`. Magit declares it once in `magit-merge.el` and
//! both prefixes name the same symbol, so the two rows cannot diverge
//! there; wagit borrows the row the same way rather than keeping a second
//! copy.
//!
//! Reading the defun to wire the second row up showed the first one was
//! wrong:
//!
//! ```elisp
//! (defun magit-merge-squash (rev)
//!   "Squash commit REV into the current branch; don't create a commit.
//! \n(git merge --squash REV)"
//!   (interactive (list (magit-read-other-branch-or-commit "Squash")))
//!   (magit-merge-assert)
//!   (magit-run-git-async "merge" "--squash" rev))
//! ```
//!
//! One parameter. Its neighbours `magit-merge-plain` and
//! `magit-merge-nocommit` are `(rev &optional args)` and pass
//! `(magit-merge-arguments)`; squash takes no `args` at all, and its
//! reader is the *singular* `magit-read-other-branch-or-commit`, which
//! deletes the current branch from the candidates.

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

fn candidates(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Input { candidates, .. }) => candidates
            .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
            .unwrap_or_default(),
        _ => panic!("no input modal"),
    }
}

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `main` and `topic`, each one commit past their common ancestor - so
/// neither can fast-forward onto the other.
fn diverged_repo() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("from_topic.txt"), "topic\n").expect("write");
    run(repo.path(), &["add", "from_topic.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "topic work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("from_main.txt"), "main\n").expect("write");
    run(repo.path(), &["add", "from_main.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "main work"]);
    repo
}

fn typed(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
        _ => None,
    }
}

/// Replace what the reader opened holding, then accept - `A m` reads with
/// `magit-read-other-branch-or-commit`, which has a DEF.
fn answer(driver: &mut TestDriver, app: &mut App, text: &str) {
    while typed(app).is_some_and(|t| !t.is_empty()) {
        driver.press(app, Key::new(KeyCode::Backspace));
    }
    type_text(driver, app, text);
    driver.press(app, Key::new(KeyCode::Enter));
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

/// The row itself: `m` sits in `[Apply here]` under `a`, and it runs.
#[test]
fn the_cherry_pick_popup_lists_squash_as_a_live_row() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();

    let rows = action_rows(&app);
    let squash = rows
        .iter()
        .find(|(k, help, _)| *k == "m" && help == "Squash")
        .expect("the popup lists an `m` Squash row");

    assert!(
        squash.2,
        "`A m` is `magit-merge-squash`, which wagit already runs for the \
         merge popup's `s` - there is nothing left to dim it for"
    );
}

/// `magit-read-other-branch-or-commit` binds EXCLUDE to the current branch
/// and reads over `(delete exclude (magit-list-refnames))`. Squashing a
/// branch into itself is not a thing to offer.
#[test]
fn the_squash_reader_does_not_offer_the_branch_being_squashed_into() {
    let repo = diverged_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('m'));

    let offered = candidates(&app);
    assert!(
        offered.iter().any(|c| c == "topic"),
        "the other branch is a candidate: {offered:?}"
    );
    assert!(
        !offered.iter().any(|c| c == "main"),
        "`main` is what is being squashed *into* - EXCLUDE drops it: {offered:?}"
    );
}

/// The same reader, reached through the merge popup's own `s`. Both rows
/// are one command, so a candidate list that differs between them is a bug
/// in whichever one diverged.
#[test]
fn the_merge_popups_squash_row_reads_the_same_candidates() {
    let repo = diverged_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_merge_transient();
    driver.press(&mut app, key('s'));

    let offered = candidates(&app);
    assert!(
        !offered.iter().any(|c| c == "main"),
        "`magit-read-other-branch-or-commit` excludes the current branch \
         here too: {offered:?}"
    );
}

/// End to end: the other branch's work lands staged, and no commit is
/// made - that is the whole of `git merge --squash`.
#[test]
fn squashing_from_the_cherry_pick_popup_stages_the_work_without_committing() {
    let repo = diverged_repo();
    let before = git(repo.path(), &["rev-parse", "HEAD"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('m'));
    answer(&mut driver, &mut app, "topic");

    assert_eq!(
        git(repo.path(), &["rev-parse", "HEAD"]),
        before,
        "`--squash` records no commit of its own"
    );
    assert_eq!(
        git(repo.path(), &["diff", "--cached", "--name-only"]),
        "from_topic.txt",
        "topic's file is staged"
    );
}

/// **The divergence.** `magit-merge-squash` takes no `args`, so the
/// popup's switches never reach it. wagit passed `switches_from(opts)`,
/// and `-f` turns into `--ff-only` - which makes git refuse outright on a
/// branch that has diverged, exactly where a squash is worth doing.
#[test]
fn the_squash_row_ignores_the_popups_switches() {
    let repo = diverged_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_merge_transient();
    // `-f`, `--ff-only`.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));

    driver.press(&mut app, key('s'));
    answer(&mut driver, &mut app, "topic");

    assert_eq!(
        git(repo.path(), &["diff", "--cached", "--name-only"]),
        "from_topic.txt",
        "`git merge --squash topic` staged topic's work; had `--ff-only` \
         been passed alongside it, git would have refused the diverged \
         branch and staged nothing"
    );
}
