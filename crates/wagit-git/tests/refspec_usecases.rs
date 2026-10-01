//! `M P`, `magit-remote-prune-refspecs`, against a real repository: the
//! config surgery and the tracking refs it deletes.
//!
//! What *counts* as stale is decided in `wagit_domain::refspec` and tested
//! there; this is about the writes landing.

mod support;

use support::{init_repo, run};
use wagit_domain::refspec::{self, Plan, Stale};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository with a remote whose second refspec fetches a branch the
/// remote has never had, and a tracking ref left over from it.
fn repo_with_a_stale_refspec() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["remote", "add", "origin", "/nowhere"]);
    run(
        repo.path(),
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/heads/gone:refs/remotes/origin/gone",
        ],
    );
    let head = git(repo.path(), &["rev-parse", "HEAD"]);
    run(
        repo.path(),
        &["update-ref", "refs/remotes/origin/gone", &head],
    );
    run(
        repo.path(),
        &["update-ref", "refs/remotes/origin/main", &head],
    );
    repo
}

#[test]
fn tracking_refs_are_listed_by_full_name_for_one_remote() {
    let repo = repo_with_a_stale_refspec();
    run(repo.path(), &["remote", "add", "other", "/elsewhere"]);
    let head = git(repo.path(), &["rev-parse", "HEAD"]);
    run(
        repo.path(),
        &["update-ref", "refs/remotes/other/main", &head],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    let refs = service
        .remote_tracking_refs("origin")
        .expect("tracking refs");

    assert_eq!(
        refs,
        vec![
            "refs/remotes/origin/gone".to_string(),
            "refs/remotes/origin/main".to_string(),
        ],
        "full refnames, and only this remote's"
    );
}

/// `magit-get-all`: every value, in config order, as written.
#[test]
fn every_value_of_a_multi_valued_variable_comes_back() {
    let repo = repo_with_a_stale_refspec();
    let service = Repository::open(repo.path()).expect("open repo");

    assert_eq!(
        service.config_get_all("remote.origin.fetch"),
        vec![
            "+refs/heads/*:refs/remotes/origin/*".to_string(),
            "+refs/heads/gone:refs/remotes/origin/gone".to_string(),
        ]
    );
}

/// The write half: the stale refspec leaves the config and its tracking
/// ref is deleted, while the refspec that still matches is untouched.
#[test]
fn pruning_removes_the_refspec_and_its_tracking_refs() {
    let repo = repo_with_a_stale_refspec();
    let service = Repository::open(repo.path()).expect("open repo");

    refspec::prune(
        &service,
        "origin",
        &[Stale {
            refspec: "+refs/heads/gone:refs/remotes/origin/gone".to_string(),
            tracking: vec!["refs/remotes/origin/gone".to_string()],
        }],
    )
    .expect("prune");

    assert_eq!(
        service.config_get_all("remote.origin.fetch"),
        vec!["+refs/heads/*:refs/remotes/origin/*".to_string()],
        "only the stale value went"
    );
    assert_eq!(
        service
            .remote_tracking_refs("origin")
            .expect("tracking refs"),
        vec!["refs/remotes/origin/main".to_string()]
    );
}

/// The value git matches is a *regexp*, so a refspec's `*` and `+` have to
/// be escaped - unescaped, `+refs/heads/*:...` matches nothing (or the
/// wrong entry) and the stale refspec survives the prune.
#[test]
fn a_refspec_full_of_regexp_characters_is_still_matched_exactly() {
    let repo = init_repo();
    run(repo.path(), &["remote", "add", "origin", "/nowhere"]);
    run(
        repo.path(),
        &[
            "config",
            "--add",
            "remote.origin.fetch",
            "+refs/pull/*:refs/remotes/origin/pr/*",
        ],
    );
    let service = Repository::open(repo.path()).expect("open repo");

    refspec::prune(
        &service,
        "origin",
        &[Stale {
            refspec: "+refs/pull/*:refs/remotes/origin/pr/*".to_string(),
            tracking: Vec::new(),
        }],
    )
    .expect("prune");

    assert_eq!(
        service.config_get_all("remote.origin.fetch"),
        vec!["+refs/heads/*:refs/remotes/origin/*".to_string()]
    );
}

/// The all-stale prompt's `s`: whatever was configured is replaced by the
/// refspec a freshly added remote would have had.
#[test]
fn restoring_the_default_refspec_replaces_every_value() {
    let repo = repo_with_a_stale_refspec();
    let service = Repository::open(repo.path()).expect("open repo");

    refspec::restore_default_refspec(&service, "origin").expect("restore");

    assert_eq!(
        service.config_get_all("remote.origin.fetch"),
        vec!["+refs/heads/*:refs/remotes/origin/*".to_string()]
    );
}

/// And the read the plan is built from, end to end against real config:
/// the second refspec matches nothing the remote advertises.
#[test]
fn the_plan_is_built_from_the_repositorys_own_config() {
    let repo = repo_with_a_stale_refspec();
    let service = Repository::open(repo.path()).expect("open repo");

    let plan = refspec::plan(
        &service.config_get_all("remote.origin.fetch"),
        // What a live `git ls-remote` would have said.
        &["refs/heads/main".to_string()],
        &service
            .remote_tracking_refs("origin")
            .expect("tracking refs"),
    );

    assert_eq!(
        plan,
        Plan::Prune(vec![Stale {
            refspec: "+refs/heads/gone:refs/remotes/origin/gone".to_string(),
            tracking: vec!["refs/remotes/origin/gone".to_string()],
        }])
    );
}
