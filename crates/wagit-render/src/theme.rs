//! Theme config loading, the presentation half of the old combined
//! config module - the
//! `Theme` half of that file (the `Keymap` half moved to `wagit-app`'s
//! `keymap.rs` in an earlier task).

use std::path::{Path, PathBuf};

use ratatui::style::Color;
use serde::Deserialize;

/// Colors for every themed element - one field per semantic slot, matching
/// what Magit's own faces cover (section highlight, diff add/del, headers).
/// Values are parsed by ratatui's own `Color: FromStr`/`Deserialize`, so a
/// config entry can be a named color (`"green"`), hex (`"#262626"`), or a
/// 256-color index (`"242"`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub head_branch: Color,
    /// `magit-branch-current`: the checked-out branch, which magit paints
    /// differently from every other local branch. Separate from
    /// `head_branch` (`magit-branch-local`) because the refs buffer draws
    /// both faces in one column, and telling the current branch from its
    /// neighbours is that column's whole purpose.
    pub branch_current: Color,
    pub upstream: Color,
    pub tag: Color,
    /// Background behind the single row point is on.
    pub cursor_bg: Color,
    pub modal_bg: Color,
    /// The rule separating the popup from the buffer above it.
    pub border: Color,
    /// The key column in a popup row.
    pub popup_key: Color,
    pub section_header: Color,
    /// Foreground for a transient row real Magit has but wagit can't run
    /// yet - dimmer than everything else in the popup, never used outside
    /// grouped-transient rendering.
    pub disabled: Color,
    pub hunk_header: Color,
    /// Background band behind a hunk header line, matching real
    /// magit-diff-hunk-heading's full-width highlight rather than plain
    /// colored text.
    pub hunk_header_bg: Color,
    /// The same band for the hunk point is currently in
    /// (magit-diff-hunk-heading-highlight) - the undiluted accent colour,
    /// where the resting state is that colour blended toward the
    /// background.
    pub hunk_header_highlight_bg: Color,
    /// A file's `modified path` line (magit-diff-file-heading), which is
    /// bold rather than coloured.
    pub file_heading: Color,
    /// The old/new line-number columns before each diff line. wagit's own
    /// addition - magit shows no line numbers - so it borrows whatever the
    /// theme dims with (magit-dimmed / doom's base5).
    pub gutter: Color,
    /// Unchanged lines inside a diff (magit-diff-context), which are
    /// deliberately *dimmer* than ordinary text. This is what makes an
    /// add/remove stand out without needing a loud background: changed
    /// lines are the only full-brightness text in a hunk.
    pub diff_context: Color,
    /// magit-diff-context-highlight: context restored to full brightness,
    /// over a faint band, for the hunk point is in.
    pub diff_context_highlight: Color,
    pub diff_context_highlight_bg: Color,
    pub diff_add: Color,
    pub diff_del: Color,
    /// Background wash behind an added/removed line - magit blends the
    /// add/remove colour only ~10% into the background, so it reads as a
    /// tint over the region rather than a block behind the text. The
    /// foreground carries the actual signal.
    pub diff_add_bg: Color,
    pub diff_del_bg: Color,
    /// magit-diff-added-highlight / -removed-highlight: for the hunk point
    /// is in, the same colours at full saturation over a wash twice as
    /// strong, plus bold. Two tiers, so point's location is legible from
    /// the diff colours themselves.
    pub diff_add_highlight: Color,
    pub diff_add_bg_highlight: Color,
    pub diff_del_highlight: Color,
    pub diff_del_bg_highlight: Color,
    /// diff-refine-added / diff-refine-removed: the words that actually
    /// changed within a refined line. Emacs specifies these as
    /// `:inverse-video t` over diff-added/diff-removed, so they resolve to
    /// the background colour drawn *on* the add/remove colour - the one
    /// place in a diff where a solid block is the point.
    pub diff_refine_add_fg: Color,
    pub diff_refine_add_bg: Color,
    pub diff_refine_del_fg: Color,
    pub diff_refine_del_bg: Color,
    pub commit_sha: Color,
    /// `magit-log-graph`: the lanes `--graph` draws in the log buffer.
    ///
    /// A field of its own rather than a reuse of `commit_sha`, because the
    /// two only coincide under Doom - `doom-themes-base.el` maps both
    /// `magit-hash` and `magit-log-graph` to `comments`, while stock magit
    /// defines the graph as `grey80` against `magit-hash`'s own grey.
    pub log_graph: Color,
    /// magit-diff-base / -highlight: the common-ancestor side of a
    /// conflict. Ours and theirs need no fields of their own - Magit
    /// defines `magit-diff-our` as inheriting `magit-diff-removed` and
    /// `magit-diff-their` as inheriting `magit-diff-added`, so they are the
    /// add/remove pairs this theme already has.
    pub diff_base: Color,
    pub diff_base_bg: Color,
    pub diff_base_highlight: Color,
    pub diff_base_bg_highlight: Color,
    /// The `<<<<<<<` / `|||||||` / `=======` / `>>>>>>>` marker lines.
    /// Magit inverts these into light bands with dark text, and Doom does
    /// not override them, so every preset gets Magit's own values.
    pub conflict_our_heading: Color,
    pub conflict_our_heading_bg: Color,
    pub conflict_base_heading: Color,
    pub conflict_base_heading_bg: Color,
    pub conflict_their_heading: Color,
    pub conflict_their_heading_bg: Color,
    /// A failed git command in the status row. Emacs' `error` face, which
    /// is what magit's `mode-line-process-error` inherits.
    pub status_error: Color,
}

/// Doom Emacs' default theme, which is what Magit actually looks like for
/// anyone running Doom. Values are `doom-one`'s own palette and
/// `doom-themes-base`'s Magit face mappings, with the derived ones computed
/// the way doom-themes does (`doom-darken c 0.2` is `c * 0.8`;
/// `doom-blend a b alpha` is `alpha*a + (1-alpha)*b`):
///
/// | face | doom-one | resolved |
/// |---|---|---|
/// | magit-branch-local | cyan | #46D9FF |
/// | magit-branch-remote | green | #98be65 |
/// | magit-tag | yellow | #ECBE7B |
/// | magit-section-heading | blue | #51afef |
/// | magit-section-highlight | hl-line = bg-alt | #21242b |
/// | magit-diff-hunk-heading | fg bg, bg blend(violet,bg,.3) | #282c34 on #4F4F68 |
/// | magit-diff-added | darken(green,.2) on blend(green,bg,.1) | #7A9851 on #333B39 |
/// | magit-diff-removed | darken(red,.2) on blend(red,base3,.1) | #CC5656 on #392E34 |
/// | magit-hash | comments = base5 | #5B6268 |
/// | transient-key | builtin = magenta | #c678dd |
/// | shadow | base5 | #5B6268 |
pub fn doom_one_theme() -> Theme {
    Theme {
        head_branch: Color::Rgb(70, 217, 255),
        // Doom One's blue, `magit-branch-current`.
        branch_current: Color::Rgb(81, 175, 239),
        upstream: Color::Rgb(152, 190, 101),
        tag: Color::Rgb(236, 190, 123),
        cursor_bg: Color::Rgb(33, 36, 43),
        modal_bg: Color::Reset,
        // vertical-border = vertical-bar = darken(base1, 0.1). Doom's window
        // dividers are darker than the background, not brighter.
        border: Color::Rgb(25, 28, 32),
        section_header: Color::Rgb(81, 175, 239),
        popup_key: Color::Rgb(198, 120, 221),
        disabled: Color::Rgb(91, 98, 104),
        // Doom inverts this one: dark text on a violet band, where stock
        // Magit uses light text on grey.
        hunk_header: Color::Rgb(40, 44, 52),
        hunk_header_bg: Color::Rgb(79, 79, 104),
        hunk_header_highlight_bg: Color::Rgb(169, 161, 225), // violet, undiluted
        file_heading: Color::Rgb(187, 194, 207),             // fg
        gutter: Color::Rgb(91, 98, 104),                     // base5
        diff_context: Color::Rgb(112, 116, 124),             // darken(fg, 0.4)
        diff_context_highlight: Color::Rgb(187, 194, 207),   // fg
        diff_context_highlight_bg: Color::Rgb(33, 36, 43),   // bg-alt
        diff_add: Color::Rgb(122, 152, 81),
        diff_del: Color::Rgb(204, 86, 86),
        diff_add_bg: Color::Rgb(51, 59, 57),
        diff_del_bg: Color::Rgb(57, 46, 52),
        diff_add_highlight: Color::Rgb(152, 190, 101), // green, undarkened
        diff_add_bg_highlight: Color::Rgb(62, 73, 62), // blend(green, bg, 0.2)
        diff_del_highlight: Color::Rgb(255, 108, 107), // red, undarkened
        diff_del_bg_highlight: Color::Rgb(79, 53, 58), // blend(red, base3, 0.2)
        // diff-added is `hl-line` + green fg, diff-removed is base3 + red
        // fg; inverse-video swaps each pair.
        diff_refine_add_fg: Color::Rgb(33, 36, 43), // bg-alt
        diff_refine_add_bg: Color::Rgb(152, 190, 101), // green
        diff_refine_del_fg: Color::Rgb(35, 39, 46), // base3
        diff_refine_del_bg: Color::Rgb(255, 108, 107), // red
        commit_sha: Color::Rgb(91, 98, 104),
        log_graph: Color::Rgb(91, 98, 104), // doom: magit-log-graph -> comments, as magit-hash is
        status_error: Color::Rgb(255, 108, 107),
        diff_base: Color::Rgb(174, 106, 58), // darken(orange, 0.2)
        diff_base_bg: Color::Rgb(58, 53, 54), // blend(orange, bg, 0.1)
        diff_base_highlight: Color::Rgb(218, 133, 72), // orange
        diff_base_bg_highlight: Color::Rgb(76, 62, 56), // blend(orange, bg, 0.2)
        conflict_our_heading: Color::Rgb(85, 51, 51), // magit-diff-our-heading
        conflict_our_heading_bg: Color::Rgb(255, 221, 221),
        conflict_base_heading: Color::Rgb(85, 85, 34), // magit-diff-base-heading
        conflict_base_heading_bg: Color::Rgb(255, 255, 204),
        conflict_their_heading: Color::Rgb(51, 85, 51), // magit-diff-their-heading
        conflict_their_heading_bg: Color::Rgb(221, 255, 221),
    }
}

pub fn default_theme() -> Theme {
    doom_one_theme()
}

pub fn magit_dark_theme() -> Theme {
    // Magit's own face definitions for a dark background, read out of a
    // real Emacs (`face-default-spec`) rather than eyeballed. X11 colour
    // names resolved: LightSkyBlue1 #B0E2FF, DarkSeaGreen2 #B4EEB4,
    // LightGoldenrod2 #EEDD82, grey20 #333, grey25 #404040, grey95 #F2F2F2,
    // grey40 #666.
    Theme {
        head_branch: Color::Rgb(176, 226, 255), // magit-branch-local
        // `magit-branch-current` is `:inherit magit-branch-local :box t`;
        // the box has no TUI equivalent, so the colour is the same.
        branch_current: Color::Rgb(176, 226, 255), // magit-branch-current
        upstream: Color::Rgb(180, 238, 180),       // magit-branch-remote
        tag: Color::Rgb(238, 221, 130),            // magit-tag
        cursor_bg: Color::Rgb(51, 51, 51),         // magit-section-highlight
        // Magit paints no popup background - the transient window shows a
        // buffer with the default one. `Color::Black` is ANSI 0, which
        // themes remap freely (Solarized renders it #073642, a blue-grey),
        // so painting it tinted the whole popup.
        modal_bg: Color::Reset,
        border: Color::Rgb(64, 64, 64),
        // transient-key inherits font-lock-builtin-face: LightSteelBlue.
        popup_key: Color::Rgb(176, 196, 222),
        section_header: Color::Rgb(238, 221, 130), // magit-section-heading
        // Not a Magit face: wagit dims rows Magit *can* run but wagit
        // can't, which has no upstream equivalent.
        disabled: Color::Rgb(179, 179, 179), // Emacs `shadow`, what transient dims with
        // magit-diff-hunk-heading is neutral grey, not blue - this was the
        // most conspicuous difference from real Magit.
        hunk_header: Color::Rgb(242, 242, 242),
        hunk_header_bg: Color::Rgb(64, 64, 64),
        hunk_header_highlight_bg: Color::Rgb(89, 89, 89), // grey35
        file_heading: Color::Rgb(242, 242, 242),          // magit-diff-file-heading, bold
        gutter: Color::Rgb(128, 128, 128),                // magit-dimmed, grey50
        diff_context: Color::Rgb(179, 179, 179),          // grey70
        diff_context_highlight: Color::Rgb(179, 179, 179), // grey70 over a band
        diff_context_highlight_bg: Color::Rgb(51, 51, 51), // grey20
        // magit-diff-added/removed: a light foreground over a medium wash,
        // rather than saturated green/red over near-black.
        diff_add: Color::Rgb(221, 255, 221),
        diff_del: Color::Rgb(255, 221, 221),
        diff_add_bg: Color::Rgb(51, 85, 51),
        diff_del_bg: Color::Rgb(85, 51, 51),
        diff_add_highlight: Color::Rgb(204, 238, 204), // #cceecc
        diff_add_bg_highlight: Color::Rgb(51, 102, 51), // #336633
        diff_del_highlight: Color::Rgb(238, 204, 204), // #eecccc
        diff_del_bg_highlight: Color::Rgb(102, 51, 51), // #663333
        // Magit's own palette is light-fg-on-dark-wash, so inverting it
        // literally would give a near-white block. A saturated version of
        // the same hue reads the way inverse-video does under Doom.
        diff_refine_add_fg: Color::Rgb(221, 255, 221),
        diff_refine_add_bg: Color::Rgb(34, 119, 34),
        diff_refine_del_fg: Color::Rgb(255, 221, 221),
        diff_refine_del_bg: Color::Rgb(153, 34, 34),
        commit_sha: Color::Rgb(102, 102, 102), // magit-hash
        log_graph: Color::Rgb(204, 204, 204),  // magit-log-graph, dark background: grey80
        status_error: Color::Rgb(255, 110, 110),
        diff_base: Color::Rgb(255, 255, 204), // magit-diff-base, dark
        diff_base_bg: Color::Rgb(85, 85, 34),
        diff_base_highlight: Color::Rgb(238, 238, 187),
        diff_base_bg_highlight: Color::Rgb(102, 102, 34),
        conflict_our_heading: Color::Rgb(85, 51, 51), // magit-diff-our-heading
        conflict_our_heading_bg: Color::Rgb(255, 221, 221),
        conflict_base_heading: Color::Rgb(85, 85, 34), // magit-diff-base-heading
        conflict_base_heading_bg: Color::Rgb(255, 255, 204),
        conflict_their_heading: Color::Rgb(51, 85, 51), // magit-diff-their-heading
        conflict_their_heading_bg: Color::Rgb(221, 255, 221),
    }
}

/// Magit's own faces on a dark background, for anyone not running Doom.
/// Selectable as the `magit-dark` preset.
pub fn solarized_dark_theme() -> Theme {
    Theme {
        head_branch: Color::Rgb(38, 139, 210), // blue
        // magit's own `magit-branch-current` inherits `magit-branch-local`
        // and adds a box, which a TUI has no equivalent for - so outside
        // Doom the two faces are the same colour.
        branch_current: Color::Rgb(38, 139, 210), // blue
        upstream: Color::Rgb(133, 153, 0),        // green
        tag: Color::Rgb(181, 137, 0),             // yellow
        cursor_bg: Color::Rgb(7, 54, 66),         // base02
        modal_bg: Color::Rgb(0, 43, 54),          // base03
        border: Color::Rgb(7, 54, 66),            // base02
        popup_key: Color::Rgb(38, 139, 210),      // blue
        section_header: Color::Rgb(203, 75, 22),  // orange
        disabled: Color::Rgb(88, 110, 117),       // base01
        hunk_header: Color::Rgb(147, 161, 161),   // base1
        hunk_header_bg: Color::Rgb(7, 54, 66),    // base02
        hunk_header_highlight_bg: Color::Rgb(88, 110, 117), // base01
        file_heading: Color::Rgb(147, 161, 161),  // base1
        gutter: Color::Rgb(88, 110, 117),         // base01
        diff_context: Color::Rgb(88, 110, 117),   // base01, dimmer than base0 fg
        diff_context_highlight: Color::Rgb(131, 148, 150), // base0
        diff_context_highlight_bg: Color::Rgb(7, 54, 66), // base02
        diff_add: Color::Rgb(133, 153, 0),        // green
        diff_del: Color::Rgb(220, 50, 47),        // red
        diff_add_bg: Color::Rgb(15, 40, 10),
        diff_del_bg: Color::Rgb(40, 10, 10),
        diff_add_highlight: Color::Rgb(133, 153, 0),
        diff_add_bg_highlight: Color::Rgb(25, 60, 15),
        diff_del_highlight: Color::Rgb(220, 50, 47),
        diff_del_bg_highlight: Color::Rgb(65, 18, 18),
        diff_refine_add_fg: Color::Rgb(0, 43, 54), // base03
        diff_refine_add_bg: Color::Rgb(133, 153, 0),
        diff_refine_del_fg: Color::Rgb(0, 43, 54),
        diff_refine_del_bg: Color::Rgb(220, 50, 47),
        commit_sha: Color::Rgb(88, 110, 117), // base01
        log_graph: Color::Rgb(88, 110, 117),  // base01
        status_error: Color::Rgb(220, 50, 47),
        diff_base: Color::Rgb(181, 137, 0), // yellow
        diff_base_bg: Color::Rgb(40, 35, 10),
        diff_base_highlight: Color::Rgb(203, 161, 30),
        diff_base_bg_highlight: Color::Rgb(60, 52, 15),
        conflict_our_heading: Color::Rgb(85, 51, 51), // magit-diff-our-heading
        conflict_our_heading_bg: Color::Rgb(255, 221, 221),
        conflict_base_heading: Color::Rgb(85, 85, 34), // magit-diff-base-heading
        conflict_base_heading_bg: Color::Rgb(255, 255, 204),
        conflict_their_heading: Color::Rgb(51, 85, 51), // magit-diff-their-heading
        conflict_their_heading_bg: Color::Rgb(221, 255, 221),
    }
}

pub fn solarized_light_theme() -> Theme {
    Theme {
        head_branch: Color::Rgb(38, 139, 210),    // blue
        branch_current: Color::Rgb(38, 139, 210), // blue
        upstream: Color::Rgb(133, 153, 0),        // green
        tag: Color::Rgb(181, 137, 0),             // yellow
        cursor_bg: Color::Rgb(238, 232, 213),     // base2
        modal_bg: Color::Rgb(253, 246, 227),
        border: Color::Rgb(238, 232, 213),
        popup_key: Color::Rgb(38, 139, 210),       // base3
        section_header: Color::Rgb(203, 75, 22),   // orange
        disabled: Color::Rgb(147, 161, 161),       // base1
        hunk_header: Color::Rgb(101, 123, 131),    // base00
        hunk_header_bg: Color::Rgb(238, 232, 213), // base2
        hunk_header_highlight_bg: Color::Rgb(147, 161, 161), // base1
        file_heading: Color::Rgb(88, 110, 117),    // base01
        gutter: Color::Rgb(147, 161, 161),         // base1
        diff_context: Color::Rgb(147, 161, 161),   // base1, lighter than base00 fg
        diff_context_highlight: Color::Rgb(101, 123, 131), // base00
        diff_context_highlight_bg: Color::Rgb(238, 232, 213), // base2
        diff_add: Color::Rgb(133, 153, 0),         // green
        diff_del: Color::Rgb(220, 50, 47),         // red
        diff_add_bg: Color::Rgb(220, 235, 200),
        diff_del_bg: Color::Rgb(245, 220, 215),
        diff_add_highlight: Color::Rgb(133, 153, 0),
        diff_add_bg_highlight: Color::Rgb(200, 225, 175),
        diff_del_highlight: Color::Rgb(220, 50, 47),
        diff_del_bg_highlight: Color::Rgb(240, 200, 195),
        diff_refine_add_fg: Color::Rgb(253, 246, 227), // base3
        diff_refine_add_bg: Color::Rgb(133, 153, 0),
        diff_refine_del_fg: Color::Rgb(253, 246, 227),
        diff_refine_del_bg: Color::Rgb(220, 50, 47),
        commit_sha: Color::Rgb(147, 161, 161), // base1
        log_graph: Color::Rgb(147, 161, 161),  // base1
        status_error: Color::Rgb(220, 50, 47),
        diff_base: Color::Rgb(181, 137, 0), // yellow
        diff_base_bg: Color::Rgb(245, 238, 200),
        diff_base_highlight: Color::Rgb(150, 113, 0),
        diff_base_bg_highlight: Color::Rgb(235, 225, 170),
        conflict_our_heading: Color::Rgb(85, 51, 51), // magit-diff-our-heading
        conflict_our_heading_bg: Color::Rgb(255, 221, 221),
        conflict_base_heading: Color::Rgb(85, 85, 34), // magit-diff-base-heading
        conflict_base_heading_bg: Color::Rgb(255, 255, 204),
        conflict_their_heading: Color::Rgb(51, 85, 51), // magit-diff-their-heading
        conflict_their_heading_bg: Color::Rgb(221, 255, 221),
    }
}

/// Resolves a config `preset` name to its built-in `Theme`, or `None` for
/// an unrecognized name - the caller falls back to `default_theme()`.
fn preset_theme(name: &str) -> Option<Theme> {
    match name {
        "doom-one" => Some(doom_one_theme()),
        "magit-dark" => Some(magit_dark_theme()),
        "solarized-dark" => Some(solarized_dark_theme()),
        "solarized-light" => Some(solarized_light_theme()),
        _ => None,
    }
}

#[derive(Deserialize, Default)]
struct RawConfig {
    #[serde(default)]
    theme: RawThemeSection,
}

#[derive(Deserialize, Default)]
struct RawThemeSection {
    head_branch: Option<Color>,
    branch_current: Option<Color>,
    upstream: Option<Color>,
    tag: Option<Color>,
    cursor_bg: Option<Color>,
    modal_bg: Option<Color>,
    section_header: Option<Color>,
    disabled: Option<Color>,
    hunk_header: Option<Color>,
    hunk_header_bg: Option<Color>,
    hunk_header_highlight_bg: Option<Color>,
    file_heading: Option<Color>,
    gutter: Option<Color>,
    diff_context: Option<Color>,
    diff_context_highlight: Option<Color>,
    diff_context_highlight_bg: Option<Color>,
    diff_add: Option<Color>,
    diff_del: Option<Color>,
    diff_add_bg: Option<Color>,
    diff_del_bg: Option<Color>,
    diff_add_highlight: Option<Color>,
    diff_add_bg_highlight: Option<Color>,
    diff_del_highlight: Option<Color>,
    diff_del_bg_highlight: Option<Color>,
    diff_refine_add_fg: Option<Color>,
    diff_refine_add_bg: Option<Color>,
    diff_refine_del_fg: Option<Color>,
    diff_refine_del_bg: Option<Color>,
    commit_sha: Option<Color>,
    status_error: Option<Color>,
    preset: Option<String>,
}

impl RawThemeSection {
    fn apply_to(self, theme: &mut Theme) {
        macro_rules! patch {
            ($($field:ident),*) => {
                $(if let Some(color) = self.$field { theme.$field = color; })*
            };
        }
        patch!(
            head_branch,
            branch_current,
            upstream,
            tag,
            cursor_bg,
            modal_bg,
            section_header,
            disabled,
            hunk_header,
            hunk_header_bg,
            hunk_header_highlight_bg,
            file_heading,
            gutter,
            diff_context,
            diff_context_highlight,
            diff_context_highlight_bg,
            diff_add,
            diff_del,
            diff_add_bg,
            diff_del_bg,
            diff_add_highlight,
            diff_add_bg_highlight,
            diff_del_highlight,
            diff_del_bg_highlight,
            diff_refine_add_fg,
            diff_refine_add_bg,
            diff_refine_del_fg,
            diff_refine_del_bg,
            commit_sha,
            status_error
        );
    }
}

fn default_config_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    Path::new(&home)
        .join(".config")
        .join("wagit")
        .join("config.toml")
}

/// Loads `config_path` (or `~/.config/wagit/config.toml` if `None`),
/// overriding individual [`default_theme`] colors with whatever's set under
/// `[theme]`. Missing file or unparseable content both just return the
/// defaults, same as Python's `load_theme`.
pub fn load_theme(config_path: Option<&Path>) -> Theme {
    let path = config_path
        .map(Path::to_path_buf)
        .unwrap_or_else(default_config_path);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return default_theme();
    };
    let Ok(raw) = toml::from_str::<RawConfig>(&text) else {
        return default_theme();
    };
    let mut theme = raw
        .theme
        .preset
        .as_deref()
        .and_then(preset_theme)
        .unwrap_or_else(default_theme);
    raw.theme.apply_to(&mut theme);
    theme
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_config_file_returns_default_theme() {
        let theme = load_theme(Some(Path::new("/nonexistent/wagit/config.toml")));
        assert_eq!(theme, default_theme());
    }

    #[test]
    fn partial_theme_override_merges_over_defaults() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[theme]\ndiff_add = \"cyan\"\ncursor_bg = \"#123456\"\n",
        )
        .unwrap();

        let theme = load_theme(Some(&path));

        assert_eq!(theme.diff_add, Color::Cyan);
        assert_eq!(theme.cursor_bg, Color::Rgb(0x12, 0x34, 0x56));
        assert_eq!(theme.diff_del, default_theme().diff_del);
    }

    /// Magit's own `magit-diff-hunk-heading` on a dark background is
    /// grey25 on grey95 - neutral, not tinted.
    #[test]
    fn magit_dark_gives_hunk_headers_magits_neutral_grey_band() {
        let theme = magit_dark_theme();
        assert_eq!(theme.hunk_header_bg, Color::Rgb(64, 64, 64));
        assert_eq!(theme.hunk_header, Color::Rgb(242, 242, 242));
    }

    /// doom-one inverts it: dark text on a violet band, `blend(violet, bg,
    /// 0.3)` over the theme background.
    #[test]
    fn doom_one_gives_hunk_headers_its_violet_band() {
        let theme = doom_one_theme();
        assert_eq!(theme.hunk_header_bg, Color::Rgb(79, 79, 104));
        assert_eq!(theme.hunk_header, Color::Rgb(40, 44, 52));
    }

    /// Magit's transient window has no background of its own. Painting one
    /// with `Color::Black` meant ANSI 0, which terminal themes remap - under
    /// Solarized that is #073642, so the whole popup came out blue.
    #[test]
    fn the_popup_paints_no_background_of_its_own() {
        assert_eq!(default_theme().modal_bg, Color::Reset);
    }

    /// `transient-key` inherits `font-lock-builtin-face`, which is
    /// LightSteelBlue in stock Emacs and doom-one's `builtin` (magenta)
    /// under Doom.
    #[test]
    fn popup_keys_follow_each_theme_s_builtin_face() {
        assert_eq!(magit_dark_theme().popup_key, Color::Rgb(176, 196, 222));
        assert_eq!(doom_one_theme().popup_key, Color::Rgb(198, 120, 221));
    }

    #[test]
    fn hunk_header_bg_is_overridable_via_config() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[theme]\nhunk_header_bg = \"#101010\"\n").unwrap();

        let theme = load_theme(Some(&path));

        assert_eq!(theme.hunk_header_bg, Color::Rgb(0x10, 0x10, 0x10));
    }

    #[test]
    fn the_default_is_doom_one_with_magit_dark_still_selectable() {
        // Doom's default theme is what Magit actually looks like for anyone
        // running Doom, so it is wagit's default too. Magit's own faces stay
        // available for anyone who isn't.
        assert_eq!(default_theme(), doom_one_theme());
        assert_ne!(magit_dark_theme(), doom_one_theme());
        assert_eq!(preset_theme("magit-dark"), Some(magit_dark_theme()));
        assert_eq!(preset_theme("doom-one"), Some(doom_one_theme()));
    }

    #[test]
    fn solarized_dark_theme_has_its_own_palette() {
        let theme = solarized_dark_theme();
        assert_eq!(theme.modal_bg, Color::Rgb(0, 43, 54));
        assert_ne!(theme.diff_add, default_theme().diff_add);
    }

    #[test]
    fn solarized_light_theme_has_its_own_palette() {
        let theme = solarized_light_theme();
        assert_eq!(theme.modal_bg, Color::Rgb(253, 246, 227));
    }

    /// The two-tier scheme only works if every preset actually *has* two
    /// tiers: a resting face and a brighter one for the hunk point is in.
    /// A preset that copied the same colour into both would silently lose
    /// the highlight.
    #[test]
    fn every_preset_separates_its_resting_and_highlighted_diff_faces() {
        for theme in [
            doom_one_theme(),
            magit_dark_theme(),
            solarized_dark_theme(),
            solarized_light_theme(),
        ] {
            assert_ne!(theme.diff_add_bg, theme.diff_add_bg_highlight);
            assert_ne!(theme.diff_del_bg, theme.diff_del_bg_highlight);
            assert_ne!(theme.hunk_header_bg, theme.hunk_header_highlight_bg);
        }
    }

    /// Context reading differently from a changed line is what carries
    /// add/remove without a loud background, so it holds for every preset
    /// rather than being a property of any one of them.
    #[test]
    fn context_never_shares_a_foreground_with_a_changed_line() {
        for theme in [
            doom_one_theme(),
            magit_dark_theme(),
            solarized_dark_theme(),
            solarized_light_theme(),
        ] {
            assert_ne!(theme.diff_context, theme.diff_add);
            assert_ne!(theme.diff_context, theme.diff_del);
        }
    }

    /// The highlighted tier has to be *visibly* different, but not
    /// necessarily in the foreground: Magit's own `magit-diff-context` and
    /// `magit-diff-context-highlight` are both grey70 on a dark
    /// background, and differ only by the latter's grey20 band. So the
    /// invariant is on the pair, not on either half.
    #[test]
    fn the_highlighted_context_tier_differs_from_the_resting_one_somehow() {
        for theme in [
            doom_one_theme(),
            magit_dark_theme(),
            solarized_dark_theme(),
            solarized_light_theme(),
        ] {
            assert_ne!(
                (theme.diff_context, Color::Reset),
                (
                    theme.diff_context_highlight,
                    theme.diff_context_highlight_bg
                )
            );
        }
    }

    /// doom-one's magit-diff-context is `(doom-darken fg 0.4)` - the fg
    /// #bbc2cf at 60% brightness.
    #[test]
    fn doom_one_dims_diff_context_to_sixty_percent_of_its_foreground() {
        assert_eq!(doom_one_theme().diff_context, Color::Rgb(112, 116, 124));
    }

    /// doom-themes defines diff-refine-added as diff-added (green on
    /// hl-line) with `:inverse-video t`, so the resolved pair is the
    /// hl-line colour drawn on green.
    #[test]
    fn doom_one_refines_with_inverse_video_over_diff_added() {
        let theme = doom_one_theme();
        assert_eq!(theme.diff_refine_add_bg, Color::Rgb(152, 190, 101)); // green
        assert_eq!(theme.diff_refine_add_fg, Color::Rgb(33, 36, 43)); // bg-alt = hl-line
    }

    #[test]
    fn preset_selects_the_base_theme_before_individual_fields_override() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(
            &path,
            "[theme]\npreset = \"solarized-dark\"\ndiff_add = \"cyan\"\n",
        )
        .unwrap();

        let theme = load_theme(Some(&path));

        assert_eq!(theme.head_branch, solarized_dark_theme().head_branch);
        assert_eq!(theme.diff_add, Color::Cyan); // individual override still wins
    }

    #[test]
    fn unknown_preset_name_falls_back_to_the_default_theme() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("config.toml");
        std::fs::write(&path, "[theme]\npreset = \"nonexistent\"\n").unwrap();

        let theme = load_theme(Some(&path));

        assert_eq!(theme, default_theme());
    }
}
