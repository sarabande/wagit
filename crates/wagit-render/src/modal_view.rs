//! Rendering for `wagit_view::ModalView` - turning the popup's data into
//! styled lines. Everything here is a formatting decision (which glyph
//! marks a highlighted candidate, how a diff is indented); what to show was
//! decided by `wagit-app`.

use ratatui::text::Line;

use wagit_view::ModalView;

use crate::theme::Theme;

/// The lines to render for a modal that isn't laid out as a grid - an open
/// input step, an error, or a confirmation. `None` for a transient showing
/// its switch/action columns, which `view::grouped_view_lines` lays out
/// instead.
///
/// The log used to be here too, as flat text with its own paging. It is a
/// buffer now (`wagit_app::log_buffer`), navigated with the same section
/// keys as the status buffer, so nothing about it is a modal any more.
pub fn lines(modal: &ModalView<'_>, _theme: &Theme) -> Option<Vec<Line<'static>>> {
    match modal {
        ModalView::Transient { .. } => None,
        ModalView::Confirm { prompt } => Some(vec![Line::from(prompt.to_string())]),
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
                    for (i, item) in candidates.matches.iter().enumerate() {
                        let marker = if i == candidates.selected { "> " } else { "  " };
                        lines.push(Line::from(format!("{marker}{item}")));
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
