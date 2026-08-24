//! `b`, `magit-branch`, and `b`'s `C` / `f`/`F`'s `C` sub-popup
//! `magit-branch-configure` - `Branch`/`BranchConfigure` share
//! `branch_actions`' tags, so one handler serves both.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    // `u`: a pure toggle, not a cycle. Checked against the exact variant
    // first, ahead of the merged Branch|BranchConfigure lookups below,
    // because which popup to reopen once the "set" half's prompt answers
    // depends on which one `u` was pressed from - the merged lookups don't
    // otherwise care which variant is open.
    if tag == crate::branch_actions::TOGGLE_UPSTREAM {
        return match app.modal.as_ref() {
            Some(Modal::Branch(t)) => toggle_upstream(app, t.ctx.clone(), false),
            Some(Modal::BranchConfigure(t)) => toggle_upstream(app, t.ctx.clone(), true),
            _ => Ok(()),
        };
    }

    let (Some(Modal::Branch(t)) | Some(Modal::BranchConfigure(t))) = app.modal.as_ref() else {
        return Ok(());
    };

    // A branch cycling row, in either the top popup or `C`'s sub-popup -
    // `self.modal` stays untouched so the row re-reads fresh next time it
    // is pressed.
    if let Some((template, choices)) = crate::branch_actions::cycle_for(tag) {
        let variable = crate::branch_actions::variable_name(template, &t.ctx);
        let choices = choices.resolve(app.service.as_ref());
        let current = app.service.config_string(&variable);
        let next = super::next_cycle_choice(current.as_deref(), &choices);
        return app.service.config_set(&variable, next.as_deref(), false);
    }

    // `b`'s `C`: always re-prompts for which branch to configure - only
    // `Branch`'s own table can ever produce this tag.
    if tag == crate::branch_actions::OPEN_CONFIGURE {
        app.modal = None;
        let Some(branch) = answers.into_iter().next().filter(|b| !b.is_empty()) else {
            return Ok(());
        };
        app.modal = Some(Modal::branch_configure_transient(branch));
        return Ok(());
    }

    super::unhandled("branch", tag)
}

/// `u`'s dispatch handler, shared by both popups it appears in.
/// `is_configure` says which one to reopen once a prompted answer comes
/// back - see `App::pending_upstream`.
fn toggle_upstream(app: &mut App, branch: String, is_configure: bool) -> Result<(), GitError> {
    if wagit_domain::branch::has_upstream(app.service.as_ref(), &branch) {
        wagit_domain::branch::set_upstream(app.service.as_ref(), &branch, None)?;
        app.refresh()
        // `app.modal` untouched - every `magit--git-variable` row (this
        // one's own subclass included) stays open.
    } else {
        app.pending_upstream = Some((branch, is_configure));
        app.modal = Some(Modal::prompt(
            app.service.as_ref(),
            crate::branch_actions::UPSTREAM_STEPS,
            crate::dispatch_actions::SET_UPSTREAM,
        ));
        Ok(())
    }
}
