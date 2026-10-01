//! `run_git_interactive`: the one path where git is allowed to open an
//! editor, because wagit has suspended its own screen and handed the
//! terminal over.
//!
//! Everywhere else `GIT_EDITOR=true` is pinned, which makes git accept
//! whatever message it already generated. That pinning is a property of the
//! *runner*, not of git, so the exception is expressible without loosening
//! the rule.
//!
//! **These tests name the editor explicitly rather than through
//! `core.editor`.** `GIT_EDITOR` beats config in git's resolution order, so
//! a shell that exports one - as CI images and sandboxes routinely do -
//! would silently decide the outcome. Passing it as the caller's own pair
//! is what production does for `rebase -i` anyway.

use std::path::Path;

fn run(cwd: &Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .status()
        .expect("run git");
    assert!(status.success(), "git {args:?}");
}

fn git(cwd: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repo with `main` and a `topic` that has diverged, so a merge has a
/// message to edit.
fn diverged() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().expect("temp dir");
    run(dir.path(), &["init", "-q", "-b", "main"]);
    run(dir.path(), &["config", "user.email", "t@example.com"]);
    run(dir.path(), &["config", "user.name", "T"]);
    std::fs::write(dir.path().join("base.txt"), "base\n").unwrap();
    run(dir.path(), &["add", "."]);
    run(dir.path(), &["commit", "-q", "-m", "base"]);
    run(dir.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(dir.path().join("topic.txt"), "topic\n").unwrap();
    run(dir.path(), &["add", "."]);
    run(dir.path(), &["commit", "-q", "-m", "on topic"]);
    run(dir.path(), &["checkout", "-q", "main"]);
    std::fs::write(dir.path().join("main.txt"), "main\n").unwrap();
    run(dir.path(), &["add", "."]);
    run(dir.path(), &["commit", "-q", "-m", "on main"]);
    dir
}

/// The editor really runs, and what it writes is what git commits. A shell
/// one-liner stands in for `$EDITOR`: git invokes it with the path of the
/// file to edit, exactly as it would a real one.
#[test]
fn the_editor_git_resolves_is_the_one_that_runs() {
    let repo = diverged();
    wagit_git::commands::run_git_interactive(
        &["merge", "--edit", "topic"],
        repo.path(),
        &[(
            "GIT_EDITOR",
            "sh -c 'printf %s \"written by the editor\" > \"$1\"' --",
        )],
    )
    .expect("merge --edit");

    assert_eq!(
        git(repo.path(), &["log", "--format=%s", "-1"]),
        "written by the editor",
        "git opened the editor and took its answer"
    );
}

/// And a failure is a failure: the editor exiting non-zero aborts the
/// merge, as it does on the command line.
#[test]
fn an_editor_that_refuses_aborts_the_command() {
    let repo = diverged();
    let before = git(repo.path(), &["rev-parse", "HEAD"]);

    let result = wagit_git::commands::run_git_interactive(
        &["merge", "--edit", "topic"],
        repo.path(),
        &[("GIT_EDITOR", "false")],
    );

    assert!(result.is_err(), "git reported the editor's refusal");
    assert_eq!(
        git(repo.path(), &["rev-parse", "HEAD"]),
        before,
        "and nothing was committed"
    );
}

/// The rule the exception is carved out of: an ordinary captured command
/// still refuses to open one, whatever the environment says.
#[test]
fn the_ordinary_runner_still_pins_the_editor_off() {
    let repo = diverged();
    run(repo.path(), &["config", "core.editor", "false"]);

    // The captured path pins `GIT_EDITOR=true`, which wins over the
    // `core.editor` above - so `false` is never reached.: `GIT_EDITOR=true` accepts
    // git's own generated message rather than running `false`.
    let service = wagit_git::Repository::open(repo.path()).expect("open");
    use wagit_domain::service::prelude::*;
    service
        .merge(&wagit_domain::service::MergeOptions {
            ff_only: false,
            no_ff: false,
            no_commit: false,
            squash: false,
            strategy: None,
            edit: false,
            target: "topic",
        })
        .expect("merge");

    assert!(
        git(repo.path(), &["log", "--format=%s", "-1"]).starts_with("Merge branch"),
        "git's own message, the editor never having been asked"
    );
}
