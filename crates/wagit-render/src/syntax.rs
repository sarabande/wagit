//! Syntax colour for diff lines (#179).
//!
//! Presentation only: a pure function from a hunk's lines to per-line colour
//! ranges, so nothing here touches diff data. A hunk is highlighted as two
//! coherent texts - the old side (context + removed) and the new side
//! (context + added) - because a parser needs source, not a mixed patch.
//! A fragment cut from mid-file may parse imperfectly; the colour then
//! degrades towards plain text rather than being wrong in a loud way.

use std::path::Path;
use std::sync::OnceLock;

use ratatui::style::Color;
use tree_sitter_highlight::{HighlightConfiguration, HighlightEvent, Highlighter};
use wagit_view::node::LineKind;

/// Byte range within one line, and the colour of the token it covers.
pub type Span = (usize, usize, Color);

/// Capture names we colour, in `configure` order; index = `Highlight.0`.
const NAMES: [&str; 14] = [
    "keyword",
    "function",
    "type",
    "string",
    "comment",
    "number",
    "constant",
    "property",
    "variable.builtin",
    "operator",
    "attribute",
    "constructor",
    "escape",
    "tag",
];

/// Doom One-ish palette, one entry per `NAMES` slot.
const COLOURS: [Color; 14] = [
    Color::Rgb(0xc6, 0x78, 0xdd), // keyword
    Color::Rgb(0x61, 0xaf, 0xef), // function
    Color::Rgb(0xe5, 0xc0, 0x7b), // type
    Color::Rgb(0x98, 0xc3, 0x79), // string
    Color::Rgb(0x7f, 0x84, 0x8e), // comment
    Color::Rgb(0xd1, 0x9a, 0x66), // number
    Color::Rgb(0xd1, 0x9a, 0x66), // constant
    Color::Rgb(0xe0, 0x6c, 0x75), // property
    Color::Rgb(0xe0, 0x6c, 0x75), // variable.builtin
    Color::Rgb(0x56, 0xb6, 0xc2), // operator
    Color::Rgb(0xe5, 0xc0, 0x7b), // attribute
    Color::Rgb(0xe5, 0xc0, 0x7b), // constructor
    Color::Rgb(0x56, 0xb6, 0xc2), // escape
    Color::Rgb(0xe0, 0x6c, 0x75), // tag
];

type Grammar = (&'static [&'static str], HighlightConfiguration);

fn grammars() -> &'static [Grammar] {
    static GRAMMARS: OnceLock<Vec<Grammar>> = OnceLock::new();
    GRAMMARS.get_or_init(|| {
        let build = |exts: &'static [&'static str],
                     lang: tree_sitter_language::LanguageFn,
                     name: &str,
                     query: &str|
         -> Option<Grammar> {
            let mut cfg = HighlightConfiguration::new(lang.into(), name, query, "", "").ok()?;
            cfg.configure(&NAMES);
            Some((exts, cfg))
        };
        [
            build(
                &["rs"],
                tree_sitter_rust::LANGUAGE,
                "rust",
                tree_sitter_rust::HIGHLIGHTS_QUERY,
            ),
            build(
                &["py"],
                tree_sitter_python::LANGUAGE,
                "python",
                tree_sitter_python::HIGHLIGHTS_QUERY,
            ),
            build(
                &["js", "mjs", "cjs", "jsx"],
                tree_sitter_javascript::LANGUAGE,
                "javascript",
                tree_sitter_javascript::HIGHLIGHT_QUERY,
            ),
            build(
                &["json"],
                tree_sitter_json::LANGUAGE,
                "json",
                tree_sitter_json::HIGHLIGHTS_QUERY,
            ),
            build(
                &["sh", "bash"],
                tree_sitter_bash::LANGUAGE,
                "bash",
                tree_sitter_bash::HIGHLIGHT_QUERY,
            ),
        ]
        .into_iter()
        .flatten()
        .collect()
    })
}

fn grammar_for(path: &str) -> Option<&'static HighlightConfiguration> {
    let ext = Path::new(path).extension()?.to_str()?;
    grammars()
        .iter()
        .find(|(exts, _)| exts.contains(&ext))
        .map(|(_, cfg)| cfg)
}

/// Colour ranges per line of `text` (lines split on `\n`).
fn highlight_text(cfg: &HighlightConfiguration, text: &str, line_count: usize) -> Vec<Vec<Span>> {
    let mut lines: Vec<Vec<Span>> = vec![Vec::new(); line_count];
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut hl = Highlighter::new();
    let Ok(events) = hl.highlight(cfg, text.as_bytes(), None, |_| None) else {
        return lines;
    };
    let mut stack: Vec<usize> = Vec::new();
    for event in events.flatten() {
        match event {
            HighlightEvent::HighlightStart(h) => stack.push(h.0),
            HighlightEvent::HighlightEnd => {
                stack.pop();
            }
            HighlightEvent::Source { start, end } => {
                let Some(&slot) = stack.last() else { continue };
                let colour = COLOURS[slot];
                // Split the token at line boundaries into per-line ranges.
                let first = starts.partition_point(|&s| s <= start).saturating_sub(1);
                for (n, &line_start) in starts.iter().enumerate().skip(first) {
                    if line_start >= end || n >= line_count {
                        break;
                    }
                    let line_end = starts.get(n + 1).map_or(text.len(), |&s| s - 1);
                    let (a, b) = (start.max(line_start), end.min(line_end));
                    if a < b {
                        lines[n].push((a - line_start, b - line_start, colour));
                    }
                }
            }
        }
    }
    lines
}

/// Per-line colour ranges for one hunk, aligned with `lines`.
///
/// Context and added lines take their colour from the new side, removed
/// lines from the old side. An unknown extension yields no colour at all.
pub fn highlight_hunk(path: &str, lines: &[(LineKind, &str)]) -> Vec<Vec<Span>> {
    let Some(cfg) = grammar_for(path) else {
        return vec![Vec::new(); lines.len()];
    };
    let side = |keep: fn(LineKind) -> bool| -> (String, Vec<usize>) {
        let picked: Vec<(usize, &str)> = lines
            .iter()
            .enumerate()
            .filter(|(_, (k, _))| keep(*k))
            .map(|(i, (_, t))| (i, *t))
            .collect();
        let text = picked
            .iter()
            .map(|(_, t)| *t)
            .collect::<Vec<_>>()
            .join("\n");
        (text, picked.into_iter().map(|(i, _)| i).collect())
    };
    let (new_text, new_idx) = side(|k| k != LineKind::Del);
    let (old_text, old_idx) = side(|k| k != LineKind::Add);
    let new_hl = highlight_text(cfg, &new_text, new_idx.len());
    let old_hl = highlight_text(cfg, &old_text, old_idx.len());

    let mut out = vec![Vec::new(); lines.len()];
    for (spans, i) in new_hl.into_iter().zip(new_idx) {
        out[i] = spans;
    }
    for (spans, i) in old_hl.into_iter().zip(old_idx) {
        if lines[i].0 == LineKind::Del {
            out[i] = spans;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn coloured(spans: &[Span], text: &str) -> Vec<String> {
        spans
            .iter()
            .map(|&(a, b, _)| text[a..b].to_string())
            .collect()
    }

    #[test]
    fn a_rust_keyword_and_string_get_a_colour() {
        let lines = [
            (LineKind::Context, "fn main() {"),
            (LineKind::Add, "    let s = \"hi\";"),
            (LineKind::Context, "}"),
        ];
        let out = highlight_hunk("src/a.rs", &lines);
        assert!(coloured(&out[0], lines[0].1).contains(&"fn".to_string()));
        let added = coloured(&out[1], lines[1].1);
        assert!(added.contains(&"let".to_string()));
        assert!(added.iter().any(|t| t.contains("hi")));
    }

    #[test]
    fn a_removed_line_is_coloured_from_the_old_side() {
        let lines = [
            (LineKind::Del, "let old = 1;"),
            (LineKind::Add, "let new = 2;"),
        ];
        let out = highlight_hunk("a.rs", &lines);
        assert!(coloured(&out[0], lines[0].1).contains(&"let".to_string()));
        assert!(coloured(&out[1], lines[1].1).contains(&"let".to_string()));
    }

    #[test]
    fn an_unknown_extension_is_left_plain() {
        let out = highlight_hunk("notes.xyz", &[(LineKind::Add, "fn main() {}")]);
        assert!(out[0].is_empty());
    }
}
