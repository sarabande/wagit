//! `s`/`u` over a **region** of file rows (#125).
//!
//! magit's region is Emacs' point-plus-mark, narrowed by
//! `magit-region-sections` to "the sections the region covers" - valid only
//! when both ends sit on a section's heading and the two sections are
//! siblings. The model and its refusals are unit-tested against the outline
//! in `outline::navigate`; these drive the real thing end to end, because
//! staging writes to a real index and the shape of the invocation is part
//! of the behaviour.
//!
//! **Every test here selects two rows.** A one-row region and no region at
//! all produce byte-identical git invocations *in magit itself* - measured
//! with its git calls trapped - so a single-row test passes with the whole
//! feature stubbed to "act on the row at point".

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

/// Three unstaged files and two staged, so a span can also cross the
/// Unstaged/Staged boundary - which is where the contiguity rule gets its
/// hardest test.
fn repo() -> tempfile::TempDir {
    let dir = init_repo();
    let p = dir.path();
    for f in ["a", "b", "c", "d", "e"] {
        std::fs::write(p.join(format!("{f}.txt")), "orig\n").expect("write");
    }
    run(p, &["add", "-A"]);
    run(p, &["commit", "-q", "-m", "base"]);
    for f in ["a", "b", "c", "d", "e"] {
        std::fs::write(p.join(format!("{f}.txt")), "changed\n").expect("write");
    }
    run(p, &["add", "d.txt", "e.txt"]);
    dir
}

fn porcelain(repo: &std::path::Path) -> String {
    let out = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).to_string()
}

/// Put point on the file row for `path`, walking with `p` back to the top
/// and then `n` forward - the motion a user makes, rather than an index
/// poked in from outside.
///
/// Rewinding first matters: `n` stops at the last row rather than
/// wrapping, so a forward-only walk cannot reach a row *above* point and
/// the second `go_to` of a test would run off the end. The mark stays put
/// while point moves, which is the whole point of having one.
fn go_to(app: &mut App, driver: &mut TestDriver, path: &str) {
    for _ in 0..200 {
        driver.press(app, Key::new(KeyCode::Char('p')));
    }
    for _ in 0..200 {
        if matches!(app.focused_node(), Some(Node::File { path: p, .. }) if p == path) {
            return;
        }
        driver.press(app, Key::new(KeyCode::Char('n')));
    }
    panic!("never reached the file row for {path}");
}

fn mark(app: &mut App, driver: &mut TestDriver) {
    driver.press(app, Key::ctrl(KeyCode::Char(' ')));
}

/// `s` over `a.txt`..`c.txt` stages all three - **one** `git add` carrying
/// every path, which is magit's own shape.
#[test]
fn staging_a_region_stages_every_file_it_covers() {
    let dir = repo();
    let mut app = new_app(dir.path());
    let mut driver = new_driver(dir.path());

    go_to(&mut app, &mut driver, "a.txt");
    mark(&mut app, &mut driver);
    go_to(&mut app, &mut driver, "c.txt");
    driver.press(&mut app, Key::new(KeyCode::Char('s')));

    let status = porcelain(dir.path());
    for f in ["a.txt", "b.txt", "c.txt"] {
        assert!(
            status.contains(&format!("M  {f}")),
            "{f} should be staged: {status:?}"
        );
    }
}

/// The one that would pass with the feature stubbed out if it selected a
/// single row: `b.txt` is **between** the two ends and is staged without
/// point ever resting on it.
#[test]
fn a_region_stages_the_sibling_between_its_ends() {
    let dir = repo();
    let mut app = new_app(dir.path());
    let mut driver = new_driver(dir.path());

    go_to(&mut app, &mut driver, "a.txt");
    mark(&mut app, &mut driver);
    go_to(&mut app, &mut driver, "c.txt");
    driver.press(&mut app, Key::new(KeyCode::Char('s')));

    assert!(
        porcelain(dir.path()).contains("M  b.txt"),
        "the middle sibling is filled in, not skipped"
    );
}

/// **The refusal**, and the direction of the span is load-bearing.
///
/// A span from Unstaged into Staged is not a selection - the two ends are
/// not siblings - so `s` falls back to the row at point, which is magit's
/// behaviour when `magit-region-sections` returns NIL.
///
/// The mark goes on `d.txt` (Staged) and point on `a.txt` (Unstaged),
/// **not** the other way round, and that is the whole test. With the mark
/// on `a.txt` the fallback lands on a *staged* row that `s` declines
/// anyway, so the assertion holds even with the sibling check deleted - a
/// surviving mutation showed exactly that. This way round the fallback
/// really does stage something, so "only the row at point" and "the whole
/// Unstaged run" are different observable outcomes.
#[test]
fn a_region_across_the_section_boundary_falls_back_to_the_row_at_point() {
    let dir = repo();
    let mut app = new_app(dir.path());
    let mut driver = new_driver(dir.path());

    go_to(&mut app, &mut driver, "d.txt"); // Staged
    mark(&mut app, &mut driver);
    go_to(&mut app, &mut driver, "a.txt"); // Unstaged - not a sibling
    driver.press(&mut app, Key::new(KeyCode::Char('s')));

    let status = porcelain(dir.path());
    assert!(
        status.contains("M  a.txt"),
        "the fallback stages the row at point: {status:?}"
    );
    assert!(
        status.contains(" M b.txt") && status.contains(" M c.txt"),
        "and nothing else - a refused span is no selection at all, not the \
         part of the run that happens to share a parent: {status:?}"
    );
}

/// `u` is the mirror: `git reset HEAD -- d.txt e.txt`, one call.
#[test]
fn unstaging_a_region_unstages_every_file_it_covers() {
    let dir = repo();
    let mut app = new_app(dir.path());
    let mut driver = new_driver(dir.path());

    go_to(&mut app, &mut driver, "d.txt");
    mark(&mut app, &mut driver);
    go_to(&mut app, &mut driver, "e.txt");
    driver.press(&mut app, Key::new(KeyCode::Char('u')));

    let status = porcelain(dir.path());
    for f in ["d.txt", "e.txt"] {
        assert!(
            status.contains(&format!(" M {f}")),
            "{f} should be unstaged: {status:?}"
        );
    }
}

/// `C-SPC` on the row the mark is already on **drops** it, which is Emacs'
/// `C-SPC C-SPC` and the only way out of a region without moving point.
/// Without it, `s` would still act on the whole run.
#[test]
fn pressing_the_mark_key_twice_on_one_row_drops_the_region() {
    let dir = repo();
    let mut app = new_app(dir.path());
    let mut driver = new_driver(dir.path());

    go_to(&mut app, &mut driver, "a.txt");
    mark(&mut app, &mut driver);
    mark(&mut app, &mut driver); // dropped
    go_to(&mut app, &mut driver, "c.txt");
    driver.press(&mut app, Key::new(KeyCode::Char('s')));

    let status = porcelain(dir.path());
    assert!(
        status.contains("M  c.txt"),
        "the row at point is staged: {status:?}"
    );
    assert!(
        status.contains(" M a.txt") && status.contains(" M b.txt"),
        "and only that row - the mark was dropped: {status:?}"
    );
}
