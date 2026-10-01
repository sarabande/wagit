//! `r i`/`r m`/`r w`/`r k` at the git layer: which invocation each row
//! builds, and where its todo comes from.
//!
//! `r i` hands the todo to the user's own editor; the other three point
//! `GIT_SEQUENCE_EDITOR` at a filter that rewrites it and exits. This file
//! is about the *invocation* - `-i`, `--root`, the comment-character pin,
//! and which of wagit's two runners the row goes through - so the filter
//! here is a shell one-liner standing in for wagit's own binary, which is
//! what production points it at. The rewriting itself is
//! `wagit_domain::rebase::rewrite_todo`, tested there.
//!
//! **These tests name the editor through repository config, never the
//! environment.** A shell exporting `GIT_EDITOR`/`GIT_SEQUENCE_EDITOR`
//! beats config in git's resolution order and would silently decide the
//! outcome - the hazard `interactive_editor.rs` records at length.

use std::path::Path;

use wagit_domain::rebase::{Base, TodoAction};
use wagit_git::commands::{RebaseOptions, rebase_interactive, rebase_todo, todo_rewriter_command};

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

/// Three commits on `main`, oldest first: `one`, `two`, `three`.
fn three_commits() -> tempfile::TempDir {
    let dir = tempfile::TempDir::new().expect("temp dir");
    run(dir.path(), &["init", "-q", "-b", "main"]);
    run(dir.path(), &["config", "user.email", "t@example.com"]);
    run(dir.path(), &["config", "user.name", "T"]);
    for name in ["one", "two", "three"] {
        std::fs::write(dir.path().join(format!("{name}.txt")), name).unwrap();
        run(dir.path(), &["add", "."]);
        run(dir.path(), &["commit", "-q", "-m", name]);
    }
    dir
}

/// A stand-in for wagit's own `--rewrite-todo` mode: an executable git can
/// invoke with the todo's path, which edits it in place.
fn filter(dir: &Path, name: &str, script: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("write filter");
    let mut perms = std::fs::metadata(&path).expect("stat").permissions();
    std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o755);
    std::fs::set_permissions(&path, perms).expect("chmod");
    path.display().to_string()
}

fn switches() -> RebaseOptions<'static> {
    RebaseOptions {
        keep_empty: false,
        update_refs: false,
        committer_date_is_author_date: false,
        ignore_date: false,
        autosquash: false,
        autostash: false,
        no_verify: false,
        interactive: false,
        rebase_merges: None,
        // Never read: these rows name where to start replaying from
        // through `Base`, the way `rebase_subset` names it through its own
        // two arguments.
        onto: "",
    }
}

fn rebasing(dir: &Path) -> bool {
    dir.join(".git/rebase-merge").exists()
}

/// The last invocation wagit recorded in this repository - the `$` buffer's
/// own view of what ran.
fn last_run(dir: &Path) -> wagit_domain::types::ProcessEntry {
    wagit_git::commands::process_log(dir)
        .pop()
        .expect("the rebase was recorded")
}

/// `r m`: the rewritten todo says `edit`, so git replays that commit and
/// stops on it rather than running to the end.
#[test]
fn an_edit_rebase_stops_on_the_commit_its_todo_names() {
    let dir = three_commits();
    let two = git(dir.path(), &["rev-parse", "HEAD^"]);
    let editor = filter(dir.path(), "edit.sh", r#"sed -i "1s/^pick/edit/" "$1""#);

    rebase_todo(
        dir.path(),
        &Base::Since(format!("{two}^")),
        &switches(),
        TodoAction::Edit,
        &editor,
    )
    .expect("rebase -i");

    assert!(rebasing(dir.path()), "the rebase should have stopped");
    assert_eq!(git(dir.path(), &["rev-parse", "HEAD"]), two);
    // The captured runner, which `a_reword_hands_the_terminal_over` is the
    // other half of: git's own report of what it did is in the process
    // log, where the terminal runner leaves nothing.
    assert!(!last_run(dir.path()).output.is_empty());
}

/// `Base::Root` is the commit with no parent to name, so the invocation
/// has to reach it with `--root` and no revision at all. An `edit` on the
/// todo's first line therefore stops on the repository's very first commit.
#[test]
fn a_root_commit_is_reached_with_root_rather_than_a_parent() {
    let dir = three_commits();
    let one = git(dir.path(), &["rev-list", "--max-parents=0", "HEAD"]);
    let editor = filter(dir.path(), "edit.sh", r#"sed -i "1s/^pick/edit/" "$1""#);

    rebase_todo(
        dir.path(),
        &Base::Root,
        &switches(),
        TodoAction::Edit,
        &editor,
    )
    .expect("rebase -i --root");

    assert!(rebasing(dir.path()));
    assert_eq!(git(dir.path(), &["rev-parse", "HEAD"]), one);
}

/// `r k` writes `noop` and comments the original line out beneath it, so
/// the invocation must pin the comment character the way magit's own
/// `-c core.commentChar=#` does. Checked against real git: with the
/// repository saying `;`, the unpinned run dies on "invalid command '#'".
#[test]
fn removing_a_commit_survives_a_repository_whose_comment_character_is_not_hash() {
    let dir = three_commits();
    run(dir.path(), &["config", "core.commentChar", ";"]);
    let one = git(dir.path(), &["rev-list", "--max-parents=0", "HEAD"]);
    let editor = filter(
        dir.path(),
        "drop.sh",
        r#"sed -i "1s/^pick/noop\n# pick/" "$1""#,
    );

    rebase_todo(
        dir.path(),
        &Base::Root,
        &switches(),
        TodoAction::Remove,
        &editor,
    )
    .expect("rebase -i --root");

    assert!(
        !rebasing(dir.path()),
        "the rebase should have run to the end"
    );
    assert_eq!(git(dir.path(), &["log", "--format=%s"]), "three\ntwo");
    assert!(!git(dir.path(), &["log", "--format=%H"]).contains(&one));
}

/// `r w` is the one rewriting row that still needs a *message* editor -
/// `edit` and `noop` stop or drop a commit, `reword` exists to open one -
/// so it goes through the runner that hands the terminal over and leaves
/// `GIT_EDITOR` to git, where the other two keep the `GIT_EDITOR=true`
/// pin every captured command carries.
///
/// **Asserted through the process log rather than by watching a message
/// change.** A shell exporting `GIT_EDITOR` beats `core.editor` in git's
/// resolution order - this repo already records that hazard, an ordinary
/// interactive shell being one such shell - so a message-editor assertion
/// would report the developer's environment rather than wagit's choice.
/// The log tells the two runners apart with nothing ambient in the way:
/// the terminal runner captures no output, so it records the invocation
/// with none.
#[test]
fn a_reword_hands_the_terminal_over_rather_than_capturing_the_run() {
    let dir = three_commits();
    let two = git(dir.path(), &["rev-parse", "HEAD^"]);
    // Whatever git generated, accepted: the point here is which runner
    // ran, and a repository with no editor configured would drop a real
    // `vi` into the test harness.
    run(dir.path(), &["config", "core.editor", "true"]);
    let editor = filter(dir.path(), "reword.sh", r#"sed -i "1s/^pick/reword/" "$1""#);

    rebase_todo(
        dir.path(),
        &Base::Since(format!("{two}^")),
        &switches(),
        TodoAction::Reword,
        &editor,
    )
    .expect("rebase -i");

    assert!(!rebasing(dir.path()), "the reword should have completed");
    let entry = last_run(dir.path());
    assert!(entry.command.starts_with("git rebase -i"), "{entry:?}");
    assert_eq!(entry.output, "", "the terminal runner captures nothing");
}

/// `r i` pins nothing: the todo is what the user asked to see, so git
/// resolves the sequence editor by its own rules. Were the `true` pin the
/// other rebase rows carry left on, this would run to the end instead of
/// stopping.
#[test]
fn an_interactive_rebase_hands_the_todo_to_the_users_own_editor() {
    let dir = three_commits();
    let two = git(dir.path(), &["rev-parse", "HEAD^"]);
    let editor = filter(dir.path(), "edit.sh", r#"sed -i "1s/^pick/edit/" "$1""#);
    run(dir.path(), &["config", "sequence.editor", &editor]);

    rebase_interactive(dir.path(), &Base::Since(format!("{two}^")), &switches())
        .expect("rebase -i");

    assert!(rebasing(dir.path()), "the user's editor should have run");
    assert_eq!(git(dir.path(), &["rev-parse", "HEAD"]), two);
}

/// **`wagit_domain::rebase::rewrite_todo` leaves a `--rebase-merges`
/// todo's `merge -C <hash> <label>` line untouched even when it targets
/// that very commit - and so does real magit (#79's own arch-review
/// catch).** `magit-rebase--perl-editor`'s rewrite is
/// `s/^pick %s/%s %s/`, anchored on `^pick `; a merge commit is never
/// written as a `pick` line under `--rebase-merges`, so magit's own
/// rewriter cannot touch it either. This captures a *real* todo from git
/// itself (not a hand-built fixture) to prove the shape actually produced
/// is the one the doc comment describes.
#[test]
fn rewrite_todo_leaves_a_rebase_merges_todos_merge_line_alone() {
    use wagit_domain::rebase::rewrite_todo;

    let dir = tempfile::TempDir::new().expect("temp dir");
    run(dir.path(), &["init", "-q", "-b", "main"]);
    run(dir.path(), &["config", "user.email", "t@example.com"]);
    run(dir.path(), &["config", "user.name", "T"]);
    std::fs::write(dir.path().join("base.txt"), "base").unwrap();
    run(dir.path(), &["add", "."]);
    run(dir.path(), &["commit", "-q", "-m", "base"]);
    run(dir.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(dir.path().join("feature.txt"), "feature").unwrap();
    run(dir.path(), &["add", "."]);
    run(dir.path(), &["commit", "-q", "-m", "on feature"]);
    run(dir.path(), &["checkout", "-q", "main"]);
    std::fs::write(dir.path().join("main.txt"), "main").unwrap();
    run(dir.path(), &["add", "."]);
    run(dir.path(), &["commit", "-q", "-m", "on main"]);
    run(
        dir.path(),
        &["merge", "-q", "--no-ff", "-m", "merge feature", "feature"],
    );
    let merge_sha = git(dir.path(), &["rev-parse", "HEAD"]);

    // Copy git's own `--rebase-merges` todo out before accepting it
    // unedited - nothing here inserts an `edit`/`break`, so the rebase
    // runs straight to completion and deletes `rebase-merge/` itself,
    // leaving nothing to read afterward unless it is saved first.
    let captured = dir.path().join("captured-todo");
    let editor = filter(
        dir.path(),
        "capture.sh",
        &format!(r#"cp "$1" "{}""#, captured.display()),
    );
    let base = git(dir.path(), &["rev-list", "--max-parents=0", "HEAD"]);
    let mut options = switches();
    options.rebase_merges = Some("--rebase-merges=no-rebase-cousins");
    rebase_todo(
        dir.path(),
        &Base::Since(base),
        &options,
        TodoAction::Edit,
        &editor,
    )
    .expect("rebase -i --rebase-merges");
    assert!(
        !rebasing(dir.path()),
        "nothing was rewritten, so the rebase should have run to completion"
    );
    let todo = std::fs::read_to_string(&captured).expect("read the captured todo");
    assert!(
        todo.contains("merge -C"),
        "a real --rebase-merges todo should carry a merge line: {todo}"
    );

    let rewritten = rewrite_todo(&todo, TodoAction::Edit, &merge_sha);

    assert_eq!(
        rewritten, todo,
        "a merge line is never rewritten, matching magit's own `^pick` anchor"
    );
}

/// git hands the sequence editor to a shell when it holds anything a shell
/// would treat specially, so wagit's own path has to survive being one
/// word of it.
#[test]
fn the_rewriter_command_quotes_the_program_it_names() {
    let command = todo_rewriter_command(
        Path::new("/srv/someone's files/wagit"),
        TodoAction::Reword,
        "deadbeef",
    );

    assert_eq!(
        command,
        r"'/srv/someone'\''s files/wagit' --rewrite-todo reword deadbeef"
    );
}
