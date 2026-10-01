//! `l u`, `magit-log-related` - the one `[Log]` row whose revisions are
//! derived rather than typed.
//!
//! The whole command is its interactive spec (`magit-log.el:699`): a list
//! of the current branch, `HEAD`, the push target, the upstream and the
//! upstream's own upstream, with the nils dropped. Ordering and dropping
//! are the entire behaviour, so these assert on the buffer's header
//! sentence - `Commits in <revs>` - which prints the list verbatim.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::{Header, ModalView};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn header(app: &App) -> Option<String> {
    match app.view().header {
        Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

/// `l` then `u`. The row reads nothing, so there is no answer to type
/// between the two keys - which is itself part of what is being pinned.
fn related(repo: &std::path::Path) -> Option<String> {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('u'));
    assert!(app.view().modal.is_none(), "the popup closed");
    header(&app)
}

/// git resolves `<branch>@{upstream}` through the remote's *fetch
/// refspec*, not from `branch.<name>.merge` alone - so a bare
/// `update-ref` of the remote-tracking ref is not enough to make an
/// upstream, and the remote has to be configured for the reads under test
/// to see one at all.
fn give_main_an_upstream(repo: &std::path::Path) {
    run(repo, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    run(repo, &["config", "remote.origin.url", "/nonexistent.git"]);
    run(
        repo,
        &[
            "config",
            "remote.origin.fetch",
            "+refs/heads/*:refs/remotes/origin/*",
        ],
    );
    run(repo, &["config", "branch.main.remote", "origin"]);
    run(repo, &["config", "branch.main.merge", "refs/heads/main"]);
}

/// The ordinary case: a branch with an upstream and no push remote
/// configured, which is what `push.default = simple` leaves you with.
///
/// **`origin/main` appears once, not twice.** `magit-get-push-branch` is
/// deliberately narrower than git's `@{push}`: it reads only
/// `branch.<name>.pushRemote` and `remote.pushDefault`, so with neither
/// set the target is nil and drops out of the list rather than resolving
/// to the fetch upstream.
#[test]
fn l_u_logs_the_branch_and_its_upstream() {
    let repo = init_repo();
    give_main_an_upstream(repo.path());

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in main origin/main")
    );
}

/// With a push remote configured, the target resolves to the same ref the
/// upstream does - and magit lists it **twice**, because `delq nil` drops
/// nils and nothing else. Deduplicating here would be wagit's own idea.
#[test]
fn a_push_target_equal_to_the_upstream_is_still_listed_separately() {
    let repo = init_repo();
    give_main_an_upstream(repo.path());
    run(repo.path(), &["config", "branch.main.pushRemote", "origin"]);

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in main origin/main origin/main")
    );
}

/// A push remote whose ref does not exist contributes nothing:
/// `magit-get-push-branch` is called with VERIFY here, so an unfetched or
/// never-pushed target is dropped rather than named.
#[test]
fn an_unresolvable_push_target_is_dropped_rather_than_named() {
    let repo = init_repo();
    give_main_an_upstream(repo.path());
    run(
        repo.path(),
        &["config", "branch.main.pushRemote", "elsewhere"],
    );

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in main origin/main")
    );
}

/// When the upstream is itself a *local* branch, its own upstream joins
/// the list - the `upup` step, and the only reason the command reaches
/// four revs.
#[test]
fn a_local_upstream_contributes_its_own_upstream() {
    let repo = init_repo();
    give_main_an_upstream(repo.path());
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    run(repo.path(), &["config", "branch.topic.remote", "."]);
    run(
        repo.path(),
        &["config", "branch.topic.merge", "refs/heads/main"],
    );

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in topic main origin/main")
    );
}

/// A remote-tracking upstream stops the walk one step short:
/// `magit-local-branch-p` is false for `origin/main`, so `origin/main`'s
/// own upstream is never asked for. The previous test is what makes this
/// one an assertion about the guard rather than about there being nothing
/// to find.
#[test]
fn a_remote_upstream_is_not_asked_for_an_upstream_of_its_own() {
    let repo = init_repo();
    give_main_an_upstream(repo.path());
    run(
        repo.path(),
        &["config", "branch.origin/main.remote", "origin"],
    );
    run(
        repo.path(),
        &["config", "branch.origin/main.merge", "refs/heads/main"],
    );

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in main origin/main")
    );
}

/// Detached with no rebase running: the *previous* branch stands in for
/// the current one, and `HEAD` is **not** named. That asymmetry is the
/// part that cannot be guessed - the `L`/`b` rows add `HEAD` when
/// detached, and this row does the opposite.
#[test]
fn a_detached_head_logs_the_previous_branch_instead_of_head() {
    let repo = init_repo();
    give_main_an_upstream(repo.path());
    run(repo.path(), &["checkout", "-q", "--detach", "main"]);

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in main origin/main")
    );
}

/// Detached with no branch to fall back to - the reflog's `@{-1}` names a
/// commit that is no branch's tip - and the list collapses to `HEAD`
/// alone.
#[test]
fn a_detached_head_with_no_previous_branch_logs_head_alone() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "--detach", "main"]);
    run(repo.path(), &["branch", "-qD", "main"]);

    assert_eq!(related(repo.path()).as_deref(), Some("Commits in HEAD"));
}

/// A rebase left stopped on a conflict, with `backend` choosing which
/// state directory git writes: the merge backend (the default) leaves
/// `rebase-merge/`, `--apply` leaves `rebase-apply/`. Both carry
/// `head-name`, and `magit-rebase--get-state-lines` reads whichever is
/// there.
fn stop_a_rebase(repo: &std::path::Path, backend: &[&str]) {
    run(repo, &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.join("committed.txt"), "topic\n").expect("write");
    run(repo, &["commit", "-qam", "on topic"]);
    run(repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("committed.txt"), "main\n").expect("write");
    run(repo, &["commit", "-qam", "on main"]);
    run(repo, &["checkout", "-q", "topic"]);
    // Conflicts by construction, so the rebase stops with the state
    // directory in place - `run` would assert on the non-zero exit.
    let stopped = std::process::Command::new("git")
        .arg("rebase")
        .args(backend)
        .arg("main")
        .current_dir(repo)
        .output()
        .expect("run git rebase");
    assert!(!stopped.status.success(), "the rebase was meant to stop");
}

/// Mid-rebase, `HEAD` is detached but the rebase knows which ref it is
/// rebuilding: `magit-rebase--get-state-lines "head-name"` supplies the
/// branch, and `HEAD` is named **beside** it rather than instead of it -
/// the one case where both appear.
#[test]
fn a_rebase_in_progress_names_the_rebased_branch_and_head() {
    let repo = init_repo();
    stop_a_rebase(repo.path(), &[]);

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in topic HEAD")
    );
}

/// The same, under the `--apply` backend, which writes `rebase-apply/`
/// instead. magit's helper picks the directory that exists rather than
/// naming one - unlike `r r`'s amend-assert next door, which reads
/// `rebase-merge/orig-head` specifically - so a rebase started this way
/// still knows its own branch.
#[test]
fn the_apply_backends_state_directory_is_read_too() {
    let repo = init_repo();
    stop_a_rebase(repo.path(), &["--apply"]);
    assert!(
        repo.path().join(".git/rebase-apply").is_dir(),
        "the apply backend's directory, not the merge backend's"
    );

    assert_eq!(
        related(repo.path()).as_deref(),
        Some("Commits in topic HEAD")
    );
}

/// The row is live, and reachable without answering anything - the popup
/// closes on the keypress rather than opening a prompt.
#[test]
fn the_related_row_is_no_longer_dimmed() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('l'));

    let ModalView::Transient { groups, .. } = app.view().modal.expect("the log popup") else {
        panic!("not a transient")
    };
    let related = groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .find(|(key, help, _)| *key == "u" && help.contains("related"))
        .expect("the related row");
    assert!(related.2, "{related:?}");

    driver.press(&mut app, Key::char('u'));
    assert!(app.view().modal.is_none(), "no second prompt");
}
