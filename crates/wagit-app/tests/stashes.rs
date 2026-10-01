//! The stashes buffer - magit's `magit-stashes-mode`, opened by the stash
//! popup's `l` (`magit-stash-list`).
//!
//! `magit-stashes-mode` *derives* from `magit-reflog-mode`, which makes
//! this look like the reflog buffer with a different ref. It is not: the
//! read is `reflog --format=%gd%x00%aN%x00%at%x00%gs refs/stash`, the wash
//! style is `stash` rather than `reflog`, and `magit-log-wash-rev`'s
//! number and action columns are both gated on `(eq style 'reflog)` - so a
//! stash row has neither, and keeps the `On main: ` prefix a reflog row
//! would have split off.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;
use wagit_view::{Header, MarginStyle, ModalView};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn header(app: &App) -> Option<String> {
    match app.view().header {
        Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

/// `(index, message)` per stash row, in the order the buffer shows them.
fn rows(app: &App) -> Vec<(u32, String)> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Stash { index, message, .. } => Some((*index, message.clone())),
            _ => None,
        })
        .collect()
}

fn stash(repo: &std::path::Path, content: &str, message: &str) {
    std::fs::write(repo.join("committed.txt"), format!("{content}\n")).expect("write");
    run(repo, &["stash", "push", "-q", "-m", message]);
}

/// Two stashes, so ordering is visible: `stash@{0}` is the newest.
fn repo_with_stashes() -> tempfile::TempDir {
    let repo = init_repo();
    stash(repo.path(), "first", "first stash");
    stash(repo.path(), "second", "second stash");
    repo
}

fn open_stashes(driver: &mut TestDriver, app: &mut App) {
    driver.press(app, key('z'));
    driver.press(app, key('l'));
}

/// The Inspect column's rows, `(key, help, enabled)`.
fn inspect_rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let ModalView::Transient { groups, .. } = app.view().modal.expect("the stash popup") else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .filter(|(title, _)| title == "Inspect")
        .flat_map(|(_, rows)| rows)
        .map(|(key, help, enabled)| (key, help.to_string(), enabled))
        .collect()
}

/// The Inspect column with nothing at point, which is where the status
/// buffer opens (its Stashes section starts folded, so the first row is
/// that section's header). `magit-stash-list` takes no argument at all,
/// while `magit-stash-show` reads a stash - so `l` is offered here and `v`
/// is not. Pinned because `l` shipped dimmed: a row that stops being
/// dimmed is exactly the change nothing else here would catch.
#[test]
fn list_is_offered_with_no_stash_at_point_and_show_is_not() {
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('z'));

    assert_eq!(inspect_rows(&app), vec![("l", "List".to_string(), true)]);
}

/// A row of *this* buffer answers the stash popup the way a status
/// buffer's own stash row does - magit gives both the `stash` section
/// type, which is the whole of what `magit-stash-at-point` reads.
#[test]
fn a_row_of_this_buffer_is_the_stash_popups_target() {
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);
    driver.press(&mut app, key('z'));

    assert_eq!(
        inspect_rows(&app),
        vec![
            ("l", "List".to_string(), true),
            ("v", "Show".to_string(), true),
        ],
        "the cursor opens on the first stash, so Show has its target"
    );
}

/// `z l` is `magit-stash-list`, and it needs no stash at point - unlike
/// `a`/`p`/`k`/`v`, whose rows are all gated on one. Here the cursor is on
/// the status buffer's first row, which is a section header.
#[test]
fn z_l_opens_the_stashes_buffer() {
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);

    assert!(app.view().modal.is_none(), "the popup closed");
    assert_eq!(
        rows(&app),
        vec![
            (0, "On main: second stash".to_string()),
            (1, "On main: first stash".to_string()),
        ]
    );
}

/// The heading is magit's own, `(t)` and all. `magit-insert-heading t`
/// inserts ` (t)` as a *placeholder* for the child count, and
/// `magit-insert-child-count` - the function that would rewrite it - is
/// only called by `magit-insert-section--finish` for a section that is
/// **not** `magit-root-section`. In this buffer the section carrying the
/// heading (`stashesbuf`) *is* the root, so the placeholder is what a real
/// Magit draws. Dumped, not recalled.
#[test]
fn the_heading_is_magits_own_unsubstituted_child_count() {
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);

    assert_eq!(header(&app).as_deref(), Some("Stashes (t)"));
}

/// The status buffer's own Stashes section is unaffected: its heading is
/// inserted by `magit-insert-stashes` into a *child* section, so the count
/// is substituted there the way it is everywhere else.
#[test]
fn the_status_buffers_stashes_heading_still_counts_its_rows() {
    let repo = repo_with_stashes();
    let app = new_app(repo.path());

    let titles: Vec<&str> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::SectionHeader { title, .. } => Some(title.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        titles.contains(&"Stashes (2)"),
        "the status buffer counts: {titles:?}"
    );
}

/// A reflog row splits `commit: second` into an action column and a
/// summary; a stash row does not, because `magit-log-wash-rev` gates both
/// of those columns on `(eq style 'reflog)`. So the `On main: ` prefix
/// git writes stays in the message here.
#[test]
fn a_stash_row_keeps_the_prefix_a_reflog_row_would_split_off() {
    let repo = init_repo();
    stash(repo.path(), "kept", "with a prefix");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);

    assert_eq!(
        rows(&app),
        vec![(0, "On main: with a prefix".to_string())],
        "no action column, and nothing split off the front"
    );
}

/// `magit-stashes-margin` is `magit-log-margin` with its AUTHOR field
/// replaced by nil - shown, ages, no author. The same shape
/// `magit-reflog-margin` has, and the reason a stash row carries an author
/// it never draws.
#[test]
fn the_margin_is_shown_and_drops_the_author() {
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);

    let margin = app.view().margin.expect("the stashes buffer has a margin");
    assert!(matches!(margin.style, MarginStyle::Age));
    assert!(!margin.details, "AUTHOR is nil in magit-stashes-margin");
}

/// The rows carry the `%at` magit reads for that margin. Without it every
/// age would render from the epoch, which is the failure a margin drawn
/// from a type that never carried a date produces.
#[test]
fn a_row_carries_the_date_the_margin_is_drawn_from() {
    // Read the clock *before* the stashes exist. Taken afterwards, this
    // asserted `date >= before` against stashes that were already made,
    // which held only while both landed inside the same second - a flake
    // that fired roughly one run in ten.
    let before = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock after 1970")
        .as_secs() as i64;
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);

    let dates: Vec<i64> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Stash { date, .. } => Some(*date),
            _ => None,
        })
        .collect();
    assert_eq!(dates.len(), 2);
    assert!(
        dates.iter().all(|date| *date >= before),
        "stashed just now, not at the epoch: {dates:?}"
    );
}

/// `q` is `magit-mode-bury-buffer` here as everywhere: back to status.
#[test]
fn q_buries_back_to_the_status_buffer() {
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);
    // Asserted before `q`, or this test passes on a `z l` that never
    // opened anything: the status buffer is where it starts.
    assert_eq!(header(&app).as_deref(), Some("Stashes (t)"));

    driver.press(&mut app, key('q'));

    assert!(
        matches!(app.view().header, Header::Status(_)),
        "back in the status buffer"
    );
}

/// `g` re-runs this buffer's own read, as `magit-refresh` does for the
/// buffer point is in.
#[test]
fn g_re_reads_the_stash_list() {
    let repo = repo_with_stashes();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);
    run(repo.path(), &["stash", "drop", "-q", "stash@{0}"]);
    driver.press(&mut app, key('g'));

    assert_eq!(
        rows(&app),
        vec![(0, "On main: first stash".to_string())],
        "the dropped stash is gone, and the survivor renumbered"
    );
}

/// `RET` on a row is `magit-stash-show`, the same thing it is on the
/// status buffer's own stash rows - magit gives both the `stash` section
/// type, and the section map is what carries that binding.
#[test]
fn ret_on_a_row_opens_the_stash() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "stashed\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "shown"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let titles: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::SectionHeader { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect();
    assert!(
        titles.iter().any(|title| title.starts_with("Unstaged")),
        "the stash's own diff: {titles:?}"
    );
}

/// An empty listing still opens the buffer: `magit-stash-list` has no
/// guard on `refs/stash` existing.
///
/// One deliberate divergence, dumped: magit runs `git reflog refs/stash`
/// regardless, and `magit-git-wash` inserts git's own
/// `fatal: ambiguous argument 'refs/stash'` into the buffer as content.
/// wagit resolves the ref instead of shelling out, so a missing one is an
/// empty listing rather than an error message rendered as rows.
#[test]
fn z_l_opens_an_empty_buffer_when_there_are_no_stashes() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_stashes(&mut driver, &mut app);

    assert_eq!(header(&app).as_deref(), Some("Stashes (t)"));
    assert!(rows(&app).is_empty());
}
