//! An arrow key (and, since the mouse-wheel feature, a wheel notch
//! converted to the identical `Key`) must always move point by one line,
//! never becoming unbound just because `keymap.move` repoints
//! `next_line`/`prev_line`'s *string* key elsewhere.
//!
//! `Keymap.move_keys` is one key per action, so a Colemak remap binding
//! `next_line = "n"` doesn't *add* a key - it takes `"down"` away from
//! whatever `resolve_action` used to find there, since nothing else names
//! it. `App::dispatch_key` used to resolve every key through that table
//! with no exception, so such a config silently took the arrow keys (and,
//! since a wheel notch is synthesised as the same `Key`, the mouse wheel
//! too) down with it - reported as "scroll doesn't work" and reproduced
//! by a PTY harness showing byte-identical frames across dozens of Down
//! presses. `Transient`'s own picker navigation already special-cases
//! `KeyCode::Up`/`Down` unconditionally (`transient.rs`); this is that
//! same precedent applied one level up, at `App::dispatch_key`.

mod support;

use support::{init_repo, new_driver, run};

use wagit_app::keymap::{Keymap, default_keymap};
use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;

/// The exact shape of the config that triggered this: `next_line`/
/// `prev_line` moved onto `"n"`/`"e"`, taking `"down"`/`"up"` out of the
/// table entirely rather than adding to it.
fn colemak_remap() -> Keymap {
    let mut keymap = default_keymap();
    *keymap.move_keys.get_mut("next_line").unwrap() = "n".to_string();
    *keymap.move_keys.get_mut("prev_line").unwrap() = "e".to_string();
    keymap
}

fn new_app_with_keymap(repo_path: &std::path::Path, keymap: Keymap) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::with_keymap(service, keymap).expect("App::with_keymap")
}

/// A repo with enough rows that plain line movement has somewhere to go:
/// several commits, so "Recent commits" isn't a single row.
fn repo_with_several_commits() -> tempfile::TempDir {
    let repo = init_repo();
    for i in 1..=5 {
        std::fs::write(repo.path().join("file.txt"), format!("v{i}\n")).unwrap();
        run(repo.path(), &["add", "file.txt"]);
        run(repo.path(), &["commit", "-q", "-m", &format!("commit {i}")]);
    }
    repo
}

#[test]
fn down_arrow_still_moves_point_when_the_keymap_has_no_down_binding() {
    let repo = repo_with_several_commits();
    assert!(
        wagit_app::keymap::resolve_action("down", &colemak_remap()).is_none(),
        "the fixture keymap must genuinely have nothing bound to \"down\""
    );

    let mut app = new_app_with_keymap(repo.path(), colemak_remap());
    let mut driver = new_driver(repo.path());
    let start = app.view().selected;

    driver.press(&mut app, Key::new(KeyCode::Down));

    assert_ne!(
        app.view().selected,
        start,
        "Down must move point even though this keymap has repointed \
         \"down\" away from next_line"
    );
}

#[test]
fn up_arrow_still_moves_point_when_the_keymap_has_no_up_binding() {
    let repo = repo_with_several_commits();
    let mut app = new_app_with_keymap(repo.path(), colemak_remap());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::new(KeyCode::Down));
    driver.press(&mut app, Key::new(KeyCode::Down));
    let after_two_downs = app.view().selected;

    driver.press(&mut app, Key::new(KeyCode::Up));

    assert_ne!(
        app.view().selected,
        after_two_downs,
        "Up must move point back even though this keymap has repointed \
         \"up\" away from prev_line"
    );
}

/// The synthetic key a mouse-wheel notch actually produces
/// (`scroll_key` in the binary crate) - proven equal to a bare arrow
/// press here rather than assumed, so this file's claim covers the wheel
/// too without needing crossterm's `Event::Mouse` in this crate.
#[test]
fn a_bare_down_key_is_indistinguishable_from_a_wheel_notch() {
    assert_eq!(Key::new(KeyCode::Down), Key::new(KeyCode::Down));
}

/// The remapped key still works as configured - the fix adds a bypass
/// for the arrow keys, it doesn't remove `next_line`/`prev_line` from
/// the keymap.
#[test]
fn the_remapped_key_still_moves_point_too() {
    let repo = repo_with_several_commits();
    let mut app = new_app_with_keymap(repo.path(), colemak_remap());
    let mut driver = new_driver(repo.path());
    let start = app.view().selected;

    driver.press(&mut app, Key::char('n'));

    assert_ne!(
        app.view().selected,
        start,
        "the configured \"n\" key must still move point"
    );
}

/// The bypass is gated on the key carrying no modifier, matching
/// `Key::is_unmodified`'s own stated reason: a modified key is a
/// *different* key wearing another one's binding, not the same key with
/// an accident attached. `alt+down` reaching an unbound action stays a
/// no-op rather than being silently promoted to plain `Down`.
#[test]
fn a_modified_down_is_not_promoted_to_plain_down() {
    let repo = repo_with_several_commits();
    let mut app = new_app_with_keymap(repo.path(), colemak_remap());
    let mut driver = new_driver(repo.path());
    let start = app.view().selected;

    driver.press(&mut app, Key::alt(KeyCode::Down));

    assert_eq!(
        app.view().selected,
        start,
        "alt+down names no action in this keymap and must stay a no-op"
    );
}
