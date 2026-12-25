//! Frame layout: turns a `View` into ratatui widgets each draw. Pure
//! line/style computation lives in `crate::view`; this just arranges areas
//! and hands them widgets.
//!
//! Takes `&View`, never `&App` - the presenter has no way to reach past the
//! data it was given, and `wagit-render` doesn't depend on `wagit-app` at all.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, ListState, Paragraph};

use wagit_view::{Header, StatusLine, View};

use crate::theme::Theme;
use crate::view;

/// The status buffer's `Head:`/`Merge:`/`Push:`/`Tag:` lines, or the log
/// buffer's single heading.
fn header_lines(model: &View, theme: &Theme) -> Vec<Line<'static>> {
    match model.header {
        Header::Status(branch) => view::header_lines(branch, theme),
        Header::Log { subject } => vec![view::log_header_line(subject, theme)],
        Header::Revision { refs, sha } => vec![view::revision_header_line(refs, sha, theme)],
        Header::Cherry {
            head,
            head_summary,
            upstream,
            upstream_summary,
        } => view::cherry_header_lines(head, head_summary, upstream, upstream_summary, theme),
    }
}

/// How tall the status row may grow for a multi-line message, as a share of
/// the frame - Emacs' `max-mini-window-height`, which defaults to the same
/// quarter. A refused push is several lines of git hint, and truncating it
/// to one would throw away the part that says what to do.
fn status_height(model: &View, frame_height: u16) -> u16 {
    let lines = match model.status {
        StatusLine::Hints | StatusLine::Busy => 1,
        StatusLine::Message(text) | StatusLine::Error(text) => text.lines().count().max(1) as u16,
    };
    lines.clamp(1, (frame_height / 4).max(1))
}

/// The status row's content: the last command's outcome if there is one,
/// and otherwise the key hints. Magit has no hint line at all - it has `?` -
/// but it also has a mode line and `C-h`, neither of which a TUI inherits,
/// so the row does both jobs rather than costing two rows.
fn status_lines(model: &View, theme: &Theme, height: u16) -> Vec<Line<'static>> {
    let (text, style) = match model.status {
        StatusLine::Hints => (footer(model), Style::default()),
        // Deliberately unnamed: the loop knows a command is running but not
        // which one, since the command is chosen inside the dispatch it is
        // about to make. Naming it would need git to be a value rather than
        // a call - see the note in `wagit/src/lib.rs`.
        StatusLine::Busy => ("Working...", Style::default().fg(theme.section_header)),
        StatusLine::Message(text) => (text, Style::default()),
        StatusLine::Error(text) => (text, Style::default().fg(theme.status_error)),
    };
    text.lines()
        .take(height as usize)
        .map(|line| Line::from(Span::styled(line.to_string(), style)))
        .collect()
}

/// Magit shows no key hints - it has `?`. wagit keeps a one-line footer,
/// and it names what the *current* buffer answers to.
fn footer(model: &View) -> &'static str {
    match model.header {
        Header::Status(_) => {
            "n/p move  M-n/M-p skip siblings  tab toggle  S-tab toggle all  s stage  u unstage  k discard  c commit  z stash  l log  ? help  g refresh  q quit"
        }
        // The process buffer reuses the Log header shape; its own subject
        // ("Process log") is what tells them apart on screen.
        Header::Log {
            subject: "Process log",
        } => "n/p move  tab fold output  ? help  q back to status",
        Header::Log { .. } => {
            "n/p move  M-n/M-p skip siblings  tab expand commit  enter show commit  S-tab toggle all  ? help  g refresh  q back to status"
        }
        Header::Revision { .. } => "n/p move  tab fold file  ? help  q back",
        Header::Cherry { .. } => "n/p move  enter show commit  ? help  q back",
    }
}

/// Draws one frame: header, the status outline (as a list, keeping point
/// kept on the viewport's middle row rather than letting it ride the
/// top/bottom edge), a static footer, and - if a popup
/// is open - the modal overlay on top.
///
/// `list_state` is owned by the caller (the event loop) and persists
/// across frames - `App` itself only tracks the selected *index*
/// (`selected: Option<usize>`, no ratatui dependency), but ratatui's own
/// `List` widget uses `ListState`'s `offset` field to keep the scroll
/// window stable between renders; rebuilding a fresh `ListState` each call
/// would still keep the selection visible (ratatui recomputes a valid
/// window from `scroll_padding` + selection alone) but can pick a
/// different window than a persisted one would on jump-style navigation
/// (skip-siblings, refresh), not just during rapid repeated movement -
/// threading it through avoids that discontinuity.
pub fn render(
    frame: &mut Frame,
    model: &View,
    theme: &Theme,
    list_state: &mut ListState,
) -> wagit_view::Metrics {
    let mut metrics = wagit_view::Metrics::default();
    let header_lines = header_lines(model, theme);
    // Magit separates the header block from the first section with a blank
    // line; wagit ran them together. The row is part of the header area
    // rather than a Spacer node, so it cannot be navigated onto.
    let header_height = header_lines.len().max(1) as u16 + 1;
    let status_height = status_height(model, frame.area().height);
    let [header_area, list_area, footer_area] = Layout::vertical([
        Constraint::Length(header_height),
        Constraint::Min(0),
        Constraint::Length(status_height),
    ])
    .areas(frame.area());

    // No "empty header" fallback: a repository with no commits is magit's
    // own "In the beginning there was darkness", which `header_lines`
    // returns. wagit used to invent the wording *here* instead - a string
    // magit never prints, unreachable since the header learned the real
    // one, and a second answer to a question that should have one.
    frame.render_widget(Paragraph::new(header_lines), header_area);

    // Magit highlights the section point is in, not the row - so the hunk
    // is resolved once here and every row inside it draws in the highlight
    // tier. `List::highlight_style` deliberately goes unused: ratatui
    // applies it *after* the item's own style
    // (ratatui-widgets `list/rendering.rs`), which would repaint the one
    // row where the add/remove wash matters most with a flat `cursor_bg`.
    let highlighted = crate::row::hunk_at(model.rows, model.selected);
    let rows = crate::row::build_rows(
        model.rows,
        highlighted,
        model.refine_hunks,
        model.syntax_highlight,
    );
    let gutter = view::gutter_width(&rows);
    // One instant for the whole frame, so two rows the same age never
    // disagree because the clock ticked between them - and, when a margin
    // is actually showing, the same instant `utc_offset_seconds` is
    // resolved against, so a date-style margin can't disagree with an
    // age-style one drawn a tick later. Most buffers (diff, refs, cherry,
    // process) carry no margin at all, and `TimeZone::system()` is a real
    // tz-database lookup rather than a cheap syscall, so both are computed
    // only once a margin says it needs them.
    let margin = model.margin.map(|margin| {
        let instant = jiff::Timestamp::now();
        // The offset is only ever read under `MarginStyle::Date` - see
        // `margin::render` - so every other style skips the lookup too.
        let utc_offset_seconds = if margin.style == wagit_view::MarginStyle::Date {
            jiff::tz::TimeZone::system().to_offset(instant).seconds()
        } else {
            0
        };
        view::MarginSpec {
            margin,
            total_width: list_area.width as usize,
            now: instant.as_second(),
            utc_offset_seconds,
        }
    });
    let lines: Vec<(Line<'static>, Style)> = rows
        .iter()
        .enumerate()
        .map(|(index, row)| {
            let (line, style) = view::row_line(
                row,
                theme,
                gutter,
                model.selected == Some(index),
                list_area.width as usize,
                margin,
            );
            // `magit-section-heading-selection` on each heading a region
            // covers (#125).
            //
            // **Per span, not on the item style**, which is where a first
            // cut put it. The item style is what ratatui stretches to full
            // row width, which is why the diff washes live there - but
            // that only works for a *background*: every span carries its
            // own `fg`, so an item-level foreground is overridden by each
            // one and nothing changes colour. This face is a foreground
            // (LightSalmon3 stock, `orange` under Doom), so it has to be
            // patched onto the spans themselves.
            if model.region.contains(&index) {
                let painted: Vec<Span<'static>> = line
                    .spans
                    .into_iter()
                    .map(|span| {
                        let style = span
                            .style
                            .fg(theme.section_heading_selection)
                            .add_modifier(Modifier::BOLD);
                        Span::styled(span.content, style)
                    })
                    .collect();
                return (Line::from(painted), style);
            }
            (line, style)
        })
        .collect();
    // A row wider than the viewport - a long diff line, most often - used
    // to run off the right edge with no way to see its tail. Real Magit
    // truncates too (`magit-section-mode` sets `truncate-lines t`) and
    // relies on Emacs' own hscroll-follows-point to reveal it; wagit has no
    // intra-line point, so the selected row stands in for where point is.
    let hscroll = view::hscroll_for_selection(&lines, model.selected, list_area.width as usize);
    let items: Vec<ListItem> = lines
        .into_iter()
        .map(|(line, style)| ListItem::new(view::scroll_line(line, hscroll)).style(style))
        .collect();
    // The selection is kept on the middle row of the list, always: the
    // offset is derived from `selected` every frame rather than left to
    // ratatui's minimal scroll. Near either end of the buffer there are not
    // enough rows to pad with, so the offset clamps to `0..=last_top` and
    // the selection drifts off-centre there instead of showing blank rows.
    // This is a deliberate divergence from Doom's `scroll-conservatively 10`.
    let list = List::new(items);
    list_state.select(model.selected);
    if let Some(selected) = model.selected {
        let height = list_area.height as usize;
        let last_top = rows.len().saturating_sub(height);
        *list_state.offset_mut() = selected.saturating_sub(height / 2).min(last_top);
    }
    frame.render_stateful_widget(list, list_area, list_state);

    // Sticky file/hunk heading: overlaid on the list's top rows once the real
    // ones have scrolled off. `offset` is only final after the list was
    // drawn, hence after `render_stateful_widget`.
    let pinned = view::sticky_rows(&rows, list_state.offset(), model.selected);
    for (slot, &index) in pinned.iter().enumerate() {
        let (line, style) = view::row_line(
            &rows[index],
            theme,
            gutter,
            false,
            list_area.width as usize,
            margin,
        );
        let area = ratatui::layout::Rect {
            y: list_area.y + slot as u16,
            height: 1,
            ..list_area
        };
        frame.render_widget(ratatui::widgets::Clear, area);
        frame.render_widget(
            Paragraph::new(view::scroll_line(line, hscroll)).style(style),
            area,
        );
    }

    frame.render_widget(
        Paragraph::new(status_lines(model, theme, status_height)),
        footer_area,
    );
    // Magit's own mode-line `%p` (#154) - drawn as a second, right-aligned
    // Paragraph over just the footer's top line rather than folded into
    // `status_lines` itself, so the hints/message text and its existing
    // tests stay untouched: this is independent of what the row's other
    // job is showing, the same way Emacs' mode-line is independent of
    // whatever the echo area happens to hold. `list_state.offset()` only
    // reflects *this* frame's scroll window once the list above has
    // actually been drawn, which is why this has to come after it.
    if footer_area.width > 0 {
        let marker_area = ratatui::layout::Rect {
            height: 1,
            ..footer_area
        };
        let marker =
            view::scroll_position(list_state.offset(), rows.len(), list_area.height as usize);
        // Deliberately no `.style(...)` here: `Paragraph::render` calls
        // `buf.set_style(text_area, self.style)` over its *whole* area
        // before drawing, and `Cell::set_style` only overwrites the
        // fields a style actually sets - so this is a no-op precisely
        // because the style is `Style::default()`'s every field `None`.
        // Giving this paragraph a background (to make the marker stand
        // out, say) would patch that colour across the *entire* row,
        // blanking the hints/message text underneath it - the opposite of
        // this row's whole point, layering rather than replacing.
        frame.render_widget(
            Paragraph::new(marker).alignment(ratatui::layout::Alignment::Right),
            marker_area,
        );
    }

    if let Some(modal) = &model.modal {
        let text: Vec<Line> =
            match crate::modal_view::lines(modal, theme, frame.area().width as usize) {
                Some(lines) => lines,
                None => {
                    // Budget for the action grid: the frame, less the header,
                    // footer, borders, popup title and switch rows.
                    // Chrome only - title, blank lines, hint, borders. The
                    // switch rows are columned too, so counting one line per
                    // switch (as this used to) under-reported the budget by
                    // fifteen lines on the log popup, which then split its
                    // groups into unlabelled orphan columns.
                    let grid_height = (frame.area().height as usize).saturating_sub(6).max(3);
                    view::grouped_view_lines(modal, theme, frame.area().width as usize, grid_height)
                }
            };
        metrics.modal_content = text.len() as u16;
        let height = (text.len() as u16 + 2).min(frame.area().height.saturating_sub(2));
        metrics.modal_height = height.saturating_sub(2);
        let modal_area = ratatui::layout::Rect {
            x: frame.area().x,
            y: frame.area().height.saturating_sub(height),
            width: frame.area().width,
            height,
        };
        frame.render_widget(Clear, modal_area);
        frame.render_widget(
            Paragraph::new(text)
                .style(Style::default().bg(theme.modal_bg))
                .block(
                    ratatui::widgets::Block::default()
                        .borders(ratatui::widgets::Borders::TOP)
                        .border_style(Style::default().fg(theme.border)),
                ),
            modal_area,
        );

        // Like magit dropping point into the COMMIT_EDITMSG buffer: put
        // the terminal cursor in the message field so it's visibly
        // ready for typing rather than left wherever the outline's
        // selection last was.
        if let Some(text) = crate::modal_view::input_text(modal) {
            // `modal_area`'s own height is already clamped to what the
            // frame can hold, but a +2 offset past its top can still walk
            // past the frame's *bottom* on a frame too short to give the
            // popup its two full header rows in the first place - a
            // fixed offset with nothing bounding the far end. Clamped to
            // the frame's last row rather than the popup's own, since a
            // terminal cursor position has to be a coordinate that frame
            // can actually display.
            let text_row = (modal_area.y + 2).min(frame.area().bottom().saturating_sub(1));
            let cursor_x = modal_area.x + Line::from(text).width() as u16;
            frame.set_cursor_position((
                cursor_x.min(modal_area.right().saturating_sub(1)),
                text_row,
            ));
        }
    } else if let Some(selected) = model.selected {
        // Emacs' own point is a native terminal cursor everywhere, not a
        // colour this codebase would have to invent - and inside a diff
        // there is no colour left to spend on it anyway: the background
        // there already carries add/remove (see `cursor_cell`'s own
        // doc), so a single leading `>` was all the row itself could
        // offer, and within one large hunk every row shares that same
        // background - the `>` is then the *only* thing distinguishing
        // point from its neighbours, easy to lose in a wall of identical
        // colour. Positioning the real cursor here costs nothing row-kind
        // -specific and needs no special case for diff lines: it sits at
        // the left edge of whichever row is selected, in every buffer,
        // the same way `frame.set_cursor_position` already drops it into
        // a modal's text field above.
        //
        // `list_state.offset()` is only valid *after* `render_stateful_widget`
        // has run - the scroll-marker code above already relies on that
        // ordering - and ratatui keeps the selected row within
        // `[offset, offset + list_area.height)` by construction, so a
        // selection outside that window here would mean the list widget
        // itself disagrees with `list_state`, not a case to render around.
        if let Some(row_on_screen) = selected.checked_sub(list_state.offset()) {
            if row_on_screen < list_area.height as usize {
                frame.set_cursor_position((list_area.x, list_area.y + row_on_screen as u16));
            }
        }
    }

    metrics.list_height = list_area.height;
    metrics
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;
    use wagit_domain::types::Branch;
    use wagit_view::node::{LineKind, Node};

    fn branch() -> Branch {
        Branch {
            name: "main".into(),
            unborn: false,
            upstream: None,
            ahead: 0,
            behind: 0,
            head_summary: Some("initial commit".into()),
            upstream_summary: None,
            upstream_rebase: false,
            push_remote: None,
            push_summary: None,
            tag: None,
            next_tag: None,
        }
    }

    fn view(header: Header<'_>) -> View<'_> {
        View {
            margin: None,
            header,
            rows: &[],
            selected: None,
            region: Vec::new(),
            refine_hunks: true,
            syntax_highlight: false,
            status: StatusLine::Hints,
            modal: None,
        }
    }

    /// The loop draws one frame with this before dispatching, since git runs
    /// synchronously inside the dispatch and no other frame can appear while
    /// a command is in flight.
    #[test]
    fn a_busy_status_row_says_so_instead_of_showing_hints() {
        let branch = branch();
        let theme = crate::theme::default_theme();
        let mut view = view(Header::Status(&branch));
        view.status = StatusLine::Busy;

        assert_eq!(
            status_height(&view, 40),
            1,
            "one row, like the hints it replaces"
        );
        let lines: Vec<String> = status_lines(&view, &theme, 1)
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(lines, vec!["Working..."]);
        assert!(!lines[0].contains("q quit"), "the hints are not showing");
    }

    /// The log buffer is a peer of the status buffer, not an overlay on it,
    /// so it heads and footers as itself - including `q`, which buries back
    /// to status there rather than quitting.
    #[test]
    fn each_buffer_heads_and_footers_as_itself() {
        let branch = branch();
        let status = view(Header::Status(&branch));
        let log = view(Header::Log {
            subject: "Commits in main",
        });

        let refs = vec!["main".to_string(), "v1.0".to_string()];
        let status_header: Vec<String> = header_lines(&status, &crate::theme::default_theme())
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(status_header, vec!["Head:     main initial commit"]);

        let log_header: Vec<String> = header_lines(&log, &crate::theme::default_theme())
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(log_header, vec!["Commits in main"]);

        // `$` was never bound - the log lives behind `l`.
        assert!(footer(&status).contains("l log") && !footer(&status).contains('$'));
        assert!(footer(&status).contains("q quit"));
        assert!(footer(&log).contains("q back to status"));
        // `tab` and `enter` are different verbs on a commit, as in magit:
        // one expands the diff in place, the other opens the commit.
        assert!(footer(&log).contains("tab expand commit"));
        assert!(footer(&log).contains("enter show commit"));
        // Staging is status-buffer work; the log's footer doesn't advertise it.
        assert!(!footer(&log).contains("s stage"));

        let revision = View {
            margin: None,
            header: Header::Revision {
                refs: &refs,
                sha: "c95afa7312edce2c840c8f79193ee6752e6ccb6a",
            },
            rows: &[],
            selected: None,
            region: Vec::new(),
            refine_hunks: true,
            syntax_highlight: false,
            status: StatusLine::Hints,
            modal: None,
        };
        let revision_header: Vec<String> = header_lines(&revision, &crate::theme::default_theme())
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(
            revision_header,
            vec!["main v1.0 c95afa7312edce2c840c8f79193ee6752e6ccb6a"],
            "magit heads the revision buffer with its refs and full hash"
        );
        assert!(footer(&revision).contains("q back"));
    }

    fn line_text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    /// Idle, the row earns its keep by showing the hints; with something to
    /// report it shows that instead, so the message costs no extra row.
    #[test]
    fn the_status_row_shows_hints_only_when_there_is_nothing_to_report() {
        let branch = branch();
        let theme = crate::theme::default_theme();

        let idle = view(Header::Status(&branch));
        assert_eq!(status_height(&idle, 40), 1);
        assert!(
            status_lines(&idle, &theme, 1)[0].spans[0]
                .content
                .contains("q quit")
        );

        let mut said = view(Header::Status(&branch));
        said.status = StatusLine::Message("Fetch finished.");
        let lines: Vec<String> = status_lines(&said, &theme, 1)
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(lines, vec!["Fetch finished."]);
        assert_eq!(
            status_height(&said, 40),
            1,
            "a one-line message still costs one row"
        );
    }

    /// A refused push is several lines of git hint, and the part that says
    /// what to do is not the first one - so the row grows rather than
    /// truncating, exactly as Emacs' echo area does.
    #[test]
    fn a_multi_line_error_grows_the_row_up_to_a_quarter_of_the_frame() {
        let branch = branch();
        let theme = crate::theme::default_theme();
        let mut view = view(Header::Status(&branch));
        view.status = StatusLine::Error(
            "! [rejected] main -> main
hint: updates were rejected
hint: pull first",
        );

        assert_eq!(
            status_height(&view, 40),
            3,
            "all three lines fit in a quarter of 40 rows"
        );
        let lines: Vec<String> = status_lines(&view, &theme, 3)
            .iter()
            .map(line_text)
            .collect();
        assert_eq!(lines.len(), 3);
        assert!(
            lines[2].contains("pull first"),
            "the actionable line survives"
        );

        // On a short terminal it is capped rather than eating the buffer.
        assert_eq!(status_height(&view, 8), 2);
        assert_eq!(
            status_height(&view, 2),
            1,
            "never zero, however short the frame"
        );
    }

    /// `GitError::Command`'s own `"git command failed: {0}"` glues wagit's
    /// prefix onto git's own first line with no line break - the identical
    /// shape the sparse-index refusal was rewritten away from (see
    /// `wagit-git/src/status.rs`'s `explain_if_sparse`, and
    /// `wagit-app/tests/sparse_index.rs`'s
    /// `the_remedy_stands_on_its_own_line...`), just in the other
    /// direction: there it was wagit's *own* remedy at risk, here it is
    /// git's. A real `fatal:` line naming a remote URL is often already
    /// close to a terminal's width on its own; wagit's 20-character prefix
    /// is exactly the kind of avoidable addition that tips a line from
    /// "fits" to "loses its tail" - the row is rendered end to end through
    /// a real `TestBackend` here (not just measured as a string) because
    /// that is where the actual horizontal clipping happens.
    #[test]
    fn wagits_own_error_prefix_does_not_push_gits_line_past_a_realistic_width() {
        let branch = branch();
        let theme = crate::theme::default_theme();
        let git_line =
            "fatal: repository 'ssh://example.org/user/repo-name.git' does not exist".to_string();
        assert!(
            git_line.len() < 80,
            "fixture sanity: git's own line alone should already fit 80 columns: {git_line:?}"
        );
        let err = wagit_domain::error::GitError::Command(git_line.clone());
        let text = err.to_string();
        // Pinned like the sparse-index precedent itself: git's line has to
        // sit on a line of its own, not merely stay short enough to fit -
        // a fix that shortened wagit's own prefix instead of giving it a
        // line break would satisfy the render-level check below without
        // actually adopting the sparse-index fix's pattern.
        assert!(
            text.lines().any(|line| line == git_line),
            "git's own line has to stand on its own, unprefixed: {text:?}"
        );

        let mut view = view(Header::Status(&branch));
        view.status = StatusLine::Error(&text);
        let backend = TestBackend::new(80, 20);
        let mut terminal = Terminal::new(backend).unwrap();
        let mut list_state = ListState::default();
        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            rendered.contains("does not exist"),
            "git's own line lost its tail to wagit's prefix on an 80-column \
             frame:\n{rendered}"
        );
    }

    #[test]
    fn an_error_is_coloured_and_a_plain_message_is_not() {
        let branch = branch();
        let theme = crate::theme::default_theme();

        let mut failed = view(Header::Status(&branch));
        failed.status = StatusLine::Error("git command failed: nothing to commit");
        assert_eq!(
            status_lines(&failed, &theme, 1)[0].spans[0].style.fg,
            Some(theme.status_error)
        );

        let mut fine = view(Header::Status(&branch));
        fine.status = StatusLine::Message("Fetch finished.");
        assert_eq!(status_lines(&fine, &theme, 1)[0].spans[0].style.fg, None);
    }

    /// The selection sits on the list's middle row wherever it is, however
    /// far the jump - not at the bottom edge, as minimal scroll would leave it.
    #[test]
    fn a_far_jump_lands_the_selection_on_the_middle_row() {
        let rows: Vec<Node> = (0..100)
            .map(|i| Node::GraphLine {
                graph: format!("{i}").into(),
            })
            .collect();
        let branch = branch();
        let view = View {
            margin: None,
            header: Header::Status(&branch),
            rows: &rows,
            selected: Some(50),
            region: Vec::new(),
            refine_hunks: true,
            syntax_highlight: false,
            status: StatusLine::Hints,
            modal: None,
        };
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let backend = TestBackend::new(40, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        // header_height 2 (one status line + the blank separator) + status
        // height 1 leaves a 17-row list area; row 50 landing at its bottom
        // edge would be offset 34; centred is 50 - 17 / 2 = 42.
        assert_eq!(
            list_state.offset(),
            42,
            "the selection should land on the middle row"
        );
    }

    /// Scrolled deep into a file, the file's own heading is drawn over the
    /// list's top row. Control: the same buffer unscrolled shows it natively.
    #[test]
    fn a_scrolled_file_keeps_its_heading_on_the_top_row() {
        use wagit_domain::types::ChangeKind;
        let mut rows = vec![Node::File {
            path: "pinned.txt".into(),
            kind: ChangeKind::Modified,
            old_path: None,
            merge_status: None,
            foldable: true,
        }];
        rows.extend((0..80).map(|i| Node::DiffLine {
            path: "pinned.txt".into(),
            hunk_index: 0,
            kind: wagit_view::node::LineKind::Context,
            text: format!("body {i}"),
            old_lineno: Some(i + 1),
            new_lineno: Some(i + 1),
        }));
        let branch = branch();
        let theme = crate::theme::default_theme();
        let top_row = |selected: usize| {
            let view = View {
                margin: None,
                header: Header::Status(&branch),
                rows: &rows,
                selected: Some(selected),
                region: Vec::new(),
                refine_hunks: true,
                syntax_highlight: false,
                status: StatusLine::Hints,
                modal: None,
            };
            let mut list_state = ListState::default();
            let mut terminal = Terminal::new(TestBackend::new(40, 20)).unwrap();
            terminal
                .draw(|frame| {
                    render(frame, &view, &theme, &mut list_state);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            // list starts below the 2-row header
            (0..40)
                .map(|x| buffer[(x, 2)].symbol().to_string())
                .collect::<String>()
        };

        assert!(top_row(0).contains("pinned.txt"), "control: unscrolled");
        assert!(top_row(70).contains("pinned.txt"), "pinned while scrolled");
    }

    /// The right edge of the footer's own first line carries Emacs' `%p`
    /// (#154) - drawn as a percentage here because the same 100-row,
    /// offset-42 scroll the test above already established is neither at
    /// the top nor the bottom: `(42 * 100) / 100 == 42`.
    ///
    /// Read off the buffer's own cells at the footer's row, not merely
    /// `.contains("42%")` on the whole frame - a marker landing in the
    /// wrong place, or duplicated, would still satisfy a bare substring
    /// check.
    #[test]
    fn the_footer_carries_the_scroll_percentage_at_its_right_edge() {
        let rows: Vec<Node> = (0..100)
            .map(|i| Node::GraphLine {
                graph: format!("{i}").into(),
            })
            .collect();
        let branch = branch();
        let view = View {
            margin: None,
            header: Header::Status(&branch),
            rows: &rows,
            selected: Some(50),
            region: Vec::new(),
            refine_hunks: true,
            syntax_highlight: false,
            status: StatusLine::Hints,
            modal: None,
        };
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let (width, height) = (40, 20);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();

        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        // header_height 2 + list_area.height 17 puts the footer's own
        // first line at row 19, the frame's last - fixed here rather than
        // recomputed, since a layout change that moved it should be
        // visible as this test breaking, not silently adapting past it.
        let footer_row = height - 1;
        let buffer = terminal.backend().buffer();
        let text: String = (0..width)
            .map(|x| buffer[(x, footer_row)].symbol())
            .collect();
        assert!(
            text.trim_end().ends_with("42%"),
            "expected the marker flush to the right edge: {text:?}"
        );
    }

    /// The marker shows whatever the row's *other* job is doing - it is
    /// not folded into `status_lines` and so does not disappear behind an
    /// error message, the same way Emacs' mode-line is unaffected by
    /// whatever the echo area holds.
    #[test]
    fn the_scroll_marker_survives_an_error_message_on_the_same_row() {
        let rows: Vec<Node> = (0..100)
            .map(|i| Node::GraphLine {
                graph: format!("{i}").into(),
            })
            .collect();
        let branch = branch();
        let mut view = View {
            margin: None,
            header: Header::Status(&branch),
            rows: &rows,
            selected: Some(50),
            region: Vec::new(),
            refine_hunks: true,
            syntax_highlight: false,
            status: StatusLine::Hints,
            modal: None,
        };
        view.status = StatusLine::Error("git command failed: nothing to commit");
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let (width, height) = (40, 20);
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();

        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        let footer_row = height - 1;
        let buffer = terminal.backend().buffer();
        let text: String = (0..width)
            .map(|x| buffer[(x, footer_row)].symbol())
            .collect();
        assert!(
            text.starts_with("git command failed"),
            "the error still opens the line: {text:?}"
        );
        assert!(
            text.trim_end().ends_with("42%"),
            "and the marker still closes it: {text:?}"
        );
    }

    /// A row a region covers is drawn with
    /// `magit-section-heading-selection` (#125).
    ///
    /// Asserted on the **cell's own colour**, not on the text: the whole
    /// point of the face is that the row looks different, and a test that
    /// only checks the row is still there passes with the face dropped.
    /// This session already recorded a face mapping surviving three
    /// mutations because its test stopped at the row model.
    ///
    /// Only the region's rows carry it, never the ones between - magit's
    /// `magit-section-highlight-selection` overlays `start..content` per
    /// selected sibling, which is the heading line and not the body.
    #[test]
    fn a_row_the_region_covers_is_drawn_with_the_selection_face() {
        let file = |path: &str| Node::File {
            path: path.into(),
            kind: wagit_domain::types::ChangeKind::Modified,
            old_path: None,
            foldable: true,
            merge_status: None,
        };
        let rows = vec![file("a.txt"), file("b.txt")];
        let branch = branch();
        let theme = crate::theme::default_theme();
        let draw = |region: Vec<usize>| {
            let view = View {
                margin: None,
                header: Header::Status(&branch),
                rows: &rows,
                // Deliberately not the region's own rows: the cursor has a
                // style of its own, and this must not pass by borrowing it.
                selected: None,
                region,
                refine_hunks: true,
                syntax_highlight: false,
                status: StatusLine::Hints,
                modal: None,
            };
            let mut list_state = ListState::default();
            let mut terminal = Terminal::new(TestBackend::new(40, 12)).unwrap();
            terminal
                .draw(|frame| {
                    render(frame, &view, &theme, &mut list_state);
                })
                .unwrap();
            let buffer = terminal.backend().buffer().clone();
            // The row carrying `a.txt`, wherever the header put it.
            (0..12)
                .find_map(|y| {
                    let text: String = (0..40).map(|x| buffer[(x, y)].symbol()).collect();
                    text.contains("a.txt").then(|| buffer[(2, y)].style().fg)
                })
                .expect("a.txt is on screen")
        };

        assert_eq!(
            draw(vec![0, 1]),
            Some(theme.section_heading_selection),
            "a row the region covers wears the selection face"
        );
        assert_ne!(
            draw(Vec::new()),
            Some(theme.section_heading_selection),
            "and the same row without a region does not - otherwise the \
             assertion above holds however the face is wired"
        );
    }

    /// A diff line longer than the terminal is wide currently vanishes past
    /// the right edge with no way to bring the rest into view - reported as
    /// "in rev/diff buffer, line don't wrapped so i don't see the last
    /// chars of lines". `Row::DiffLine` hands its full text to one `Line`
    /// and `List` clips a `ListItem` to its area's width with no wrap, so
    /// nothing downstream ever sees the tail. This asserts the user's exact
    /// symptom - the line's tail is visible *somewhere* in the rendered
    /// frame - not a specific fix shape (wrap vs. horizontal pan), so it
    /// stays valid whichever shape is chosen. `selected` is set even though
    /// it isn't load-bearing for *this* failure (clipping happens to every
    /// row regardless of selection, confirmed by re-running with
    /// `selected: None`) - real Magit's own escape hatch is hscroll
    /// following point, which is inherently about the row point is on, so
    /// the eventual fix's test will care about it even though this one
    /// doesn't yet.
    #[test]
    fn a_long_diff_lines_tail_is_visible_when_it_is_the_selected_row() {
        let tail_marker = "TAIL_MARKER_END";
        let text = format!("{}{tail_marker}", "x".repeat(190));
        let rows = vec![Node::DiffLine {
            path: "src/main.rs".into(),
            hunk_index: 0,
            kind: LineKind::Context,
            text,
            old_lineno: Some(1),
            new_lineno: Some(1),
        }];
        let branch = branch();
        let view = View {
            margin: None,
            header: Header::Status(&branch),
            rows: &rows,
            selected: Some(0),
            region: Vec::new(),
            refine_hunks: true,
            syntax_highlight: false,
            status: StatusLine::Hints,
            modal: None,
        };
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let backend = TestBackend::new(40, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            rendered.contains(tail_marker),
            "the selected line's tail never became visible on a 40-column \
             frame:\n{rendered}"
        );
    }

    /// The fix is a horizontal pan keyed off *selection*, not a universal
    /// wrap - real Magit's own escape hatch (hscroll following point) is
    /// about where point is, and wagit reads "point is on this line" as
    /// "this row is selected". A long row's tail must therefore stay
    /// hidden while a *different* row is selected, and only appear once
    /// that row becomes the selection - the case the previous test alone
    /// can't tell apart from "every long row always wraps".
    #[test]
    fn a_long_rows_tail_only_appears_once_that_row_is_selected() {
        let tail_marker = "TAIL_MARKER_END";
        let rows = vec![
            Node::DiffLine {
                path: "src/main.rs".into(),
                hunk_index: 0,
                kind: LineKind::Context,
                text: "short".into(),
                old_lineno: Some(1),
                new_lineno: Some(1),
            },
            Node::DiffLine {
                path: "src/main.rs".into(),
                hunk_index: 0,
                kind: LineKind::Context,
                text: format!("{}{tail_marker}", "x".repeat(190)),
                old_lineno: Some(2),
                new_lineno: Some(2),
            },
        ];
        let branch = branch();
        let theme = crate::theme::default_theme();

        let rendered_with = |selected: usize| {
            let view = View {
                margin: None,
                header: Header::Status(&branch),
                rows: &rows,
                selected: Some(selected),
                region: Vec::new(),
                refine_hunks: true,
                syntax_highlight: false,
                status: StatusLine::Hints,
                modal: None,
            };
            let mut list_state = ListState::default();
            let backend = TestBackend::new(40, 20);
            let mut terminal = Terminal::new(backend).unwrap();
            terminal
                .draw(|frame| {
                    render(frame, &view, &theme, &mut list_state);
                })
                .unwrap();
            terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect::<String>()
        };

        assert!(
            !rendered_with(0).contains(tail_marker),
            "the long row's tail leaked into view while a different, short \
             row was selected - only the selected row should pan"
        );
        assert!(
            rendered_with(1).contains(tail_marker),
            "the long row's tail stayed hidden even once it was selected"
        );
    }

    /// The pan above works for ASCII, where one character is one display
    /// column. `view::hscroll_for_selection` measures how much to scroll
    /// with `Line::width()` (ratatui's own display-width measurement, wide
    /// via `unicode-width`), but `view::scroll_line` then consumes that
    /// amount as a *character* count. A row wide with CJK - two display
    /// columns per character - trips the mismatch: the same numeric
    /// `hscroll` value skips roughly twice as many display columns as it
    /// was computed for, so the pan over-scrolls straight past the tail it
    /// was supposed to bring into view.
    #[test]
    fn a_long_rows_tail_is_visible_when_wide_characters_precede_it() {
        let tail_marker = "TAIL_MARKER_END";
        let text = format!("{}{tail_marker}", "\u{4e2d}".repeat(100));
        let rows = vec![Node::DiffLine {
            path: "src/main.rs".into(),
            hunk_index: 0,
            kind: LineKind::Context,
            text,
            old_lineno: Some(1),
            new_lineno: Some(1),
        }];
        let branch = branch();
        let view = View {
            margin: None,
            header: Header::Status(&branch),
            rows: &rows,
            selected: Some(0),
            region: Vec::new(),
            refine_hunks: true,
            syntax_highlight: false,
            status: StatusLine::Hints,
            modal: None,
        };
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let backend = TestBackend::new(40, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        let rendered: String = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(
            rendered.contains(tail_marker),
            "the selected wide-character line's tail never became visible \
             on a 40-column frame:\n{rendered}"
        );
    }

    /// Reported: "when pick branch in `b b`, when typing narrows the
    /// results, the input area size will change too". The popup's height
    /// is `text.len() + 2` and it is anchored to the frame's *bottom* edge
    /// (`y: frame.area().height - height`), so as a typed query shrinks
    /// the match count the box shrinks with it - and the prompt/input row,
    /// drawn as the box's first two lines, visibly moves down a row every
    /// keystroke as the box's top edge follows. This asserts the user's
    /// exact symptom (the input row's on-screen position), not a specific
    /// fix shape.
    #[test]
    fn narrowing_a_pickers_matches_does_not_move_the_input_row() {
        use wagit_view::{CandidateList, ModalView};

        let branch = branch();
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let backend = TestBackend::new(40, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        let mut cursor_row_for =
            |terminal: &mut Terminal<TestBackend>, matches: Vec<&str>, typed: &str| {
                let mut view = view(Header::Status(&branch));
                view.modal = Some(ModalView::Input {
                    prompt: std::borrow::Cow::Borrowed("Checkout branch:"),
                    typed,
                    candidates: Some(CandidateList {
                        matches,
                        selected: 0,
                    }),
                });
                terminal
                    .draw(|frame| {
                        render(frame, &view, &theme, &mut list_state);
                    })
                    .unwrap();
                terminal.backend().cursor_position().y
            };

        let wide_row = cursor_row_for(
            &mut terminal,
            vec![
                "main",
                "feature/one",
                "feature/two",
                "feature/three",
                "feature/four",
            ],
            "f",
        );
        let narrow_row = cursor_row_for(&mut terminal, vec!["feature/one"], "feature/o");

        assert_eq!(
            wide_row, narrow_row,
            "the input row should stay on the same screen row regardless of \
             how many candidates currently match"
        );
    }

    /// The modal cursor's row is `modal_area.y + 2` - the top border plus
    /// the prompt line above the typed text - with no clamp of its own
    /// against the frame it is about to be drawn into. `modal_area.y`
    /// itself already shrinks correctly (`frame.area().height.saturating_
    /// sub(height)`), but at a small enough frame the popup's own height
    /// gets clamped to less than the two rows the offset assumes, and nudging
    /// two rows down from `modal_area.y` walks straight past the bottom
    /// of a frame that has no room for them. This reproduces it with a
    /// live `Terminal::resize` mid-session (confirms `Terminal::resize`
    /// against `TestBackend` is sufficient to drive this investigation, per
    /// the ticket's own first question - no PTY needed) rather than a
    /// terminal constructed small from the start, since that is the shape
    /// the ticket is actually asking about: a frame that shrinks *out from
    /// under* an already-open popup between frames.
    #[test]
    fn a_resize_to_a_tiny_frame_keeps_the_input_cursor_inside_it() {
        use ratatui::backend::Backend;
        use wagit_view::ModalView;

        let branch = branch();
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let backend = TestBackend::new(40, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        let mut view = view(Header::Status(&branch));
        view.modal = Some(ModalView::Input {
            prompt: std::borrow::Cow::Borrowed("New branch name:"),
            typed: "feature",
            candidates: None,
        });

        // Large frame first, so the popup is genuinely open and mid-session
        // when the shrink happens - not merely opened small.
        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        // `Terminal::resize` alone sets the *viewport* area, but for a
        // fullscreen viewport `Terminal::draw`'s own `autoresize` queries
        // the *backend*'s real size every call and resizes back to it on
        // any mismatch - so what actually simulates a live terminal
        // shrinking (a SIGWINCH) is resizing the backend itself, exactly
        // as `Terminal::autoresize`'s own doc comment describes.
        terminal.backend_mut().resize(40, 3);
        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        let cursor = terminal.backend_mut().get_cursor_position().unwrap();
        assert!(
            cursor.y < 3,
            "cursor row {} is outside a 3-row frame",
            cursor.y
        );
    }

    /// Reported as "in diff section, highlight line is gone, nowhere to
    /// know where i'm at": a diff row's background is already spoken for
    /// (add/remove), so the only per-row marker is `cursor_cell`'s single
    /// leading `>`, indistinguishable from its neighbours once a whole
    /// hunk shares one colour. The native terminal cursor costs no colour
    /// budget and needs no diff-specific case - it sits at the selected
    /// row's left edge in *any* buffer, the same way Emacs' own point is
    /// always a real cursor rather than a face. Compares two captured
    /// rows rather than hard-coding one, since the exact row depends on
    /// header height this test shouldn't have to recompute.
    #[test]
    fn the_native_cursor_tracks_the_selected_row_outside_any_modal() {
        let rows = vec![
            Node::DiffLine {
                path: "src/main.rs".into(),
                hunk_index: 0,
                kind: LineKind::Add,
                text: "one".into(),
                old_lineno: None,
                new_lineno: Some(1),
            },
            Node::DiffLine {
                path: "src/main.rs".into(),
                hunk_index: 0,
                kind: LineKind::Add,
                text: "two".into(),
                old_lineno: None,
                new_lineno: Some(2),
            },
            Node::DiffLine {
                path: "src/main.rs".into(),
                hunk_index: 0,
                kind: LineKind::Add,
                text: "three".into(),
                old_lineno: None,
                new_lineno: Some(3),
            },
        ];
        let branch = branch();
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let backend = TestBackend::new(40, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        let mut cursor_row_for = |terminal: &mut Terminal<TestBackend>, selected: usize| {
            let mut view = view(Header::Status(&branch));
            view.rows = &rows;
            view.selected = Some(selected);
            terminal
                .draw(|frame| {
                    render(frame, &view, &theme, &mut list_state);
                })
                .unwrap();
            assert!(
                terminal.backend().cursor_visible(),
                "point must be a visible native cursor outside any modal"
            );
            terminal.backend().cursor_position().y
        };

        let row_0 = cursor_row_for(&mut terminal, 0);
        let row_2 = cursor_row_for(&mut terminal, 2);

        assert_eq!(
            row_2,
            row_0 + 2,
            "moving point two rows down must move the real cursor two \
             screen rows down"
        );
    }

    /// A modal with no text field of its own (an action grid, a bare
    /// confirmation) takes neither branch - not the outline's cursor,
    /// which `model.modal.is_some()` steps around entirely, nor the
    /// text-field one, which has nothing to position onto. The terminal
    /// cursor must stay hidden rather than default to wherever the
    /// outline last put it, or a popup with no field of its own would
    /// show a cursor floating behind it.
    #[test]
    fn the_native_cursor_stays_hidden_behind_a_fieldless_modal() {
        use wagit_view::ModalView;

        let rows = vec![Node::DiffLine {
            path: "src/main.rs".into(),
            hunk_index: 0,
            kind: LineKind::Add,
            text: "one".into(),
            old_lineno: None,
            new_lineno: Some(1),
        }];
        let branch = branch();
        let theme = crate::theme::default_theme();
        let mut list_state = ListState::default();
        let backend = TestBackend::new(40, 20);
        let mut terminal = Terminal::new(backend).unwrap();

        let mut view = view(Header::Status(&branch));
        view.rows = &rows;
        view.selected = Some(0);
        view.modal = Some(ModalView::Confirm {
            prompt: std::borrow::Cow::Borrowed("Discard this hunk?"),
        });

        terminal
            .draw(|frame| {
                render(frame, &view, &theme, &mut list_state);
            })
            .unwrap();

        assert!(
            !terminal.backend().cursor_visible(),
            "a fieldless modal must not leave the outline's cursor showing \
             behind it"
        );
    }

    /// `ModalView::Confirm` shares the exact same border-drawing code as
    /// every other modal shape (the `Block` with `Borders::TOP` a few
    /// lines below `crate::modal_view::lines`'s own match, which a
    /// `Confirm` reaches through the identical `Some(text)` arm a
    /// `Transient`/`Input` popup does) - so it should already inherit the
    /// divider-visibility fix by construction, with nothing variant-
    /// specific to it. Confirmed rather than assumed: renders a real
    /// `Confirm` end to end and checks the actual drawn border cells carry
    /// `theme.border`'s colour, for every theme this crate ships.
    #[test]
    fn the_confirmation_modal_draws_its_border_in_the_themes_own_colour() {
        use wagit_view::ModalView;

        let branch = branch();
        for theme in [
            crate::theme::doom_one_theme(),
            crate::theme::magit_dark_theme(),
            crate::theme::solarized_dark_theme(),
            crate::theme::solarized_light_theme(),
        ] {
            let mut view = view(Header::Status(&branch));
            view.modal = Some(ModalView::Confirm {
                prompt: std::borrow::Cow::Borrowed("Discard this hunk? (y or n)"),
            });
            let backend = TestBackend::new(40, 20);
            let mut terminal = Terminal::new(backend).unwrap();
            let mut list_state = ListState::default();
            terminal
                .draw(|frame| {
                    render(frame, &view, &theme, &mut list_state);
                })
                .unwrap();

            let carries_border_colour = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .any(|cell| cell.symbol() == "─" && cell.fg == theme.border);
            assert!(
                carries_border_colour,
                "no cell drew the confirmation modal's top border in \
                 {theme:?}'s own border colour"
            );
        }
    }

    /// A broader sweep than the cursor test above: shrinking mid-session
    /// to genuinely extreme sizes - a single row, a single column, both at
    /// once - must not *panic*, across every modal shape a session can be
    /// in (none, a transient's switch/action grid, an open input step).
    /// Every `saturating_sub`/`.min()`/`.clamp()` in this file was written
    /// against one fixed `TestBackend` size throughout the rest of the
    /// suite; a transition the arithmetic wasn't exercised at is exactly
    /// where an underflow or an out-of-range `Layout` constraint would
    /// surface. Asserts only "did not panic" - the specific look of a
    /// 1-row popup is not a claim this ticket is making.
    #[test]
    fn resizing_to_extreme_sizes_does_not_panic_in_any_modal_shape() {
        use wagit_view::{ModalView, SwitchRow};

        let branch = branch();
        let theme = crate::theme::default_theme();

        let base_view = |modal| {
            let mut view = view(Header::Status(&branch));
            view.modal = modal;
            view
        };
        let modals = vec![
            None,
            Some(ModalView::Transient {
                title: "Test popup",
                switches: vec![SwitchRow {
                    group: "Arguments",
                    chord: "-a",
                    label: "A switch",
                    supported: true,
                    on: false,
                    value: None,
                }],
                groups: vec![(
                    "Actions".to_string(),
                    vec![("a", "Do a thing".to_string(), true)],
                )],
            }),
            Some(ModalView::Input {
                prompt: std::borrow::Cow::Borrowed("Prompt:"),
                typed: "typed text",
                candidates: None,
            }),
        ];

        for modal in modals {
            let view = base_view(modal);
            let backend = TestBackend::new(40, 20);
            let mut terminal = Terminal::new(backend).unwrap();
            let mut list_state = ListState::default();
            terminal
                .draw(|frame| {
                    render(frame, &view, &theme, &mut list_state);
                })
                .unwrap();

            for (width, height) in [(40, 1), (1, 20), (1, 1)] {
                terminal.backend_mut().resize(width, height);
                terminal
                    .draw(|frame| {
                        render(frame, &view, &theme, &mut list_state);
                    })
                    .unwrap();
            }
        }
    }
}
