//! `M`, `magit-remote`, and `C`'s `magit-remote-configure` sub-popup -
//! `Remote`/`RemoteConfigure` share `remote_actions`' tags, so one handler
//! serves both.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    let (Some(Modal::Remote(t)) | Some(Modal::RemoteConfigure(t))) = app.modal.as_ref() else {
        return Ok(());
    };

    // A Variables row writes and stays open - every `magit--git-variable`
    // is a transient *infix*, which transient.el keeps open
    // unconditionally. `self.modal` is left untouched, so the row re-reads
    // fresh (`config_string` is CLI-backed, not cached) the next time it
    // is pressed.
    if let Some((template, global)) = crate::remote_actions::variable_for(tag) {
        let variable = crate::remote_actions::variable_name(template, &t.ctx);
        let Some(value) = answers.first() else {
            return Ok(());
        };
        return app.service.config_set(
            &variable,
            (!value.is_empty()).then_some(value.as_str()),
            global,
        );
    }

    // A `magit--git-variable:choices` row: no editor, since one keypress
    // both answers and runs it.
    if let Some((template, choices, global)) = crate::remote_actions::cycle_for(tag) {
        let variable = crate::remote_actions::variable_name(template, &t.ctx);
        let current = app.service.config_string(&variable);
        let next = super::next_cycle_choice(current.as_deref(), choices);
        return app.service.config_set(&variable, next.as_deref(), global);
    }

    if tag == crate::remote_actions::PRUNE_REFSPECS {
        app.modal = None;
        let Some(remote) = answers.into_iter().next().filter(|name| !name.is_empty()) else {
            return Ok(());
        };
        return app.begin_prune_refspecs(remote);
    }

    if tag == crate::remote_actions::UPDATE_DEFAULT_BRANCH {
        return super::default_branch::dispatch(app);
    }

    // `C`: always re-prompts for which remote to configure, then opens the
    // same six rows in their own sub-popup - see `remote_actions`' module
    // docs for why the ambient scope isn't reused even when opened from
    // inside `magit-remote`. Only `Remote`'s own table can ever produce
    // this tag - `RemoteConfigure`'s `CONFIGURE_ACTIONS` never reuses it,
    // the same non-collision `branch.rs`'s identical shared-handler split
    // relies on for `OPEN_CONFIGURE`.
    if tag == crate::remote_actions::OPEN_CONFIGURE {
        app.modal = None;
        let Some(remote) = answers.into_iter().next().filter(|r| !r.is_empty()) else {
            return Ok(());
        };
        app.modal = Some(Modal::remote_configure_transient(Some(remote)));
        return Ok(());
    }

    super::unhandled("remote", tag)
}
