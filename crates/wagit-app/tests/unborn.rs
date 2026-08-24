//! A repository with no commits yet - `git init`, nothing committed.
//!
//! wagit exited before drawing anything here until 2026-08-24: an unborn
//! `HEAD` made `log::recent_commits` fail, and `build_snapshot` had
//! nowhere to put the error. Magit renders such a repository, so these
//! pin that wagit does too, against a real Doom Magit dump of the same
//! three states.

// Every other test binary in this crate uses `init_repo`; this one is
// about the state *before* a first commit, so its copy of the helper goes
// unused.
#[allow(dead_code)]
mod support;

use support::run;

use wagit_app::App;
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::{Node, SectionKind};

/// `git init` and nothing else - deliberately not `support::init_repo`,
/// whose whole purpose is to leave a first commit behind.
fn unborn_repo() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().expect("temp dir");
    run(dir.path(), &["init", "-q", "-b", "main"]);
    run(dir.path(), &["config", "user.email", "test@example.com"]);
    run(dir.path(), &["config", "user.name", "Test"]);
    dir
}

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("a repository with no commits still opens")
}

fn sections(app: &App) -> Vec<SectionKind> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::SectionHeader { kind, .. } => Some(*kind),
            _ => None,
        })
        .collect()
}

/// The session starts at all, which is the whole bug: `App::new` used to
/// return `Err` and the binary exited with `Branch 'refs/heads/main' does
/// not have any commits`.
#[test]
fn a_repository_with_no_commits_opens() {
    let repo = unborn_repo();

    let app = new_app(repo.path());

    match app.view().header {
        wagit_view::Header::Status(branch) => assert!(
            branch.unborn,
            "the header has to know there is no commit, or it draws a Head: line for a \
             branch that does not exist"
        ),
        _ => panic!("expected the status buffer's own header"),
    }
}

/// Magit shows no commits section for an unborn branch - its dump of this
/// exact state is the darkness line and nothing else. An empty section is
/// omitted here as everywhere, so this follows from `recent_commits`
/// coming back empty rather than erroring.
#[test]
fn no_commits_section_is_drawn_without_a_commit_to_put_in_it() {
    let repo = unborn_repo();

    let app = new_app(repo.path());

    assert!(
        !sections(&app).contains(&SectionKind::RecentCommits),
        "sections drawn: {:?}",
        sections(&app)
    );
}

/// Gives the unborn repository a *fetched* upstream and a distinct push
/// remote - `git init`, add a remote, fetch, point the branch at it,
/// which is an ordinary way to start. The tracking refs really exist
/// here, which is what makes the push/pull sections reachable at all:
/// config alone leaves `refs::upstream_ref` returning `None`, and every
/// one of those reads then stops at a guard that predates this change.
fn with_remotes(repo: &std::path::Path) -> tempfile::TempDir {
    let origin = support::init_repo();
    run(
        repo,
        &["remote", "add", "origin", origin.path().to_str().unwrap()],
    );
    run(
        repo,
        &["remote", "add", "other", origin.path().to_str().unwrap()],
    );
    run(repo, &["fetch", "-q", "origin"]);
    run(repo, &["fetch", "-q", "other"]);
    run(repo, &["config", "branch.main.remote", "origin"]);
    run(repo, &["config", "branch.main.merge", "refs/heads/main"]);
    run(repo, &["config", "branch.main.pushRemote", "other"]);
    origin
}

/// With an upstream that has commits and no commit of our own, the
/// unpulled sections must stay away: real Magit shows the darkness line
/// and nothing else here, because its `..@{upstream}` revision is
/// `fatal: no such branch: '..'` on an unborn branch, so the section comes
/// back empty and is dropped.
///
/// wagit computed those sections instead of asking git, so an unborn HEAD
/// meant "exclude nothing" and the *entire* upstream history rendered as
/// unpulled. Before this fix the crash hid it; fixing the crash alone
/// would have traded a loud failure for a quiet lie.
#[test]
fn the_unpulled_sections_stay_away_before_the_first_commit() {
    let repo = unborn_repo();
    let _origin = with_remotes(repo.path());

    let app = new_app(repo.path());

    let drawn = sections(&app);
    for absent in [
        SectionKind::UnpulledFromUpstream,
        SectionKind::UnpulledFromPushRemote,
        SectionKind::UnpushedToPushRemote,
    ] {
        assert!(
            !drawn.contains(&absent),
            "{absent:?} has no business here - nothing is committed: {drawn:?}"
        );
    }
}

/// What the buffer is actually *for* before the first commit: staging.
/// Magit's dump of this state shows `Untracked files (1)` and, once
/// added, `Staged changes (1)` with the file's diff - so both sections
/// have to work with no HEAD to compare against.
#[test]
fn untracked_and_staged_sections_work_before_the_first_commit() {
    let repo = unborn_repo();
    std::fs::write(repo.path().join("new.txt"), "hello\n").unwrap();

    let app = new_app(repo.path());
    assert!(
        sections(&app).contains(&SectionKind::Untracked),
        "an untracked file shows: {:?}",
        sections(&app)
    );

    run(repo.path(), &["add", "new.txt"]);
    let app = new_app(repo.path());
    assert!(
        sections(&app).contains(&SectionKind::Staged),
        "and staging it moves it to Staged: {:?}",
        sections(&app)
    );
    assert!(
        app.nodes()
            .iter()
            .any(|node| matches!(node, Node::File { path, .. } if path == "new.txt")),
        "with the file itself on a row"
    );
}
