//! Rendering for `wagit_view::ModalView` - turning the popup's data into
//! styled lines. Everything here is a formatting decision (which glyph
//! marks a highlighted candidate, how a diff is indented); what to show was
//! decided by `wagit-app`.

use ratatui::style::Style;
use ratatui::text::Line;

use wagit_view::ModalView;

use crate::theme::Theme;

/// How many candidate rows a picker always reserves, regardless of how many
/// currently match - the same fixed-count window Vertico's own
/// `vertico-count` gives Emacs' minibuffer. Padding a short match list out
/// to this height (rather than sizing the popup to whatever currently
/// matches) is what keeps the prompt/input row above it from moving as a
/// typed query narrows or widens the results: reported as "when typing
/// narrows the results, the input area size will change too", because the
/// popup is anchored to the frame's bottom edge and a shrinking box moves
/// its own top edge - and the prompt - down with it.
const VISIBLE_CANDIDATES: usize = 8;

/// A fixed-length window of `matches` around `selected`, so the picker
/// always renders exactly `VISIBLE_CANDIDATES` rows: real matches where
/// there are enough of them, padded with blanks where there aren't, and a
/// scrolled slice keeping `selected` on screen where there are too many.
fn windowed_matches<'a>(matches: &[&'a str], selected: usize) -> Vec<Option<(usize, &'a str)>> {
    let total = matches.len();
    let start = if total <= VISIBLE_CANDIDATES {
        0
    } else {
        selected
            .saturating_sub(VISIBLE_CANDIDATES / 2)
            .min(total - VISIBLE_CANDIDATES)
    };
    (start..start + VISIBLE_CANDIDATES)
        .map(|i| matches.get(i).map(|item| (i, *item)))
        .collect()
}

/// The lines to render for a modal that isn't laid out as a grid - an open
/// input step, an error, or a confirmation. `None` for a transient showing
/// its switch/action columns, which `view::grouped_view_lines` lays out
/// instead.
///
/// The log used to be here too, as flat text with its own paging. It is a
/// buffer now (`wagit_app::log_buffer`), navigated with the same section
/// keys as the status buffer, so nothing about it is a modal any more.
///
/// `width` is the popup's own rendered width (the frame's, since the popup
/// always spans it) - needed only to pad the selected candidate's row out
/// to a full-width highlight band, the same shape the outline's own
/// selected row gets (`theme.cursor_bg`). A `Line`'s style paints exactly
/// its characters, not the row it sits in, so a marker glyph alone is easy
/// to miss in a busy picker; every other row ignores `width` entirely.
pub fn lines(modal: &ModalView<'_>, theme: &Theme, width: usize) -> Option<Vec<Line<'static>>> {
    match modal {
        ModalView::Transient { .. } => None,
        // Split on newlines: `magit-confirm` builds a multi-line prompt
        // for more than one item - the items joined by newlines, a blank
        // line, then the count question (magit-base.el:889). A
        // single-line prompt is the one-element case of the same thing.
        //
        // **This fixed a shipped bug rather than only serving `K`'s new
        // region prompt (#128).** `dispatch::rebase`'s `published_prompt`
        // and `amend_prompt` have built exactly that shape since #59, and
        // a `Confirm` was folded into a single `Line` here - so a rebase
        // touching several published branches drew its `\n`s instead of
        // breaking on them. The #128 commit claimed its own prompt was
        // the first of this shape; a review found the two older ones,
        // which is the "check the neighbours before concluding a
        // mechanism is missing" rule catching a claim rather than a gap.
        ModalView::Confirm { prompt } => Some(
            prompt
                .split('\n')
                .map(|line| Line::from(line.to_string()))
                .collect(),
        ),
        ModalView::Input {
            prompt,
            typed,
            candidates,
        } => {
            let mut lines = vec![
                Line::from(prompt.to_string()),
                Line::from(typed.to_string()),
            ];
            match candidates {
                Some(candidates) => {
                    for slot in windowed_matches(&candidates.matches, candidates.selected) {
                        lines.push(match slot {
                            Some((i, item)) if i == candidates.selected => Line::styled(
                                // A candidate is real repository data - a
                                // branch, remote, tag, or path name - and
                                // can hold CJK or emoji, so the highlight
                                // band has to be padded on display width
                                // rather than `format!`'s own char-counted
                                // `width$`, which under-pads it (the same
                                // bug `view::fit_path`'s own padding had).
                                crate::grid::pad_display_width(&format!("> {item}"), width),
                                Style::default().bg(theme.cursor_bg),
                            ),
                            Some((_, item)) => Line::from(format!("  {item}")),
                            None => Line::from(""),
                        });
                    }
                    lines.push(Line::from("up/down  move  enter  select  esc  cancel"));
                }
                None => lines.push(Line::from("esc  cancel")),
            }
            Some(lines)
        }
    }
}

/// The typed text of an open input step, for positioning the terminal
/// cursor over it.
pub fn input_text<'a>(modal: &ModalView<'a>) -> Option<&'a str> {
    match modal {
        ModalView::Input { typed, .. } => Some(typed),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wagit_view::CandidateList;

    /// The selected candidate has to be visibly distinct from its
    /// neighbours, not just by its "> " marker text - the outline's own
    /// selected row already gets a background highlight
    /// (`theme.cursor_bg`), and a marker alone is easy to miss in a busy
    /// picker. The row is also padded to the popup's full width, so the
    /// highlight reads as a band rather than a patch stopping mid-line.
    #[test]
    fn the_selected_candidate_is_highlighted_like_the_outlines_own_selected_row() {
        let theme = crate::theme::default_theme();
        let modal = ModalView::Input {
            prompt: std::borrow::Cow::Borrowed("Checkout branch:"),
            typed: "f",
            candidates: Some(CandidateList {
                matches: vec!["feature/one", "feature/two"],
                selected: 0,
            }),
        };

        let rendered = lines(&modal, &theme, 40).expect("an input modal always renders");

        // rendered[0] is the prompt, [1] is the typed text, candidates
        // follow starting at [2].
        assert_eq!(
            rendered[2].style.bg,
            Some(theme.cursor_bg),
            "the selected candidate must carry the cursor highlight"
        );
        assert_ne!(
            rendered[3].style.bg,
            Some(theme.cursor_bg),
            "an unselected candidate must not"
        );
        assert_eq!(
            rendered[2].width(),
            40,
            "the highlighted row should span the popup's full width"
        );
    }

    /// A candidate is real repository data - a branch, remote, tag, or
    /// path name - and can hold CJK or emoji, which `format!`'s own
    /// `width$` under-pads (it counts characters, not display columns).
    /// The band's own invariant is the same one the test above pins for
    /// the ASCII case: it has to span the popup's full width regardless of
    /// what the candidate is made of.
    #[test]
    fn a_wide_character_candidates_highlight_still_spans_the_popups_full_width() {
        let theme = crate::theme::default_theme();
        let modal = ModalView::Input {
            prompt: std::borrow::Cow::Borrowed("Checkout branch:"),
            typed: "",
            candidates: Some(CandidateList {
                matches: vec!["功能/一", "feature/two"],
                selected: 0,
            }),
        };

        let rendered = lines(&modal, &theme, 40).expect("an input modal always renders");

        assert_eq!(
            rendered[2].width(),
            40,
            "the highlighted row should span the popup's full width, got {:?}",
            rendered[2]
        );
    }

    /// The highlight guard matches on the candidate's *real* index
    /// (`i == candidates.selected`), not on where it lands within the
    /// rendered window - so a long list that has scrolled must still
    /// highlight the right row, not whichever row happens to be at the
    /// same on-screen offset the unscrolled case exercises above.
    #[test]
    fn the_highlight_follows_the_selection_through_a_scrolled_window() {
        let theme = crate::theme::default_theme();
        let matches: Vec<&str> = (0..20).map(|_| "branch").collect();
        let selected = 15;
        let modal = ModalView::Input {
            prompt: std::borrow::Cow::Borrowed("Checkout branch:"),
            typed: "",
            candidates: Some(CandidateList { matches, selected }),
        };

        let rendered = lines(&modal, &theme, 40).expect("an input modal always renders");
        let window = windowed_matches(&(0..20).map(|_| "branch").collect::<Vec<_>>(), selected);
        let offset = window
            .iter()
            .position(|slot| matches!(slot, Some((i, _)) if *i == selected))
            .expect("the selection must appear in its own window");

        for (position, slot) in window.iter().enumerate() {
            let row = &rendered[2 + position];
            if position == offset {
                assert_eq!(
                    row.style.bg,
                    Some(theme.cursor_bg),
                    "the selected candidate must be highlighted wherever it \
                     lands in a scrolled window"
                );
            } else if slot.is_some() {
                assert_ne!(
                    row.style.bg,
                    Some(theme.cursor_bg),
                    "a candidate other than the selection must not be"
                );
            }
        }
    }

    /// The line count driving the popup's height (see `render.rs`) must
    /// never depend on how many matches remain - that dependency is what
    /// moved the prompt row up and down as a typed query narrowed the
    /// results.
    #[test]
    fn the_window_is_always_the_same_length_no_matter_how_many_matches_there_are() {
        for total in [0, 1, VISIBLE_CANDIDATES, VISIBLE_CANDIDATES * 3] {
            let matches: Vec<&str> = (0..total).map(|_| "branch").collect();
            assert_eq!(
                windowed_matches(&matches, 0).len(),
                VISIBLE_CANDIDATES,
                "window length changed for {total} matches"
            );
        }
    }

    /// A long list must scroll to keep the highlighted candidate on
    /// screen - before this, an unbounded match list simply ran past the
    /// popup's clamped height with no way to reach anything below the
    /// fold.
    #[test]
    fn the_window_scrolls_to_keep_a_faraway_selection_visible() {
        let matches: Vec<&str> = (0..50).map(|_| "branch").collect();
        let selected = 40;

        let window = windowed_matches(&matches, selected);

        assert!(
            window
                .iter()
                .any(|slot| matches!(slot, Some((i, _)) if *i == selected)),
            "the selected candidate must appear in the rendered window"
        );
    }

    /// Scrolling must not run the window past the end of the list and
    /// start padding with blanks while candidates below still exist.
    #[test]
    fn the_window_does_not_pad_early_when_more_real_candidates_remain() {
        let matches: Vec<&str> = (0..50).map(|_| "branch").collect();

        let window = windowed_matches(&matches, 49);

        assert!(
            window.iter().all(|slot| slot.is_some()),
            "selecting the last item should fill the window with real \
             candidates, not blanks"
        );
    }
}
