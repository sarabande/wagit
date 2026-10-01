//! `a`/`v`, `magit-apply`/`magit-reverse` - applying or reversing the
//! change at point against the *worktree only*, never the index. Real
//! Magit resolves `magit-diff-type` as `'committed` unconditionally for
//! the whole revision *and* stash buffer, which is what makes every row
//! of either qualify, and refuses on a working-tree section with "Change
//! is already in the working tree" / "Cannot reverse unstaged changes" -
//! checked against `magit-apply.el`, not assumed. A `Plain` diff buffer's
//! own type is not uniform the way revision/stash's is - see
//! `plain_diff_allows` in `git_actions.rs` for the per-query classification,
//! itself checked live against `magit-diff-type` for each of
//! `magit-diff-working-tree`/`-staged`/`-unstaged`/`-range`.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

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

fn file_contents(repo: &std::path::Path) -> String {
    std::fs::read_to_string(repo.join("committed.txt")).unwrap()
}

fn hunk_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::Hunk { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no Hunk node for {path}"))
}

fn file_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::File { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no File node for {path}"))
}

/// A silent refusal and a wrongly-permitted-then-git-rejected attempt both
/// leave the file byte-identical, so `file_contents` alone cannot tell them
/// apart - a real gap an arch-review caught, since a mutation that wrongly
/// let `plain_diff_allows` permit an operation on an Unstaged/Staged plain
/// diff still left every refusal test green (the fed hunk's "new" side is
/// always already the current worktree/index content there, so `git apply`
/// fails on its own and produces the same unchanged file, just via
/// `Status::Error` rather than a clean no-op). Checking the status row
/// stayed `Hints` (never touched `handle_key`'s error arm) is what actually
/// distinguishes "refused by design" from "attempted and coincidentally
/// failed".
fn assert_refused_cleanly(app: &App) {
    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Hints),
        "expected a silent no-op, not a git error: {:?}",
        match app.view().status {
            wagit_view::StatusLine::Error(e) => e.to_string(),
            _ => String::new(),
        }
    );
}

fn confirm_prompt(app: &App) -> String {
    match app.view().modal.expect("a prompt is open") {
        wagit_view::ModalView::Confirm { prompt } => prompt.to_string(),
        _ => panic!("expected a confirmation prompt"),
    }
}

/// Opens the revision buffer for the log's *second* row - `init_repo`'s
/// own commit plus two more pushes the commit under test one row below
/// HEAD, which is what lets a test set up "the worktree has since moved
/// on" without the target commit being what's currently checked out.
fn open_second_commit(driver: &mut TestDriver, app: &mut App) {
    app.open_log().expect("open_log");
    driver.press(app, key('n'));
    driver.press(app, Key::new(KeyCode::Enter));
    assert!(
        matches!(app.view().header, wagit_view::Header::Revision { .. }),
        "expected the revision buffer to open"
    );
}

/// `a` on a hunk from an *older* commit re-applies that commit's own
/// change to the current worktree - the case `s`/`u` cannot reach at all,
/// since there is no index entry for a committed hunk to stage against.
#[test]
fn apply_on_a_hunk_reapplies_an_older_commits_change_to_the_worktree() {
    let repo = init_repo();
    // second commit: line2 -> CHANGED
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    // third commit: line2 back to its original text - HEAD no longer
    // carries the change the test applies.
    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "third commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_second_commit(&mut driver, &mut app);
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "the second commit's own change is back in the worktree"
    );
    let status = String::from_utf8(
        std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(repo.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(
        status.trim_end(),
        " M committed.txt",
        "unstaged only - apply never touches the index (leading space is \
         porcelain's index column, staying clean)"
    );
}

/// `a` on a `File` row applies every one of its hunks in one patch.
#[test]
fn apply_on_a_file_row_applies_every_hunk() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "third commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_second_commit(&mut driver, &mut app);
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(file_contents(repo.path()), "line1\nCHANGED\nline3\n");
}

/// `a` on a `File` row of a file that ends mid-line - the whole-file
/// patch, where `\ No newline at end of file` lands *inside* a
/// concatenation of hunk blocks rather than at the end of the only one.
///
/// Worth its own test rather than being assumed from the hunk-level
/// case: `build_file_patch` exists precisely because a whole-file patch
/// is not one hunk's patch repeated, and every other marker test drives
/// a single-hunk file. The file is deliberately long enough for two
/// separated hunks, so only the second carries markers.
#[test]
fn apply_on_a_file_row_that_ends_mid_line_applies_every_hunk() {
    let repo = init_repo();
    let base: String = (1..=30)
        .map(|n| format!("line{n}"))
        .collect::<Vec<_>>()
        .join("\n");
    let changed = base.replace("line2\n", "TWO\n").replace("line30", "THIRTY");
    std::fs::write(repo.path().join("committed.txt"), &base).unwrap();
    run(
        repo.path(),
        &["commit", "-q", "-am", "a file ending mid-line"],
    );
    std::fs::write(repo.path().join("committed.txt"), &changed).unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    std::fs::write(repo.path().join("committed.txt"), &base).unwrap();
    run(repo.path(), &["commit", "-q", "-am", "third commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_second_commit(&mut driver, &mut app);
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(
        file_contents(repo.path()),
        changed,
        "both hunks reapplied, and the file still ends mid-line"
    );
}

/// `v` asks first, matching `magit-reverse-hunk`'s own `magit-confirm`
/// call - unlike `a`, whose `magit-apply` never confirms.
#[test]
fn reverse_asks_before_touching_the_worktree() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('v'));

    assert_eq!(
        confirm_prompt(&app),
        "Reverse hunk in committed.txt? (y or n)"
    );
    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "nothing happens until the prompt is answered"
    );
}

/// Answering `y` reverses the hunk in the worktree only - HEAD (and the
/// index) still carry the change, so `git status` shows it as an
/// unstaged modification rather than gone from history.
#[test]
fn reverse_on_a_hunk_undoes_that_commits_change_in_the_worktree_only() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('v'));
    driver.press(&mut app, key('y'));

    assert_eq!(file_contents(repo.path()), "line1\nline2\nline3\n");

    let log = String::from_utf8(
        std::process::Command::new("git")
            .args(["log", "-1", "--format=%s"])
            .current_dir(repo.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(
        log.trim(),
        "second commit",
        "history is untouched - only the worktree changed"
    );
}

/// Magit's own exclusion: `a`/`v` refuse on the status buffer's own
/// working-tree sections ("Change is already in the working tree" /
/// "Cannot reverse unstaged changes"), which here is not a message but a
/// silent no-op, matching every other row this repo declines rather than
/// approximates.
#[test]
fn apply_and_reverse_do_nothing_on_a_status_buffer_hunk() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));
    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "apply does nothing outside a diff buffer"
    );

    driver.press(&mut app, key('v'));
    assert!(
        app.view().modal.is_none(),
        "reverse does not even open a confirmation outside a diff buffer"
    );
}

/// The other half of Magit's own exclusion: a `Plain` diff buffer whose
/// query is `'unstaged` refuses both, the same as the status buffer's own
/// inline Unstaged section. Checked live (`emacs -Q --batch`,
/// `magit-diff-type` after `magit-diff-unstaged`), not assumed - an
/// earlier version of this test used `d w` (`magit-diff-working-tree`)
/// here, which turned out to be the *wrong* case: that command passes
/// `'committed` explicitly (`magit-diff-setup-buffer`'s own `type`
/// argument), so `a`/`v` are supposed to work there. See
/// `apply_works_in_a_worktree_diff_buffer` below for the corrected case.
#[test]
fn apply_and_reverse_do_nothing_in_an_unstaged_diff_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('u'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Unstaged changes"),
        "expected the `d u` plain diff buffer to open"
    );
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));
    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "apply does nothing in an unstaged plain diff buffer"
    );
    assert_refused_cleanly(&app);

    driver.press(&mut app, key('v'));
    assert!(
        app.view().modal.is_none(),
        "reverse does not open a confirmation in an unstaged plain diff buffer either"
    );
}

/// A `Plain` diff buffer whose query is `'committed` - `d w`
/// (`magit-diff-working-tree`) - allows both, the same as the revision and
/// stash buffers. Checked live, not assumed (see the note on the test
/// above): `magit-diff-working-tree` passes `'committed` to
/// `magit-diff-setup-buffer` explicitly, bypassing the range-based
/// fallback entirely. `v` here reverts the worktree's own uncommitted
/// change back toward HEAD's content - a real, useful case distinct from
/// `k` (discard) only in which code path reaches the same result.
#[test]
fn reverse_works_in_a_worktree_diff_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Changes from HEAD to working tree"),
        "expected the `d w` plain diff buffer to open"
    );
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('v'));
    assert_eq!(
        confirm_prompt(&app),
        "Reverse hunk in committed.txt? (y or n)"
    );
    driver.press(&mut app, key('y'));

    assert_eq!(
        file_contents(repo.path()),
        "line1\nline2\nline3\n",
        "the worktree's own change is reverted"
    );
}

/// The other direction on the same `'committed` entry point as the test
/// above - an arch-review catch: with only a reverse test on `Worktree`, a
/// mutation carving `Worktree` out of the shared `true` arm into its own
/// `op == ApplyOp::Reverse` arm (still `true` for the one op that test
/// exercises) would have gone undetected. A diff buffer's subject is
/// captured at open time, not re-read, so `a` still reapplies the hunk it
/// holds regardless of what happened to the file since - proven here by
/// resetting the worktree back to HEAD's content out from under the open
/// buffer before pressing `a`.
#[test]
fn apply_works_in_a_worktree_diff_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    app.select(hunk_row_index(&app, "committed.txt"));

    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nline3\n").unwrap();

    driver.press(&mut app, key('a'));

    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "the buffer's own captured hunk is reapplied"
    );
}

/// The other `'committed` entry point - `d r` (`magit-diff-range`) - via
/// its own query construction path in `App::diff_query`, distinct from
/// `d w`'s. Mirrors `apply_on_a_hunk_reapplies_an_older_commits_change_to_the_worktree`
/// but reached through a range diff rather than the revision buffer.
#[test]
fn apply_works_in_a_range_diff_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "third commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('r'));
    for c in "HEAD~2..HEAD~1".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { .. }),
        "expected the `d r` range diff buffer to open"
    );
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "the range's own change (introduced by the second commit) is reapplied"
    );
}

/// The other direction for the same `d r` entry point - closes the same
/// arch-review gap `apply_works_in_a_worktree_diff_buffer` closes, for
/// `Range` instead of `Worktree`.
#[test]
fn reverse_works_in_a_range_diff_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('r'));
    for c in "HEAD~1..HEAD".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('v'));
    driver.press(&mut app, key('y'));

    assert_eq!(
        file_contents(repo.path()),
        "line1\nline2\nline3\n",
        "the range's own change is undone in the worktree"
    );
}

/// A `Plain` diff buffer whose query is `'staged` - `d s`
/// (`magit-diff-staged`) - splits the two operations: `magit-apply`
/// refuses it outright ("Change is already in the working tree"), but
/// `magit-reverse` allows it - reversing a staged hunk in the worktree
/// while leaving the index alone, the same asymmetry the revision/stash
/// buffers already exercise, now proven for a live `git diff --cached`
/// read too.
#[test]
fn apply_is_refused_but_reverse_works_in_a_staged_diff_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('s'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Staged changes"),
        "expected the `d s` plain diff buffer to open"
    );
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));
    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "apply is refused - the change is already in the working tree"
    );
    assert_refused_cleanly(&app);

    driver.press(&mut app, key('v'));
    driver.press(&mut app, key('y'));
    assert_eq!(
        file_contents(repo.path()),
        "line1\nline2\nline3\n",
        "reverse undoes the staged hunk in the worktree only"
    );
    let status = String::from_utf8(
        std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(repo.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    assert_eq!(
        status.trim_end(),
        "MM committed.txt",
        "staged column still M (the index still carries CHANGED) - reverse \
         only dirtied the worktree column, undoing it back toward line2"
    );
}

/// `a` works in the buffer `d t` "Show stash" opens.
///
/// That row is `magit-stash-show`, unconditionally `'committed` by the
/// first clause of `magit-diff-type`'s `cond` (matched on `derived-mode-p`
/// before any section is considered), so both directions are allowed.
///
/// What this covers is the *entry point*: that reaching a stash buffer
/// through the popup rather than through `RET` still resolves a hunk to
/// apply. It once covered a `DiffQuery::CommitFiles` arm in
/// `plain_diff_allows`, and was named for it until #108 deleted that
/// variant - the name is the half that gets believed, so it moved with
/// the behaviour rather than being explained away in prose.
#[test]
fn apply_works_in_the_buffer_d_t_opens() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "stashed away\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "one change", "-q"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('t'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { .. }),
        "expected the `d t` plain diff buffer to open"
    );
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(file_contents(repo.path()), "stashed away\n");
}

/// The other direction on the same `d t` entry point. Puts the stash's own
/// change into the worktree directly (mirroring what the test above proves
/// `a` does) so there is something for `v` to undo.
#[test]
fn reverse_works_in_the_buffer_d_t_opens() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "stashed away\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "one change", "-q"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('t'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    app.select(hunk_row_index(&app, "committed.txt"));

    std::fs::write(repo.path().join("committed.txt"), "stashed away\n").unwrap();

    driver.press(&mut app, key('v'));
    driver.press(&mut app, key('y'));

    assert_eq!(file_contents(repo.path()), "line1\nline2\nline3\n");
}

fn open_stash(app: &mut App) {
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
}

/// The first `Node::Hunk` for `path` at or after `section`'s own header -
/// needed once a path can appear under more than one heading, which only
/// the stash buffer's three sections do.
fn hunk_row_after(app: &App, section: SectionKind, path: &str) -> usize {
    let header = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::SectionHeader { kind, .. } if *kind == section))
        .unwrap_or_else(|| panic!("no {section:?} section"));
    (header..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::Hunk { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no Hunk node for {path} under {section:?}"))
}

/// `a`/`v` reach a stash buffer's rows too, not just the revision
/// buffer's - real Magit's `'committed` diff type covers the whole stash
/// buffer the same way, its own "Untracked files" section included
/// (unlike `K`'s exclusion, which is about `magit-read-tracked-file`
/// specifically, not the diff type).
#[test]
fn apply_works_on_a_stash_hunk() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "stashed away\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "one change", "-q"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_stash(&mut app);
    app.select(hunk_row_after(&app, SectionKind::Unstaged, "committed.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(file_contents(repo.path()), "stashed away\n");
}

/// A stash's Unstaged and Staged sections can name the *same path* with
/// *different* hunks (a file staged, then dirtied again before the
/// stash). Selecting the Staged row and applying it must resolve that
/// section's own hunk - not whichever one a naive path-only lookup across
/// the combined three lists would find first (the Unstaged one, since it
/// lists before Staged). Applying the wrong hunk here doesn't silently
/// succeed either: its patch context doesn't match a clean worktree, so
/// resolving the wrong side would fail loudly rather than mis-apply.
#[test]
fn apply_resolves_the_hunk_from_the_section_actually_selected() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "staged-change\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "staged-change\nfurther-unstaged\n",
    )
    .unwrap();
    run(repo.path(), &["stash", "push", "-m", "mixed", "-q"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_stash(&mut app);
    app.select(hunk_row_after(&app, SectionKind::Staged, "committed.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(
        file_contents(repo.path()),
        "staged-change\n",
        "the Staged section's own hunk (HEAD -> index) applied - not the \
         Unstaged section's (index -> worktree), which would have failed \
         to apply to a clean HEAD checkout at all"
    );
}

/// The Untracked arm is code-identical in shape to Unstaged/Staged, but
/// exercising it directly is what would catch a copy/paste slip (e.g.
/// wiring it to the wrong field) the way the collision test above catches
/// the Unstaged/Staged mix-up.
#[test]
fn apply_works_on_a_stashs_untracked_hunk() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();
    run(
        repo.path(),
        &["stash", "push", "-u", "-m", "with untracked", "-q"],
    );
    assert!(!repo.path().join("new.txt").exists(), "stashed away");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_stash(&mut app);
    app.select(hunk_row_after(&app, SectionKind::Untracked, "new.txt"));

    driver.press(&mut app, key('a'));

    assert_eq!(
        std::fs::read_to_string(repo.path().join("new.txt")).unwrap(),
        "brand new\n"
    );
}

// --- #9: `a`/`v` reached through the `?` dispatch popup, not the bare key ---

/// The dispatch popup's `a` row must actually *apply*, not merely close the
/// popup.
///
/// The first version of this test lived in `popups.rs`, ran in the status
/// buffer, and asserted only that the modal closed - which an arch-review
/// mutation-proved vacuous: `apply_target` returns `None` outside a diff
/// buffer, so `apply()` was a guaranteed no-op there, and every arm of the
/// `RUN_*` block clears the modal first. Swapping the handler for
/// `app.stage()` left the whole suite green. Asserting the worktree file
/// changed is what distinguishes apply from stage, reverse and refresh.
#[test]
fn apply_from_the_dispatch_popup_reapplies_the_hunk_to_the_worktree() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "third commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_second_commit(&mut driver, &mut app);
    app.select(hunk_row_index(&app, "committed.txt"));

    app.open_help();
    driver.press(&mut app, key('a'));

    assert!(
        app.view().modal.is_none(),
        "the dispatch popup closed before acting"
    );
    assert_eq!(
        file_contents(repo.path()),
        "line1\nCHANGED\nline3\n",
        "`?` then `a` re-applied the commit's own change to the worktree"
    );
}

/// The dispatch popup's `v` row must reach `reverse()`, which *asks first*.
///
/// The confirmation's wording is what makes this test non-vacuous: it is
/// unique to `reverse()`, so no other `RUN_*` arm can satisfy it. It also
/// pins a fact the old status-buffer test had backwards - from a diff
/// buffer `?` then `v` deliberately leaves a modal *open* (the confirm),
/// so "the popup closed" was never the right contract for this row.
#[test]
fn reverse_from_the_dispatch_popup_asks_before_undoing() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nline2\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "third commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_second_commit(&mut driver, &mut app);
    app.select(hunk_row_index(&app, "committed.txt"));

    app.open_help();
    driver.press(&mut app, key('v'));

    let prompt = confirm_prompt(&app);
    assert!(
        prompt.contains("Reverse") && prompt.contains("committed.txt"),
        "expected reverse's own confirmation, got {prompt:?}"
    );
}

// --- #3: an Added/Deleted patch must carry the file's real mode ---

/// `patch_preamble` used to hardcode `100644` for every added file, so
/// re-applying a commit that added an **executable** silently dropped the
/// `+x` bit. Confirmed against a real `git apply` before the fix: a patch
/// claiming `100644` stages a `100644` blob no matter what the file was.
///
/// Asserted against the filesystem, not wagit's own view - wagit never
/// displays a mode, so its view cannot tell the two apart, which is
/// exactly how this stayed invisible.
#[test]
#[cfg(unix)]
fn applying_a_commit_that_added_an_executable_keeps_it_executable() {
    use std::os::unix::fs::PermissionsExt;

    let repo = init_repo();
    let script = repo.path().join("run.sh");
    std::fs::write(&script, "echo hi\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    run(repo.path(), &["add", "run.sh"]);
    run(repo.path(), &["commit", "-q", "-m", "add an executable"]);
    // A later commit removes it, so `a` has something to re-apply and the
    // worktree file is genuinely recreated by the patch rather than left
    // untouched from the commit that made it.
    run(repo.path(), &["rm", "-q", "run.sh"]);
    run(repo.path(), &["commit", "-q", "-m", "remove it again"]);
    assert!(!script.exists(), "precondition: the script is gone");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_second_commit(&mut driver, &mut app);
    app.select(hunk_row_index(&app, "run.sh"));

    driver.press(&mut app, key('a'));

    assert!(script.exists(), "`a` recreated the file");
    let mode = std::fs::symlink_metadata(&script)
        .unwrap()
        .permissions()
        .mode();
    assert!(
        mode & 0o111 != 0,
        "the executable bit survived the patch (mode {mode:o}); \
         a hardcoded 100644 preamble drops it silently"
    );
}

/// The worse half of the same bug: a symlink's blob content *is* its
/// target path, so a patch claiming `100644` recreates it as a **regular
/// file containing that path as text** rather than as a link. Nothing
/// errors; the data is simply wrong.
#[test]
#[cfg(unix)]
fn applying_a_commit_that_added_a_symlink_keeps_it_a_symlink() {
    let repo = init_repo();
    let link = repo.path().join("link");
    std::os::unix::fs::symlink("committed.txt", &link).unwrap();
    run(repo.path(), &["add", "link"]);
    run(repo.path(), &["commit", "-q", "-m", "add a symlink"]);
    run(repo.path(), &["rm", "-q", "link"]);
    run(repo.path(), &["commit", "-q", "-m", "remove it again"]);
    assert!(
        std::fs::symlink_metadata(&link).is_err(),
        "precondition: the link is gone"
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_second_commit(&mut driver, &mut app);
    app.select(hunk_row_index(&app, "link"));

    driver.press(&mut app, key('a'));

    let meta = std::fs::symlink_metadata(&link).expect("`a` recreated the entry");
    assert!(
        meta.is_symlink(),
        "it came back a symlink, not a regular file holding its target as text"
    );

    // The target is asserted *exactly*, which it could not be until the
    // patch learned to emit `\ No newline at end of file`: a symlink's
    // blob content is its target path and ends mid-line, so a patch
    // claiming a trailing newline restored a link to `"committed.txt\n"`
    // - broken, and silently so.
    assert_eq!(
        std::fs::read_link(&link).unwrap(),
        std::path::Path::new("committed.txt"),
        "the link points at exactly the path the commit named, with no \
         trailing newline swallowed into it"
    );
}

/// The same positional resolution, with `-s` turned on first (#107).
///
/// A stash buffer draws a diffstat under each of its three headings once
/// `--stat` is on, which puts a `SectionHeader{DiffStat}` between a
/// section's heading and its file rows. `apply_target` resolves which of
/// the three sections a hunk belongs to positionally, through
/// `Outline::enclosing_section_kind` - so a diffstat header standing
/// between them made that walk answer `DiffStat` and the resolution fail,
/// turning `a` into a silent refusal.
///
/// Probed against a real magit, which is unambiguous about the shape: a
/// file row's parent there is the `commit` section, **not** the diffstat -
/// the diffstat is the files' *sibling*, both children of the heading.
///
/// ```text
///   2 | sec=diffstat  val=nil    | PARENT sec=commit   val=stash@{0}
///   6 | sec=file      val=f.txt  | PARENT sec=commit   val=stash@{0}
/// ```
///
/// The `--stat`-off twin above is the control: it passes throughout, so a
/// failure here is the diffstat's presence and nothing about the fixture.
#[test]
fn apply_resolves_the_section_with_a_diffstat_in_the_way() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "staged-change\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "staged-change\nfurther-unstaged\n",
    )
    .unwrap();
    run(repo.path(), &["stash", "push", "-m", "mixed", "-q"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    open_stash(&mut app);

    // `D` `-s` `g` - turn the diffstat on in the showing stash buffer.
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));
    assert!(
        app.nodes().iter().any(|n| matches!(
            n,
            Node::SectionHeader {
                kind: SectionKind::DiffStat,
                ..
            }
        )),
        "the setup has to have worked, or this passes for the wrong reason"
    );

    app.select(hunk_row_after(&app, SectionKind::Staged, "committed.txt"));
    driver.press(&mut app, key('a'));

    assert_eq!(
        file_contents(repo.path()),
        "staged-change\n",
        "the Staged section's own hunk applied - the diffstat between the \
         heading and the hunk must not shadow the section it sits in"
    );
    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Hints),
        "and it was not a refusal or a failed `git apply` either"
    );
}
