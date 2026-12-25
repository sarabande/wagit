//! `j` in a diff buffer is `magit-jump-to-diffstat-or-diff` (#162).
//!
//! ```elisp
//! (defun magit-jump-to-diffstat-or-diff (&optional expand)
//!   (cond-let
//!     ([section (magit-get-section
//!                (append (magit-section-case
//!                          ([file diffstat] `((file . ,(oref it value))))
//!                          (file `((file . ,(oref it value)) (diffstat)))
//!                          (hunk `((file . ,(magit-section-parent-value it))
//!                                  (diffstat)))
//!                          (t '((diffstat))))
//!                        (magit-section-ident magit-root-section)))]
//!      (goto-char (oref section start)) ...)
//!     ((user-error "No diffstat in this buffer"))))
//! ```
//!
//! **It resolves by section *identity*, not by position** - it builds the
//! ident of the section it wants and asks `magit-get-section` for it. Two
//! consequences follow that positional reasoning would miss.
//!
//! **The two `file` arms are one magit type at two depths.** `[file
//! diffstat]` is a file row *inside* the diffstat; a bare `file` is the
//! diff's own. wagit needs no nesting test for this: its row model already
//! has `Node::DiffStatFile` and `Node::File` as separate kinds, so what
//! magit distinguishes by ident, wagit distinguishes by variant.
//!
//! **In a stash buffer it always fails**, which is the ticket's own open
//! question answered. `magit-stash-mode` nests each diffstat under a
//! `commit` section - probed: `((diffstat) (commit . "stash@{0}") (stash))`
//! - while the command looks up `(append '((diffstat)) root-ident)`, i.e.
//!   `((diffstat) (stash))`. No match, so `j` there raises "No diffstat in
//!   this buffer" however many diffstats the buffer draws. Reproduced rather
//!   than tidied: it is magit's behaviour, and #107 already records that a
//!   stash buffer's three diffstats are nested that way.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::new(KeyCode::Char(c))
}

/// A short description of the row point is on, enough to tell the four
/// arms' destinations apart.
fn at_point(app: &App) -> String {
    match app.focused_node() {
        Some(Node::DiffStatFile { path, .. }) => format!("diffstat:{path}"),
        Some(Node::File { path, .. }) => format!("file:{path}"),
        Some(Node::Hunk { path, .. }) => format!("hunk:{path}"),
        Some(Node::SectionHeader { kind, .. }) => format!("header:{kind:?}"),
        Some(other) => format!("{other:?}").chars().take(24).collect(),
        None => "none".to_string(),
    }
}

/// Moves point down until `at_point` matches, so a test says which row it
/// starts on rather than counting keypresses.
fn move_to(driver: &mut TestDriver, app: &mut App, wanted: &str) {
    for _ in 0..80 {
        if at_point(app) == wanted {
            return;
        }
        driver.press(app, Key::new(KeyCode::Down));
    }
    panic!("no {wanted} row; rows are {:?}", rows(app));
}

fn rows(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .map(|node| match node {
            Node::DiffStatFile { path, .. } => format!("diffstat:{path}"),
            Node::File { path, .. } => format!("file:{path}"),
            Node::Hunk { path, .. } => format!("hunk:{path}"),
            Node::SectionHeader { kind, .. } => format!("header:{kind:?}"),
            _ => "-".to_string(),
        })
        .collect()
}

/// Two files, both modified, so the diffstat has two entries and the diff
/// has two file sections - enough that jumping to *the respective* one is
/// distinguishable from jumping to the first.
fn repo_with_two_changes() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("one.txt"), "a\nb\nc\n").expect("write");
    std::fs::write(repo.path().join("two.txt"), "x\ny\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "base"]);
    std::fs::write(repo.path().join("one.txt"), "a\nB\nc\n").expect("write");
    std::fs::write(repo.path().join("two.txt"), "x\nY\n").expect("write");
    repo
}

/// `d w`, a plain worktree diff - `magit-diff-mode`, where `j` is this
/// command and the diffstat is a direct child of the root.
fn diff_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    (app, driver)
}

/// The `t` arm: from anywhere else, jump to the diffstat itself.
///
/// **The blank row between the diffstat and the first file is the one
/// that reaches it.** A first cut used a *diff line*, which is wrong -
/// see `a_diff_line_takes_the_hunk_arm` below - and asserted wagit's own
/// answer as though it were magit's. What is left after that correction
/// is the spacer and the diffstat heading, and only the spacer moves
/// point, so only the spacer can tell this arm from doing nothing.
#[test]
fn j_from_elsewhere_jumps_to_the_diffstat() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = diff_buffer(repo.path());
    move_to(&mut driver, &mut app, "Spacer");

    driver.press(&mut app, key('j'));

    assert_eq!(at_point(&app), "header:DiffStat");
}

/// **A diff line takes the `hunk` arm, not the `t` arm.**
///
/// `magit-section-case` binds `it` to `(magit-current-section)`, and
/// magit's hunk body is diff-line text rather than child sections - so on
/// a diff line the current section *is* the hunk. It is the same fact that
/// sends `^` from a diff line to its file and gives it its hunk's depth
/// for the level commands, both already recorded here.
///
/// So `j` there jumps to the file's diffstat entry. A first cut sent it to
/// the diffstat heading and had a test saying so, which is the half-parity
/// the standing rule exists to catch: wagit's own behaviour wearing
/// magit's key, pinned by an assertion that read like parity.
#[test]
fn a_diff_line_takes_the_hunk_arm() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = diff_buffer(repo.path());
    move_to(&mut driver, &mut app, "hunk:two.txt");
    driver.press(&mut app, Key::new(KeyCode::Down));
    assert!(
        at_point(&app).starts_with("DiffLine"),
        "on a diff line: {}",
        at_point(&app)
    );

    driver.press(&mut app, key('j'));

    assert_eq!(
        at_point(&app),
        "diffstat:two.txt",
        "its hunk's file, not the heading"
    );
}

/// Arm 1, `[file diffstat]`: from a diffstat entry to **that file's**
/// section in the diff.
///
/// Two files, and the *second* one - a fixture with one file cannot tell
/// "the respective diff section" from "the first diff section".
#[test]
fn j_from_a_diffstat_entry_jumps_to_that_files_diff() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = diff_buffer(repo.path());
    move_to(&mut driver, &mut app, "diffstat:two.txt");

    driver.press(&mut app, key('j'));

    assert_eq!(at_point(&app), "file:two.txt");
}

/// Arm 2, a bare `file`: from the diff's file section back to **that
/// file's** diffstat entry. The inverse of arm 1, and the reason the two
/// are separate arms at all.
#[test]
fn j_from_a_diff_file_jumps_to_that_files_diffstat_entry() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = diff_buffer(repo.path());
    move_to(&mut driver, &mut app, "file:two.txt");

    driver.press(&mut app, key('j'));

    assert_eq!(at_point(&app), "diffstat:two.txt");
}

/// Arm 3, `hunk`: `magit-section-parent-value` - the hunk's **file**, not
/// the hunk. Indistinguishable from arm 2 unless the fixture puts point on
/// a hunk of the second file.
#[test]
fn j_from_a_hunk_jumps_to_its_files_diffstat_entry() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = diff_buffer(repo.path());
    move_to(&mut driver, &mut app, "hunk:two.txt");

    driver.press(&mut app, key('j'));

    assert_eq!(at_point(&app), "diffstat:two.txt");
}

/// **Round trip.** Arms 1 and 2 are inverses, so pressing `j` twice from a
/// diff file section returns to it - which a pair of one-way tests does
/// not establish, both being satisfied by a command that always jumps to
/// whichever kind of row it is not currently on.
#[test]
fn j_twice_from_a_file_returns_to_it() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = diff_buffer(repo.path());
    move_to(&mut driver, &mut app, "file:one.txt");

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('j'));

    assert_eq!(at_point(&app), "file:one.txt");
}

/// **A stash buffer always fails**, however many diffstats it draws.
///
/// `magit-stash-mode` nests each diffstat under a `commit` section, and
/// the command looks up an ident rooted directly at the buffer - probed,
/// `((diffstat) (stash))` matches nothing against
/// `((diffstat) (commit . "stash@{0}") (stash))`. So every arm falls
/// through to `user-error "No diffstat in this buffer"`.
#[test]
fn j_in_a_stash_buffer_always_reports_no_diffstat() {
    let repo = repo_with_two_changes();
    run(repo.path(), &["stash", "push", "-q", "-m", "wip"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `z l` then `RET` on the stash row - `magit-stash-show`.
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let before = at_point(&app);
    driver.press(&mut app, key('j'));

    match app.view().status {
        wagit_view::StatusLine::Error(text) => {
            assert_eq!(text, "No diffstat in this buffer");
        }
        _ => panic!("expected magit's own complaint"),
    }
    assert_eq!(at_point(&app), before, "and point did not move");
}

/// **And it still fails once the buffer really has diffstats**, which is
/// the only state where the stash guard is load-bearing.
///
/// `magit-stash-mode`'s own diff defaults are `("--no-ext-diff")` alone,
/// so a stash buffer draws no diffstat by default and *any* implementation
/// reports none - mutation-confirmed, removing the guard survived the test
/// above. `D -s g` turns `--stat` on, and #107 records what appears: three
/// diffstats, one per section, each nested under its `commit` section. So
/// there are diffstats to find and magit still finds none, because it
/// looks for one rooted at the buffer.
#[test]
fn j_in_a_stash_buffer_fails_even_when_it_does_draw_diffstats() {
    let repo = repo_with_two_changes();
    run(repo.path(), &["stash", "push", "-q", "-m", "wip"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // `D -s g`: turn the diffstat on and re-read.
    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));
    assert!(
        rows(&app).iter().any(|r| r.starts_with("diffstat:")),
        "the buffer really does draw them now: {:?}",
        rows(&app)
    );

    let before = at_point(&app);
    driver.press(&mut app, key('j'));

    match app.view().status {
        wagit_view::StatusLine::Error(text) => {
            assert_eq!(text, "No diffstat in this buffer");
        }
        _ => panic!("expected magit's own complaint even with diffstats present"),
    }
    assert_eq!(at_point(&app), before, "and point did not move");
}

/// A revision buffer's `j` is `magit-revision-jump`, its own command,
/// reached only via `App::open_jump`'s dispatch rather than this one -
/// see `revision_jump.rs` (#163) for its own behaviour. It still calls
/// through to this function on the one path magit's own `interactive`
/// spec sends here: standing on a file row with no prefix argument.
#[test]
fn j_in_a_revision_buffer_on_a_file_row_runs_this_command_too() {
    let repo = repo_with_two_changes();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "touch both"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `l l` then `RET` on the newest commit - `magit-show-commit`.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    move_to(&mut driver, &mut app, "file:two.txt");

    driver.press(&mut app, key('j'));

    assert_eq!(
        at_point(&app),
        "diffstat:two.txt",
        "the diffstat/diff toggle ran, exactly as it does in a plain diff buffer"
    );
}

/// **A diff buffer with no diffstat at all.** `-s` is on by default for
/// `magit-diff-mode`, but it is a switch, so turning it off is one
/// keypress - and then every arm's ident lookup fails and the command
/// reports the same thing the stash buffer does.
///
/// Arm 1 is unreachable there by construction: with no diffstat there are
/// no diffstat entries for point to be on.
#[test]
fn j_with_the_diffstat_switched_off_reports_no_diffstat() {
    let repo = repo_with_two_changes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `d`, then `-s` to turn the diffstat off, then `w`.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('w'));
    assert!(
        !rows(&app).iter().any(|r| r.starts_with("diffstat:")),
        "no diffstat rows: {:?}",
        rows(&app)
    );

    move_to(&mut driver, &mut app, "file:two.txt");
    let before = at_point(&app);
    driver.press(&mut app, key('j'));

    match app.view().status {
        wagit_view::StatusLine::Error(text) => {
            assert_eq!(text, "No diffstat in this buffer");
        }
        _ => panic!("expected magit's own complaint"),
    }
    assert_eq!(at_point(&app), before, "and point did not move");
}
