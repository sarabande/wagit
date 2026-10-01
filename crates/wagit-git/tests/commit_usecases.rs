// Real-git integration tests for `wagit_domain`'s use cases, driven through
// the real `GitService` implementation. They live here rather than in
// wagit-domain's own tests because they need an actual repository, and
// wagit-domain must not dev-depend on the infrastructure beneath it.
// wagit-domain's own tests cover the same use cases' call sequencing
// against a fake.
//
mod support;

use wagit_git::Repository;

use support::{init_repo, run};
use wagit_domain::commit::{
    Switches, alter, amend, augment, commit, extend, fixup, instant_fixup, instant_squash, revise,
    reword, squash,
};
use wagit_domain::service::prelude::*;

fn log_summaries(repo: &std::path::Path) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["log", "--pretty=format:%s"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn head_sha(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn head_message(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["log", "-1", "--format=%B"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn commit_creates_a_new_commit_with_staged_changes() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    commit(&service, Switches::default(), "second commit").expect("commit");

    assert_eq!(
        log_summaries(repo.path()),
        vec!["second commit", "initial commit"]
    );
}

#[test]
fn extend_folds_staged_changes_into_head() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    extend(&service, Switches::default()).expect("extend");

    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}

#[test]
fn amend_replaces_heads_message_and_keeps_new_staged_content() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    amend(&service, Switches::default(), "amended message").expect("amend");

    assert_eq!(log_summaries(repo.path()), vec!["amended message"]);
}

#[test]
fn reword_changes_only_the_message() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    reword(&service, Switches::default(), "reworded").expect("reword");

    assert_eq!(log_summaries(repo.path()), vec!["reworded"]);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
}

#[test]
fn fixup_and_squash_create_conventionally_named_commits() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let target = head_sha(repo.path());

    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    fixup(&service, &target, Switches::default()).expect("fixup");
    assert_eq!(log_summaries(repo.path())[0], "fixup! initial commit");

    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nCHANGED2\nline3\n",
    )
    .unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    squash(&service, &target, Switches::default()).expect("squash");
    assert_eq!(log_summaries(repo.path())[0], "squash! initial commit");
}

#[test]
fn alter_folds_in_and_rewords_the_target_via_rebase() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let target = head_sha(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    alter(&service, &target, Switches::default(), "altered message").expect("alter");
    service
        .rebase_autosquash(&target)
        .expect("rebase_autosquash");

    assert_eq!(log_summaries(repo.path()), vec!["altered message"]);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}

#[test]
fn augment_and_revise_also_round_trip_through_autosquash_rebase() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let target = head_sha(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    augment(&service, &target, Switches::default(), "augmented message").expect("augment");
    service
        .rebase_autosquash(&target)
        .expect("rebase_autosquash");

    // Squash (unlike fixup's amend: form) concatenates target's original
    // message with the new one, matching real magit's Squash semantics.
    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
    assert_eq!(
        head_message(repo.path()),
        "initial commit\n\naugmented message"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );

    // revise on a fresh repo: reword-only via fixup, no tree change.
    let repo2 = init_repo();
    let service2 = Repository::open(repo2.path()).expect("open repo");
    let target2 = head_sha(repo2.path());
    revise(&service2, &target2, Switches::default(), "revised message").expect("revise");
    service2
        .rebase_autosquash(&target2)
        .expect("rebase_autosquash");

    assert_eq!(log_summaries(repo2.path()), vec!["revised message"]);
    assert_eq!(
        std::fs::read_to_string(repo2.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
}

#[test]
fn instant_fixup_folds_in_immediately() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let target = head_sha(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    instant_fixup(&service, &target, Switches::default()).expect("instant_fixup");

    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}

#[test]
fn instant_squash_folds_in_immediately_with_a_new_message() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    let target = head_sha(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    instant_squash(
        &service,
        &target,
        Switches::default(),
        "instant squash message",
    )
    .expect("instant_squash");

    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
    assert_eq!(
        head_message(repo.path()),
        "initial commit\n\ninstant squash message"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}

/// Regression: `git commit` with nothing staged writes its complaint to
/// stdout and exits non-zero, so reading stderr alone produced an error
/// carrying no message. That is wagit's most common rejection, and with
/// errors reported in the status row rather than a modal, an empty one
/// leaves nothing on screen at all.
#[test]
fn a_rejection_reported_on_stdout_still_reaches_the_error_message() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    let error = commit(&service, Switches::default(), "nothing staged").expect_err("git refuses");

    let text = error.to_string();
    assert!(
        text.contains("nothing to commit"),
        "git's own words survive: {text:?}"
    );
}

/// `-C --reuse-message=` against real git, which is what the fake cannot
/// see. `--squash=` **accepts** `-C` where `--fixup=` refuses it, so the
/// reused message really does land - and wagit's own follow-up amend must
/// not then replace it, which is how issue #36's class came back on this
/// row during its own fix.
#[test]
fn augment_keeps_the_message_reuse_message_supplied() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "reuse me\n\nreuse body",
        ],
    );
    let source = head_rev(repo.path());
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "the target"],
    );
    let target = head_rev(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    service.stage_file("committed.txt").expect("stage");

    let switches = Switches {
        reuse_message: Some(&source),
        ..Switches::default()
    };
    augment(&service, &target, switches, "typed but unused").expect("augment");

    let message = head_message(repo.path());
    assert!(
        message.starts_with("squash! "),
        "the autosquash marker survives: {message:?}"
    );
    assert!(
        message.contains("reuse body"),
        "and `-C`'s message is what the commit carries: {message:?}"
    );
    assert!(
        !message.contains("typed but unused"),
        "not a message of wagit's, which git would refuse beside -C: {message:?}"
    );
}

/// The `--fixup=` side of the same question: git refuses `-C` there, so the
/// row fails loudly rather than quietly ignoring the switch. Magit reaches
/// the identical error, its own `args` carrying `-C` into the same command.
#[test]
fn revise_refuses_reuse_message_the_way_git_does() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "the target"],
    );
    let target = head_rev(repo.path());

    let switches = Switches {
        reuse_message: Some("HEAD"),
        ..Switches::default()
    };
    let error = revise(&service, &target, switches, "m").expect_err("git refuses -C with --fixup");

    assert!(
        format!("{error}").contains("--fixup"),
        "git's own complaint reaches the caller: {error}"
    );
}

fn head_rev(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}
