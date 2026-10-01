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
    // `s`/`S`, `magit--branch-spinoff`. The message it can hand back is
    // the reason these are dispatched rather than run: a dirty worktree
    // turns a spin-out into a spin-off, and this is the only thing that
    // says so.
    if tag == crate::branch_actions::SPINOFF || tag == crate::branch_actions::SPINOUT {
        app.modal = None;
        let Some(name) = answers.first().filter(|name| !name.is_empty()) else {
            return Ok(());
        };
        let note = wagit_domain::branch::spinoff(
            app.service.as_ref(),
            name,
            tag == crate::branch_actions::SPINOFF,
        )?;
        if let Some(note) = note {
            app.status = crate::app::Status::Message(note.to_string());
        }
        return app.refresh();
    }

    if tag == crate::branch_actions::UPDATE_DEFAULT_BRANCH {
        return super::default_branch::dispatch(app);
    }
    if tag == crate::branch_actions::TOGGLE_UPSTREAM {
        return match app.modal.as_ref() {
            Some(Modal::Branch(t)) => toggle_upstream(app, t.ctx.branch.clone(), false),
            Some(Modal::BranchConfigure(t)) => toggle_upstream(app, t.ctx.branch.clone(), true),
            _ => Ok(()),
        };
    }

    if tag == crate::branch_actions::CHECKOUT_LOCAL {
        return checkout_local(app, answers);
    }

    if tag == crate::branch_actions::DELETE {
        return delete(app, answers);
    }

    let (Some(Modal::Branch(t)) | Some(Modal::BranchConfigure(t))) = app.modal.as_ref() else {
        return Ok(());
    };

    // A branch cycling row, in either the top popup or `C`'s sub-popup -
    // `self.modal` stays untouched so the row re-reads fresh next time it
    // is pressed.
    if let Some((template, choices)) = crate::branch_actions::cycle_for(tag) {
        let variable = crate::branch_actions::variable_name(template, &t.ctx.branch);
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
        app.open_sub_transient(Modal::branch_configure_transient(branch));
        return Ok(());
    }

    super::unhandled("branch", tag)
}

/// `b l`, `magit-branch-checkout`: one answer, three commands.
///
/// The popup closes first in every arm - this row runs a checkout rather
/// than editing a variable, so it is one of the rows magit's own transient
/// exits after.
fn checkout_local(app: &mut App, answers: Vec<String>) -> Result<(), GitError> {
    use wagit_domain::branch::CheckoutChoice;

    app.modal = None;
    // An empty answer is one `magit-completing-read` returns as nil, and
    // every other stepped row here treats that as "never mind" rather than
    // handing git an empty branch name.
    let Some(answer) = answers.into_iter().next().filter(|a| !a.is_empty()) else {
        return Ok(());
    };
    match wagit_domain::branch::checkout_lists(app.service.as_ref()).classify(&answer) {
        CheckoutChoice::Existing(branch) => {
            wagit_domain::branch::do_checkout(app.service.as_ref(), &branch)?;
            app.refresh()
        }
        CheckoutChoice::Tracking {
            branch,
            start_point,
        } => {
            wagit_domain::branch::checkout_new(app.service.as_ref(), &branch, &start_point)?;
            app.refresh()
        }
        // The third arm reads a starting point first, which is a second
        // question rather than a second step - see `CHECKOUT_START_POINT_STEPS`.
        CheckoutChoice::New(name) => {
            app.modal = Some(Modal::prompt(
                app.service.as_ref(),
                crate::branch_actions::CHECKOUT_START_POINT_STEPS,
                crate::dispatch_actions::CHECKOUT_START_POINT,
                crate::modal::PromptCtx::NewBranch(name),
            ));
            Ok(())
        }
    }
}

/// `u`'s dispatch handler, shared by both popups it appears in.
/// `is_configure` says which one to reopen once a prompted answer comes
/// back - see [`crate::modal::PromptCtx::Upstream`].
fn toggle_upstream(app: &mut App, branch: String, is_configure: bool) -> Result<(), GitError> {
    if wagit_domain::branch::has_upstream(app.service.as_ref(), &branch) {
        wagit_domain::branch::set_upstream(app.service.as_ref(), &branch, None)?;
        app.refresh()
        // `app.modal` untouched - every `magit--git-variable` row (this
        // one's own subclass included) stays open.
    } else {
        // `magit-read-upstream-branch` offers every branch but the one it
        // is asked about. That branch rides on the modal now, so
        // `UPSTREAM_STEPS`' own `items` does the excluding - magit's
        // `(delete branch ...)` where it belongs, rather than a general
        // EXCLUDE facility in the engine serving this one caller.
        app.modal = Some(Modal::prompt(
            app.service.as_ref(),
            crate::branch_actions::UPSTREAM_STEPS,
            crate::dispatch_actions::SET_UPSTREAM,
            crate::modal::PromptCtx::Upstream {
                branch,
                is_configure,
            },
        ));
        Ok(())
    }
}

/// `k`, `magit-branch-delete` - the reader's own two questions
/// (magit-branch.el:626), which is why the row hands its answer back.
///
/// ```elisp
/// (let ((branches (magit-region-values 'branch t)))
///   (if (length> branches 1)
///       (magit-confirm t nil "Delete %d branches" nil branches)
///     (setq branches (list (magit-read-branch-prefer-other "Delete branch")))))
/// ```
///
/// The set question, then the unmerged one in [`delete_unmerged_check`].
/// A region is never one row, so "non-empty" is `(length> branches 1)`.
fn delete(app: &mut App, answers: Vec<String>) -> Result<(), GitError> {
    let region = match app.modal.as_ref() {
        Some(Modal::Branch(t)) => t.ctx.region.clone(),
        _ => Vec::new(),
    };
    app.modal = None;
    if region.is_empty() {
        let Some(name) = answers.into_iter().next().filter(|n| !n.is_empty()) else {
            return Ok(());
        };
        return delete_unmerged_check(app, vec![name]);
    }
    let prompt = format!(
        "{}\n\nDelete {} branches? (y or n)",
        region.join("\n"),
        region.len()
    );
    app.modal = Some(Modal::confirm_tagged(
        prompt,
        crate::dispatch_actions::DELETE_BRANCHES,
        region,
    ));
    Ok(())
}

/// The `cond-let` that follows the set question (magit-branch.el:634).
///
/// ```elisp
/// [[unmerged (seq-remove #'magit-branch-merged-p branches)]]
/// ((magit-confirm 'delete-unmerged-branch
///    "Delete unmerged branch %s" "Delete %d unmerged branches" 'noabort unmerged)
///  (setq force branches))
/// ((setq branches (cl-set-difference branches unmerged :test #'equal)))
/// ((user-error "Abort"))
/// ```
///
/// So the question is about **forcing**, not about the command: `y` sends
/// the whole set through `git branch -D`, and `n` narrows it to the merged
/// ones and deletes those with `-d`. With nothing merged left, magit's own
/// third clause aborts - `n` is simply not offered here, since a declined
/// confirmation cancels in wagit everywhere and reproducing magit's
/// `user-error "Abort"` in this one place would be its own divergence.
///
/// `magit-confirm` with an **empty** item list and `'noabort` returns nil
/// without asking anything, which is the no-unmerged-branches path: the
/// next clause narrows the set to itself and the delete runs unforced.
pub(super) fn delete_unmerged_check(app: &mut App, branches: Vec<String>) -> Result<(), GitError> {
    use crate::modal::{Answer, PendingAction};

    let unmerged: Vec<String> = branches
        .iter()
        .filter(|branch| !wagit_domain::branch::merged(app.service.as_ref(), branch))
        .cloned()
        .collect();
    if unmerged.is_empty() {
        wagit_domain::branch::delete(app.service.as_ref(), &branches, false)?;
        return app.refresh();
    }
    let prompt = match unmerged.as_slice() {
        [one] => format!("Delete unmerged branch {one}? (y or n)"),
        many => format!(
            "{}\n\nDelete {} unmerged branches? (y or n)",
            many.join("\n"),
            many.len()
        ),
    };
    let merged: Vec<String> = branches
        .iter()
        .filter(|branch| !unmerged.contains(branch))
        .cloned()
        .collect();
    let mut choices = vec![(
        'y',
        Answer::Run(PendingAction::DeleteBranches {
            names: branches,
            force: true,
        }),
    )];
    if !merged.is_empty() {
        choices.push((
            'n',
            Answer::Run(PendingAction::DeleteBranches {
                names: merged,
                force: false,
            }),
        ));
    }
    app.modal = Some(Modal::Confirm { prompt, choices });
    Ok(())
}
