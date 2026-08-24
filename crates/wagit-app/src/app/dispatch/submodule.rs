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
    if tag != crate::submodule_actions::REMOVE {
        return super::unhandled("submodule", tag);
    }
    let Some(Modal::Submodule(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    let args = crate::submodule_actions::args_from(t.options());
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
            vec![module],
        ));
        return Ok(());
    }
    app.remove_submodule(&module, &args, false)
}
