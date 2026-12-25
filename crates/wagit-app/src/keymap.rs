//! Keymap config loading, ported from Python's `config.py` - a TOML file
//! at `~/.config/wagit/config.toml` overriding individual keys on top of
//! [`default_keymap`], not replacing the whole map.
//!
//! This is the `Keymap` half of the old combined config module; the
//! `Theme` half is presentation-layer and lives in `wagit-render::theme`.

use std::path::{Path, PathBuf};

use crate::transient::{Key, KeyCode};
use indexmap::IndexMap;
use serde::Deserialize;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    /// Section/hunk navigation: action name (`next_section`, `prev_section`,
    /// `next_hunk`, `prev_hunk`) -> key string.
    ///
    /// Insertion-ordered (not sorted): `resolve_action` returns the first
    /// entry whose value matches a given key, and a stale config entry
    /// (leftover action name from an older keymap schema) can collide on
    /// the same key as a current one. Inserting defaults first and
    /// appending config overrides after - matching Python's dict merge,
    /// where insertion order is preserved - means the real action always
    /// wins that tie instead of losing to alphabetical sort order.
    pub move_keys: IndexMap<String, String>,
    /// Everything else: action name -> key string. Same ordering rationale
    /// as `move_keys`.
    pub actions: IndexMap<String, String>,
    /// Entries the config named that no action answers to, qualified by
    /// their table (`keymap.move.down`), **in the order the file wrote
    /// them** - which is what the user can check against.
    ///
    /// That ordering needs `toml`'s `preserve_order` feature; without it a
    /// table is collected into a `BTreeMap` and arrives sorted by name.
    /// This doc claimed file order before the feature was enabled and was
    /// wrong, which a real config caught: four entries written
    /// left/down/up/right were reported down/left/right/up.
    ///
    /// A lenient parser that drops what it cannot use has to say so, or
    /// the config silently does nothing - which is exactly what happened:
    /// an older schema used `down`/`up`/`left`/`right` for movement, and a
    /// config still carrying those names bound nothing at all while
    /// looking like it bound four keys. The session reports these once at
    /// startup.
    ///
    /// Empty for [`default_keymap`], which names only what exists.
    pub ignored: Vec<String>,
}

pub fn default_keymap() -> Keymap {
    Keymap {
        move_keys: IndexMap::from([
            ("next_section".to_string(), "n".to_string()),
            ("prev_section".to_string(), "p".to_string()),
            ("next_hunk".to_string(), "alt+n".to_string()),
            ("prev_hunk".to_string(), "alt+p".to_string()),
            ("next_file".to_string(), "}".to_string()),
            ("prev_file".to_string(), "{".to_string()),
            ("next_change".to_string(), ")".to_string()),
            ("prev_change".to_string(), "(".to_string()),
            ("parent".to_string(), "^".to_string()),
            ("next_line".to_string(), "down".to_string()),
            ("prev_line".to_string(), "up".to_string()),
            ("next_page".to_string(), "pagedown".to_string()),
            ("prev_page".to_string(), "pageup".to_string()),
        ]),
        actions: IndexMap::from([
            ("stage".to_string(), "s".to_string()),
            ("unstage".to_string(), "u".to_string()),
            ("discard".to_string(), "k".to_string()),
            ("apply".to_string(), "a".to_string()),
            ("reverse".to_string(), "v".to_string()),
            ("untrack".to_string(), "K".to_string()),
            ("reset_quickly".to_string(), "x".to_string()),
            // Emacs' own `C-u`. The prefix argument arms on this key and
            // is spent by the next command (#123).
            ("prefix_argument".to_string(), "ctrl+u".to_string()),
            // Emacs' `set-mark-command`, which is what drives
            // `magit-region-sections` (#125). magit binds no key for this
            // itself - the mark is Emacs' - so the default is Emacs' key
            // and the keymap is the escape hatch: `C-SPC` and `C-@` are
            // both NUL in a terminal and not every one delivers them.
            ("set_mark".to_string(), "ctrl+space".to_string()),
            ("rename".to_string(), "R".to_string()),
            ("show_level_1".to_string(), "alt+1".to_string()),
            ("show_level_2".to_string(), "alt+2".to_string()),
            ("show_level_3".to_string(), "alt+3".to_string()),
            ("show_level_4".to_string(), "alt+4".to_string()),
            ("show_level_at_1".to_string(), "1".to_string()),
            ("show_level_at_2".to_string(), "2".to_string()),
            ("show_level_at_3".to_string(), "3".to_string()),
            ("show_level_at_4".to_string(), "4".to_string()),
            ("stage_all".to_string(), "S".to_string()),
            ("unstage_all".to_string(), "U".to_string()),
            ("commit_popup".to_string(), "c".to_string()),
            ("refresh".to_string(), "g".to_string()),
            ("refresh_all".to_string(), "G".to_string()),
            ("toggle".to_string(), "tab".to_string()),
            ("toggle_all".to_string(), "shift+tab".to_string()),
            ("help".to_string(), "?".to_string()),
            ("quit".to_string(), "q".to_string()),
            // `magit-log-select-pick`. **Magit binds two keys, `.` and
            // `e`; wagit binds only `.`** - and that is the keymap's
            // shape rather than an omission. Magit's pair lives in
            // `magit-log-select-mode-map`, a *buffer-local* map, so `e`
            // there costs nothing elsewhere; wagit has one global keymap,
            // where `e` already belongs to `magit-ediff-dwim`'s row.
            // Claiming it for a buffer-scoped command would make `?`
            // report a bound key as dim, which is the under-advertising
            // `no_dispatch_row_is_dimmed_for_a_key_the_keymap_actually_binds`
            // exists to catch - it caught exactly this. `.` is unclaimed
            // and does the whole job, the two being one command in magit.
            ("log_select_pick".to_string(), ".".to_string()),
            // `magit-log-{half,double,toggle}-commit-limit`, the log
            // buffer's own `-`/`+`/`=`. All three are free at the top
            // level: `-` and `=` are switch-chord prefixes only *inside*
            // an open popup, where the transient reads them before the
            // keymap is consulted at all.
            ("log_half_commit_limit".to_string(), "-".to_string()),
            ("log_double_commit_limit".to_string(), "+".to_string()),
            ("log_toggle_commit_limit".to_string(), "=".to_string()),
            // `magit-refs-mode-map`'s own `C-y`. Free here - `ctrl+u` and
            // `ctrl+space` are the only other ctrl chords - and genuinely
            // a different key from `y`, which is `magit-show-refs`
            // everywhere. Outside the refs buffer magit leaves `C-y` as
            // Emacs' `yank`, which wagit has no kill ring to offer.
            ("refs_set_commit_count".to_string(), "ctrl+y".to_string()),
            ("stash_popup".to_string(), "z".to_string()),
            ("worktree_popup".to_string(), "Z".to_string()),
            ("push_popup".to_string(), "P".to_string()),
            ("fetch_popup".to_string(), "f".to_string()),
            ("pull_popup".to_string(), "F".to_string()),
            ("merge_popup".to_string(), "m".to_string()),
            ("diff_popup".to_string(), "d".to_string()),
            ("reset_popup".to_string(), "X".to_string()),
            ("branch_popup".to_string(), "b".to_string()),
            ("log_popup".to_string(), "l".to_string()),
            ("gitignore_popup".to_string(), "i".to_string()),
            ("bisect_popup".to_string(), "B".to_string()),
            ("sparse_popup".to_string(), ">".to_string()),
            ("show_refs_popup".to_string(), "y".to_string()),
            ("init_repository".to_string(), "I".to_string()),
            ("clone_popup".to_string(), "C".to_string()),
            ("cherry_buffer".to_string(), "Y".to_string()),
            ("notes_popup".to_string(), "T".to_string()),
            ("submodule_popup".to_string(), "o".to_string()),
            ("subtree_popup".to_string(), "O".to_string()),
            ("am_popup".to_string(), "w".to_string()),
            ("patch_popup".to_string(), "W".to_string()),
            ("log_refresh_popup".to_string(), "L".to_string()),
            ("diff_refresh_popup".to_string(), "D".to_string()),
            ("process_buffer".to_string(), "$".to_string()),
            ("jump_popup".to_string(), "j".to_string()),
            ("tag_popup".to_string(), "t".to_string()),
            ("remote_popup".to_string(), "M".to_string()),
            ("rebase_popup".to_string(), "r".to_string()),
            ("run_popup".to_string(), "!".to_string()),
            ("cherry_pick_popup".to_string(), "A".to_string()),
            ("revert_popup".to_string(), "V".to_string()),
            ("visit".to_string(), "enter".to_string()),
        ]),
        ignored: Vec::new(),
    }
}

#[derive(Deserialize, Default)]
struct RawConfig {
    #[serde(default)]
    keymap: RawKeymapSection,
}

#[derive(Deserialize, Default)]
struct RawKeymapSection {
    #[serde(default, rename = "move")]
    move_keys: IndexMap<String, String>,
    #[serde(default)]
    actions: IndexMap<String, String>,
}

fn default_config_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    Path::new(&home)
        .join(".config")
        .join("wagit")
        .join("config.toml")
}

/// Loads `config_path` (or `~/.config/wagit/config.toml` if `None`),
/// merging its `[keymap.move]`/`[keymap.actions]` tables on top of
/// [`default_keymap`]. Missing file or unparseable content both fall back
/// to the defaults outright, same as Python's `load_keymap`.
pub fn load_keymap(config_path: Option<&Path>) -> Keymap {
    let path = config_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);
    let mut keymap = default_keymap();
    let Ok(text) = std::fs::read_to_string(&path) else {
        return keymap;
    };
    let Ok(raw) = toml::from_str::<RawConfig>(&text) else {
        return keymap;
    };
    // Only names the default keymap already knows are merged. Anything
    // else has no handler and could never fire; keeping it would only let
    // it shadow a real binding on the same key, which is the collision the
    // `move_keys` doc above describes. Dropped and reported instead.
    // The set of names that *exist*, taken before any merging. It cannot
    // be read off the map being built: `bind` removes the entry of an
    // action whose key was taken, so a later line giving that action a new
    // home would be read as naming something unknown - and dropped, which
    // is exactly the line that was fixing it. Found against a real config
    // (`next_line = "n"` then `next_section = "N"`), not a fixture.
    let known_move: std::collections::HashSet<String> = keymap.move_keys.keys().cloned().collect();
    let known_actions: std::collections::HashSet<String> = keymap.actions.keys().cloned().collect();

    let mut ignored = Vec::new();
    for (name, key) in raw.keymap.move_keys {
        if known_move.contains(&name) {
            bind(&mut keymap, name, key, Table::Move);
        } else {
            ignored.push(format!("keymap.move.{name}"));
        }
    }
    for (name, key) in raw.keymap.actions {
        if known_actions.contains(&name) {
            bind(&mut keymap, name, key, Table::Actions);
        } else {
            ignored.push(format!("keymap.actions.{name}"));
        }
    }
    keymap.ignored = ignored;
    keymap
}

/// Which of the two tables a binding belongs to. They are separate because
/// `resolve_action` prefixes a move key's action name with `move_` - but a
/// *key* belongs to at most one action across both of them.
#[derive(Clone, Copy)]
enum Table {
    Move,
    Actions,
}

/// Binds `name` to `key`, **taking that key away from whatever held it**.
///
/// wagit stores the inverse of a keymap - action to key, not key to action
/// - which lets two actions claim one key, and `resolve_action` then hands
///   it to whichever was declared first. Defaults are declared first, so
///   without this an override of a key a default already held changed
///   nothing and reported nothing: `next_line = "n"` looked right and lost
///   silently to the default `next_section = "n"`. That is the trap a user
///   hits the moment they try to fix a keymap.
///
/// A key belongs to one action, so claiming it takes it from the other,
/// which can leave that other action unbound - exactly as re-binding a key
/// in an Emacs keymap leaves the command it displaced unreachable. The
/// sweep covers both tables because `resolve_action` searches both.
///
/// Later entries beat earlier ones, so two config lines claiming one key
/// resolve to the second - what a keymap does when a key is bound twice.
/// "Later" means later *in the file*, which needs `toml`'s
/// `preserve_order`: without it a table arrives sorted by action name and
/// the winner is decided by something the user cannot see.
fn bind(keymap: &mut Keymap, name: String, key: String, table: Table) {
    keymap.move_keys.retain(|n, k| k != &key || n == &name);
    keymap.actions.retain(|n, k| k != &key || n == &name);
    match table {
        Table::Move => keymap.move_keys.insert(name, key),
        Table::Actions => keymap.actions.insert(name, key),
    };
}

/// The key-string form `Keymap` entries are written in - `"n"`, `"alt+n"`,
/// `"ctrl+u"`, `"tab"`, `"$"`, `"?"`. Only what wagit's own keymap
/// actually uses; unmapped keys just won't resolve to any action.
pub fn key_string(key: Key) -> String {
    let base = match key.code {
        // Named, not the character itself: `C-SPC` would otherwise
        // stringify to `"ctrl+ "` with a trailing literal space, which is
        // unreadable in a config file and trivially mistyped. Nothing
        // binds a bare space, so this renames no existing binding.
        KeyCode::Char(' ') => "space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Tab => "tab".to_string(),
        KeyCode::BackTab => "shift+tab".to_string(),
        KeyCode::Esc => "esc".to_string(),
        KeyCode::Enter => "enter".to_string(),
        KeyCode::Backspace => "backspace".to_string(),
        KeyCode::Up => "up".to_string(),
        KeyCode::Down => "down".to_string(),
        KeyCode::PageUp => "pageup".to_string(),
        KeyCode::PageDown => "pagedown".to_string(),
        KeyCode::Other => return String::new(),
    };
    // Both modifiers, in a fixed order, so one spelling exists per chord.
    // Ctrl outermost matches Emacs' own `C-M-x` reading order, and no
    // binding uses both today - it is written this way so that the first
    // one to do so has an answer rather than two.
    let base = if key.alt { format!("alt+{base}") } else { base };
    if key.ctrl {
        format!("ctrl+{base}")
    } else {
        base
    }
}

/// Action name for a key string, or `None` if unbound - mirrors
/// `keymap.py`'s `resolve_action` (actions first, then move keys prefixed
/// with `move_`).
pub fn resolve_action(key: &str, keymap: &Keymap) -> Option<String> {
    keymap
        .actions
        .iter()
        .find(|(_, bound_key)| bound_key.as_str() == key)
        .map(|(name, _)| name.clone())
        .or_else(|| {
            keymap
                .move_keys
                .iter()
                .find(|(_, bound_key)| bound_key.as_str() == key)
                .map(|(direction, _)| format!("move_{direction}"))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_config_file_returns_defaults() {
        let keymap = load_keymap(Some(Path::new("/nonexistent/wagit/config.toml")));
        assert_eq!(keymap, default_keymap());
    }

    #[test]
    fn partial_override_merges_over_defaults() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[keymap.actions]\nstage = \"x\"\n").unwrap();

        let keymap = load_keymap(Some(&path));

        assert_eq!(keymap.actions["stage"], "x");
        assert_eq!(
            keymap.actions["unstage"],
            default_keymap().actions["unstage"]
        );
        assert_eq!(keymap.move_keys, default_keymap().move_keys);
    }

    #[test]
    fn resolves_stage_key_and_move_key_with_prefix() {
        let keymap = default_keymap();
        assert_eq!(resolve_action("s", &keymap), Some("stage".to_string()));
        assert_eq!(
            resolve_action("n", &keymap),
            Some("move_next_section".to_string())
        );
        // A key magit binds nowhere, so it stays a stand-in for "unbound"
        // as wagit fills in more of magit's table. `y` used to sit here and
        // stopped being unbound when `magit-show-refs` landed.
        assert_eq!(resolve_action("~", &keymap), None);
    }

    /// **Rebinding an action whose key an earlier line just took is still
    /// a valid name.** Displacement removes the *entry*, so checking "is
    /// this a name I know" against the map being built treats the
    /// displaced action as unknown from that point on - and drops the very
    /// line that was giving it a new home.
    ///
    /// Found against a real config rather than a fixture: `next_line = "n"`
    /// followed by `next_section = "N"` reported `next_section` as naming
    /// no action, and left `N` bound to nothing.
    #[test]
    fn an_action_displaced_earlier_in_the_file_can_still_be_rebound() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[keymap.move]\nnext_line = \"n\"\nnext_section = \"N\"\n",
        )
        .unwrap();

        let keymap = load_keymap(Some(&path));

        assert!(
            keymap.ignored.is_empty(),
            "both names exist; neither is unknown, got {:?}",
            keymap.ignored
        );
        assert_eq!(
            resolve_action("N", &keymap),
            Some("move_next_section".to_string()),
            "the action that lost `n` found a new home"
        );
        assert_eq!(
            resolve_action("n", &keymap),
            Some("move_next_line".to_string()),
            "and the line that took `n` still has it"
        );
    }

    /// **File order, not alphabetical order.** Both of the tests below
    /// deliberately write their entries in an order that disagrees with
    /// sorting by name, because `toml` collects a table into a `BTreeMap`
    /// unless `preserve_order` is on - so a test whose two orders happen to
    /// agree passes either way and says nothing. The first cut of
    /// `the_last_config_entry_to_claim_a_key_wins` was exactly that.
    #[test]
    fn the_report_lists_dead_entries_in_the_order_the_file_wrote_them() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        // Written up-then-down; sorted, `down` would come first.
        std::fs::write(&path, "[keymap.move]\nup = \"e\"\ndown = \"n\"\n").unwrap();

        let keymap = load_keymap(Some(&path));

        assert_eq!(
            keymap.ignored,
            vec!["keymap.move.up".to_string(), "keymap.move.down".to_string()],
            "the user reads their own file, not an alphabetised list"
        );
    }

    #[test]
    fn the_later_line_in_the_file_takes_a_contested_key() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        // `prev_line` is written first but sorts *after* `next_line`, so
        // file order and name order disagree about which wins.
        std::fs::write(
            &path,
            "[keymap.move]\nprev_line = \"z\"\nnext_line = \"z\"\n",
        )
        .unwrap();

        let keymap = load_keymap(Some(&path));

        assert_eq!(
            resolve_action("z", &keymap),
            Some("move_next_line".to_string()),
            "the line written later wins, as a keymap bound twice does"
        );
    }

    /// **An explicit binding takes the key off whatever held it.** A
    /// keymap maps a key to one thing; wagit stores the inverse, action to
    /// key, which lets two actions claim the same key and made the first
    /// one declared win. So binding `next_line = "n"` did nothing at all,
    /// because the default `next_section = "n"` was declared earlier and
    /// `resolve_action` returns the first entry matching a key.
    ///
    /// That is the trap a user hits the moment they try to fix a keymap:
    /// the override looks right, changes nothing, and says nothing.
    #[test]
    fn an_explicit_binding_takes_the_key_from_the_default_that_held_it() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[keymap.move]\nnext_line = \"n\"\n").unwrap();

        let keymap = load_keymap(Some(&path));

        assert_eq!(
            resolve_action("n", &keymap),
            Some("move_next_line".to_string()),
            "the override wins"
        );
        assert!(
            !keymap.move_keys.contains_key("next_section"),
            "and `next_section` no longer holds `n` - a key belongs to one \
             action, so claiming it takes it away"
        );
    }

    /// The displacement reaches across both tables, because `resolve_action`
    /// searches both: an action bound in `[keymap.move]` has to be able to
    /// take a key an `[keymap.actions]` default was holding, or the default
    /// still shadows it.
    #[test]
    fn an_explicit_binding_displaces_across_both_tables() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        // `s` is `stage` in the actions table by default.
        std::fs::write(&path, "[keymap.move]\nnext_hunk = \"s\"\n").unwrap();

        let keymap = load_keymap(Some(&path));

        assert_eq!(
            resolve_action("s", &keymap),
            Some("move_next_hunk".to_string())
        );
        assert!(
            !keymap.actions.contains_key("stage"),
            "`stage` lost the key it used to hold"
        );
    }

    /// **A config naming an action that does not exist is reported, not
    /// silently ignored.** An older schema used `down`/`up`/`left`/`right`
    /// for movement; a config still carrying those names binds nothing at
    /// all, because no handler answers to `move_down`. Before this it
    /// simply did nothing, and there was no way to find that out from
    /// inside wagit - the user's own config had sat dead for months.
    #[test]
    fn an_action_name_that_does_not_exist_is_reported() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[keymap.move]\ndown = \"n\"\nup = \"e\"\nnext_hunk = \"]\"\n\
             [keymap.actions]\nnope = \"Q\"\nstage = \"s\"\n",
        )
        .unwrap();

        let keymap = load_keymap(Some(&path));

        assert_eq!(
            keymap.ignored,
            vec![
                "keymap.move.down".to_string(),
                "keymap.move.up".to_string(),
                "keymap.actions.nope".to_string(),
            ],
            "every name with no handler, qualified by the table it was in"
        );
        assert_eq!(
            keymap.move_keys.get("next_hunk").map(String::as_str),
            Some("]"),
            "and a name that does exist still takes effect"
        );
    }

    /// The dead entries are dropped rather than merged. They can never
    /// fire - nothing dispatches them - so the only thing keeping one
    /// could do is shadow a real binding on the same key.
    #[test]
    fn an_unknown_entry_is_dropped_rather_than_merged() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[keymap.move]\ndown = \"n\"\n").unwrap();

        let keymap = load_keymap(Some(&path));

        assert!(
            !keymap.move_keys.contains_key("down"),
            "a name with no handler does not reach the keymap at all"
        );
    }

    #[test]
    fn a_stale_action_name_reusing_a_current_key_does_not_shadow_the_real_action() {
        // Regression: an older wagit keymap schema used "down"/"up"/
        // "left"/"right" for movement; the current schema reuses "n" for
        // "next_section". A config file still carrying the old names (an
        // upgrade that never removed them) must not make "n" resolve to
        // the now-nonexistent "move_down" instead of "move_next_section".
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[keymap.move]\ndown = \"n\"\nup = \"e\"\n").unwrap();

        let keymap = load_keymap(Some(&path));

        assert_eq!(
            resolve_action("n", &keymap),
            Some("move_next_section".to_string())
        );
    }

    #[test]
    fn key_string_formats_alt_chords_and_named_keys() {
        assert_eq!(key_string(Key::char('n')), "n");
        assert_eq!(key_string(Key::alt(KeyCode::Char('n'))), "alt+n");
        assert_eq!(key_string(Key::new(KeyCode::Tab)), "tab");
        assert_eq!(key_string(Key::new(KeyCode::BackTab)), "shift+tab");
    }

    /// A ctrl chord must not stringify to its bare key, or it resolves to
    /// that key's action - `C-u` to `unstage` (#123). This is the same
    /// dropped-modifier bug the crossterm conversion had, one layer up,
    /// and fixing only the lower one leaves the upper one holding it.
    #[test]
    fn key_string_distinguishes_a_ctrl_chord_from_its_bare_key() {
        assert_eq!(key_string(Key::ctrl(KeyCode::Char('u'))), "ctrl+u");
        assert_ne!(
            key_string(Key::ctrl(KeyCode::Char('u'))),
            key_string(Key::char('u'))
        );
    }

    /// And the string it produces has to be the one the keymap is written
    /// in, so a ctrl chord round-trips through `resolve_action` like every
    /// other binding. Asserted against the real default keymap rather than
    /// a synthetic entry, since that is what a keypress is matched against.
    ///
    /// The pair is the point: `C-u` reaching the prefix argument while a
    /// bare `u` still reaches `unstage` is precisely what the dropped
    /// modifier used to prevent.
    #[test]
    fn a_ctrl_chord_resolves_through_the_keymap_like_any_other_binding() {
        let keymap = default_keymap();

        assert_eq!(
            resolve_action(&key_string(Key::ctrl(KeyCode::Char('u'))), &keymap),
            Some("prefix_argument".to_string())
        );
        assert_eq!(
            resolve_action(&key_string(Key::char('u')), &keymap),
            Some("unstage".to_string()),
            "and the bare key still reaches its own action"
        );
    }

    #[test]
    fn toggle_all_resolves_to_its_default_shift_tab_binding() {
        let keymap = default_keymap();
        assert_eq!(
            resolve_action("shift+tab", &keymap),
            Some("toggle_all".to_string())
        );
    }
}
