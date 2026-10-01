// The `$` process buffer's source: every side-effecting `git` wagit ran.

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

#[test]
fn a_command_is_recorded_with_its_exit_code_and_output() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(
        repo.path(),
        &["remote", "add", "origin", "/nonexistent/x.git"],
    );
    // Pinned per-repo so the push reaches the remote whatever the ambient
    // config says: without an upstream, `push.default = simple` refuses
    // before contacting it and git's complaint is a different one.
    run(repo.path(), &["config", "branch.main.remote", "origin"]);
    run(
        repo.path(),
        &["config", "branch.main.merge", "refs/heads/main"],
    );

    // Something that fails, with git having plenty to say about it.
    let _ = service.push(&wagit_domain::service::PushOptions {
        force_with_lease: false,
        force: false,
        no_verify: false,
        dry_run: false,
        tags: false,
        follow_tags: false,
        target: wagit_domain::service::PushTarget::Configured,
    });

    let log = service.process_log();
    let push = log
        .iter()
        .find(|e| e.command.starts_with("git push"))
        .expect("the push was recorded");
    assert_ne!(push.code, 0, "and its failure recorded with it");
    assert!(
        push.output
            .contains("does not appear to be a git repository"),
        "{:?}",
        push.output
    );
}

#[test]
fn a_successful_command_is_recorded_too_with_code_zero() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();

    service.stage_file("committed.txt").expect("stage");

    let entry = service
        .process_log()
        .into_iter()
        .find(|e| e.command.starts_with("git add"))
        .expect("staging was recorded");
    assert_eq!(entry.code, 0);
}

/// Magit's process buffer is fed only by its side-effecting path; probes go
/// through `magit-git-string` and are never recorded. A buffer that listed
/// every `git describe --tags` would bury the command you came to read.
#[test]
fn read_only_probes_are_not_recorded() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    // The status header's tag line's `describe` reads. **Not** the
    // `rev-list` that counts the distance to a next tag: this fixture has
    // no tags, so `describe --long --tags` fails and that branch never
    // runs. `tags_header.rs`'s own probe test uses a between-two-tags
    // fixture for exactly that reason and says so.
    service.status().expect("status");
    service.list_branches_by_recency().expect("list branches");
    service.list_remotes().expect("list remotes");
    // `magit-get-tracked` reads every `remote.*.fetch` through
    // `magit-git-lines`, which never reaches magit's process buffer.
    // Without `("config", "--list")` in `READ_ONLY_FORMS`, every `P o`
    // dumped the whole local config directly above the `git push` you
    // opened `$` to read.
    service.fetch_refspecs();

    let log = service.process_log();
    assert!(
        log.iter().all(|e| !e.command.contains("describe")),
        "{log:?}"
    );
    assert!(
        log.iter().all(|e| !e.command.contains("for-each-ref")),
        "{log:?}"
    );
    assert!(
        log.iter().all(|e| !e.command.contains("git remote")),
        "{log:?}"
    );
    assert!(
        log.iter()
            .all(|e| !e.command.contains("config --local --list")),
        "{log:?}"
    );
}

/// The log is process-wide - one `run_git` records for every repository -
/// but each entry carries the directory it ran in, so a repository only
/// ever sees its own. That is what keeps this correct with tests running in
/// parallel, each in its own temp directory.
#[test]
fn a_repository_only_sees_its_own_commands() {
    let mine = init_repo();
    let theirs = init_repo();
    let my_service = Repository::open(mine.path()).expect("open");
    let their_service = Repository::open(theirs.path()).expect("open");

    std::fs::write(theirs.path().join("committed.txt"), "changed\n").unwrap();
    their_service
        .stage_file("committed.txt")
        .expect("stage in the other repo");

    assert!(
        my_service
            .process_log()
            .iter()
            .all(|e| !e.command.starts_with("git add")),
        "not mine to see"
    );
    assert!(
        their_service
            .process_log()
            .iter()
            .any(|e| e.command.starts_with("git add")),
        "but theirs to see"
    );
}
