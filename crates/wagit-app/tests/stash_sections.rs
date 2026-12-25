//! A stash buffer's three headings are **commit sections**, so `RET` on
//! one opens that stash ref as a revision (issue #107).
//!
//! They look like the status buffer's `Unstaged changes`/`Staged changes`
//! and are a different section type entirely. `magit-stash-insert-section`
//! (magit-stash.el:642) wraps each block in a `commit` section:
//!
//! ```elisp
//! (defun magit-stash-insert-section (rev range message &optional files)
//!   (magit-insert-section (commit rev)
//!     (magit-insert-heading message)
//!     (magit--insert-diff nil
//!       "diff" range "-p" "--no-prefix" magit-buffer-diff-args
//!       "--" (or files magit-buffer-diff-files))))
//! ```
//!
//! and `magit-commit-section-map` (magit-log.el:1307) remaps
//! `magit-visit-thing` to `magit-show-commit`. Probed line by line against
//! a real `magit-stash-show` buffer rather than reasoned:
//!
//! ```text
//! line 1  type=commit  value="stash@{0}"    RET=magit-show-commit | Unstaged
//! line 8  type=commit  value="stash@{0}^2"  RET=magit-show-commit | Staged
//! ```
//!
//! **The rev is the right-hand side of the range each section diffs**, not
//! the section's own name: `Unstaged` is `git diff stash@{N}^2 stash@{N}`
//! and so is valued `stash@{N}`; `Staged` is `git diff stash@{N}^
//! stash@{N}^2` and so is valued `stash@{N}^2`; `Untracked files` is
//! `git show stash@{N}^3`.
//!
//! `stash@{N}^3` exists only for a stash made with `-u`, and wagit omits
//! an empty section entirely - so on a stash without one there is no row
//! to stand on, and the case needs no guard of its own.
//!
//! Until this landed wagit answered these rows with `section_to_visit`,
//! running a live `git diff` of the **working tree** from inside a frozen
//! stash; #106 gated that to the status buffer, leaving the row inert.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::Header;
use wagit_view::node::{Node, SectionKind};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::new(KeyCode::Char(c))
}

/// Moves point onto the first row `matches` accepts.
fn select<F: Fn(&Node) -> bool>(driver: &mut TestDriver, app: &mut App, matches: F) {
    for _ in 0..200 {
        if app
            .view()
            .selected
            .and_then(|i| app.nodes().get(i))
            .is_some_and(&matches)
        {
            return;
        }
        driver.press(app, key('n'));
    }
    panic!("no matching row");
}

/// The independent source of truth for what a rev-spec names - `git`'s own
/// answer, never wagit's. An assertion recomputing the sha the way the
/// implementation does could not disagree with it.
fn rev_parse(repo: &std::path::Path, spec: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", spec])
        .current_dir(repo)
        .output()
        .expect("git rev-parse");
    assert!(out.status.success(), "git rev-parse {spec} failed");
    String::from_utf8(out.stdout)
        .expect("utf-8")
        .trim()
        .to_string()
}

/// Opens the status buffer's Stashes section, which is collapsed in a
/// fresh buffer, then opens the stash under point.
fn open_the_stash(driver: &mut TestDriver, app: &mut App, _repo: &std::path::Path) {
    select(
        driver,
        app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Stashes),
    );
    driver.press(app, Key::new(KeyCode::Tab));
    select(driver, app, |n| matches!(n, Node::Stash { .. }));
    driver.press(app, Key::new(KeyCode::Enter));
}

/// A stash carrying **both** a staged and an unstaged change, so its
/// `Unstaged` and `Staged` sections are both non-empty and name different
/// commits - which is what makes "the right rev per section" falsifiable.
fn repo_with_a_stash() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "second"]);

    std::fs::write(repo.path().join("f.txt"), "a\nstaged\n").expect("write");
    run(repo.path(), &["add", "f.txt"]);
    std::fs::write(repo.path().join("f.txt"), "a\nstaged\nunstaged\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "work"]);
    repo
}

/// A stash made with `-u`, which is the only shape that has a third
/// parent at all - `git stash push -u` records the untracked files as
/// `stash@{N}^3`.
fn repo_with_an_untracked_stash() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "second"]);

    std::fs::write(repo.path().join("f.txt"), "a\nchanged\n").expect("write");
    std::fs::write(repo.path().join("new.txt"), "untracked\n").expect("write");
    run(repo.path(), &["stash", "push", "-u", "-q", "-m", "work"]);
    repo
}

/// `RET` on `Staged` opens `stash@{0}^2` - the stash's *index* commit.
///
/// The ticket's own distinguishing test: it must open a revision buffer
/// naming that commit, rather than leaving the stash buffer showing.
#[test]
fn ret_on_the_staged_heading_opens_the_stashs_index_commit() {
    let repo = repo_with_a_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Staged),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let Header::Revision { sha, .. } = app.view().header else {
        panic!("`RET` on a stash's `Staged` heading opens a revision buffer");
    };
    assert_eq!(
        sha,
        rev_parse(repo.path(), "stash@{0}^2"),
        "`Staged` is `git diff stash@{{0}}^ stash@{{0}}^2`, so its section \
         is valued `stash@{{0}}^2`"
    );
}

/// `RET` on `Unstaged` opens `stash@{0}` - the stash commit itself.
///
/// The control for the test above, and not a duplicate of it: with only
/// one section asserted, a mapping that answered `^2` for every heading
/// would pass. These two commits are one `^2` apart, so an implementation
/// collapsing them fails exactly one of the pair.
#[test]
fn ret_on_the_unstaged_heading_opens_the_stash_commit_itself() {
    let repo = repo_with_a_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Unstaged),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let Header::Revision { sha, .. } = app.view().header else {
        panic!("`RET` on a stash's `Unstaged` heading opens a revision buffer");
    };
    assert_eq!(
        sha,
        rev_parse(repo.path(), "stash@{0}"),
        "`Unstaged` is `git diff stash@{{0}}^2 stash@{{0}}`, so its section \
         is valued `stash@{{0}}` - not the `^2` its neighbour names"
    );
}

/// `RET` on `Untracked files` opens `stash@{0}^3`.
///
/// That parent exists only for a stash made with `-u`, so this is the one
/// section whose fixture differs - and the third distinct rev, which is
/// what stops the pair above from being satisfied by a two-way mapping.
#[test]
fn ret_on_the_untracked_heading_opens_the_stashs_untracked_commit() {
    let repo = repo_with_an_untracked_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Untracked),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let Header::Revision { sha, .. } = app.view().header else {
        panic!("`RET` on a stash's `Untracked files` heading opens a revision buffer");
    };
    assert_eq!(
        sha,
        rev_parse(repo.path(), "stash@{0}^3"),
        "`Untracked files` is `git show stash@{{0}}^3`"
    );
}

/// The status buffer's own `Unstaged changes` heading still opens a live
/// working-tree diff, not a revision.
///
/// The gate added for #107 is on the *stash* buffer, and this is what says
/// so: an implementation answering stash revs for every buffer that draws
/// such a heading would break exactly here, and #106's own regression -
/// running a working-tree diff from inside a stash - is the same mistake
/// in the other direction.
#[test]
fn the_status_buffers_own_unstaged_heading_is_untouched() {
    let repo = repo_with_a_stash();
    std::fs::write(repo.path().join("f.txt"), "a\nlive\n").expect("write");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Unstaged),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !matches!(app.view().header, Header::Revision { .. }),
        "the status buffer's `Unstaged changes` is `magit-diff-unstaged`, \
         which opens a plain diff rather than a revision"
    );
}

/// The exact repository the `magit-stash-show` probe was run against, so
/// the diffstat summaries below can be asserted as the literal strings a
/// real magit printed rather than as numbers recomputed here.
fn repo_matching_the_probe() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\n").expect("write");
    std::fs::write(repo.path().join("g.txt"), "x\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "first"]);

    std::fs::write(repo.path().join("f.txt"), "a\nstaged\n").expect("write");
    run(repo.path(), &["add", "f.txt"]);
    std::fs::write(repo.path().join("f.txt"), "a\nstaged\nunstaged\n").expect("write");
    std::fs::write(repo.path().join("g.txt"), "y\nchanged\n").expect("write");
    std::fs::write(repo.path().join("new.txt"), "new\n").expect("write");
    run(repo.path(), &["stash", "push", "-u", "-q", "-m", "work"]);
    repo
}

/// Every section heading in order, as `(kind, title)`.
fn headings(app: &App) -> Vec<(SectionKind, String)> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::SectionHeader { kind, title } => Some((*kind, title.clone())),
            _ => None,
        })
        .collect()
}

/// `D -s g` in a stash buffer draws a diffstat **per section**, each
/// counting only that section's own files.
///
/// `magit-stash-insert-section` splices `magit-buffer-diff-args` into
/// each of the three `magit--insert-diff` calls, so the switch reaches
/// all three separately. Probed against a real magit rather than derived
/// - these are its literal summary lines:
///
/// ```text
///   1 | commit   | stash@{0}   | Unstaged
///   2 | diffstat | nil         | 2 files changed, 3 insertions(+), 1 deletion(-)
///  17 | commit   | stash@{0}^2 | Staged
///  18 | diffstat | nil         | 1 file changed, 1 insertion(+)
///  26 | commit   | stash@{0}^3 | Untracked files
///  27 | diffstat | nil         | 1 file changed, 1 insertion(+)
/// ```
///
/// **The per-section scoping is the assertion, not the presence of a
/// diffstat.** One diffstat over the buffer's flattened file list would
/// read `4 files changed, 5 insertions(+), 1 deletion(-)` - so an
/// implementation reusing the revision buffer's single-stat path fails
/// on the numbers even though it renders a diffstat.
#[test]
fn a_stash_draws_a_diffstat_per_section_counting_only_that_section() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));

    assert_eq!(
        headings(&app),
        vec![
            (SectionKind::Unstaged, "Unstaged".to_string()),
            (
                SectionKind::DiffStat,
                "2 files changed, 3 insertions(+), 1 deletion(-)".to_string()
            ),
            (SectionKind::Staged, "Staged".to_string()),
            (
                SectionKind::DiffStat,
                "1 file changed, 1 insertion(+)".to_string()
            ),
            (SectionKind::Untracked, "Untracked files".to_string()),
            (
                SectionKind::DiffStat,
                "1 file changed, 1 insertion(+)".to_string()
            ),
        ],
        "each section carries its own diffstat, directly under its heading"
    );
}

/// Every ordinary file row on screen, in order - the diff sections'
/// own children, as against `diffstat_files`' summary lines.
fn file_rows(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::File { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// Every diffstat file row on screen, in order.
fn diffstat_files(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::DiffStatFile { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// Folding one section's diffstat leaves the other two open.
///
/// The three are separate `diffstat` sections in magit - the probe shows
/// one under each `commit` section - with independent `hidden` slots. A
/// single global `SectionKind::DiffStat` fold key folds all three at
/// once, which is the same collision `collapsed_files`' `(section, path)`
/// key exists to prevent and the one `collapsed_log_diffstats` solves
/// per-sha for the log buffer (#89).
///
/// **The assertion is what is left showing, not how many rows went
/// away.** Under the collision every diffstat file row disappears, so an
/// implementation sharing one key yields an empty list where this expects
/// the other two sections' files.
///
/// **It also has to assert the section's own files survive**, which the
/// first cut did not - a mutation caught it. Writing the fold into
/// `collapsed_sections` instead collapses the whole `Unstaged` *section*,
/// taking its diffstat away with it, and the surviving diffstat rows are
/// then the same two this expects. Only the file rows tell the two apart,
/// and magit is unambiguous: `TAB` on a `(diffstat)` heading hides its own
/// children and leaves the sibling file sections open - the same fact
/// `collapsed_log_diffstats` records for the log buffer.
#[test]
fn folding_one_stash_diffstat_leaves_the_others_open() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));

    assert_eq!(
        diffstat_files(&app),
        vec!["f.txt", "g.txt", "f.txt", "new.txt"],
        "all three diffstats start open - the control"
    );
    let files_before = file_rows(&app);
    assert!(!files_before.is_empty(), "the sections show their files");

    // The first `DiffStat` header is the Unstaged section's.
    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::DiffStat),
    );
    driver.press(&mut app, Key::new(KeyCode::Tab));

    assert_eq!(
        diffstat_files(&app),
        vec!["f.txt", "new.txt"],
        "only the Unstaged section's diffstat folded - the Staged and \
         Untracked ones keep their file rows"
    );
    assert_eq!(
        file_rows(&app),
        files_before,
        "the diffstat's fold takes only its own children - the Unstaged \
         section itself is still open, showing the same files as before"
    );
}

/// The row point is on, for asserting where `^` landed.
fn selected(app: &App) -> String {
    let Some(i) = app.view().selected else {
        return "<none>".to_string();
    };
    match &app.nodes()[i] {
        Node::SectionHeader { kind, title } => format!("SectionHeader({kind:?}, {title:?})"),
        Node::DiffStatFile { path, .. } => format!("DiffStatFile({path:?})"),
        Node::File { path, .. } => format!("File({path:?})"),
        other => format!("{other:?}"),
    }
}

/// `^` on a stash's diffstat heading lands on the section it sits in.
///
/// A diffstat lives *inside* a section here, where in a revision or plain
/// diff buffer it sits at the buffer root with no parent at all - so
/// giving a stash three of them (#107) is what created a parent for `^`
/// to find. Probed rather than assumed; a real magit reports the diffstat
/// section's parent as the `commit` section, which is the heading row:
///
/// ```text
///   1 | sec=commit    val=stash@{0} | PARENT sec=stash    val=nil
///   2 | sec=diffstat  val=nil       | PARENT sec=commit   val=stash@{0}
/// ```
///
/// `magit-section-up` resolves the current section first and walks to
/// *that* section's parent, so from the diffstat heading the current
/// section is the diffstat and `^` lands on `Unstaged`. wagit answered
/// `None`, silently no-opping on a key that moves everywhere else.
///
/// The heading is the row this can be asserted from: a diffstat's *file*
/// lines are body text rather than sections, so `n` steps over them and
/// point never reaches one - `navigable_stops` puts `Node::DiffStatFile`
/// in its false arm, and `available_actions` gives it nothing.
#[test]
fn caret_from_a_stash_diffstat_lands_on_its_section_heading() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    app.open_diff_refresh();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));

    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::DiffStat),
    );
    driver.press(&mut app, key('^'));

    assert_eq!(
        selected(&app),
        "SectionHeader(Unstaged, \"Unstaged\")",
        "the diffstat's parent is the `commit` section it sits in"
    );
}

/// Two stashes, so `stash@{1}` is a different commit from `stash@{0}`.
/// The newer stash touches a different path, so a resolver that ignored
/// the index would name a commit whose diff does not even contain
/// `older.txt`.
fn repo_with_two_stashes() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "second"]);

    // The older stash - `stash@{1}` once the second is pushed.
    std::fs::write(repo.path().join("older.txt"), "older\n").expect("write");
    run(repo.path(), &["add", "older.txt"]);
    std::fs::write(repo.path().join("f.txt"), "a\nolder\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "older work"]);

    std::fs::write(repo.path().join("f.txt"), "a\nnewer\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "newer work"]);
    repo
}

/// The rev is built from the stash the buffer was opened on, not from a
/// hardcoded `stash@{0}`.
///
/// Every other test here uses a repository with one stash, where "resolve
/// the index" and "always say zero" are the same answer -
/// `format!("stash@{{{index}}}")` could be replaced by the literal
/// `"stash@{0}"` and the whole file would still pass. This is the older
/// stash of two, which is the same catch `z f`'s own review made: *"the
/// first test cut created only one stash, so it couldn't tell a
/// correctly-resolved target from a hardcoded `stash@{0}`"*.
#[test]
fn the_rev_names_the_stash_the_buffer_was_opened_on() {
    let repo = repo_with_two_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Stashes),
    );
    driver.press(&mut app, Key::new(KeyCode::Tab));
    // The *second* stash row - `stash@{1}`, the older one.
    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::Stash { index, .. } if *index == 1),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Staged),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let Header::Revision { sha, .. } = app.view().header else {
        panic!("`RET` on the older stash's `Staged` heading opens a revision buffer");
    };
    assert_eq!(
        sha,
        rev_parse(repo.path(), "stash@{1}^2"),
        "the buffer was opened on `stash@{{1}}`, so its sections name that \
         stash's parents - not `stash@{{0}}`'s"
    );
    assert_ne!(
        sha,
        rev_parse(repo.path(), "stash@{0}^2"),
        "the two stashes must differ, or this test cannot fail"
    );
}

/// Turns the diffstat on in the showing stash buffer - `D` `-s` `g`.
fn turn_stat_on(driver: &mut TestDriver, app: &mut App, _repo: &std::path::Path) {
    app.open_diff_refresh();
    driver.press(app, key('-'));
    driver.press(app, key('s'));
    driver.press(app, key('g'));
}

/// `TAB` on a file row still folds its hunks with a diffstat above it.
///
/// A file's fold key is `(section, path)`, and the section half is
/// resolved *positionally* when `TAB` is pressed but supplied *explicitly*
/// when the rows are built (`build_file_nodes(entry, Some(kind), fold)`).
/// A diffstat header standing between the section heading and its files
/// made the two disagree - `toggle` wrote `(Some(DiffStat), path)` where
/// the builder read `(Some(Unstaged), path)` - so `TAB` silently did
/// nothing.
#[test]
fn tab_still_folds_a_stash_file_row_with_a_diffstat_above_it() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    turn_stat_on(&mut driver, &mut app, repo.path());

    let hunks = |app: &App| {
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::Hunk { .. }))
            .count()
    };
    let before = hunks(&app);
    assert!(before > 0, "the sections show their hunks to begin with");

    select(&mut driver, &mut app, |n| matches!(n, Node::File { .. }));
    driver.press(&mut app, Key::new(KeyCode::Tab));

    assert!(
        hunks(&app) < before,
        "`TAB` folded the file's hunks away: {before} -> {}",
        hunks(&app)
    );
}

/// `M-n` steps between files *within* a section, never across into the
/// next one.
///
/// Sibling scope is the same positional section question the fold key
/// asks, so the diffstat shadowing its section broke it the same way: the
/// last file of `Unstaged` and the first of `Staged` both resolved to the
/// same (wrong) scope and became siblings of each other.
#[test]
fn sibling_motion_does_not_cross_a_stash_section_with_a_diffstat_above_it() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    turn_stat_on(&mut driver, &mut app, repo.path());

    let staged_heading = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Staged))
        .expect("a Staged heading");
    // The last file row of the Unstaged section - the one `M-n` would
    // step out of the section from.
    let last_unstaged_file = (0..staged_heading)
        .rev()
        .find(|&i| matches!(app.nodes()[i], Node::File { .. }))
        .expect("a file in the Unstaged section");
    app.select(last_unstaged_file);

    driver.press(&mut app, Key::alt(KeyCode::Char('n')));

    let landed = app.view().selected.expect("a selection");
    assert!(
        landed < staged_heading,
        "`M-n` stayed inside the Unstaged section (row {landed}), rather \
         than stepping past the Staged heading at row {staged_heading}"
    );
}

/// `RET` on a stash section's own `(diffstat)` heading does nothing.
///
/// Probed rather than assumed, and the probe refuted the plausible guess
/// that the heading inherits the enclosing `commit` section's binding:
///
/// ```text
/// magit-diffstat-section-map bound? no
///
///   1 | sec=commit    | RET=magit-show-commit      | Unstaged
///   2 | sec=diffstat  | RET=magit-visit-thing      | 2 files changed, ...
///   3 | sec=file      | RET=magit-diff-visit-file  | f.txt | 1 +
/// ```
///
/// There is no `magit-diffstat-section-map`, so `RET` there is the
/// unremapped `magit-visit-thing` - magit's "no thing at point that could
/// be visited" - rather than `magit-show-commit`. Inert is the parity.
///
/// This is also what makes `stash_section_rev`'s fallback arm reachable:
/// the resolver hands over every section heading, and that function
/// decides which name a rev.
#[test]
fn ret_on_a_stash_diffstat_heading_does_nothing() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    turn_stat_on(&mut driver, &mut app, repo.path());
    let before = format!("{:?}", app.nodes());

    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::DiffStat),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !matches!(app.view().header, Header::Revision { .. }),
        "no revision buffer opened - the diffstat heading names no rev"
    );
    assert_eq!(
        format!("{:?}", app.nodes()),
        before,
        "the stash buffer is still showing, unchanged"
    );
}

/// `^` on a stash file row lands on the section it is in, with the
/// diffstat above it.
///
/// The fourth symptom of the shadowing bug: `parent_index`'s `Node::File`
/// arm goes through `working_tree_section`, which rejected `DiffStat` and
/// so returned `None` - `^` silently no-opped on a file row.
#[test]
fn caret_from_a_stash_file_row_lands_on_its_section_heading() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    turn_stat_on(&mut driver, &mut app, repo.path());

    select(&mut driver, &mut app, |n| matches!(n, Node::File { .. }));
    driver.press(&mut app, key('^'));

    assert_eq!(
        selected(&app),
        "SectionHeader(Unstaged, \"Unstaged\")",
        "a file's parent is the section heading, not the diffstat beside it"
    );
}

/// Folding a stash section hides its diffstat along with its files.
///
/// The diffstat is drawn inside the `!collapsed_sections.contains(&kind)`
/// branch, which is what magit's tree says: the diffstat is a *child* of
/// the section heading, so an ordinary section fold covers it. Hoisting
/// the `if stat` block out of that check leaves a diffstat drawn under a
/// collapsed section, and without this nothing notices.
#[test]
fn folding_a_stash_section_hides_its_diffstat_too() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    turn_stat_on(&mut driver, &mut app, repo.path());

    let diffstat_headings = |app: &App| {
        app.nodes()
            .iter()
            .filter(
                |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::DiffStat),
            )
            .count()
    };
    assert_eq!(diffstat_headings(&app), 3, "one per section to begin with");

    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::Unstaged),
    );
    driver.press(&mut app, Key::new(KeyCode::Tab));

    assert_eq!(
        diffstat_headings(&app),
        2,
        "the folded section took its own diffstat with it"
    );
}

/// `d t` "Show stash" opens the same three-section buffer `RET` does
/// (#108).
///
/// Both are `magit-stash-show` - dumped from the live diff popup rather
/// than assumed:
///
/// ```text
/// [Actions]
///     c      Show commit      magit-show-commit
///     t      Show stash       magit-stash-show
/// ```
///
/// wagit built `DiffQuery::CommitFiles` here, which is `commit_diff` -
/// the commit against its **first parent**. For a stash that is HEAD, and
/// the stash commit's own tree does not contain the untracked files at
/// all; those live only in `^3`. So a `-u` stash lost `new.txt` entirely,
/// where `RET` on the same stash lists it under `Untracked files`.
///
/// `z v` already built `DiffQuery::Stash` for exactly this reason ("so
/// `v` and `RET` cannot drift into two notions of what a stash shows") -
/// three routes to one magit command, and this was the one that
/// disagreed.
#[test]
fn show_stash_opens_the_same_buffer_ret_does() {
    let repo = repo_with_an_untracked_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_diff_transient();
    driver.press(&mut app, key('t'));
    // The row reads which stash to show; there is only one.
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let files: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::File { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert!(
        files.iter().any(|p| p == "new.txt"),
        "a `-u` stash's untracked file is part of what the stash holds: {files:?}"
    );
    assert_eq!(
        headings(&app),
        vec![
            (SectionKind::Unstaged, "Unstaged".to_string()),
            (SectionKind::Untracked, "Untracked files".to_string()),
        ],
        "the three-section buffer, with the empty Staged section omitted"
    );
}

/// `d t` shows the stash that was *picked*, not `stash@{0}`.
///
/// The test above uses a repository with one stash, where parsing the
/// index out of the answer and hardcoding zero are the same answer - a
/// mutation replacing `stash::index_of(&spec)` with `0` survives it. This
/// picks the older of two, which is the catch `z f`'s own review made and
/// `the_rev_names_the_stash_the_buffer_was_opened_on` makes for `RET`.
#[test]
fn show_stash_opens_the_stash_that_was_picked() {
    let repo = repo_with_two_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_diff_transient();
    driver.press(&mut app, key('t'));
    // Type the older stash's name; the picker is `Match::Exact` over
    // `stash@{N}`, so this filters to it and Enter takes it.
    for c in "stash@{1}".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let files: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::File { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert!(
        files.iter().any(|p| p == "older.txt"),
        "`stash@{{1}}` is the one that carries `older.txt`: {files:?}"
    );
}

/// `D`'s `[Do]` rows are **absent** in a `d t` buffer, not dim.
///
/// `magit-diff-refresh`'s `[Do]` group carries `:if-mode
/// magit-diff-mode`, so `r` (switch range type) and `f` (flip revisions)
/// are listed only for a *plain* diff - neither a revision nor a stash
/// has a range to flip.
///
/// This is a behaviour change #108 brought along rather than aimed at,
/// and it is a parity improvement: a `d t` buffer used to be a `Plain`
/// subject, so both rows were listed and refused with "No range to
/// change". `d t` is `magit-stash-mode`, where magit lists neither.
/// Untested behaviour changes are how a row quietly moves sides, which is
/// what issue #10's own row-enumeration tests exist to stop.
#[test]
fn the_do_rows_are_absent_in_a_show_stash_buffer() {
    let repo = repo_with_an_untracked_stash();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_diff_transient();
    driver.press(&mut app, key('t'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    app.open_diff_refresh();
    let Some(wagit_view::ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("`D` opened");
    };
    let keys: Vec<&str> = groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(key, _, _)| key)
        .collect();
    assert!(
        !keys.contains(&"r") && !keys.contains(&"f"),
        "a stash buffer is `magit-stash-mode`, where the `[Do]` group's \
         `:if-mode magit-diff-mode` hides both rows: {keys:?}"
    );
    assert!(
        keys.contains(&"g"),
        "the rest of the popup is still there - the control: {keys:?}"
    );
}

/// A folded stash diffstat leaves its `Spacer` behind, which is what lets
/// `wagit-render` draw the folded marker on it.
///
/// `row::section_is_expanded` infers a heading's marker from the node
/// *after* it, and #107 taught it that a `DiffStat` heading is content
/// rather than the next section - so the enclosing section reads as
/// expanded. That carve-out says nothing about the diffstat's own marker,
/// which stays correct only because `diffstat_nodes` pushes its `Spacer`
/// unconditionally: folded, the block is `[heading, Spacer]` and the
/// ordinary collapsed arm fires.
///
/// A review read the carve-out without the emitter and concluded the
/// diffstat would draw the *open* marker over a hidden body. It does not -
/// but nothing said so, and making that `Spacer` conditional (the obvious
/// "don't emit what isn't shown" tidy-up) would silently make it true.
/// This is the emitter half; `row.rs` asserts the marker itself.
#[test]
fn a_folded_stash_diffstat_is_followed_by_its_spacer() {
    let repo = repo_matching_the_probe();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_the_stash(&mut driver, &mut app, repo.path());
    turn_stat_on(&mut driver, &mut app, repo.path());

    select(
        &mut driver,
        &mut app,
        |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::DiffStat),
    );
    // Expanded first: the control. Without it a `Spacer` emitted in both
    // states would satisfy the assertion below and prove nothing.
    let at = app
        .nodes()
        .iter()
        .position(
            |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::DiffStat),
        )
        .expect("a diffstat heading");
    assert!(
        matches!(app.nodes()[at + 1], Node::DiffStatFile { .. }),
        "expanded, its own file rows follow it"
    );

    driver.press(&mut app, Key::new(KeyCode::Tab));

    let at = app
        .nodes()
        .iter()
        .position(
            |n| matches!(n, Node::SectionHeader { kind, .. } if *kind == SectionKind::DiffStat),
        )
        .expect("the diffstat heading survives folding");
    assert!(
        matches!(app.nodes()[at + 1], Node::Spacer),
        "folded, a Spacer follows it - the shape the folded marker is read from"
    );
}
