//! `wagit --rewrite-todo`: the mode `r m`/`r w`/`r k` point
//! `GIT_SEQUENCE_EDITOR` at.
//!
//! Magit's answer to "git wants to open an editor" is `with-editor`,
//! pointing the variable at emacsclient so Emacs hosts it. This is the
//! same move with wagit in Emacs' place - which is why the binary has to
//! be runnable as something other than a TUI, and why the only end-to-end
//! test of it lives here: `CARGO_BIN_EXE_wagit` exists in this package's
//! tests and nowhere else.

use std::path::Path;
use std::process::Command;

const TODO: &str = "pick aaaa1111 first\npick bbbb2222 second\n";

fn rewrite(dir: &Path, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_wagit"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("run wagit")
}

/// **Every refusal here asserts what wagit *said*, not merely that it
/// exited non-zero.** The temp dir these run in is not a repository, so a
/// wagit that ignored the flag entirely and fell through to the TUI would
/// fail too - with "not a git repository", having rewritten nothing and
/// noticed nothing. All three refusal tests passed that way before the
/// mode existed.
fn refused_naming(out: &std::process::Output, mention: &str) {
    let said = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success(), "should have failed: {said}");
    assert!(
        said.contains(mention),
        "{said:?} never mentions {mention:?}"
    );
}

#[test]
fn the_rewriter_turns_the_targets_pick_into_the_action_it_names() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let todo = dir.path().join("git-rebase-todo");
    std::fs::write(&todo, TODO).expect("write todo");

    let out = rewrite(
        dir.path(),
        &[
            "--rewrite-todo",
            "edit",
            "bbbb2222",
            &todo.display().to_string(),
        ],
    );

    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        std::fs::read_to_string(&todo).expect("read todo"),
        "pick aaaa1111 first\nedit bbbb2222 second\n"
    );
}

/// git runs this with the todo's path appended to whatever wagit put in
/// the variable, so the target really does arrive as a full object name
/// while the todo holds an abbreviation of it.
#[test]
fn a_full_object_name_finds_the_todos_abbreviation_of_it() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let todo = dir.path().join("git-rebase-todo");
    std::fs::write(&todo, TODO).expect("write todo");

    let out = rewrite(
        dir.path(),
        &[
            "--rewrite-todo",
            "remove",
            "bbbb2222444455556666777788889999",
            &todo.display().to_string(),
        ],
    );

    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        std::fs::read_to_string(&todo).expect("read todo"),
        "pick aaaa1111 first\nnoop\n# pick bbbb2222 second\n"
    );
}

/// A sequence editor that cannot do what it was asked must fail loudly:
/// git aborts the rebase on a non-zero editor, where a silent success
/// would run the todo unchanged and quietly do the wrong thing.
#[test]
fn an_action_naming_no_row_is_refused_and_the_todo_left_alone() {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let todo = dir.path().join("git-rebase-todo");
    std::fs::write(&todo, TODO).expect("write todo");

    let out = rewrite(
        dir.path(),
        &[
            "--rewrite-todo",
            "squash",
            "bbbb2222",
            &todo.display().to_string(),
        ],
    );

    refused_naming(&out, "squash");
    assert_eq!(std::fs::read_to_string(&todo).expect("read todo"), TODO);
}

#[test]
fn a_todo_that_is_not_there_is_refused() {
    let dir = tempfile::TempDir::new().expect("temp dir");

    let out = rewrite(
        dir.path(),
        &["--rewrite-todo", "edit", "bbbb2222", "no-such-todo"],
    );

    refused_naming(&out, "no-such-todo");
}

#[test]
fn the_mode_needs_an_action_a_target_and_a_file() {
    let dir = tempfile::TempDir::new().expect("temp dir");

    let out = rewrite(dir.path(), &["--rewrite-todo", "edit"]);

    refused_naming(&out, "--rewrite-todo");
}
