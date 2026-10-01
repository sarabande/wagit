//! `o`'s `k` - magit's own procedure rather than one command: a module with
//! uncommitted changes is refused outright, and only `--force` offers to
//! stash and remove it anyway. The confirmation this can open (`--force`
//! path) answers back through `Modal::Confirm`, so its own handling lives
//! in `prompt_confirm`, not here.

use super::App;
use crate::app::Status;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    // Before the target is resolved, because this row has none:
    // `magit-list-submodules` takes no argument. Closes the popup, the
    // same shape the stash popup's own `l` (`LIST_STASHES`) already uses.
    if tag == crate::submodule_actions::LIST {
        app.modal = None;
        return app.open_submodule_list_buffer();
    }
    if tag != crate::submodule_actions::REMOVE {
        return super::unhandled("submodule", tag);
    }
    let Some(Modal::Submodule(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    let args = crate::submodule_actions::args_from(t.options());
    // `magit-submodule-remove`'s interactive spec takes `trash-gitdirs`
    // from `current-prefix-arg` (magit-submodule.el:384). The row reads a
    // module first, so it is the *step sequence's* prefix, not this
    // keypress's - see `Transient::steps_prefix`.
    let trash = t.steps_prefix();
    app.modal = None;
    let Some(module) = answers.first().filter(|m| !m.is_empty()).cloned() else {
        return Ok(());
    };
    if app.service.submodule_is_dirty(&module) {
        if !args.force {
            app.status = Status::Message(format!(
                "Omitting module {module}, it has uncommitted changes"
            ));
            return Ok(());
        }
        app.modal = Some(Modal::confirm_tagged(
            format!("Remove dirty module {module}? (y or n)"),
            crate::dispatch_actions::CONFIRM_REMOVE_MODULE,
            // The prefix travels with the answer: the `--force` path asks
            // a question of its own first, and by the time it is answered
            // the flag is long spent.
            vec![module, trash.to_string()],
        ));
        return Ok(());
    }
    app.remove_submodule(&module, &args, false, trash)
}
