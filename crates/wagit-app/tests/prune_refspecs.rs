//! `M P`, `magit-remote-prune-refspecs`: drop the fetch refspecs that no
//! longer match anything on the remote.
//!
//! Three outcomes, and which one happens is the command's own decision
//! rather than a question: nothing to do, an ordinary prune behind one
//! confirmation, or - when *every* refspec is stale - a three-way prompt,
//! because deleting them all would leave a remote that cannot be fetched.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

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

fn confirm_prompt(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => Some(prompt.to_string()),
        _ => None,
    }
}

fn message(app: &App) -> Option<String> {
    match app.view().status {
        StatusLine::Message(text) | StatusLine::Error(text) => Some(text.to_string()),
        _ => None,
    }
}

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn refspecs(repo: &std::path::Path) -> Vec<String> {
    git(repo, &["config", "--get-all", "remote.origin.fetch"])
        .lines()
        .map(str::to_string)
        .collect()
}

/// A repository with a *real* remote - the plan needs `git ls-remote` to
/// answer, so a bogus URL would fail before deciding anything.
fn repo_with_remote() -> (tempfile::TempDir, tempfile::TempDir) {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["fetch", "-q", "origin"]);
    (repo, remote)
}

/// Adds a refspec for a branch the remote has not got, and the tracking
/// ref it would have created.
fn add_stale_refspec(repo: &std::path::Path) {
    run(
        repo,
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/gone:refs/remotes/origin/gone",
        ],
    );
    let head = git(repo, &["rev-parse", "HEAD"]);
    run(repo, &["update-ref", "refs/remotes/origin/gone", &head]);
}

fn open_prune(driver: &mut TestDriver, app: &mut App) {
    driver.press(app, key('M'));
    driver.press(app, key('P'));
    for c in "origin".chars() {
        driver.press(app, key(c));
    }
    driver.press(app, Key::new(KeyCode::Enter));
}

/// Nothing stale: magit's `message`, `%S`-quoted remote and all.
#[test]
fn a_remote_with_no_stale_refspecs_says_so() {
    let (repo, _remote) = repo_with_remote();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);

    assert!(app.view().modal.is_none());
    assert_eq!(
        message(&app).as_deref(),
        Some("No stale refspecs for remote \"origin\"")
    );
}

/// The ordinary case: one confirmation naming the refspec and the branch,
/// then the config entry and the tracking ref both go.
#[test]
fn a_stale_refspec_is_pruned_with_its_tracking_ref() {
    let (repo, _remote) = repo_with_remote();
    add_stale_refspec(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);

    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some(
            "Prune stale refspec +refs/heads/gone:refs/remotes/origin/gone \
             and branch refs/remotes/origin/gone? (y or n)"
        )
    );
    driver.press(&mut app, key('y'));

    assert_eq!(
        refspecs(repo.path()),
        vec!["+refs/heads/*:refs/remotes/origin/*".to_string()],
        "the stale value went and the good one stayed"
    );
    assert!(
        !git(repo.path(), &["branch", "-r"]).contains("origin/gone"),
        "and the tracking ref with it"
    );
}

/// Declining leaves the config exactly as it was.
#[test]
fn declining_prunes_nothing() {
    let (repo, _remote) = repo_with_remote();
    add_stale_refspec(repo.path());
    let before = refspecs(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    driver.press(&mut app, Key::new(KeyCode::Esc));

    assert!(app.view().modal.is_none());
    assert_eq!(refspecs(repo.path()), before);
}

/// A lone stale refspec whose tracking refs are already gone. Magit's
/// `magit-confirm` asks nothing when its item list is empty and - with no
/// `noabort` here - raises `user-error` instead, so the command ends
/// without touching the config. Reproduced rather than repaired.
#[test]
fn a_stale_refspec_with_nothing_to_delete_aborts_as_magit_does() {
    let (repo, _remote) = repo_with_remote();
    run(
        repo.path(),
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/gone:refs/remotes/origin/gone",
        ],
    );
    let before = refspecs(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);

    assert!(app.view().modal.is_none(), "no question was asked");
    assert_eq!(message(&app).as_deref(), Some("Abort"));
    assert_eq!(refspecs(repo.path()), before, "and nothing was pruned");
}

/// Every refspec stale: the three-way prompt, whose wording is magit's -
/// including that the first answer *reads* `[d]efault` while the key that
/// gives it is `s`. That mismatch is magit's own (`?s` with a `[d]`
/// label), reproduced rather than quietly fixed.
#[test]
fn every_refspec_being_stale_offers_the_three_way_prompt() {
    let (repo, _remote) = repo_with_remote();
    run(
        repo.path(),
        &[
            "config",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/pull/*:refs/remotes/origin/pr/*",
        ],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);

    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some(
            "All of origin's refspecs are stale.  \
             replace with [d]efault refspec, [r]emove remote, or [a]abort"
        )
    );
}

/// `s` - the answer the prompt spells `[d]efault`.
#[test]
fn the_default_refspec_answer_replaces_every_value() {
    let (repo, _remote) = repo_with_remote();
    run(
        repo.path(),
        &[
            "config",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/pull/*:refs/remotes/origin/pr/*",
        ],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    driver.press(&mut app, key('s'));

    assert_eq!(
        refspecs(repo.path()),
        vec!["+refs/heads/*:refs/remotes/origin/*".to_string()]
    );
}

/// `r` - the remote goes entirely.
#[test]
fn the_remove_answer_deletes_the_remote() {
    let (repo, _remote) = repo_with_remote();
    run(
        repo.path(),
        &[
            "config",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/pull/*:refs/remotes/origin/pr/*",
        ],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    driver.press(&mut app, key('r'));

    assert!(
        git(repo.path(), &["remote"]).is_empty(),
        "no remotes left: {:?}",
        git(repo.path(), &["remote"])
    );
}

/// `a` - magit's `user-error`, so nothing changes.
#[test]
fn the_abort_answer_changes_nothing() {
    let (repo, _remote) = repo_with_remote();
    run(
        repo.path(),
        &[
            "config",
            "--replace-all",
            "remote.origin.fetch",
            "+refs/pull/*:refs/remotes/origin/pr/*",
        ],
    );
    let before = refspecs(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_prune(&mut driver, &mut app);
    driver.press(&mut app, key('a'));

    assert!(app.view().modal.is_none());
    assert_eq!(message(&app).as_deref(), Some("Abort"));
    assert_eq!(refspecs(repo.path()), before);
    assert_eq!(git(repo.path(), &["remote"]), "origin", "still there");
}
