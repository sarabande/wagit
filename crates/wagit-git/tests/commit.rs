mod support;

use support::{init_repo, run};
use wagit_git::commands::{CommitOptions, commit, rebase_autosquash};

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

#[test]
fn plain_commit_with_a_message_and_all() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    commit(
        repo.path(),
        &CommitOptions {
            message: Some("second commit"),
            all: true,
            ..Default::default()
        },
    )
    .expect("commit");

    assert_eq!(
        log_summaries(repo.path()),
        vec!["second commit", "initial commit"]
    );
}

#[test]
fn extend_amends_staged_changes_into_head_without_editing_the_message() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    commit(
        repo.path(),
        &CommitOptions {
            amend: true,
            no_edit: true,
            ..Default::default()
        },
    )
    .expect("commit");

    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}

#[test]
fn reword_changes_only_the_message() {
    let repo = init_repo();

    commit(
        repo.path(),
        &CommitOptions {
            message: Some("reworded"),
            amend: true,
            only: true,
            allow_empty: true,
            ..Default::default()
        },
    )
    .expect("commit");

    assert_eq!(log_summaries(repo.path()), vec!["reworded"]);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
}

#[test]
fn instant_fixup_folds_the_fixup_into_its_target_via_autosquash_rebase() {
    let repo = init_repo();
    let target = String::from_utf8(
        std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(repo.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();

    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    commit(
        repo.path(),
        &CommitOptions {
            no_edit: true,
            fixup: Some(&target),
            ..Default::default()
        },
    )
    .expect("fixup commit");
    assert_eq!(
        log_summaries(repo.path()),
        vec!["fixup! initial commit", "initial commit"]
    );

    rebase_autosquash(repo.path(), &target).expect("rebase_autosquash");

    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}
