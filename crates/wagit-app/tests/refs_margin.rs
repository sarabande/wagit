//! Turning the refs margin on draws the tip's committer and date on a
//! branch, remote-branch or tag row - issue #167.
//!
//! ```elisp
//! (defun magit-refs--maybe-format-margin (rev)
//!   (when (magit--right-margin-active)
//!     (if-let ((line (magit-rev-format "%cN%x00%ct" rev)))
//!         (apply #'magit-log-format-margin rev (split-string line "\0"))
//!       (magit-make-margin-overlay))))
//! ```
//!
//! Two things in that function are easy to get backwards:
//!
//! - **`%cN`/`%ct` is the *committer*, not the author** - the one field
//!   this buffer's margin reads the other of, from every other
//!   margin-bearing buffer in wagit.
//! - **The read is gated on the margin being active**, so the cost (one
//!   commit lookup per ref) is paid only once `L L` turns it on - not on
//!   every open or refresh regardless.
//!
//! The bare `(magit-make-margin-overlay)` fallback - reached only if the
//! `rev-format` read itself fails - draws a single space; there is
//! nothing that failure case can be provoked into in a wagit fixture, so
//! it is reproduced (`append_blank_margin`, reserved columns, no text)
//! but not separately tested here.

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

/// `y y`, `magit-show-refs-head`.
fn refs_buffer(repo: &std::path::Path) -> (App, TestDriver) {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    (app, driver)
}

fn ref_margins(app: &App) -> Vec<(String, Option<(String, i64)>)> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::Ref { name, margin, .. } => Some((name.clone(), margin.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn the_refs_margin_ships_hidden_and_no_row_carries_data() {
    let repo = init_repo();
    run(repo.path(), &["branch", "topic"]);
    run(repo.path(), &["tag", "v1"]);
    let (app, _driver) = refs_buffer(repo.path());

    assert!(app.view().margin.is_none(), "hidden by default");
    let margins = ref_margins(&app);
    assert!(!margins.is_empty(), "there are ref rows to check");
    for (name, margin) in &margins {
        assert!(margin.is_none(), "{name} carries no margin data yet");
    }
}

/// `L L`, `magit-toggle-margin` - and, because this is the one buffer
/// whose rows don't already carry the data, a re-read to fill it.
#[test]
fn turning_the_margin_on_fills_every_ref_rows_committer_and_date() {
    let repo = init_repo();
    run(repo.path(), &["branch", "topic"]);
    run(repo.path(), &["tag", "v1"]);
    let (mut app, mut driver) = refs_buffer(repo.path());

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));

    assert!(app.view().margin.is_some(), "now visible");
    let margins = ref_margins(&app);
    assert!(!margins.is_empty());
    for (name, margin) in &margins {
        assert!(
            margin.is_some(),
            "{name} should carry committer/date once the margin is on"
        );
    }
}

/// **Committer, not author.** `init_repo` configures `user.name` "Test" -
/// the committer identity `git commit --author=...` never overrides - so
/// a commit made with a different author still reports "Test" here.
#[test]
fn the_margin_reads_the_committer_not_the_author() {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "x").unwrap();
    run(repo.path(), &["add", "f.txt"]);
    run(
        repo.path(),
        &[
            "commit",
            "-q",
            "-m",
            "authored by someone else",
            "--author=Someone Else <else@example.com>",
        ],
    );
    let (mut app, mut driver) = refs_buffer(repo.path());

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));

    let margins = ref_margins(&app);
    let main = margins
        .iter()
        .find(|(name, _)| name == "main")
        .expect("main is listed");
    let (committer, _date) = main.1.as_ref().expect("margin data is present");
    assert_eq!(
        committer, "Test",
        "the committer (init_repo's configured user.name), not the author"
    );
}

/// Off, then on again - the read has to happen again rather than only
/// once, since the data was never kept around while hidden.
#[test]
fn turning_the_margin_off_and_on_again_still_refills_it() {
    let repo = init_repo();
    let (mut app, mut driver) = refs_buffer(repo.path());

    // The first `L` opens the popup; every one after that is a press of
    // its own `L` row (`:transient t`, so it never closes) rather than a
    // fresh open.
    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));
    assert!(
        ref_margins(&app).iter().all(|(_, m)| m.is_some()),
        "on the first toggle"
    );

    driver.press(&mut app, key('L'));
    assert!(app.view().margin.is_none(), "toggled back off");

    driver.press(&mut app, key('L'));
    assert!(app.view().margin.is_some());
    assert!(
        ref_margins(&app).iter().all(|(_, m)| m.is_some()),
        "refilled on the second toggle"
    );
}

/// Cycling the style or toggling details are `:transient t` rows that
/// mutate `MarginState` alone - they must not disturb data a previous
/// `L` already filled in.
#[test]
fn cycling_style_and_toggling_details_do_not_lose_the_data() {
    let repo = init_repo();
    let (mut app, mut driver) = refs_buffer(repo.path());
    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('L'));
    assert!(ref_margins(&app).iter().all(|(_, m)| m.is_some()));

    // The popup is still open (`:transient t`) - `l`/`d` press its other
    // two rows without reopening anything.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('d'));

    assert!(app.view().margin.is_some());
    assert!(
        ref_margins(&app).iter().all(|(_, m)| m.is_some()),
        "style/details rows kept the data"
    );
}
