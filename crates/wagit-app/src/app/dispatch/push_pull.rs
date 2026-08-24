//! `f`/`F`'s `C` (`magit-fetch`/`magit-pull`'s `magit-branch-configure`
//! entry point - never re-prompts, unlike `b`'s own `C`) and the pull
//! popup's own `r` cycling row.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    if matches!(app.modal, Some(Modal::Fetch(_)))
        && tag == crate::fetch_actions::OPEN_BRANCH_CONFIGURE
    {
        app.modal = Some(Modal::branch_configure_transient(
            app.snapshot.branch.name.clone(),
        ));
        return Ok(());
    }
    if matches!(app.modal, Some(Modal::Pull(_))) {
        if tag == crate::pull_actions::OPEN_BRANCH_CONFIGURE {
            app.modal = Some(Modal::branch_configure_transient(
                app.snapshot.branch.name.clone(),
            ));
            return Ok(());
        }
        // The identical cycling row the branch popup's `r` is, resolved
        // against the checked-out branch directly rather than through
        // `Ctx` (this popup's is `()`) - reuses `branch_actions::cycle_for`
        // rather than a second copy of the same template/choices.
        if tag == crate::pull_actions::CYCLE_BRANCH_REBASE {
            let Some((template, choices)) =
                crate::branch_actions::cycle_for(crate::branch_actions::CYCLE_REBASE)
            else {
                return Ok(());
            };
            let variable =
                crate::branch_actions::variable_name(template, &app.snapshot.branch.name);
            let choices = choices.resolve(app.service.as_ref());
            let current = app.service.config_string(&variable);
            let next = super::next_cycle_choice(current.as_deref(), &choices);
            return app.service.config_set(&variable, next.as_deref(), false);
        }
    }
    super::unhandled("push_pull", tag)
}
