//! `magit-margin-settings`' four rows (#159).
//!
//! Each of the three margin suffixes mutates the buffer-local
//! `magit--right-margin-config` and then calls `magit-set-buffer-margins`
//! - so the row edits *whichever buffer the popup was opened over*, and
//!   wagit's equivalent of the redisplay half is free, the margin being
//!   resolved from that state on every frame.
//!
//! All three are `:transient t`, so none of them closes the popup: these
//! arms return without touching `app.modal`.

use super::unhandled;
use crate::app::App;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag == crate::margin_actions::TOGGLE_VISIBILITY
        || tag == crate::margin_actions::CYCLE_STYLE
        || tag == crate::margin_actions::TOGGLE_DETAILS
    {
        // `magit-toggle-margin` and its two siblings open with
        // `(unless (magit--right-margin-option) (user-error "Magit margin
        // isn't supported in this buffer"))`. That refusal is unreachable
        // here rather than merely unimplemented: `L` opens this popup
        // only in the four buffers whose mode map overrides `L`, and
        // `magit--right-margin-option` answers for every one of them. A
        // buffer with no margin never gets a popup to press a row in.
        let buffer = app.buffer();
        let Some(margin) = app.active_margin_mut() else {
            return Ok(());
        };
        if tag == crate::margin_actions::TOGGLE_VISIBILITY {
            margin.toggle_visible();
        } else if tag == crate::margin_actions::CYCLE_STYLE {
            margin.cycle_style();
        } else {
            margin.toggle_details();
        }
        // The refs buffer is the one buffer here whose rows don't already
        // carry what the margin needs: `list_refs` reads a ref's
        // committer/date only `(when (magit--right-margin-active) ...)`
        // (#167), where the other three (reflog/stashes/cherry) always
        // carry an author and date and only decide whether to *draw*
        // them. So this is the one case where flipping the flag alone
        // would leave the columns reserved and blank until some other
        // keypress happened to re-read the buffer.
        if buffer == crate::app::Buffer::Refs {
            app.refresh_buffer(crate::app::Buffer::Refs)?;
        }
        return Ok(());
    }
    if tag == crate::margin_actions::CHANGE_VERBOSITY {
        // `:transient nil` (magit-refs.el:419), alone among the four -
        // so this *replaces* the popup rather than leaving it up, which
        // is what opening a confirmation does here anyway. The command is
        // shared with the `y` popup's `r` row rather than written twice.
        app.open_refs_verbosity();
        return Ok(());
    }
    unhandled("margin_settings", tag)
}
