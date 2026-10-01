//! `d`'s `-s` (`--stat`), which decides whether a diff or revision buffer
//! opens with a diffstat.
//!
//! It is a switch that starts **on**, which is unusual enough to say why:
//! `--stat` is in the mode's own default arguments, and
//! `magit-diff--get-value` falls back to those when nothing has been saved.
//!
//! ```elisp
//! (put 'magit-diff-mode          'magit-diff-default-arguments '("--stat" "--no-ext-diff"))
//! (put 'magit-revision-mode      'magit-diff-default-arguments '("--stat" "--no-ext-diff"))
//! (put 'magit-merge-preview-mode 'magit-diff-default-arguments '("--no-ext-diff"))
//! ```
//!
//! The third line is why a merge preview has no diffstat, which wagit
//! already got right by a different route.
//!
//! `magit-diff:--stat` also carries `:if magit-diff-argument-predicate`,
//! which turns out never to fire here - see
//! `the_refresh_popup_offers_the_switch_in_a_revision_buffer_too`.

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

fn switch(app: &App, chord: &str) -> Option<(bool, bool)> {
    let Some(ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    switches
        .iter()
        .find(|s| s.chord == chord)
        .map(|s| (s.supported, s.on))
}

/// Whether the buffer shows a diffstat at all - its heading, which magit
/// hoists out of git's own output, plus a line per file.
fn has_diffstat(app: &App) -> bool {
    app.nodes()
        .iter()
        .any(|node| matches!(node, Node::DiffStatFile { .. }))
}

/// One commit past the fixture's, so a revision buffer has something to
/// count.
fn with_a_change() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "a change"]);
    repo
}

/// **The level commands reach a revision buffer, and its tree is one
/// level shallower than the status buffer's.** Magit binds `1`-`4` and
/// `M-1`-`M-4` in `magit-section-mode-map`, so they work in every section
/// buffer; wagit gated them to the status buffer because the depth mapping
/// was a hardcoded table written for that one tree.
///
/// Dumped from Magit 4.6.0 - a revision buffer's file is `((file . "a.txt")
/// (commitbuf))`, two elements, against the status buffer's `((file .
/// "a.txt") (unstaged) (status))`, three. So a file sits at depth 1 here
/// and 2 there, and `M-2` shows hunk headings where the status buffer
/// needs `M-3`.
#[test]
fn m2_in_a_diff_buffer_shows_hunk_headings_with_bodies_hidden() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "and again\n").expect("write");
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    driver.press(&mut app, Key::alt(KeyCode::Char('2')));

    assert!(
        app.nodes().iter().any(|n| matches!(n, Node::Hunk { .. })),
        "hunk headings are on screen"
    );
    assert!(
        !app.nodes()
            .iter()
            .any(|n| matches!(n, Node::DiffLine { .. })),
        "and no hunk body is"
    );
}

/// The **positional** `1`-`4` split at the same shallower depth, since
/// `current_section` derives its depth from the tree too. `2` from a file
/// row leaves that file's hunk headings with their bodies hidden, where
/// the status buffer needs `3`.
#[test]
fn the_positional_levels_are_shallower_in_a_diff_buffer_too() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "and again\n").expect("write");
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { .. }))
        .expect("a file row");
    app.select(file);
    driver.press(&mut app, key('2'));

    assert!(
        app.nodes().iter().any(|n| matches!(n, Node::Hunk { .. })),
        "its hunk headings are on screen"
    );
    assert!(
        !app.nodes()
            .iter()
            .any(|n| matches!(n, Node::DiffLine { .. })),
        "and their bodies are not"
    );
}

/// And `M-3` there expands them, one level shallower than the status
/// buffer's `M-4`.
#[test]
fn m3_in_a_diff_buffer_expands_the_hunk_bodies() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "and again\n").expect("write");
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    driver.press(&mut app, Key::alt(KeyCode::Char('2')));
    assert!(
        !app.nodes()
            .iter()
            .any(|n| matches!(n, Node::DiffLine { .. })),
        "M-2 hid them first - without this the test passes on a buffer \
         that was never folded"
    );

    driver.press(&mut app, Key::alt(KeyCode::Char('3')));
    assert!(
        app.nodes()
            .iter()
            .any(|n| matches!(n, Node::DiffLine { .. })),
        "the bodies come back"
    );
}

/// **A diffstat's file lines are sections, so `n` stops on them.** wagit
/// recorded the opposite - that they are body text of the one `(diffstat)`
/// section and therefore not stops - and `navigable_stops` skipped them.
///
/// Dumped from Magit 4.6.0, walking `magit-section-forward` through a
/// revision buffer opened with `--stat`:
///
/// ```text
///  4  [diffstat] |3 files changed, 19 insertions(+)|
///  5  [file    ] |a.txt | 15 +++++++++++++++|
///  6  [file    ] |b.txt |  2 ++|
///  7  [file    ] |c.txt |  2 ++|
///  8  [file    ] |new file   a.txt|
/// ```
///
/// Each stat line is a `file` section nested under `(diffstat)` - ident
/// `((file . "a.txt") (diffstat) (commitbuf))` - not text inside it.
#[test]
fn n_stops_on_each_line_of_the_diffstat() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `d w` diffs the worktree against HEAD, so the worktree has to differ.
    std::fs::write(repo.path().join("committed.txt"), "and again\n").expect("write");
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    assert!(has_diffstat(&app), "a diff buffer opens with one");

    let stats = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::DiffStatFile { .. }))
        .count();

    // Walk the whole buffer with `n` and count how many stat rows it
    // stopped on.
    app.select(0);
    let mut stopped = 0;
    for _ in 0..app.nodes().len() {
        driver.press(&mut app, key('n'));
        if matches!(
            app.nodes()[app.selected().expect("a row")],
            Node::DiffStatFile { .. }
        ) {
            stopped += 1;
        }
    }
    assert_eq!(
        stopped, stats,
        "`n` stops on every stat line, where it used to skip all of them"
    );
}

/// `^` from a stat line lands on the diffstat heading - its parent. It used
/// to skip past that heading to *its* parent, on the theory that the line
/// was body text and the heading was its own current section.
#[test]
fn caret_from_a_diffstat_line_lands_on_the_diffstat_heading() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `d w` diffs the worktree against HEAD, so the worktree has to differ.
    std::fs::write(repo.path().join("committed.txt"), "and again\n").expect("write");
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    let stat = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::DiffStatFile { .. }))
        .expect("a stat line");
    app.select(stat);
    driver.press(&mut app, key('^'));

    let at = app.selected().expect("a row");
    assert!(
        matches!(
            &app.nodes()[at],
            Node::SectionHeader { kind, .. } if *kind == wagit_view::node::SectionKind::DiffStat
        ),
        "the heading it sits under, not whatever that heading sits under"
    );
    assert!(at < stat, "which is above it");
}

/// **`TAB` on a stat line stays inert, and that is parity rather than an
/// omission.** The section reports `children=0 content=nil content-p=nil`
/// in a live dump - a leaf with *nothing to hide*, the same shape a commit
/// row has and the reason `TAB` is inert there too. A hunk, by contrast,
/// reports `content: t`, which is why #138 made it foldable.
///
/// `magit-section-content-p` being nil also means magit draws no fold
/// indicator on one.
#[test]
fn tab_on_a_diffstat_line_does_nothing() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `d w` diffs the worktree against HEAD, so the worktree has to differ.
    std::fs::write(repo.path().join("committed.txt"), "and again\n").expect("write");
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    let stat = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::DiffStatFile { .. }))
        .expect("a stat line");
    let before = app.nodes().len();
    app.select(stat);
    driver.press(&mut app, Key::new(KeyCode::Tab));

    assert_eq!(app.nodes().len(), before, "nothing folded away");
    assert_eq!(app.selected(), Some(stat), "and point did not move");
}

/// `magit-diff-mode`'s own default arguments carry `--stat`, so the popup
/// opens with the switch on rather than off - which is the half of this
/// the inventory missed, since a switch that merely *runs* would still
/// have started in the wrong place.
#[test]
fn the_stat_switch_runs_and_opens_on() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));

    assert_eq!(
        switch(&app, "-s"),
        Some((true, true)),
        "`--stat` is in `magit-diff-default-arguments`"
    );
}

/// A plain diff buffer opens with the diffstat, and turning `-s` off in
/// the `D` popup takes it away.
#[test]
fn turning_the_switch_off_drops_the_diffstat_from_a_diff_buffer() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "and again\n").expect("write");
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    assert!(has_diffstat(&app), "a diff buffer opens with one");

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));

    assert!(!has_diffstat(&app), "and `-s` takes it away");
}

/// A revision buffer's diffstat is the same argument - `magit-revision-mode`
/// carries `--stat` in its defaults too.
#[test]
fn a_revision_buffer_opens_with_a_diffstat() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    for _ in 0..40 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            break;
        }
        driver.press(&mut app, key('n'));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(has_diffstat(&app));
}

/// **The `:if` on `-s` never fires here, and finding out why took reading
/// the derivation chain rather than the predicate.**
///
/// ```elisp
/// (transient-define-argument magit-diff:--stat ()
///   :key "-s" :argument "--stat" :if 'magit-diff-argument-predicate)
///
/// (defun magit-diff-argument-predicate ()
///   (or (eq (oref transient--prefix command) 'magit-diff)
///       (derived-mode-p 'magit-diff-mode)))
/// ```
///
/// That reads like "the `d` popup, or a plain diff buffer" - but
/// `magit-revision-mode`, `magit-stash-mode` and
/// `magit-merge-preview-mode` are all `define-derived-mode ...
/// magit-diff-mode`, so the second arm is true in every diff-family
/// buffer. The predicate exists to hide the switch where `D` is opened
/// over something else - a status buffer - and wagit's `D` returns early
/// unless `self.active == Buffer::Diff`. So it is always offered, and this
/// pins the case that looks like it should be the exception.
#[test]
fn the_refresh_popup_offers_the_switch_in_a_revision_buffer_too() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    for _ in 0..40 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            break;
        }
        driver.press(&mut app, key('n'));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('D'));

    assert_eq!(
        switch(&app, "-s"),
        Some((true, true)),
        "`magit-revision-mode` derives from `magit-diff-mode`"
    );
}

/// The other direction for a revision buffer, which had only its
/// opens-*on* half pinned. The behaviour is shared with the plain diff
/// buffer above, so this is coverage rather than a second decision - but
/// #63's own "Done when" names both buffers, and a revision buffer reaches
/// the diffstat through `magit-revision-mode`'s defaults rather than
/// `magit-diff-mode`'s, which is a second `put` and could be lost on its
/// own.
#[test]
fn turning_the_switch_off_drops_the_diffstat_from_a_revision_buffer() {
    let repo = with_a_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    for _ in 0..40 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            break;
        }
        driver.press(&mut app, key('n'));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(has_diffstat(&app), "a revision buffer opens with one");

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('g'));

    assert!(!has_diffstat(&app), "and `-s` takes it away here too");
}
