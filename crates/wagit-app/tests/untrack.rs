//! `K`, `magit-file-untrack` - `git rm --cached` on the file at point.
//! Real Magit defaults its completing-read to `magit-current-file`
//! (`magit-read-file`, checked against `magit-files.el`) and only
//! confirms when a *region* selects several files - wagit has no
//! multi-select cursor, so the single-file path this exercises is the
//! whole feature: no picker, no confirmation, matching the same
//! act-on-point directness `s`/`u`/`k` already have.

mod support;

use support::{init_repo, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::{Node, SectionKind};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn tracked_files(repo: &std::path::Path) -> Vec<String> {
    String::from_utf8(
        std::process::Command::new("git")
            .args(["ls-files"])
            .current_dir(repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .lines()
    .map(str::to_string)
    .collect()
}

fn file_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::File { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no File node for {path}"))
}

fn hunk_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::Hunk { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no Hunk node for {path}"))
}

/// `K` on an unstaged file's row untracks it - the file itself is
/// untouched (`git rm --cached`, not `rm`), it just falls out of the
/// index and reappears as untracked.
#[test]
fn untrack_on_a_file_removes_it_from_the_index_but_not_the_worktree() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));

    app.handle_key(key('K'));

    assert!(
        !tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "no longer in the index"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n",
        "the worktree file is untouched - `--cached` only touches the index"
    );
}

/// `K` is bound in the base keymap Magit shares across every buffer
/// (`magit-mode-map`, not `magit-status-mode-map` alone - checked against
/// a real keymap dump), so it acts on a revision buffer's file row too,
/// not only the status buffer's.
#[test]
fn untrack_works_from_the_revision_buffer_too() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_log().expect("open_log");
    app.handle_key(Key::new(KeyCode::Enter));
    assert!(matches!(
        app.view().header,
        wagit_view::Header::Revision { .. }
    ));
    app.select(file_row_index(&app, "committed.txt"));

    app.handle_key(key('K'));

    assert!(
        !tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "untrack acts on the real working file, not something scoped to the revision shown"
    );
}

/// `magit-file-untrack`'s own candidate list (`magit-list-files`, with
/// `magit-untracked-files` explicitly excluded - checked against
/// `magit-files.el`) never includes an untracked path, so real Magit's
/// prompt would open with no default from an Untracked row rather than
/// naming it. This matters most for a *stash* buffer's own "Untracked
/// files" section, which shows a frozen snapshot - the path at point
/// there may not name the same file today, so acting on it at all (rather
/// than declining) risks untracking an unrelated live file. The status
/// buffer's own Untracked section is the simpler case pinned here.
#[test]
fn untrack_does_nothing_on_an_untracked_file_row() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "new.txt"));

    app.handle_key(key('K'));

    assert!(
        repo.path().join("new.txt").exists(),
        "the untracked file is left alone entirely"
    );
    assert!(
        !tracked_files(repo.path()).contains(&"new.txt".to_string()),
        "still untracked - not accidentally added to the index either"
    );
}

/// Real Magit's own default (`magit-section-value-if '(file submodule)`)
/// matches only the section *at point*, with no walk up to an enclosing
/// file - a hunk's section class is `hunk`, not `file`, so pressing `K`
/// from inside one opens Magit's prompt with nothing filled in rather
/// than naming the file the hunk belongs to. wagit has no completing-read
/// to hand that "no default" case to, so it declines instead of guessing.
#[test]
fn untrack_does_nothing_from_a_hunk_row() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));

    app.handle_key(key('K'));

    assert!(
        tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "a hunk row's default does not walk up to its file, unlike `i`'s"
    );
}

/// The scenario `untrack_does_nothing_on_an_untracked_file_row` cannot
/// reach: the status buffer's own Untracked row is self-limiting even
/// without the fix above (`git rm --cached` on a path that was never in
/// the index just errors), but a *stash* buffer's "Untracked files"
/// section shows a frozen snapshot - the live worktree can easily have
/// moved on since. Here a different, currently-*tracked* file ends up at
/// the same path the stashed snapshot names; `K` there must not touch it.
#[test]
fn untrack_does_nothing_on_a_stashed_untracked_row_even_when_the_path_is_now_a_live_tracked_file() {
    let repo = init_repo();
    std::fs::write(repo.path().join("shared.txt"), "stashed away\n").unwrap();
    run(repo.path(), &["stash", "push", "-u", "-m", "mixed", "-q"]);
    // The stash pop above cleared the worktree; a *different* shared.txt
    // now exists and is genuinely tracked.
    std::fs::write(repo.path().join("shared.txt"), "a real tracked file\n").unwrap();
    run(repo.path(), &["add", "shared.txt"]);
    run(
        repo.path(),
        &["commit", "-q", "-m", "add shared.txt for real"],
    );

    let mut app = new_app(repo.path());
    let stashes_header = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::Stashes,
                    ..
                }
            )
        })
        .expect("a Stashes section");
    app.select(stashes_header);
    app.toggle().expect("unfold Stashes");
    let stash_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Stash { .. }))
        .expect("a stash row");
    app.select(stash_row);
    app.visit().expect("RET shows the stash");

    app.select(file_row_index(&app, "shared.txt"));
    app.handle_key(key('K'));

    assert!(
        tracked_files(repo.path()).contains(&"shared.txt".to_string()),
        "the live tracked file must survive untouched, even though a \
         stashed snapshot names the same path"
    );
}

/// No file at point - a section header, say - is a silent no-op, the same
/// shape as every other row action this repo declines rather than
/// approximates.
#[test]
fn untrack_does_nothing_without_a_file_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());
    app.select(0); // the "Staged changes" section header

    app.handle_key(key('K'));

    assert!(
        tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "a section header names no file, so untrack has nothing to act on"
    );
}
