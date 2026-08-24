mod support;
use support::{init_repo, run};
use wagit_domain::service::prelude::*;

#[test]
fn repo_open_implements_git_service_status() {
    let repo = init_repo();
    let service = wagit_git::Repository::open(repo.path()).expect("open");
    let (branch, ..) = service.status().unwrap();
    assert!(!branch.name.is_empty());
}

#[test]
fn opening_a_path_that_is_not_a_repo_fails_at_open() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    assert!(wagit_git::Repository::open(dir.path()).is_err());
}

/// A bare repo has no worktree, and every unstaged-diff "new side" is read
/// straight off disk (`status`'s `worktree_text`, which falls back to an
/// empty string). Opening one used to succeed and then render diffs
/// claiming every tracked file had been emptied - so this has to fail at
/// open rather than produce confident nonsense.
#[test]
fn opening_a_bare_repo_fails_rather_than_reporting_an_empty_worktree() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    run(dir.path(), &["init", "-q", "--bare"]);
    assert!(wagit_git::Repository::open(dir.path()).is_err());
}
