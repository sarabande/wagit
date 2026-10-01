//! The merge popup's two handing-back rows, `a` Absorb and `d` Dissolve.
//!
//! Both hand back rather than running because `magit--merge-absorb` opens
//! with a `yes-or-no-p` when the branch being absorbed is the main branch,
//! and a `TransientAction` cannot open a modal.
//!
//! **Where the question sits differs between the two, and follows magit.**
//! Absorb asks before anything runs. Dissolve checks the target out
//! *first* and asks afterwards - `magit-merge-dissolve` runs `checkout`
//! and only then enters `magit--merge-absorb`, so answering no there
//! leaves you standing on the target branch rather than where you began.
//! That is also why dissolve refreshes before it asks: the question names
//! the branch being merged away, and the buffer behind it would otherwise
//! still describe the branch you were on before the checkout.

use super::App;
use crate::modal::{Modal, PendingAction};
use wagit_domain::GitError;
use wagit_domain::merge::Dissolving;

/// The popup's arguments, read at the moment the row runs - the question
/// is asked in between, so they have to be carried rather than re-read.
struct Args {
    ff_only: bool,
    no_ff: bool,
    strategy: Option<String>,
}

fn args_of(app: &App) -> Args {
    let Some(Modal::Merge(t)) = app.modal.as_ref() else {
        debug_assert!(false, "the merge popup dispatched without being open");
        return Args {
            ff_only: false,
            no_ff: false,
            strategy: None,
        };
    };
    let switches = crate::merge_actions::switches_from(t.options());
    Args {
        ff_only: switches.ff_only,
        no_ff: switches.no_ff,
        strategy: switches.strategy.map(str::to_string),
    }
}

fn absorbing(branch: String, args: Args) -> PendingAction {
    PendingAction::AbsorbBranch {
        branch,
        ff_only: args.ff_only,
        no_ff: args.no_ff,
        strategy: args.strategy,
    }
}

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    // Whether the answer is one of the offered branches is the step's own
    // business now: `ABSORB_STEPS`/`DISSOLVE_STEPS` declare
    // `magit-read-other-local-branch`'s REQUIRE-MATCH `t`, so an answer
    // that reaches here matched a candidate.
    let Some(branch) = answers.into_iter().next() else {
        return Ok(());
    };
    // `magit-merge-preview` runs nothing and reads no arguments - its
    // buffer's own are `("--no-ext-diff")`, not the popup's.
    if tag == crate::merge_actions::PREVIEW {
        app.modal = None;
        if branch.is_empty() {
            return Ok(());
        }
        return app.open_diff_buffer(crate::diff_buffer::DiffQuery::MergePreview { rev: branch });
    }
    let args = args_of(app);
    match tag {
        crate::merge_actions::ABSORB => guard(app, &branch.clone(), absorbing(branch, args)),
        crate::merge_actions::DISSOLVE => {
            app.modal = None;
            // The checkout happens here, before any question - magit's own
            // order, and the reason the `yes-or-no-p` below can leave you
            // on the target branch. Refresh straight after it, so both the
            // buffer behind the question and the one left when the answer
            // is no describe the branch actually checked out. The `Err`
            // arm does not refresh: `App::handle_key` already does that on
            // every error, and a second refresh here could replace git's
            // complaint with the refresh's own.
            let next = wagit_domain::merge::dissolve_checkout(app.service.as_ref(), &branch)?;
            app.refresh()?;
            match next {
                Dissolving::Absorb(was_on) => guard(app, &was_on.clone(), absorbing(was_on, args)),
                // Detached: there is no branch to unset a push-remote for
                // or delete, so magit merges the commit HEAD was on and
                // stops there.
                Dissolving::MergeDetached(head) => {
                    let result = wagit_domain::merge::merge_detached(
                        app.service.as_ref(),
                        &head,
                        wagit_domain::merge::Switches {
                            ff_only: args.ff_only,
                            no_ff: args.no_ff,
                            strategy: args.strategy.as_deref(),
                        },
                    );
                    // `let _`, not `?`: `result` may already carry git's
                    // own complaint (a conflicting merge), and a failing
                    // refresh must not replace it. `handle_key` refreshes
                    // on every `Err` anyway - this is the house shape,
                    // shared with `job_finished`.
                    let _ = app.refresh();
                    result
                }
            }
        }
        _ => super::unhandled("merge", tag),
    }
}

/// `magit--merge-absorb`'s opening `yes-or-no-p`, which fires only when the
/// branch about to be absorbed is the repository's main branch - merging it
/// away is nearly always a mistake. Any other branch runs unguarded.
///
/// The unguarded path refreshes here because it runs the action itself:
/// `Outcome::Dispatch` is the one arm `handle_modal_key` does not refresh
/// after, unlike the `Outcome::Done` a confirmed action comes back through.
fn guard(app: &mut App, absorbed: &str, pending: PendingAction) -> Result<(), GitError> {
    if wagit_domain::merge::absorb_needs_confirmation(app.service.as_ref(), absorbed) {
        app.modal = Some(Modal::confirm(
            format!("Do you really want to merge `{absorbed}' into another branch? (y or n)"),
            pending,
        ));
        return Ok(());
    }
    app.modal = None;
    let result = pending.run(app.service.as_ref());
    // `let _`, not `?` - see the note on the detached arm above.
    let _ = app.refresh();
    result
}
