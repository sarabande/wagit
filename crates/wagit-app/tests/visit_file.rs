//! `RET` on a file row opens the worktree file in an editor (#180).
//!
//! Magit's `RET` there is `magit-diff-visit-file`, which wagit left inert
//! (see `App::visit`). The editor is `wagit.editor`, default `meowr`; the
//! tests point it at a stub script so nothing real is launched.

mod support;

use support::{init_repo, new_driver, run};

use wagit_app::driver::Ran;
use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::{LineKind, Node};

fn new_app(path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(path).expect("open repo"));
    App::new(service).expect("App::new")
}

/// A stub editor that records its argv, one argument per line, and exits.
fn stub_editor(repo: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let out = repo.join(".git").join("editor-argv");
    let script = repo.join(".git").join("stub-editor.sh");
    std::fs::write(
        &script,
        format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > '{}'\n", out.display()),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    run(repo, &["config", "wagit.editor", script.to_str().unwrap()]);
    out
}

fn enter() -> Key {
    Key::new(KeyCode::Enter)
}

fn select_first_file(app: &mut App) {
    let row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { .. }))
        .expect("a file row");
    app.select(row);
}

#[test]
fn return_on_a_file_row_runs_the_editor_on_the_terminal() {
    let repo = init_repo();
    let argv = stub_editor(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    select_first_file(&mut app);

    driver.press(&mut app, enter());

    assert!(
        matches!(driver.runner().ran(), [Ran::Terminal(_)]),
        "an editor owns the screen, so never a worker: {:?}",
        driver.runner().ran()
    );
    assert_eq!(std::fs::read_to_string(&argv).unwrap(), "committed.txt\n");
}

#[test]
fn return_on_a_section_header_runs_no_editor() {
    let repo = init_repo();
    let argv = stub_editor(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let header = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::SectionHeader { .. }))
        .expect("a section header");
    app.select(header);

    driver.press(&mut app, enter());

    assert!(
        !driver
            .runner()
            .ran()
            .iter()
            .any(|r| matches!(r, Ran::Terminal(_))),
        "{:?}",
        driver.runner().ran()
    );
    assert!(!argv.exists(), "the stub must not have run");
}

/// Five lines committed, then line 4 changed: the diff's hunk starts above
/// the change, so a hunk row and a diff line name different lines.
fn repo_with_a_changed_fourth_line() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("five.txt"), "a\nb\nc\nd\ne\n").unwrap();
    run(repo.path(), &["add", "five.txt"]);
    run(repo.path(), &["commit", "-qm", "five"]);
    std::fs::write(repo.path().join("five.txt"), "a\nb\nc\nD\ne\n").unwrap();
    repo
}

fn argv_after_return_on(
    app: &mut App,
    driver: &mut support::TestDriver,
    argv: &std::path::Path,
    pick: impl Fn(&Node) -> bool,
) -> String {
    let row = app
        .nodes()
        .iter()
        .position(pick)
        .expect("the row to press on");
    app.select(row);
    driver.press(app, enter());
    std::fs::read_to_string(argv).expect("the editor ran")
}

#[test]
fn return_on_an_added_diff_line_opens_at_its_line() {
    let repo = repo_with_a_changed_fourth_line();
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let got = argv_after_return_on(&mut app, &mut driver, &argv, |n| {
        matches!(
            n,
            Node::DiffLine {
                kind: LineKind::Add,
                ..
            }
        )
    });

    assert_eq!(got, "+4\nfive.txt\n");
}

#[test]
fn return_on_a_deleted_diff_line_opens_where_it_was() {
    let repo = repo_with_a_changed_fourth_line();
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // `-d` has no new number; the line that replaced it is 4.
    let got = argv_after_return_on(&mut app, &mut driver, &argv, |n| {
        matches!(
            n,
            Node::DiffLine {
                kind: LineKind::Del,
                ..
            }
        )
    });

    assert_eq!(got, "+4\nfive.txt\n");
}

#[test]
fn return_on_a_hunk_opens_at_its_first_changed_line() {
    let repo = repo_with_a_changed_fourth_line();
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let got = argv_after_return_on(&mut app, &mut driver, &argv, |n| {
        matches!(n, Node::Hunk { .. })
    });

    // Three lines of context sit above the change; the hunk starts at line
    // 1 but the change is at 4, which is where the editor should land.
    assert_eq!(
        got, "+4\nfive.txt\n",
        "the first changed line, not the hunk's context"
    );
}

#[test]
fn a_staged_line_is_translated_through_edits_made_after_staging() {
    let repo = repo_with_a_changed_fourth_line();
    run(repo.path(), &["add", "five.txt"]);
    // Two lines added on top *after* staging: index line 4 is now line 6.
    std::fs::write(repo.path().join("five.txt"), "x\ny\na\nb\nc\nD\ne\n").unwrap();
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // The path is in both sections now; press inside Staged.
    let staged_header = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: wagit_view::node::SectionKind::Staged,
                    ..
                }
            )
        })
        .expect("a Staged section");
    let add = staged_header
        + app.nodes()[staged_header..]
            .iter()
            .position(|n| {
                matches!(
                    n,
                    Node::DiffLine {
                        kind: LineKind::Add,
                        ..
                    }
                )
            })
            .expect("an added line under Staged");
    app.select(add);
    driver.press(&mut app, enter());
    let got = std::fs::read_to_string(&argv).expect("the editor ran");

    assert_eq!(got, "+6\nfive.txt\n", "the index's 4, the file's 6");
}

#[test]
fn return_on_the_deleted_last_line_opens_after_the_one_before_it() {
    // No row follows the deletion, so the next-row rule has nothing to read
    // and the previous row's number plus one is what answers.
    let repo = init_repo();
    std::fs::write(repo.path().join("three.txt"), "a\nb\nc\n").unwrap();
    run(repo.path(), &["add", "three.txt"]);
    run(repo.path(), &["commit", "-qm", "three"]);
    std::fs::write(repo.path().join("three.txt"), "a\nb\n").unwrap();
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let got = argv_after_return_on(&mut app, &mut driver, &argv, |n| {
        matches!(
            n,
            Node::DiffLine {
                kind: LineKind::Del,
                ..
            }
        )
    });

    assert_eq!(got, "+3\nthree.txt\n");
}

/// Opens the revision buffer for the newest commit and returns the argv the
/// editor got after `RET` on the first added line there.
fn argv_from_the_revisions_added_line(repo: &std::path::Path, argv: &std::path::Path) -> String {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    let commit = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit);
    driver.press(&mut app, enter());
    argv_after_return_on(&mut app, &mut driver, argv, |n| {
        matches!(
            n,
            Node::DiffLine {
                kind: LineKind::Add,
                ..
            }
        )
    })
}

#[test]
fn return_on_a_line_in_a_revision_opens_at_its_line() {
    let repo = repo_with_a_changed_fourth_line();
    run(repo.path(), &["commit", "-qam", "change four"]);
    let argv = stub_editor(repo.path());

    let got = argv_from_the_revisions_added_line(repo.path(), &argv);

    assert_eq!(got, "+4\nfive.txt\n");
}

#[test]
fn a_revision_line_is_translated_through_edits_made_since_the_commit() {
    let repo = repo_with_a_changed_fourth_line();
    run(repo.path(), &["commit", "-qam", "change four"]);
    // Two lines added on top *after* the commit: its line 4 is now line 6.
    std::fs::write(repo.path().join("five.txt"), "x\ny\na\nb\nc\nD\ne\n").unwrap();
    let argv = stub_editor(repo.path());

    let got = argv_from_the_revisions_added_line(repo.path(), &argv);

    assert_eq!(got, "+6\nfive.txt\n", "the commit's 4, the file's 6");
}

#[test]
fn return_on_a_hunk_in_a_stash_buffer_runs_no_editor() {
    // A stash buffer draws `Unstaged`/`Staged` headings of its own, so the
    // section alone does not say the rows number worktree or index lines:
    // they are the stash commit's. Only the status buffer's are.
    let repo = repo_with_a_changed_fourth_line();
    run(repo.path(), &["stash", "push", "-q"]);
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // The Stashes section opens collapsed: expand it, then visit the stash.
    let section = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(n, Node::SectionHeader { kind, .. }
                if *kind == wagit_view::node::SectionKind::Stashes)
        })
        .expect("a Stashes section");
    app.select(section);
    driver.press(&mut app, Key::new(KeyCode::Tab));
    let stash = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Stash { .. }))
        .expect("a stash row");
    app.select(stash);
    driver.press(&mut app, enter());
    let hunk = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Hunk { .. }))
        .expect("the stash buffer shows a hunk");
    app.select(hunk);
    driver.press(&mut app, enter());

    assert!(!argv.exists(), "no editor may start from a stash's hunk");
}

#[test]
fn a_staged_line_with_no_later_edit_maps_to_itself() {
    // The control for the translation test above: same file, same row, but
    // nothing changed after staging, so index line 4 is file line 4.
    let repo = repo_with_a_changed_fourth_line();
    run(repo.path(), &["add", "five.txt"]);
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let got = argv_after_return_on(&mut app, &mut driver, &argv, |n| {
        matches!(
            n,
            Node::DiffLine {
                kind: LineKind::Add,
                ..
            }
        )
    });

    assert_eq!(got, "+4\nfive.txt\n");
}

#[test]
fn return_on_a_file_in_a_revision_buffer_opens_it_at_the_top() {
    let repo = repo_with_a_changed_fourth_line();
    run(repo.path(), &["commit", "-qam", "change four"]);
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let commit = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit);
    driver.press(&mut app, enter());

    let got = argv_after_return_on(&mut app, &mut driver, &argv, |n| {
        matches!(n, Node::File { .. })
    });

    assert_eq!(got, "five.txt\n", "a file, no +N");
}

#[test]
fn an_older_revisions_line_is_translated_through_the_commits_since() {
    // The change under test is *not* HEAD: a later commit pushed it down two
    // lines, so reading the diff against HEAD instead of the shown commit
    // would leave the line where the shown commit had it.
    let repo = repo_with_a_changed_fourth_line();
    run(repo.path(), &["commit", "-qam", "change four"]);
    std::fs::write(repo.path().join("five.txt"), "x\ny\na\nb\nc\nD\ne\n").unwrap();
    run(repo.path(), &["commit", "-qam", "two lines on top"]);
    let argv = stub_editor(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let older = app
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::Commit { summary, .. } if summary == "change four"))
        .map(|(i, _)| i)
        .next()
        .expect("the older commit's row");
    app.select(older);
    driver.press(&mut app, enter());

    let got = argv_after_return_on(&mut app, &mut driver, &argv, |n| {
        matches!(
            n,
            Node::DiffLine {
                kind: LineKind::Add,
                ..
            }
        )
    });

    assert_eq!(got, "+6\nfive.txt\n", "its line 4, the file's 6");
}
