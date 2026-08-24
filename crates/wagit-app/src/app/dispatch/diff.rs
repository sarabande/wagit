//! `d` (`Modal::Diff`) and `D` (`Modal::DiffRefresh`) - `magit-diff` and
//! `magit-diff-refresh`. Every `d` row is a *read*: the popup closes, the
//! read runs here rather than on a worker, and what comes back is a
//! buffer.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch_diff(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    let Some(Modal::Diff(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    let args = crate::diff_actions::args_from(t.options());
    app.modal = None;
    let query = app.diff_query(tag, answers)?;
    app.open_diff_buffer_with(query, args)
}

pub(super) fn dispatch_refresh(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag == crate::diff_refresh_actions::REFRESH_BUFFER {
        let Some(Modal::DiffRefresh(t)) = app.modal.as_ref() else {
            return Ok(());
        };
        let args = crate::diff_actions::args_from(t.options());
        let Some(query) = app.diff.as_ref().map(|d| d.query.clone()) else {
            app.modal = None;
            return Ok(());
        };
        app.modal = None;
        return app.open_diff_buffer_with(query, args);
    }
    if tag == crate::diff_refresh_actions::TOGGLE_REFINE {
        app.refine_hunks = !app.refine_hunks;
        app.modal = None;
        return Ok(());
    }
    super::unhandled("diff_refresh", tag)
}
