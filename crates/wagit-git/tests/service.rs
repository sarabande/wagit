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

/// `git config --unset-all` exits **5** when the key was not set, and magit
/// treats that as nothing to do - `magit-set` runs through `magit-call-git`
/// and never reads the code, so every `magit--git-variable` infix unsets an
/// absent variable silently. Absorb depends on it: it clears
/// `branch.<name>.pushRemote` whether or not one was ever configured.
#[test]
fn unsetting_a_config_key_that_was_never_set_succeeds() {
    let repo = support::init_repo();
    let service = wagit_git::Repository::open(repo.path()).expect("open repo");

    service
        .config_set("branch.nosuch.pushRemote", None, false)
        .expect("unsetting an absent key is nothing to do, not a failure");
}

/// The forgiveness above is scoped to that one exit code, not to every
/// `--unset` failure: an invalid key name still fails, so a typo in a
/// variable name cannot pass silently.
#[test]
fn unsetting_an_invalid_config_key_still_fails() {
    let repo = support::init_repo();
    let service = wagit_git::Repository::open(repo.path()).expect("open repo");

    assert!(
        service.config_set("notavalidkey", None, false).is_err(),
        "a key with no section exits 2, not 5. Measured against git 2.55: \
         absent key 5, no section 2, invalid key 1, unwritable .git 255 - \
         and a read-only config *file* exits 0, since git writes a lock \
         and renames, so the file's own mode never matters"
    );
}
