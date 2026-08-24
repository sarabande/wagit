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
}

pub fn default_keymap() -> Keymap {
    Keymap {
        move_keys: IndexMap::from([
            ("next_section".to_string(), "n".to_string()),
            ("prev_section".to_string(), "p".to_string()),
            ("next_hunk".to_string(), "alt+n".to_string()),
            ("prev_hunk".to_string(), "alt+p".to_string()),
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
            ("rename".to_string(), "R".to_string()),
            ("show_level_1".to_string(), "alt+1".to_string()),
            ("show_level_2".to_string(), "alt+2".to_string()),
            ("show_level_3".to_string(), "alt+3".to_string()),
            ("show_level_4".to_string(), "alt+4".to_string()),
            ("stage_all".to_string(), "S".to_string()),
            ("unstage_all".to_string(), "U".to_string()),
            ("commit_popup".to_string(), "c".to_string()),
            ("refresh".to_string(), "g".to_string()),
            ("refresh_all".to_string(), "G".to_string()),
            ("toggle".to_string(), "tab".to_string()),
            ("toggle_all".to_string(), "shift+tab".to_string()),
            ("help".to_string(), "?".to_string()),
            ("quit".to_string(), "q".to_string()),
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
    keymap.move_keys.extend(raw.keymap.move_keys);
    keymap.actions.extend(raw.keymap.actions);
    keymap
}

/// The key-string form `Keymap` entries are written in - `"n"`, `"alt+n"`,
/// `"tab"`, `"$"`, `"?"`. Only what wagit's own keymap actually uses;
/// unmapped keys just won't resolve to any action.
pub fn key_string(key: Key) -> String {
    let base = match key.code {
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
    if key.alt { format!("alt+{base}") } else { base }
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

    #[test]
    fn toggle_all_resolves_to_its_default_shift_tab_binding() {
        let keymap = default_keymap();
        assert_eq!(
            resolve_action("shift+tab", &keymap),
            Some("toggle_all".to_string())
        );
    }
}
