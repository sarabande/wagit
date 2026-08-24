// (Originally written against the pre-split crate layout, before this
// crate and wagit-render's render.rs/row.rs existed.) Two tests have
// no direct equivalent here: `header_shows_head_line_on_a_fresh_repo...`
// and `header_shows_rebase_instead_of_merge...`, both of which called
// `App::header_text()` - a styled (`Theme`-dependent) rendering method
// that wagit-app's `App` deliberately doesn't have (dropped per Task 7's
// design). Their coverage was restored, not lost: `wagit-render`'s
// `view::header_lines` (the equivalent logic, now a pure function of
// `Branch`+`Theme`) has its own direct unit tests covering the same
// Head:/Merge:/Rebase: label selection, without needing a real git repo.
// Every other test below is a full, working port - `Row` (styled) became
// `Node` (plain data, no `section` tag), so tests that used to check
// `Row::File { section: Section::Staged, .. }` now walk back from a node's
// index to its nearest preceding `Node::SectionHeader` via
// `section_kind_at`, mirroring what `context::ContextProvider::section_of` does
// internally against `RepoSnapshot`.
//
// `expand_all` (a defensive helper in the original, re-toggling any
// collapsed section before staging/discarding) is dropped: per
// `FoldState::seeded_for`'s own doc comment, nothing starts collapsed
// except an empty Stashes section, which none of these fixtures have - so
// it was already a no-op for every test that called it.

mod support;

use support::{init_repo, run};
use wagit_app::App;
use wagit_app::Flow;
use wagit_app::keymap_actions::KEYMAP_ACTIONS;
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::{Node, SectionKind};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

#[test]
fn q_is_wired_to_an_action_that_quits() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    let quit = KEYMAP_ACTIONS
        .iter()
        .find(|a| a.name == "quit")
        .expect("a \"quit\" action is registered");
    assert!(matches!(
        (quit.handler)(&mut app).expect("quit handler"),
        Flow::Quit
    ));
}

fn path_at(app: &App, index: usize) -> Option<&str> {
    match &app.nodes()[index] {
        Node::File { path, .. } | Node::Hunk { path, .. } | Node::DiffLine { path, .. } => {
            Some(path.as_str())
        }
        _ => None,
    }
}

fn is_section_header(app: &App, index: usize) -> bool {
    matches!(app.nodes()[index], Node::SectionHeader { .. })
}

/// Walks back from `index` to the nearest preceding `Node::SectionHeader`,
/// mirroring what `context::ContextProvider::section_of` does internally against
/// `RepoSnapshot` - the black-box equivalent, since `Node` itself carries
/// no section tag.
fn section_kind_at(app: &App, index: usize) -> Option<SectionKind> {
    app.nodes()[..index].iter().rev().find_map(|n| match n {
        Node::SectionHeader { kind, .. } => Some(*kind),
        _ => None,
    })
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

/// Magit's `TAB` on a commit does nothing: a commit section is a leaf in
/// the status buffer exactly as in the log (`children: 0`, and
/// `magit-section-toggle` on one changes nothing). Checked against a real
/// Doom Magit rather than recalled. `RET` (`magit-show-commit`) is the
/// only route to a commit's diff - see `tests/revision.rs`.
#[test]
fn tab_on_a_commit_does_nothing() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    // Recent commits is expanded by default (Magit's status-buffer
    // default), so the commit row is already visible - no toggle needed.
    let commit_row = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::Commit { .. }))
        .unwrap();
    app.select(commit_row);

    let before = app.nodes().len();
    app.toggle().expect("toggle");
    assert_eq!(app.nodes().len(), before, "TAB on a commit is inert");
    assert!(
        !app.nodes().iter().any(|n| matches!(n, Node::File { .. })),
        "and inlined no diff"
    );
}

/// `RET` on a row magit binds nothing to stays inert. A working-tree file
/// is magit's `magit-diff-visit-file`, which visits the index or HEAD
/// *blob* rather than the worktree file - wagit cannot match that exactly,
/// so the row is left unbound rather than approximated.
#[test]
fn visit_on_a_non_commit_row_does_nothing() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();
    let mut app = new_app(repo.path());

    let file_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { .. }))
        .expect("a working-tree file row");
    app.select(file_row);
    app.visit().expect("visit is a no-op here, not an error");

    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "still the status buffer: no diff buffer was opened"
    );
}

#[test]
fn unmerged_into_upstream_heading_shows_a_count_like_every_other_section() {
    let remote = init_repo();
    let repo_dir = tempfile::TempDir::new().unwrap();
    run(
        repo_dir.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    run(
        repo_dir.path(),
        &["config", "user.email", "test@example.com"],
    );
    run(repo_dir.path(), &["config", "user.name", "Test"]);
    run(repo_dir.path(), &["config", "pull.rebase", "false"]);
    run(
        repo_dir.path(),
        &["branch", "--set-upstream-to=origin/main", "main"],
    );

    std::fs::write(
        repo_dir.path().join("committed.txt"),
        "line1\nCHANGED\nline3\n",
    )
    .unwrap();
    run(
        repo_dir.path(),
        &["commit", "-q", "-am", "ahead of upstream"],
    );

    let app = new_app(repo_dir.path());
    // Magit's real heading is "Unmerged into origin/main (1)" - a count in
    // parens like every other section, not a trailing period.
    assert!(app.nodes().iter().any(
        |r| matches!(r, Node::SectionHeader { title, .. } if title == "Unmerged into origin/main (1)")
    ));
}

#[test]
fn opens_on_a_clean_repo_showing_the_recent_commits_section_expanded() {
    let repo = init_repo();
    let app = new_app(repo.path());

    // Recent commits is expanded by default (Magit's status-buffer
    // default): the section header plus its one commit row, nothing else
    // since the repo has no untracked/unstaged/staged changes or stashes.
    assert_eq!(app.nodes().len(), 2);
    assert!(is_section_header(&app, 0));
    assert!(matches!(app.nodes()[1], Node::Commit { .. }));
    assert_eq!(app.selected(), Some(0));
}

#[test]
fn toggle_all_opens_everything_then_closes_everything() {
    let repo = init_repo();
    std::fs::write(repo.path().join("untracked.txt"), "hi\n").unwrap();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    // Nothing folds by default (Magit's default): committed.txt's row and
    // its hunk header are both visible without any toggling.
    assert!(
        app.nodes()
            .iter()
            .any(|r| matches!(r, Node::File { path, .. } if path == "committed.txt"))
    );
    assert!(
        app.nodes()
            .iter()
            .any(|r| matches!(r, Node::Hunk { path, .. } if path == "committed.txt"))
    );

    // Nothing is folded, so the first press closes everything, sections
    // included.
    app.toggle_all();
    assert!(!app.nodes().iter().any(|r| matches!(r, Node::File { .. })));

    // Everything is folded now, so the next press opens it all back up,
    // hunks included.
    app.toggle_all();
    assert!(
        app.nodes()
            .iter()
            .any(|r| matches!(r, Node::Hunk { path, .. } if path == "committed.txt"))
    );
}

/// `M-1`..`M-4` fold to a uniform depth across the whole buffer - a real
/// key press this time, not a direct method call, so the keymap wiring
/// itself is exercised too.
#[test]
fn alt_digits_fold_to_a_uniform_depth() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    let mut app = new_app(repo.path());

    app.handle_key(wagit_app::Key::alt(wagit_app::KeyCode::Char('1')));
    assert!(
        !app.nodes().iter().any(|r| matches!(r, Node::File { .. })),
        "M-1 folds every section to its heading"
    );

    app.handle_key(wagit_app::Key::alt(wagit_app::KeyCode::Char('2')));
    assert!(
        app.nodes().iter().any(|r| matches!(r, Node::File { .. })),
        "M-2 shows files"
    );
    assert!(
        !app.nodes().iter().any(|r| matches!(r, Node::Hunk { .. })),
        "M-2 still folds their hunks"
    );

    app.handle_key(wagit_app::Key::alt(wagit_app::KeyCode::Char('3')));
    assert!(
        app.nodes().iter().any(|r| matches!(r, Node::Hunk { .. })),
        "M-3 shows hunks too"
    );
}

/// Only wired up for the status buffer so far - a diff/revision buffer's
/// files sit at a different depth than the status buffer's own, and each
/// other buffer shape would need its own mapping. The refs buffer is what
/// actually exercises this - unlike the log buffer (no section headers at
/// all, so `M-1` there would be a no-op even without the guard), it has
/// three foldable sections `M-1` would visibly collapse if it ran.
#[test]
fn alt_digits_do_nothing_outside_the_status_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(wagit_app::Key::char('y'));
    app.handle_key(wagit_app::Key::char('y'));
    assert!(
        app.nodes()
            .iter()
            .any(|r| matches!(r, Node::SectionHeader { .. })),
        "expected the refs buffer, with its own section headers, to open"
    );
    let before = app.nodes().len();

    app.handle_key(wagit_app::Key::alt(wagit_app::KeyCode::Char('1')));

    assert_eq!(app.nodes().len(), before);
}

#[test]
fn move_next_never_stops_on_a_diff_line_and_reaches_the_next_file() {
    let repo = init_repo();
    std::fs::write(repo.path().join("second.txt"), "a\nb\nc\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add second file"]);

    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("second.txt"), "a\nCHANGED\nc\n").unwrap();

    let mut app = new_app(repo.path());

    // committed.txt's hunk is expanded by default (Magit's default) - land
    // on its diff line (not a navigable stop - diff lines are hunk body,
    // not sections of their own), then n should land on the next section:
    // committed.txt has only one hunk, so that's second.txt.
    let diff_line_index = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::DiffLine { .. }))
        .unwrap();
    app.select(diff_line_index);

    app.move_next();

    let selected = app.selected().unwrap();
    assert!(matches!(app.nodes()[selected], Node::File { .. }));
    assert_eq!(path_at(&app, selected), Some("second.txt"));
}

#[test]
fn move_next_walks_hunk_to_hunk_within_a_file_before_the_next_file() {
    let repo = init_repo();
    let lines: Vec<String> = (1..=30).map(|n| format!("line{n}")).collect();
    std::fs::write(repo.path().join("committed.txt"), lines.join("\n") + "\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "grow the file"]);

    let mut changed = lines.clone();
    changed[1] = "CHANGED_NEAR_TOP".to_string();
    changed[25] = "CHANGED_NEAR_BOTTOM".to_string();
    std::fs::write(repo.path().join("committed.txt"), changed.join("\n") + "\n").unwrap();

    let mut app = new_app(repo.path());
    // committed.txt's hunks are expanded by default (Magit's default).
    let hunk_indices: Vec<usize> = (0..app.nodes().len())
        .filter(|&i| matches!(app.nodes()[i], Node::Hunk { .. }))
        .collect();
    assert_eq!(hunk_indices.len(), 2);

    app.select(hunk_indices[0]);
    app.move_next();
    assert_eq!(app.selected(), Some(hunk_indices[1]));
}

#[test]
fn move_sibling_steps_hunk_to_hunk_and_stops_at_the_boundary_without_wrapping() {
    let repo = init_repo();
    let lines: Vec<String> = (1..=30).map(|n| format!("line{n}")).collect();
    std::fs::write(repo.path().join("committed.txt"), lines.join("\n") + "\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "grow the file"]);

    let mut changed = lines.clone();
    changed[1] = "CHANGED_NEAR_TOP".to_string();
    changed[25] = "CHANGED_NEAR_BOTTOM".to_string();
    std::fs::write(repo.path().join("committed.txt"), changed.join("\n") + "\n").unwrap();

    let mut app = new_app(repo.path());
    // committed.txt's hunks are expanded by default (Magit's default).
    let hunk_indices: Vec<usize> = (0..app.nodes().len())
        .filter(|&i| matches!(app.nodes()[i], Node::Hunk { .. }))
        .collect();
    assert_eq!(hunk_indices.len(), 2);

    app.select(hunk_indices[0]);
    app.move_sibling(true);
    assert_eq!(app.selected(), Some(hunk_indices[1]));

    // Already at the last hunk - Magit's sibling motion stops dead here
    // rather than wrapping back around to the first.
    app.move_sibling(true);
    assert_eq!(app.selected(), Some(hunk_indices[1]));

    app.move_sibling(false);
    assert_eq!(app.selected(), Some(hunk_indices[0]));

    app.move_sibling(false);
    assert_eq!(app.selected(), Some(hunk_indices[0]));
}

#[test]
fn move_sibling_on_a_file_skips_its_hunks_and_never_crosses_into_another_section() {
    let repo = init_repo();
    std::fs::write(repo.path().join("second.txt"), "a\nb\nc\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add second file"]);

    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("second.txt"), "a\nCHANGED\nc\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);

    let mut app = new_app(repo.path());

    // committed.txt is unstaged, second.txt is staged - siblings only
    // within the same section, so from committed.txt, alt+n must not
    // cross over into the Staged section at all.
    app.select(file_row_index(&app, "committed.txt"));
    app.move_sibling(true);
    assert_eq!(app.selected(), Some(file_row_index(&app, "committed.txt")));

    app.select(file_row_index(&app, "second.txt"));
    app.move_sibling(false);
    assert_eq!(app.selected(), Some(file_row_index(&app, "second.txt")));
}

#[test]
fn refresh_picks_up_a_change_made_outside_the_app() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    assert_eq!(app.nodes().len(), 2);

    std::fs::write(repo.path().join("new_file.txt"), "hi\n").unwrap();
    app.refresh().expect("refresh");

    // Untracked is a new section header row now, on top of the existing
    // single "no changes" row having gone away.
    assert!(
        app.nodes()
            .iter()
            .any(|r| matches!(r, Node::SectionHeader { .. }))
    );
}

#[test]
fn stage_key_on_an_untracked_file_stages_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new_file.txt"), "hi\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "new_file.txt"));
    app.stage().expect("stage");

    let i = file_row_index(&app, "new_file.txt");
    assert_eq!(section_kind_at(&app, i), Some(SectionKind::Staged));
}

#[test]
fn stage_key_on_an_unstaged_file_stages_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    app.stage().expect("stage");

    let i = file_row_index(&app, "committed.txt");
    assert_eq!(section_kind_at(&app, i), Some(SectionKind::Staged));
}

#[test]
fn unstage_key_on_a_staged_file_unstages_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    app.unstage().expect("unstage");

    assert!(!(0..app.nodes().len()).any(|i| {
        matches!(&app.nodes()[i], Node::File { path, .. } if path == "committed.txt")
            && section_kind_at(&app, i) == Some(SectionKind::Staged)
    }));
    let i = file_row_index(&app, "committed.txt");
    assert_eq!(section_kind_at(&app, i), Some(SectionKind::Unstaged));
}

#[test]
fn discard_key_on_an_untracked_file_removes_it_from_disk() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new_file.txt"), "hi\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "new_file.txt"));
    app.discard().expect("prompt");
    confirm(&mut app);

    assert!(!repo.path().join("new_file.txt").exists());
}

#[test]
fn discard_key_on_an_unstaged_file_reverts_the_working_tree_change() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    app.discard().expect("prompt");
    confirm(&mut app);

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
}

#[test]
fn stage_key_on_a_hunk_stages_only_that_hunk() {
    let repo = init_repo();
    let lines: Vec<String> = (1..=30).map(|n| format!("line{n}")).collect();
    std::fs::write(repo.path().join("committed.txt"), lines.join("\n") + "\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "grow the file"]);

    let mut changed = lines.clone();
    changed[1] = "CHANGED_NEAR_TOP".to_string();
    changed[25] = "CHANGED_NEAR_BOTTOM".to_string();
    std::fs::write(repo.path().join("committed.txt"), changed.join("\n") + "\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));
    app.stage().expect("stage");

    let staged_hunks = (0..app.nodes().len())
        .filter(|&i| {
            matches!(&app.nodes()[i], Node::Hunk { path, .. } if path == "committed.txt")
                && section_kind_at(&app, i) == Some(SectionKind::Staged)
        })
        .count();
    let unstaged_hunks = (0..app.nodes().len())
        .filter(|&i| {
            matches!(&app.nodes()[i], Node::Hunk { path, .. } if path == "committed.txt")
                && section_kind_at(&app, i) == Some(SectionKind::Unstaged)
        })
        .count();
    assert_eq!((staged_hunks, unstaged_hunks), (1, 1));
}

#[test]
fn discard_key_on_a_hunk_discards_only_that_hunk() {
    let repo = init_repo();
    let lines: Vec<String> = (1..=30).map(|n| format!("line{n}")).collect();
    std::fs::write(repo.path().join("committed.txt"), lines.join("\n") + "\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "grow the file"]);

    let mut changed = lines.clone();
    changed[1] = "CHANGED_NEAR_TOP".to_string();
    changed[25] = "CHANGED_NEAR_BOTTOM".to_string();
    std::fs::write(repo.path().join("committed.txt"), changed.join("\n") + "\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));
    app.discard().expect("prompt");
    confirm(&mut app);

    let contents = std::fs::read_to_string(repo.path().join("committed.txt")).unwrap();
    assert!(!contents.contains("CHANGED_NEAR_TOP"));
    assert!(contents.contains("CHANGED_NEAR_BOTTOM"));
}

/// A tracked file deleted from the worktree (but not yet staged) shows a
/// hunk whose every line is removed - `git apply`'s patch for that needs
/// `deleted file mode`/`+++ /dev/null`, not the ordinary `a/`/`b/` pair a
/// plain content edit uses. Discarding it (restoring the file) is
/// `--reverse` on that same patch, so this is the same fix
/// `patch_preamble` makes for `a`/`v` verified end to end through `k`.
#[test]
fn discard_restores_a_tracked_file_deleted_from_the_worktree() {
    let repo = init_repo();
    std::fs::remove_file(repo.path().join("committed.txt")).unwrap();

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));
    app.discard().expect("prompt");
    confirm(&mut app);

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
}

fn porcelain(repo: &std::path::Path) -> String {
    String::from_utf8(
        std::process::Command::new("git")
            .args(["status", "--porcelain"])
            .current_dir(repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
}

/// The blob the index holds for `path`, bytes as stored - which is how a
/// missing final newline is visible at all. `git status` cannot show it:
/// a file that ends mid-line and one that doesn't are both just "M".
fn staged_blob(repo: &std::path::Path, path: &str) -> String {
    String::from_utf8(
        std::process::Command::new("git")
            .args(["show", &format!(":{path}")])
            .current_dir(repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
}

/// Commits `committed.txt` without a final newline and then changes its
/// last line, still without one - the shape whose every patch used to be
/// a lie, since wagit claimed a trailing newline neither side has.
fn ends_mid_line(repo: &std::path::Path) {
    std::fs::write(repo.join("committed.txt"), "line1\nline2\nline3").unwrap();
    run(repo, &["commit", "-q", "-am", "drop the trailing newline"]);
    std::fs::write(repo.join("committed.txt"), "line1\nline2\nCHANGED").unwrap();
}

/// Staging a change to the last line of a file that ends mid-line - the
/// hunk that reaches the file's end, which is the only one that carries
/// a marker. Without `\ No newline at end of file` the patch describes a
/// line (`line3\n`) the index does not hold, and `git apply` refuses the
/// whole thing - so `s` on such a file simply did not work.
///
/// The staged bytes are asserted, not just that staging succeeded: a
/// patch carrying the marker on the old side alone would apply cleanly
/// and quietly *add* the newline, which is the silent half of this bug.
#[test]
fn stage_hunk_stages_a_change_to_the_last_line_of_a_file_that_ends_mid_line() {
    let repo = init_repo();
    ends_mid_line(repo.path());

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));
    app.stage().expect("stage");

    assert_eq!(
        porcelain(repo.path()).trim_end(),
        "M  committed.txt",
        "the change is staged, with nothing left in the worktree column"
    );
    assert_eq!(
        staged_blob(repo.path(), "committed.txt"),
        "line1\nline2\nCHANGED",
        "and it still ends mid-line - staging did not invent a newline"
    );
}

/// `u` is `--cached --reverse` - both flags at once, and neither of the
/// two tests either side of this one exercises the combination. The
/// identical pairing was left uncovered once before for `patch_preamble`
/// (see `unstage_hunk_unstages_a_newly_added_file`), so it gets its own
/// test here rather than being assumed to follow from `s` and `k`.
#[test]
fn unstage_hunk_unstages_a_change_to_the_last_line_of_a_file_that_ends_mid_line() {
    let repo = init_repo();
    ends_mid_line(repo.path());
    run(repo.path(), &["add", "committed.txt"]);
    assert_eq!(porcelain(repo.path()).trim_end(), "M  committed.txt");

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));
    app.unstage().expect("unstage");

    assert_eq!(
        porcelain(repo.path()).trim_end(),
        " M committed.txt",
        "the change is back in the worktree column alone"
    );
    assert_eq!(
        staged_blob(repo.path(), "committed.txt"),
        "line1\nline2\nline3",
        "and the index holds the committed content, still ending mid-line"
    );
}

/// The same patch in reverse, against the worktree. `k` is `git apply
/// --reverse`, so it needs the marker on the *other* side to be right,
/// which staging alone would not prove.
#[test]
fn discard_restores_a_file_that_ends_mid_line_without_adding_a_newline() {
    let repo = init_repo();
    ends_mid_line(repo.path());

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));
    app.discard().expect("prompt");
    confirm(&mut app);

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3",
        "back to exactly what was committed, still ending mid-line"
    );
}

/// `stage_hunk`'s own `ChangeKind::Deleted` case - a tracked file removed
/// from the worktree but not yet staged. Shares `discard_hunk`'s exact
/// bug class (both need `deleted file mode`/`+++ /dev/null`), but through
/// `--cached` rather than the worktree, which nothing else covers.
#[test]
fn stage_hunk_stages_a_worktree_deletion() {
    let repo = init_repo();
    std::fs::remove_file(repo.path().join("committed.txt")).unwrap();
    assert_eq!(
        porcelain(repo.path()).trim_end(),
        " D committed.txt",
        "unstaged deletion to start"
    );

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));
    app.stage().expect("stage");

    assert_eq!(
        porcelain(repo.path()).trim_end(),
        "D  committed.txt",
        "the deletion is now staged - the index column carries the D, \
         not the worktree column"
    );
}

/// `unstage_hunk`'s own `ChangeKind::Added` case - a brand new file
/// that's been `git add`-ed but not yet committed. Shares `apply_hunk`'s
/// exact bug class (both need `new file mode`/`--- /dev/null`), but
/// through `--cached --reverse` rather than the worktree.
#[test]
fn unstage_hunk_unstages_a_newly_added_file() {
    let repo = init_repo();
    std::fs::write(repo.path().join("brand-new.txt"), "fresh content\n").unwrap();
    run(repo.path(), &["add", "brand-new.txt"]);
    assert_eq!(
        porcelain(repo.path()).trim_end(),
        "A  brand-new.txt",
        "staged addition to start"
    );

    let mut app = new_app(repo.path());
    app.select(hunk_row_index(&app, "brand-new.txt"));
    app.unstage().expect("unstage");

    assert_eq!(
        porcelain(repo.path()).trim_end(),
        "?? brand-new.txt",
        "back to plain untracked - not staged, not gone"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("brand-new.txt")).unwrap(),
        "fresh content\n",
        "the worktree file itself is untouched - only the index changed"
    );
}

#[test]
fn move_line_steps_one_row_at_a_time_and_can_land_on_a_diff_line() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    let hunk_index = hunk_row_index(&app, "committed.txt");
    app.select(hunk_index);

    app.move_line(true);

    // Unlike move_next, a single step onto the very next row lands on the
    // hunk's diff-line body, not the next section/file.
    assert_eq!(app.selected(), Some(hunk_index + 1));
    assert!(matches!(app.nodes()[hunk_index + 1], Node::DiffLine { .. }));

    app.move_line(false);
    assert_eq!(app.selected(), Some(hunk_index));
}

#[test]
fn move_line_stops_at_the_first_and_last_row_without_wrapping() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let last = app.nodes().len() - 1;

    app.select(0);
    app.move_line(false);
    assert_eq!(app.selected(), Some(0));

    app.select(last);
    app.move_line(true);
    assert_eq!(app.selected(), Some(last));
}

#[test]
fn move_page_advances_by_the_last_rendered_list_height() {
    let repo = init_repo();
    let lines: Vec<String> = (1..=30).map(|n| format!("line{n}")).collect();
    std::fs::write(repo.path().join("committed.txt"), lines.join("\n") + "\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "grow the file"]);

    let mut changed = lines.clone();
    changed[1] = "CHANGED_NEAR_TOP".to_string();
    changed[25] = "CHANGED_NEAR_BOTTOM".to_string();
    std::fs::write(repo.path().join("committed.txt"), changed.join("\n") + "\n").unwrap();

    let mut app = new_app(repo.path());
    let last = app.nodes().len() - 1;
    assert!(last >= 3, "test repo needs enough rows to exercise paging");

    app.set_list_height(3);
    app.select(0);

    app.move_page(true);
    assert_eq!(app.selected(), Some(3));

    app.move_page(false);
    assert_eq!(app.selected(), Some(0));
}

#[test]
fn move_page_clamps_to_the_last_row_instead_of_overshooting() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let last = app.nodes().len() - 1;

    app.set_list_height(1000);
    app.select(0);

    app.move_page(true);
    assert_eq!(app.selected(), Some(last));
}

fn init_conflicted_repo() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "topic change"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nOURS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "main change"]);
    let status = std::process::Command::new("git")
        .args(["merge", "-q", "topic"])
        .current_dir(repo.path())
        .status()
        .expect("run git merge");
    assert!(!status.success(), "merge should conflict");
    repo
}

/// Magit has no "Unmerged changes" section. A conflicted file is listed
/// under *Unstaged* with its combined diff, and again under *Staged* as a
/// bare row - the worktree still has markers in it, and the index still
/// holds three stages, which are two different facts about one path.
#[test]
fn a_conflicted_file_is_listed_under_both_unstaged_and_staged() {
    let repo = init_conflicted_repo();
    let app = new_app(repo.path());

    let sections: Vec<SectionKind> = app
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .filter_map(|(i, _)| section_kind_at(&app, i))
        .collect();
    assert_eq!(
        sections,
        vec![SectionKind::Unstaged, SectionKind::Staged],
        "listed once in each"
    );

    // The Unstaged entry is the one carrying the conflict's diff.
    let unstaged = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .expect("a row");
    assert!(
        matches!(app.nodes().get(unstaged + 1), Some(Node::Hunk { .. })),
        "the combined diff hangs off it"
    );
}

/// Resolving and staging leaves one entry, under Staged.
#[test]
fn staging_a_resolved_conflict_leaves_it_only_under_staged() {
    let repo = init_conflicted_repo();
    std::fs::write(
        repo.path().join("committed.txt"),
        "line1\nRESOLVED\nline3\n",
    )
    .unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    app.stage().expect("stage");

    let sections: Vec<SectionKind> = app
        .nodes()
        .iter()
        .enumerate()
        .filter(|(_, n)| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .filter_map(|(i, _)| section_kind_at(&app, i))
        .collect();
    assert_eq!(
        sections,
        vec![SectionKind::Staged],
        "no longer conflicted, so listed once"
    );
}

/// Magit's `s` on the "Unstaged changes" header stages the whole section,
/// not just the row under point. The header used to support only folding.
#[test]
fn stage_key_on_a_section_header_stages_every_file_in_that_section() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("second.txt"), "one\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add second"]);
    std::fs::write(repo.path().join("second.txt"), "two\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(header_index(&app, SectionKind::Unstaged));
    app.stage().expect("stage the section");

    assert!(
        !app.nodes()
            .iter()
            .any(|n| section_kind_at_node(n) == Some(SectionKind::Unstaged)),
        "both files moved out of Unstaged"
    );
    assert_eq!(
        staged_paths(repo.path()),
        vec!["committed.txt", "second.txt"]
    );
}

#[test]
fn stage_key_on_the_untracked_header_stages_every_untracked_file() {
    let repo = init_repo();
    std::fs::write(repo.path().join("a.txt"), "a\n").unwrap();
    std::fs::write(repo.path().join("b.txt"), "b\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(header_index(&app, SectionKind::Untracked));
    app.stage().expect("stage the section");

    assert_eq!(staged_paths(repo.path()), vec!["a.txt", "b.txt"]);
}

#[test]
fn unstage_key_on_the_staged_header_unstages_the_whole_section() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("new.txt"), "new\n").unwrap();
    run(repo.path(), &["add", "committed.txt", "new.txt"]);

    let mut app = new_app(repo.path());
    app.select(header_index(&app, SectionKind::Staged));
    app.unstage().expect("unstage the section");

    assert!(
        staged_paths(repo.path()).is_empty(),
        "nothing is staged any more"
    );
}

/// Sections with no staging meaning must stay inert rather than erroring.
#[test]
fn stage_key_on_a_non_working_tree_header_does_nothing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.select(header_index(&app, SectionKind::RecentCommits));
    app.stage().expect("no-op, not an error");
}

/// Index of the header row *for* `kind` - distinct from `section_kind_at`,
/// which answers which section a given row falls under.
fn header_index(app: &App, kind: SectionKind) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::SectionHeader { kind: k, .. } if *k == kind))
        .unwrap_or_else(|| panic!("no {kind:?} section header in {:?}", app.nodes()))
}

fn section_kind_at_node(node: &Node) -> Option<SectionKind> {
    match node {
        Node::SectionHeader { kind, .. } => Some(*kind),
        _ => None,
    }
}

fn staged_paths(repo: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(repo)
        .output()
        .expect("git diff --cached");
    let mut v: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    v.sort();
    v
}

/// `y` on the confirmation prompt. Destructive actions no longer fire on
/// the keypress that requests them.
fn confirm(app: &mut App) {
    app.handle_key(wagit_app::Key::char('y'));
}

#[test]
fn discard_asks_before_touching_anything() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    app.discard().expect("prompt");

    assert!(app.view().modal.is_some(), "a prompt is open");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n",
        "nothing is discarded until the prompt is answered"
    );
}

#[test]
fn answering_no_leaves_the_working_tree_alone() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    app.discard().expect("prompt");
    app.handle_key(wagit_app::Key::char('n'));

    assert!(app.view().modal.is_none(), "the prompt closes");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}

/// Emacs's `y-or-n-p` re-prompts on anything that isn't an answer, rather
/// than treating a stray key as "no" and silently cancelling.
#[test]
fn an_unrelated_key_neither_confirms_nor_cancels() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(file_row_index(&app, "committed.txt"));
    app.discard().expect("prompt");
    app.handle_key(wagit_app::Key::char('x'));

    assert!(app.view().modal.is_some(), "still asking");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
}

/// The prompt states the scale of what is about to happen - the whole point
/// of confirming a section rather than a row.
#[test]
fn discarding_a_section_names_how_many_changes_it_covers() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("second.txt"), "one\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add second"]);
    std::fs::write(repo.path().join("second.txt"), "two\n").unwrap();

    let mut app = new_app(repo.path());
    app.select(header_index(&app, SectionKind::Unstaged));
    app.discard().expect("prompt");

    let prompt = confirm_prompt(&app);
    assert!(prompt.contains('2'), "names the count: {prompt}");
    assert!(prompt.contains("Unstaged"), "names the section: {prompt}");

    confirm(&mut app);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("second.txt")).unwrap(),
        "one\n"
    );
}

fn confirm_prompt(app: &App) -> String {
    match app.view().modal.expect("a prompt is open") {
        wagit_view::ModalView::Confirm { prompt } => prompt.to_string(),
        _ => panic!("expected a confirmation prompt"),
    }
}

/// Magit's `S`: stage every tracked modification, but not untracked files -
/// "stage all" should never sweep in files you haven't decided to track.
#[test]
fn stage_all_stages_tracked_modifications_and_leaves_untracked_alone() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("untracked.txt"), "new\n").unwrap();

    let mut app = new_app(repo.path());
    app.stage_all().expect("stage all");

    assert_eq!(staged_paths(repo.path()), vec!["committed.txt"]);
    assert!(
        app.nodes()
            .iter()
            .any(|n| section_kind_at_node(n) == Some(SectionKind::Untracked)),
        "the untracked file is still untracked"
    );
}

/// Magit's `U`.
#[test]
fn unstage_all_clears_the_index() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    std::fs::write(repo.path().join("new.txt"), "new\n").unwrap();
    run(repo.path(), &["add", "committed.txt", "new.txt"]);

    let mut app = new_app(repo.path());
    app.unstage_all().expect("unstage all");
    assert!(staged_paths(repo.path()).is_empty());
}

/// Both are reachable from the `?` popup, which is where Magit lists them.
#[test]
fn the_dispatch_popup_runs_stage_all_against_the_status_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());
    app.open_help();
    app.handle_key(wagit_app::Key::char('S'));

    assert!(
        app.view().modal.is_none(),
        "the popup closes and the action runs"
    );
    assert_eq!(staged_paths(repo.path()), vec!["committed.txt"]);
}

#[test]
fn s_and_u_are_bound_at_the_top_level_too() {
    let keymap = wagit_app::keymap::default_keymap();
    assert_eq!(
        wagit_app::keymap::resolve_action("S", &keymap).as_deref(),
        Some("stage_all")
    );
    assert_eq!(
        wagit_app::keymap::resolve_action("U", &keymap).as_deref(),
        Some("unstage_all")
    );
}

/// Regression: a visited commit's file row and a dirty working-tree file
/// can share a path. Staging the commit's row used to stage the working
/// tree, because the row carries only a path and `section_of` found that
/// path in `unstaged`. Which commit (if any) a row belongs to is now
/// answered by position, not by the path.
#[test]
fn staging_a_visited_commits_file_row_does_not_stage_the_dirty_file_of_the_same_name() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();

    let mut app = new_app(repo.path());
    let commit_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("the Recent commits section lists a commit");
    app.select(commit_row);
    app.visit().expect("visit the commit");

    // The commit's own row for committed.txt, which is *also* dirty.
    let commit_file = app
        .nodes()
        .iter()
        .enumerate()
        .skip(commit_row)
        .find(|(_, n)| matches!(n, Node::File { .. }))
        .map(|(i, _)| i)
        .expect("the visited commit lists its file");
    app.select(commit_file);

    app.stage().expect("stage is a no-op here, not an error");

    let staged = std::process::Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(
        staged.stdout.is_empty(),
        "history is not stageable: {}",
        String::from_utf8_lossy(&staged.stdout)
    );
}

/// A revision buffer's file rows are siblings of one another. Before the
/// diff-buffer scope existed this motion did nothing at all: `sibling_scope`
/// asked `enclosing_commit` for a sha, and a revision buffer has no
/// `Node::Commit` row to find - so every file row scoped to `None` and
/// `move_sibling` returned early.
#[test]
fn sibling_motion_walks_a_revision_buffers_files() {
    let repo = init_repo();
    std::fs::write(repo.path().join("second.txt"), "b\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "touches two files"]);

    let mut app = new_app(repo.path());
    let commit_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);
    app.visit().expect("RET opens the revision buffer");

    let first_file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { .. }))
        .expect("the revision buffer lists its files");
    app.select(first_file);

    app.move_sibling(true);
    let landed = app.selected().expect("still selected");
    assert_ne!(landed, first_file, "M-n moved off the first file");
    assert!(
        matches!(app.nodes()[landed], Node::File { .. }),
        "and landed on the sibling file, not into its hunks"
    );
}

/// magit binds `RET` on a stash row to `magit-stash-show`, which renders
/// three sections - one per parent of the stash's merge commit - rather
/// than one flat diff. Headings carry no counts there, unlike the status
/// buffer's `Unstaged changes (1)`.
#[test]
fn ret_on_a_stash_shows_its_three_sections() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "staged-change\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(
        repo.path().join("committed.txt"),
        "staged-change\nfurther-unstaged\n",
    )
    .unwrap();
    std::fs::write(repo.path().join("untracked.txt"), "brand-new\n").unwrap();
    run(repo.path(), &["stash", "push", "-u", "-m", "mixed", "-q"]);

    let mut app = new_app(repo.path());
    // Stashes is the one section magit collapses by default.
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

    let headings: Vec<&str> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::SectionHeader { title, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(
        headings,
        vec!["Unstaged", "Staged", "Untracked files"],
        "magit's three sections, in its order and without counts"
    );
}

/// A stash taken without `-u` and with nothing staged has only the one
/// section: magit omits the empty ones rather than heading them blank.
#[test]
fn a_plain_stash_shows_only_the_unstaged_section() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "just-unstaged\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "simple", "-q"]);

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

    let headings: Vec<&str> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::SectionHeader { title, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(headings, vec!["Unstaged"]);
}

/// magit binds `RET` on "Unstaged changes" to `magit-diff-unstaged` and on
/// "Staged changes" to `magit-diff-staged`. It binds *nothing* on the
/// Untracked header - `magit-untracked-section-map` carries no visit remap
/// at all - and the Recent-commits header is `magit-diff-dwim`, which has
/// no exact specification to match. Both stay inert here, and this test is
/// what keeps them that way.
#[test]
fn ret_opens_a_diff_on_the_working_tree_headers_but_not_the_others() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "unstaged\n").unwrap();
    std::fs::write(repo.path().join("added.txt"), "staged\n").unwrap();
    run(repo.path(), &["add", "added.txt"]);
    std::fs::write(repo.path().join("untracked.txt"), "new\n").unwrap();

    let mut app = new_app(repo.path());

    let header_of = |app: &App, want: SectionKind| {
        app.nodes()
            .iter()
            .position(|n| matches!(n, Node::SectionHeader { kind, .. } if *kind == want))
    };

    for (kind, expected) in [
        (SectionKind::Unstaged, Some("Unstaged changes")),
        (SectionKind::Staged, Some("Staged changes")),
        (SectionKind::Untracked, None),
        (SectionKind::RecentCommits, None),
    ] {
        let mut app = new_app(repo.path());
        let row = header_of(&app, kind).unwrap_or_else(|| panic!("no {kind:?} header"));
        app.select(row);
        app.visit().expect("visit");

        match expected {
            Some(title) => match app.view().header {
                wagit_view::Header::Log { subject } => assert_eq!(subject, title),
                _ => panic!("{kind:?} should have opened a diff buffer"),
            },
            None => assert!(
                matches!(app.view().header, wagit_view::Header::Status(_)),
                "{kind:?} binds nothing in magit, so RET must stay inert"
            ),
        }
    }
    let _ = &mut app;
}

/// The header read is live, unlike the `d u` popup row which answers from
/// the snapshot already on screen. Magit re-runs `git diff` here, so a
/// change made since the last refresh shows up.
#[test]
fn ret_on_the_unstaged_header_re_reads_rather_than_using_the_snapshot() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "first\n").unwrap();
    let mut app = new_app(repo.path());

    // Change the file again *after* the snapshot was taken, and without
    // refreshing the buffer.
    std::fs::write(repo.path().join("committed.txt"), "first\nsecond\n").unwrap();

    let row = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::Unstaged,
                    ..
                }
            )
        })
        .expect("an Unstaged header");
    app.select(row);
    app.visit().expect("visit");

    let has_second_line = app
        .nodes()
        .iter()
        .any(|n| matches!(n, Node::DiffLine { text, .. } if text.contains("second")));
    assert!(
        has_second_line,
        "the diff buffer shows the on-disk state, not the stale snapshot"
    );
}
