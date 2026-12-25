//! `j` in a revision buffer is `magit-revision-jump` (#163), a menu -
//! unlike #162's `magit-jump-to-diffstat-or-diff`, which every *other*
//! diff-family buffer still binds `j` to.
//!
//! ```elisp
//! (transient-define-prefix magit-revision-jump (&optional menu)
//!   [["Jump to"
//!     ("h" magit-jump-to-revision-headers)
//!     ("m" magit-jump-to-revision-message)
//!     ("n" magit-jump-to-revision-notes)
//!     ("s" magit-jump-to-revision-diffstat)
//!     ("d" magit-jump-to-revision-diff)]
//!    ["Jump using"
//!     ("j" "Imenu" imenu)]]
//!   (interactive (list (or (not (magit-section-match 'file))
//!                          current-prefix-arg)))
//!   (if menu
//!       (transient-setup 'magit-revision-jump)
//!     (magit-jump-to-diffstat-or-diff)))
//! ```
//!
//! **Standing on a `file`-type section degrades to #162's command instead
//! of opening this menu, unless a prefix argument forces it.** Magit's
//! `'file` type is shared by the diff's own file heading *and* a diffstat
//! entry (wagit's `Node::File`/`Node::DiffStatFile`) - `magit-section-
//! match` checks a section's type, not its depth - so standing on either
//! one takes this branch. Everywhere else the menu always opens.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn prefix() -> Key {
    Key::ctrl(KeyCode::Char('u'))
}

/// A short description of the row point is on, enough to tell every
/// target this file cares about apart - the same shape `diff_jump.rs`
/// uses for the identical purpose one buffer over.
fn at_point(app: &App) -> String {
    match app.focused_node() {
        Some(Node::DiffStatFile { path, .. }) => format!("diffstat:{path}"),
        Some(Node::File { path, .. }) => format!("file:{path}"),
        Some(Node::Hunk { path, .. }) => format!("hunk:{path}"),
        Some(Node::RevisionField { label, .. }) => format!("field:{label}"),
        Some(Node::MessageLine { text }) => format!("message:{text}"),
        Some(Node::SectionHeader { kind, .. }) => format!("header:{kind:?}"),
        Some(other) => format!("{other:?}").chars().take(24).collect(),
        None => "none".to_string(),
    }
}

fn rows(app: &App) -> Vec<String> {
    app.nodes().iter().map(at_point_of).collect()
}

fn at_point_of(node: &Node) -> String {
    match node {
        Node::DiffStatFile { path, .. } => format!("diffstat:{path}"),
        Node::File { path, .. } => format!("file:{path}"),
        Node::Hunk { path, .. } => format!("hunk:{path}"),
        Node::SectionHeader { kind, .. } => format!("header:{kind:?}"),
        _ => "-".to_string(),
    }
}

fn move_to(driver: &mut TestDriver, app: &mut App, wanted: &str) {
    for _ in 0..200 {
        if at_point(app) == wanted {
            return;
        }
        driver.press(app, Key::new(KeyCode::Down));
    }
    panic!("no {wanted} row; rows are {:?}", rows(app));
}

fn modal_of(app: &App) -> ModalView<'_> {
    app.view().modal.expect("a modal is open")
}

fn transient_title(app: &App) -> Option<&'static str> {
    match app.view().modal? {
        ModalView::Transient { title, .. } => Some(title),
        _ => None,
    }
}

fn action_rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let ModalView::Transient { groups, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

fn group_titles(app: &App) -> Vec<String> {
    let ModalView::Transient { groups, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    groups.into_iter().map(|(title, _)| title).collect()
}

/// Two files, both modified, so the diffstat has two entries and the diff
/// has two file sections - `diff_jump.rs`'s own fixture, reused so
/// `d`'s "always the first file, never the second" is actually provable.
fn repo_with_two_changes() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("one.txt"), "a\nb\nc\n").expect("write");
    std::fs::write(repo.path().join("two.txt"), "x\ny\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "base"]);
    std::fs::write(repo.path().join("one.txt"), "a\nB\nc\n").expect("write");
    std::fs::write(repo.path().join("two.txt"), "x\nY\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "touch both"]);
    repo
}

/// Opens HEAD's revision buffer via `l l` then `RET` - `magit-show-commit`.
fn revision_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    // The buffer opens on its first changed file; these tests start at the top.
    app.select(0);
    (app, driver)
}

#[test]
fn the_revision_jump_popup_lists_magits_rows_in_order() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    // Point opens on the first header line - not a file row - so a plain
    // `j` always opens the menu here.
    driver.press(&mut app, key('j'));

    assert_eq!(transient_title(&app), Some("Jump to section"));
    assert_eq!(group_titles(&app), vec!["Jump to", "Jump using"]);
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("h", "Headings", true),
            ("m", "Message", true),
            ("n", "Notes", false),
            ("s", "Diffstat", true),
            ("d", "Diff", true),
            ("j", "Imenu", false),
        ],
        "magit's own rows; Notes and Imenu have no wagit equivalent at all"
    );
}

#[test]
fn pressing_notes_does_nothing_since_it_is_always_inapt() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    driver.press(&mut app, key('j'));
    let before = at_point(&app);

    driver.press(&mut app, key('n'));

    assert_eq!(at_point(&app), before, "inapt rows own their key and no-op");
}

#[test]
fn pressing_h_jumps_to_the_first_header_line() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "message:touch both");

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('h'));

    assert_eq!(at_point(&app), "field:Author:");
}

#[test]
fn pressing_m_jumps_to_the_message() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    // Point starts on the headers already, which is a real "elsewhere".

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('m'));

    assert_eq!(at_point(&app), "message:touch both");
}

#[test]
fn pressing_s_from_elsewhere_jumps_to_the_diffstat_heading() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "message:touch both");

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('s'));

    assert_eq!(at_point(&app), "header:DiffStat");
}

/// **The `file` clause covers both file-shaped rows, not just the diff's
/// own heading.** Magit's `magit-section-case` clause for `s` is a bare
/// `file`, matched regardless of nesting depth - so a diffstat entry (also
/// type `file`) resolves to *itself*, unlike `j`'s own four-arm version in
/// `diff_jump.rs`, which has a separate `[file diffstat]` arm precisely to
/// avoid this. There is no such split here.
#[test]
fn pressing_s_from_the_diffs_own_file_heading_jumps_to_that_files_diffstat_entry() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "file:two.txt");
    // Standing on a file row, a plain `j` would degrade straight to
    // #162's own command instead of opening this menu - force it open
    // with a prefix argument so the suffix itself is reachable at all.
    driver.press(&mut app, prefix());

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('s'));

    assert_eq!(at_point(&app), "diffstat:two.txt");
}

#[test]
fn pressing_s_from_a_diffstat_entry_stays_on_the_same_entry() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "diffstat:two.txt");
    // A diffstat entry shares magit's `file` type with the diff's own
    // heading, so a plain `j` would degrade to #162's command too.
    driver.press(&mut app, prefix());

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('s'));

    assert_eq!(at_point(&app), "diffstat:two.txt");
}

#[test]
fn pressing_s_from_a_hunk_jumps_to_its_files_diffstat_entry() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "hunk:two.txt");

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('s'));

    assert_eq!(at_point(&app), "diffstat:two.txt");
}

/// **A diff line is its hunk**, the same fact `diff_jump.rs` pins for
/// #162's own `j` - magit's hunk body is diff-line text rather than child
/// sections, so the diff line's "current section" is the hunk above it.
#[test]
fn pressing_s_from_a_diff_line_jumps_to_its_hunks_diffstat_entry() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "hunk:two.txt");
    driver.press(&mut app, Key::new(KeyCode::Down));
    assert!(
        at_point(&app).starts_with("DiffLine"),
        "on a diff line: {}",
        at_point(&app)
    );

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('s'));

    assert_eq!(at_point(&app), "diffstat:two.txt");
}

/// **`d` always names the first file, unconditionally** -
/// `magit-jump-to-revision-diff`'s own body has no `magit-section-case` at
/// all, unlike every other row here. Standing on the *second* file and
/// still landing on the first is what proves this rather than merely
/// re-proving `j_twice_from_a_file_returns_to_it`'s round trip.
#[test]
fn pressing_d_always_jumps_to_the_first_file_regardless_of_point() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "hunk:two.txt");

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('d'));

    assert_eq!(at_point(&app), "file:one.txt");
}

/// **Standing on a file row without a prefix argument skips the menu
/// entirely** and runs #162's own command instead - the two commands
/// share the same section beneath them, so this is provable by checking
/// no popup ever opened rather than by checking where point landed.
#[test]
fn on_a_file_row_plain_j_runs_the_diffstat_or_diff_toggle_instead_of_opening_the_menu() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "file:two.txt");

    driver.press(&mut app, key('j'));

    assert!(app.view().modal.is_none(), "no popup opened");
    assert_eq!(
        at_point(&app),
        "diffstat:two.txt",
        "magit-jump-to-diffstat-or-diff ran directly"
    );
}

/// The same is true from a diffstat entry, which shares magit's `file`
/// type with the diff's own file heading.
#[test]
fn on_a_diffstat_entry_plain_j_runs_the_diffstat_or_diff_toggle_instead_of_opening_the_menu() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "diffstat:two.txt");

    driver.press(&mut app, key('j'));

    assert!(app.view().modal.is_none(), "no popup opened");
    assert_eq!(at_point(&app), "file:two.txt");
}

/// **A prefix argument forces the menu open even from a file row** - the
/// `current-prefix-arg` half of `(or (not (magit-section-match 'file))
/// current-prefix-arg)`.
#[test]
fn a_prefix_argument_forces_the_menu_open_even_on_a_file_row() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "file:two.txt");

    driver.press(&mut app, prefix());
    driver.press(&mut app, key('j'));

    assert_eq!(transient_title(&app), Some("Jump to section"));
    assert_eq!(
        at_point(&app),
        "file:two.txt",
        "opening the menu moves nothing"
    );
}

/// Standing anywhere that is *not* a file row always opens the menu,
/// prefix or not - the `(not (magit-section-match 'file))` half.
#[test]
fn away_from_any_file_row_j_always_opens_the_menu() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    move_to(&mut driver, &mut app, "hunk:two.txt");

    driver.press(&mut app, key('j'));

    assert_eq!(transient_title(&app), Some("Jump to section"));
}

/// **Expanding rides on the same per-keypress prefix-argument engine
/// #124 already built for a row inside an open popup** - the sequence is
/// `j C-u h`, not `C-u j h`, matching that ticket's own `d C-u w` finding.
#[test]
fn a_prefix_argument_inside_the_menu_expands_the_collapsed_headers_block() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    let field_count = |app: &App| {
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::RevisionField { .. }))
            .count()
    };
    let expanded = field_count(&app);
    assert!(
        expanded > 1,
        "a normal commit has more than just its anchor"
    );

    // Fold `(headers)` down to its single surviving line (#150's `TAB`).
    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(field_count(&app), 1, "collapsed to its anchor row alone");
    move_to(&mut driver, &mut app, "message:touch both");

    driver.press(&mut app, key('j'));
    driver.press(&mut app, prefix());
    driver.press(&mut app, key('h'));

    assert_eq!(at_point(&app), "field:Author:");
    assert_eq!(
        field_count(&app),
        expanded,
        "the block is expanded back to every identity/graph line it had"
    );
}

/// A merge commit's revision buffer draws neither a diffstat nor any file
/// section - `git show` shows no diff for a merge by default, and wagit
/// renders that as `Node::Empty` rather than either. `s` and `d` are
/// listed but never apt there, matching magit's own `:inapt-if-not`.
#[test]
fn diffstat_and_diff_are_inapt_on_a_merge_commit_with_no_diff() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-qb", "topic"]);
    std::fs::write(repo.path().join("topic.txt"), "t\n").unwrap();
    run(repo.path(), &["add", "topic.txt"]);
    run(repo.path(), &["commit", "-qm", "topic work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("main.txt"), "m\n").unwrap();
    run(repo.path(), &["add", "main.txt"]);
    run(repo.path(), &["commit", "-qm", "main work"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "-m", "merge topic", "topic"],
    );

    let (mut app, mut driver) = revision_buffer(repo.path());
    assert!(
        app.nodes().iter().any(|n| matches!(n, Node::Empty)),
        "the merge draws (empty): {:?}",
        rows(&app)
    );

    driver.press(&mut app, key('j'));

    assert_eq!(
        action_rows(&app)
            .iter()
            .filter(|(k, _, _)| *k == "s" || *k == "d")
            .map(|(k, _, on)| (*k, *on))
            .collect::<Vec<_>>(),
        vec![("s", false), ("d", false)]
    );
}

/// **`s` and `d` gate on independent facts, not one shared "has a diff"
/// flag.** Turning `--stat` off (`D -s g`) removes the diffstat while the
/// diff's own file section stays - the one real state where the two
/// diverge, which is what would catch the `Ctx` fields being swapped or
/// collapsed into each other in `App::open_revision_jump`.
#[test]
fn diffstat_alone_goes_inapt_when_stat_is_switched_off() {
    let repo = repo_with_two_changes();
    let (mut app, mut driver) = revision_buffer(repo.path());
    assert!(
        rows(&app).iter().any(|r| r.starts_with("diffstat:")),
        "starts with a diffstat, as every revision buffer does by default"
    );

    // `D -s g`: turn the diffstat off and re-read this buffer.
    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));
    assert!(
        !rows(&app).iter().any(|r| r.starts_with("diffstat:")),
        "no diffstat rows now: {:?}",
        rows(&app)
    );
    assert!(
        rows(&app).iter().any(|r| r.starts_with("file:")),
        "but the diff's own file section is still there: {:?}",
        rows(&app)
    );

    driver.press(&mut app, key('j'));

    assert_eq!(
        action_rows(&app)
            .iter()
            .filter(|(k, _, _)| *k == "s" || *k == "d")
            .map(|(k, _, on)| (*k, *on))
            .collect::<Vec<_>>(),
        vec![("s", false), ("d", true)]
    );
}

/// The commit-message section is always present in practice - wagit draws
/// no "(no message)" fallback, so an empty message dims `m` rather than
/// pointing it at nothing. `git commit --allow-empty-message` is the one
/// way to reach this.
#[test]
fn message_is_inapt_for_a_commit_with_no_message() {
    let repo = init_repo();
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "--allow-empty",
            "--allow-empty-message",
            "-m",
            "",
        ],
    );

    let (mut app, mut driver) = revision_buffer(repo.path());
    driver.press(&mut app, key('j'));

    let row = action_rows(&app)
        .into_iter()
        .find(|(k, _, _)| *k == "m")
        .expect("m is listed");
    assert!(!row.2, "no message line exists to jump to");
}
