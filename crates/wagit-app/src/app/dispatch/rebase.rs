//! `r i`/`r m`/`r w`/`r k` - the session's half of
//! `magit-rebase-interactive-1`.
//!
//! The rows hand back rather than running because the function has two
//! questions to ask *after* the commit is known and before git is run,
//! and a worker has no screen to ask them on:
//!
//! ```elisp
//! (when (and branches (or (not delay-edit-confirm) ...))
//!   (magit-confirm 'rebase-published
//!     "Some of these commits have already been published to %s.
//! Do you really want to modify them"))
//! (if (magit-git-lines "rev-list" "--merges" (concat since "..HEAD"))
//!     (magit-read-char-case "Proceed despite merge in rebase range?  " nil
//!       (?c "[c]ontinue" since)
//!       (?s "[s]elect other" nil)
//!       (?a "[a]bort" (user-error "Quit"))))
//! ```
//!
//! Which of them applies is `wagit_domain::rebase::questions`; what lives
//! here is putting them on screen in magit's order and remembering what
//! was already answered.

use super::App;
use crate::modal::Modal;
use crate::rebase_actions::{CONTINUE, INTERACTIVELY, MODIFY, REMOVE, REWORD};
use wagit_domain::GitError;
use wagit_domain::rebase::{self, PUBLISHED_BRANCHES, TodoAction};
use wagit_domain::service::RebaseOptions;

/// The popup's arguments, read while it is still open and carried through
/// however many questions get asked.
///
/// **The switches themselves, not nine booleans read off them.** This held
/// a field per chord and a second copy of the chord-to-`RebaseOptions`
/// mapping that [`rebase_actions::options_from`] already is - so the nine
/// chords were spelled twice, and a row added to one list and not the
/// other would go quietly missing on exactly these four rows. Keeping the
/// `Options` means there is one mapping, and this only has to answer *when*
/// it is read: while the popup is still open, since the questions outlive
/// it.
#[derive(Clone, Default)]
pub(crate) struct Args(crate::transient::Options);

impl Args {
    fn options(&self) -> RebaseOptions<'static> {
        // `onto` is unread by these rows: they say where to start replaying
        // from through the commit, not through a target.
        crate::rebase_actions::options_from(&self.0, "")
    }

    /// `--rebase-merges`, which silences the merge question. Always off
    /// today - the popup's `-r` takes a value there is no way to prompt
    /// for and is dim - but read rather than assumed, so the link is
    /// wired if the switch ever lands.
    fn rebase_merges(&self) -> bool {
        self.0.contains("-r")
    }
}

/// `magit-commit-at-point`, as the row's own `interactive` spec reads it
/// - resolved when the popup opened, which is where `Rebasing::commit`
///   came from.
///
/// Cloned rather than borrowed for `args_of`'s reason: the borrow of
/// `app.modal` has to end before the handler calls back into the session.
fn commit_at_point(app: &App) -> Option<String> {
    match app.modal.as_ref() {
        Some(Modal::Rebase(t)) => t.ctx().commit.clone(),
        _ => None,
    }
}

fn args_of(app: &App) -> Args {
    let Some(Modal::Rebase(t)) = app.modal.as_ref() else {
        debug_assert!(false, "the rebase popup dispatched without being open");
        return Args::default();
    };
    Args(t.options().clone())
}

/// What is left to do once a question is on screen. A `Modal::Confirm`
/// carries no `Ctx`, so this is where the answer comes back to.
#[derive(Clone)]
pub(crate) struct Pending {
    commit: String,
    action: Option<TodoAction>,
    args: Args,
    /// Which of the two questions have been put to the user already. Both
    /// are set when the question is *asked* rather than when it is
    /// answered, so re-entering after an answer asks the next one rather
    /// than the same one again - the alternative is a modal that reopens
    /// itself forever.
    published_settled: bool,
    merge_settled: bool,
}

pub(super) fn dispatch(app: &mut App, tag: u8, _answers: Vec<String>) -> Result<(), GitError> {
    if tag == CONTINUE {
        return continue_rebase(app);
    }
    // `magit-rebase-interactive-1`'s EDITOR argument, which is the only
    // thing that separates the four rows here.
    let Some(action) = action_for(tag) else {
        return super::unhandled("rebase", tag);
    };
    let args = args_of(app);
    // Read before the modal is dropped - the popup's own `Ctx`, which is
    // where `magit-commit-at-point` was resolved when it opened.
    let at_point = commit_at_point(app);
    app.modal = None;
    // `magit-rebase-interactive-assert` opens by *deleting* this
    // worktree from the memo, so each invocation starts owing the
    // question again however the last one ended.
    app.rebase_public_edit_confirmed = false;
    // `(if (and commit (not confirm)) <run> (magit-log-select ...))`
    // (magit-sequence.el:683). **`confirm` is what separates `r k` from
    // the other three**: it alone passes it non-nil, so it takes the
    // selection branch even with a commit at point, where `i`/`m`/`w` run
    // straight away.
    //
    //
    // **`_answers` is always empty**: all four rows are plain
    // `Command::Dispatch`, and a pick comes back through [`picked`]
    // instead. It used to be consulted first, which read as though this
    // were also the pick's route - a review caught the claim.
    let Some(commit) = at_point.clone().filter(|_| !confirms(tag)) else {
        // Magit opens `magit-log-select` here - a log buffer you navigate
        // and pick from (#121). **`initial` is `magit-commit-at-point`
        // even on this branch**: `r k` always selects, but still opens
        // with point on whatever commit you were looking at.
        return app.open_log_select(tag, usage_for(tag), args.0.clone(), at_point.as_deref());
    };
    ask_or_run(
        app,
        Pending {
            commit,
            action,
            args,
            published_settled: false,
            merge_settled: false,
        },
    )
}

/// The commit a `magit-log-select` buffer picked, resumed (#121).
///
/// Re-entering [`dispatch`] would be wrong rather than merely redundant:
/// it reads the popup's switches through `args_of`, and the popup closed
/// when the selection opened. The switches come off the buffer instead,
/// which is where they were parked for exactly this.
pub(super) fn picked(
    app: &mut App,
    tag: u8,
    commit: String,
    options: crate::transient::Options,
) -> Result<(), GitError> {
    let Some(action) = action_for(tag) else {
        return super::unhandled("rebase", tag);
    };
    ask_or_run(
        app,
        Pending {
            commit,
            action,
            args: Args(options),
            published_settled: false,
            merge_settled: false,
        },
    )
}

/// `magit-rebase-interactive-1`'s EDITOR argument, which is the only
/// thing separating the four rewriting rows: `i` passes none, and the
/// other three point `GIT_SEQUENCE_EDITOR` at wagit itself to rewrite one
/// `pick` into `edit`/`reword`/`noop`.
///
/// `None` here means the tag is not one of the four - which is a routing
/// error, and the caller answers it with `unhandled`. Written once and
/// read by both entry points (the popup row, and a pick coming back);
/// [`tag_for`] is the inverse, for the one caller holding a `Pending`
/// rather than the tag it came from. A third hand-written copy is what
/// this repo extracted `next_cycle_choice` over.
fn action_for(tag: u8) -> Option<Option<TodoAction>> {
    match tag {
        INTERACTIVELY => Some(None),
        MODIFY => Some(Some(TodoAction::Edit)),
        REWORD => Some(Some(TodoAction::Reword)),
        REMOVE => Some(Some(TodoAction::Remove)),
        _ => None,
    }
}

/// `magit-rebase-interactive-1`'s CONFIRM argument.
///
/// Only `magit-rebase-remove-commit` passes it non-nil
/// (magit-sequence.el:805, `nil nil t`), which is why `r k` reaches the
/// selection every time and the other three only when point is on no
/// commit. It is the whole of what separates the four here, alongside
/// EDITOR.
fn confirms(tag: u8) -> bool {
    tag == REMOVE
}

/// `magit-log-select`'s MSG argument, which is per row.
///
/// `magit-rebase-remove-commit` passes `"Type %p on a commit to remove
/// it,"` (magit-sequence.el:803). The trailing comma is load-bearing:
/// `magit-log-select` appends `" or %q to abort"` to a message ending in
/// one, and takes any other message whole.
///
///
/// **All four wordings are magit's own and differ**, which is why this is
/// a match rather than one string: the row tells you what picking will
/// do. They were one arm and a `None` fallback while only `r k` reached
/// the selection (#121); #122 routed the other three here and the
/// fallback stopped being reachable from this popup.
fn usage_for(tag: u8) -> Option<&'static str> {
    match tag {
        // magit-sequence.el:754, :780, :790, :803. All four end in a
        // comma, so all four take `magit-log-select`'s appending branch.
        INTERACTIVELY => Some("Type %p on a commit to rebase it and all commits above it,"),
        MODIFY => Some("Type %p on a commit to edit it,"),
        REWORD => Some("Type %p on a commit to reword its message,"),
        REMOVE => Some("Type %p on a commit to remove it,"),
        // Unreachable: `dispatch` matches the same four tags above and
        // returns `unhandled` for anything else, so nothing else gets
        // here. Loud rather than silent for #108's reason - a row wired
        // up without a wording would otherwise open the selection with
        // magit's generic sentence and look deliberate.
        other => {
            debug_assert!(false, "no log-select wording for rebase tag {other}");
            None
        }
    }
}

/// Asks whichever question applies, in magit's order, or runs when none
/// does.
fn ask_or_run(app: &mut App, pending: Pending) -> Result<(), GitError> {
    let service = app.service.as_ref();
    let base = rebase::base_for(service, &pending.commit)?;
    let asked = rebase::questions(
        service,
        &pending.commit,
        &base,
        PUBLISHED_BRANCHES,
        // `delay-edit-confirm` is `t` for the two rows that stop *at* the
        // commit and nil for the two that rewrite it.
        matches!(pending.action, None | Some(TodoAction::Edit)),
        pending.args.rebase_merges(),
    );

    if !pending.published_settled && !asked.published.is_empty() {
        let prompt = published_prompt(&asked.published);
        app.pending_rebase = Some(Pending {
            published_settled: true,
            ..pending
        });
        app.modal = Some(Modal::confirm_tagged(
            prompt,
            crate::dispatch_actions::REBASE_ASSERTED,
            Vec::new(),
        ));
        return Ok(());
    }

    if !pending.merge_settled && asked.merge_in_range {
        app.pending_rebase = Some(Pending {
            merge_settled: true,
            ..pending
        });
        app.modal = Some(Modal::choose_tagged(
            "Proceed despite merge in rebase range? [c]ontinue, [s]elect other, or [a]bort"
                .to_string(),
            vec![
                ('c', crate::dispatch_actions::REBASE_ASSERTED),
                ('s', crate::dispatch_actions::REBASE_SELECT_OTHER),
                ('a', crate::dispatch_actions::REBASE_QUIT),
            ],
        ));
        return Ok(());
    }

    run(app, pending)
}

/// `magit-confirm`'s two wordings: the one-branch form names it, the
/// several-branch form counts them and lists them above the question.
fn published_prompt(branches: &[String]) -> String {
    let question = "Do you really want to modify them?";
    match branches {
        [one] => format!("Some of these commits have already been published to {one}. {question}"),
        many => format!(
            "{}\n\nSome of these commits have already been published to {} public branches. {question}",
            many.join("\n"),
            many.len()
        ),
    }
}

/// `magit-commit-amend-assert`'s two, which `r r` asks. **Singular**
/// throughout where [`published_prompt`] is plural: that one is about the
/// commits a rebase is going to replay, this one about the single commit
/// the staged change would be folded into.
fn amend_prompt(branches: &[String]) -> String {
    let question = "Do you really want to modify it?";
    match branches {
        [one] => format!("This commit has already been published to {one}. {question}"),
        many => format!(
            "{}\n\nThis commit has already been published to {} public branches. {question}",
            many.join("\n"),
            many.len()
        ),
    }
}

/// `r r` - `magit-rebase-continue`'s preamble, then `--continue`.
///
/// The row is `available: running`, which is magit's first `cond` arm
/// (`"No rebase in progress"`) enforced by not offering the row at all.
/// What is left is the refusal and the assert.
fn continue_rebase(app: &mut App) -> Result<(), GitError> {
    app.modal = None;
    let checks = rebase::continue_checks(
        app.service.as_ref(),
        PUBLISHED_BRANCHES,
        app.rebase_public_edit_confirmed,
    )?;
    if checks.unstaged {
        // A `user-error`, so it reads as a refusal in the status row
        // rather than as a command that ran and failed.
        return Err(GitError::Refused(
            "Cannot continue rebase with unstaged changes".to_string(),
        ));
    }
    if checks.amend_published.is_empty() {
        start_continue(app);
        return Ok(());
    }
    app.modal = Some(Modal::confirm_tagged(
        amend_prompt(&checks.amend_published),
        crate::dispatch_actions::REBASE_CONTINUE_ASSERTED,
        Vec::new(),
    ));
    Ok(())
}

/// The answer to that one question. Nothing is left to ask, so this runs.
pub(super) fn continue_asserted(app: &mut App) -> Result<(), GitError> {
    app.modal = None;
    start_continue(app);
    Ok(())
}

/// The row's own work, once the preamble has let it through.
///
/// A worker rather than the terminal, which is where `r r` went before the
/// preamble landed and is left unchanged by it: the editor question here is
/// its own (`magit-rebase-continue` runs through `magit-run-git-sequencer`,
/// which can open a message buffer), and answering it is not part of
/// porting the assert.
fn start_continue(app: &mut App) {
    let job: crate::transient::Job<dyn wagit_domain::service::GitService, GitError> =
        Box::new(|service| service.rebase_continue());
    app.start_job("Rebase", job, false);
}

/// The answer to whichever question was on screen. `[c]ontinue` and the
/// published-commits `y` are the same answer - go on - and share a tag,
/// because what is left to do is the same either way: ask whatever has
/// not been asked yet, then run.
pub(super) fn asserted(app: &mut App) -> Result<(), GitError> {
    app.modal = None;
    let Some(pending) = app.pending_rebase.take() else {
        return Ok(());
    };
    // `(push (magit-toplevel) magit--rebase-public-edit-confirmed)`, which
    // magit reaches only *after* `magit-confirm` returns - so it records an
    // answered question, not an asked one. `published_settled` is set when
    // that question goes up, and the only way back here with it set is
    // having answered it, since declining closes the modal instead.
    // Idempotent, because the merge question re-enters here too.
    if pending.published_settled {
        app.rebase_public_edit_confirmed = true;
    }
    ask_or_run(app, pending)
}

/// `[a]bort`, which is `(user-error "Quit")` - so it reads as an error in
/// the status row rather than as a silent close, which is what magit's
/// own `user-error` amounts to.
pub(super) fn quit(app: &mut App) -> Result<(), GitError> {
    app.modal = None;
    app.pending_rebase = None;
    Err(GitError::Refused("Quit".to_string()))
}

/// `[s]elect other` - back to `magit-log-select`, which is the *same*
/// buffer the row itself opens.
///
/// `magit-rebase-interactive-1` re-enters itself with a nil commit here,
/// so magit lands in exactly the buffer it opened the first time. Routing
/// this through a picker instead would leave wagit with two notions of
/// one question - the split `d t` against `RET` on a stash already cost
/// once (#108) - and the inconsistency would be one #121 had just
/// introduced rather than one it inherited.
///
/// **It passes no `initial` of its own**, which is subtler than it looks.
/// `magit-rebase-interactive-assert` *returns nil* for this answer
/// (magit-sequence.el:732), so `magit-rebase-interactive-1`'s
/// `(if (and commit (not confirm)) ...)` falls through to
/// `magit-log-select` with no INITIAL - and that reads
/// `magit-commit-at-point` in whatever buffer is now current, the pick
/// having buried the selection before calling back. So point opens where
/// it is *now*, not on the commit already pending. Handing over the
/// pending commit would be wagit choosing a starting row magit does not.
pub(super) fn select_other(app: &mut App) -> Result<(), GitError> {
    let Some(pending) = app.pending_rebase.take() else {
        app.modal = None;
        return Ok(());
    };
    app.modal = None;
    let tag = tag_for(pending.action);
    let initial = app.context().current_commit();
    app.open_log_select(
        tag,
        usage_for(tag),
        pending.args.0.clone(),
        initial.as_deref(),
    )
}

/// The inverse of [`dispatch`]'s EDITOR match, for the one caller that
/// has a `Pending` in hand rather than the tag it came from.
fn tag_for(action: Option<TodoAction>) -> u8 {
    match action {
        None => INTERACTIVELY,
        Some(TodoAction::Edit) => MODIFY,
        Some(TodoAction::Reword) => REWORD,
        Some(TodoAction::Remove) => REMOVE,
    }
}

/// **Which slot the row goes out through, decided here rather than by the
/// popup engine.** The questions come between the keypress and the work,
/// so by the time there is a job to run the popup is long closed - and
/// only `r i` and `r w` open an editor: `i` hands the todo over, `w` opens
/// a message editor. `m` and `k` stop or drop a commit and need no editor,
/// so they go to a worker like any other row.
fn run(app: &mut App, pending: Pending) -> Result<(), GitError> {
    let Pending {
        commit,
        action,
        args,
        ..
    } = pending;
    let opens_an_editor = matches!(action, None | Some(TodoAction::Reword));
    let job: crate::transient::Job<dyn wagit_domain::service::GitService, GitError> =
        Box::new(move |service| rebase::interactive(service, &commit, action, &args.options()));
    app.start_job("Rebase", job, opens_an_editor);
    Ok(())
}
