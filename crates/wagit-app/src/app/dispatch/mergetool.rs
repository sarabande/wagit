//! `magit-git-mergetool`'s `["Settings"]` group - the sub-popup `! m`
//! opens under a prefix argument, and the invocation both it and the
//! plain row reach.
//!
//! Six of its seven rows write git configuration rather than passing an
//! argument along, which is why most of this file is config reads and
//! writes rather than a job. Only `-t --tool=` reaches the command line.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    let Some(Modal::Mergetool(t)) = app.modal.as_ref() else {
        return Ok(());
    };

    // `magit--git-variable:boolean`, which is `:choices ("true" "false")` -
    // one keypress both answers and runs it, so the popup stays open as
    // every infix does.
    if let Some((variable, choices)) = crate::mergetool_actions::cycle_for(tag) {
        // **`--bool`, not a plain read.** `magit--git-variable:boolean`'s
        // `transient-init-value` normalises through it, so a hand-written
        // `yes` comes back `true`. Reading it raw would leave `yes` in
        // neither choice, the cycle would miss, and the *next* keypress
        // would unset a variable the user had set.
        let current = app.service.config_bool_global(variable);
        let next = super::next_cycle_choice(current.as_deref(), choices);
        // `:global t` on every row here, so the read above is `--global`
        // too: the ordinary read consults the whole cascade and would show
        // a repository-local value about to be replaced globally.
        return app.service.config_set(variable, next.as_deref(), true);
    }

    // The two `magit--git-variable` rows, once the tool is chosen. An
    // empty answer unsets, as an empty transient argument does.
    if let Some(variable) = crate::mergetool_actions::variable_for(tag) {
        let value = answers.first().filter(|v| !v.is_empty()).cloned();
        app.service.config_set(variable, value.as_deref(), true)?;
        // Reopened rather than never left: this popup carries no switches
        // whose state a rebuild could lose, the same argument `u`'s own
        // reopen makes.
        app.modal = Some(Modal::mergetool_transient());
        return Ok(());
    }

    if tag == crate::mergetool_actions::INVOKE {
        let tool = crate::mergetool_actions::tool_from(t.options());
        app.modal = None;
        return app.read_file_then_mergetool(tool);
    }

    super::unhandled("mergetool", tag)
}
