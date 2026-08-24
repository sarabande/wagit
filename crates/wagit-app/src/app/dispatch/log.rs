//! `L`, `magit-log-refresh` (`Modal::LogRefresh`) and `l`, `magit-log`
//! (`Modal::LogMenu`'s own `g`/refresh row). The margin rows are
//! `:transient t` in magit - they change the buffer and leave the popup
//! open, unlike everything else here.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch_refresh(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag == crate::log_actions::TOGGLE_MARGIN || tag == crate::log_actions::TOGGLE_MARGIN_DETAILS
    {
        let log = app.log_mut();
        if tag == crate::log_actions::TOGGLE_MARGIN {
            log.margin_visible = !log.margin_visible;
        } else {
            log.margin_details = !log.margin_details;
        }
        return Ok(());
    }
    if tag == crate::log_actions::REFRESH_BUFFER {
        let Some(Modal::LogRefresh(t)) = app.modal.as_ref() else {
            return Ok(());
        };
        let args = crate::log_actions::args_from(t.options());
        app.modal = None;
        return app.open_log_with(args);
    }
    super::unhandled("log_refresh", tag)
}

pub(super) fn dispatch_menu(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag != crate::log_actions::OPEN_LOG {
        return super::unhandled("log_menu", tag);
    }
    let Some(Modal::LogMenu(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    // Read before closing: the switches *are* the buffer's arguments, so
    // they have to survive the popup.
    let args = crate::log_actions::args_from(t.options());
    app.modal = None;
    app.open_log_with(args)
}
