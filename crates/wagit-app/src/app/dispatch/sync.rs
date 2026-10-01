//! `f`/`F`/`P`'s `C` (`magit-fetch`/`magit-pull`/`magit-push`'s
//! `magit-branch-configure` entry point - never re-prompts, unlike `b`'s
//! own `C`) and the pull popup's own `r` cycling row.
//!
//! **One function per popup**, because a tag only means something relative
//! to the table that issued it and these three popups have three tables.
//! The reason lives once, on `dispatch_from_modal` in this module's parent;
//! this file used to be the one exception to it.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

/// `magit-branch-configure` reached from any popup that is not
/// `magit-branch`: its `interactive` spec reuses the ambient branch when
/// `transient-current-command` is something else, so there is no picker in
/// front of it. One clause of magit's, so it is written once here rather
/// than three times in the handlers below.
fn open_branch_configure(app: &mut App) -> Result<(), GitError> {
    app.open_sub_transient(Modal::branch_configure_transient(
        app.snapshot.branch.name.clone(),
    ));
    Ok(())
}

/// `P C`.
pub(super) fn dispatch_push(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag == crate::push_actions::OPEN_BRANCH_CONFIGURE {
        return open_branch_configure(app);
    }
    super::unhandled("push", tag)
}

/// `f C`.
pub(super) fn dispatch_fetch(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag == crate::fetch_actions::OPEN_BRANCH_CONFIGURE {
        return open_branch_configure(app);
    }
    super::unhandled("fetch", tag)
}

/// `F C` and `F r`.
pub(super) fn dispatch_pull(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag == crate::pull_actions::OPEN_BRANCH_CONFIGURE {
        return open_branch_configure(app);
    }
    // The identical cycling row the branch popup's `r` is, resolved
    // against the checked-out branch directly rather than through `Ctx`
    // (this popup's is `()`) - reuses `branch_actions::cycle_for` rather
    // than a second copy of the same template/choices.
    if tag == crate::pull_actions::CYCLE_BRANCH_REBASE {
        let Some((template, choices)) =
            crate::branch_actions::cycle_for(crate::branch_actions::CYCLE_REBASE)
        else {
            return Ok(());
        };
        let variable = crate::branch_actions::variable_name(template, &app.snapshot.branch.name);
        let choices = choices.resolve(app.service.as_ref());
        let current = app.service.config_string(&variable);
        let next = super::next_cycle_choice(current.as_deref(), &choices);
        return app.service.config_set(&variable, next.as_deref(), false);
    }
    super::unhandled("pull", tag)
}
