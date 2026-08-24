//! `Modal::Prompt`/`Modal::Confirm` are shared infrastructure - a bare
//! prompt or confirmation with nothing of its own behind it - reused by
//! several unrelated commands (`I`, `x`, `R`, branch `u`'s "set" half,
//! `W s`, and the confirmations `I`/`y r`/`o k --force` open). The variant
//! alone never says which command is answering, only the tag does, so
//! this is one flat table keyed by tag rather than a per-popup handler.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    use crate::dispatch_actions::{
        CONFIRM_INIT, CONFIRM_REMOVE_MODULE, OPEN_CHERRY, OPEN_INIT, RENAME_FILE, RESET_QUICKLY,
        SAVE_PATCH, SET_UPSTREAM,
    };

    if tag == OPEN_CHERRY {
        app.modal = None;
        let (Some(head), Some(upstream)) = (answers.first(), answers.get(1)) else {
            return Ok(());
        };
        if head.is_empty() || upstream.is_empty() {
            return Ok(());
        }
        return app.open_cherry_buffer(head, upstream);
    }

    if tag == OPEN_INIT {
        app.modal = None;
        let Some(directory) = answers.first().filter(|d| !d.is_empty()).cloned() else {
            return Ok(());
        };
        return app.init_repository(directory);
    }

    if tag == RESET_QUICKLY {
        app.modal = None;
        let Some(target) = answers.first().filter(|t| !t.is_empty()).cloned() else {
            return Ok(());
        };
        wagit_domain::reset::mixed(app.service.as_ref(), &target)?;
        return app.refresh();
    }

    if tag == RENAME_FILE {
        app.modal = None;
        let (Some(from), Some(to)) = (app.pending_rename.take(), answers.first().cloned()) else {
            return Ok(());
        };
        if to.is_empty() {
            return Ok(());
        }
        app.service.rename_file(&from, &to)?;
        return app.refresh();
    }

    // `u`'s "set" half answered: which popup to reopen afterwards (`b`
    // itself, or `C`'s sub-popup) travelled in `pending_upstream` since
    // `Modal::Prompt` is `Ctx`-less.
    if tag == SET_UPSTREAM {
        app.modal = None;
        let (Some((branch, is_configure)), Some(upstream)) = (
            app.pending_upstream.take(),
            answers.into_iter().next().filter(|u| !u.is_empty()),
        ) else {
            return Ok(());
        };
        // Reopen the origin popup *before* the fallible write, not after -
        // every other row in it leaves the popup exactly as it was on a
        // failed git command, matching real Magit's own
        // `magit-call-git`-backed writes never closing the transient.
        app.modal = Some(if is_configure {
            Modal::branch_configure_transient(branch.clone())
        } else {
            Modal::branch_transient(&branch)
        });
        wagit_domain::branch::set_upstream(app.service.as_ref(), &branch, Some(&upstream))?;
        return app.refresh();
    }

    if tag == SAVE_PATCH {
        app.modal = None;
        let Some(file) = answers.first().filter(|f| !f.is_empty()).cloned() else {
            return Ok(());
        };
        let Some(source) = app.patch_source() else {
            return Ok(());
        };
        let context = app.diff.as_ref().map(|d| d.args.context).unwrap_or(3);
        return app.service.write_patch(&source, context, &file);
    }

    if tag == CONFIRM_INIT {
        app.modal = None;
        let Some(directory) = answers.first().cloned() else {
            return Ok(());
        };
        app.service.init_repository(&directory)?;
        app.pending_reopen = Some(std::path::PathBuf::from(directory));
        return Ok(());
    }

    // `r`'s own answer, from the refs-buffer verbosity prompt.
    if let Some(counts) = crate::show_refs_actions::count_for(tag) {
        app.modal = None;
        return app.set_ref_counts(counts);
    }

    if tag == CONFIRM_REMOVE_MODULE {
        app.modal = None;
        let Some(module) = answers.first().cloned() else {
            return Ok(());
        };
        // The confirmation only ever appears with `--force` on.
        let args = wagit_domain::types::SubmoduleArgs {
            force: true,
            ..Default::default()
        };
        return app.remove_submodule(&module, &args, true);
    }

    super::unhandled("prompt_confirm", tag)
}
