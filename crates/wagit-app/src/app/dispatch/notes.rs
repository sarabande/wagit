//! `T`, `magit-notes`.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    // A Configure row writes and stays open, for the same reason a remote
    // Variables row does.
    if let Some((name, global)) = crate::notes_actions::variable_for(tag) {
        let Some(value) = answers.first() else {
            return Ok(());
        };
        return app
            .service
            .config_set(name, (!value.is_empty()).then_some(value.as_str()), global);
    }

    // `p` is the one notes row that ends by changing what is on screen:
    // magit shows the process buffer for a dry run, that being where the
    // report goes.
    if tag == crate::notes_actions::PRUNE {
        let Some(Modal::Notes(t)) = app.modal.as_ref() else {
            return Ok(());
        };
        let args = crate::notes_actions::args_from(t.options());
        app.modal = None;
        app.service.notes_prune(&args)?;
        if args.dry_run {
            app.open_process_buffer();
        }
        return Ok(());
    }

    super::unhandled("notes", tag)
}
