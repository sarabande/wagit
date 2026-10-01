//! `d` (`Modal::Diff`) and `D` (`Modal::DiffRefresh`) - `magit-diff` and
//! `magit-diff-refresh`. Every `d` row is a *read*: the popup closes, the
//! read runs here rather than on a worker, and what comes back is a
//! buffer.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch_diff(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    let Some(Modal::Diff(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    let args = crate::diff_actions::args_from(t.options());
    if tag == crate::diff_actions::DIFF_DWIM {
        let Some(query) = app.diff_dwim_query()? else {
            // `magit-diff-dwim`'s own `_` arm is `(call-interactively
            // #'magit-diff-range)` - with nothing recognisable at point it
            // asks, rather than doing nothing.
            // Magit's `_` arm runs inside the transient's dynamic extent,
            // so the switches just set are still what `magit-diff-range`
            // reads. wagit's popup closes first, so they are parked.
            app.modal = Some(Modal::prompt(
                app.service.as_ref(),
                crate::diff_actions::RANGE_STEPS_PROMPT,
                crate::dispatch_actions::DIFF_DWIM_RANGE,
                crate::modal::PromptCtx::DwimArgs(args),
            ));
            return Ok(());
        };
        app.modal = None;
        let args = app.command_args(&query, args);
        return app.open_diff_buffer_with(query, args);
    }
    // `magit-diff-working-tree` reads a revision to diff the working tree
    // against when a prefix argument is armed, and defaults to `HEAD`
    // otherwise (magit-diff.el:1452). The flag is armed from *inside* this
    // popup - probed rather than read: `d C-u w`, not `C-u d w`.
    //
    // Asked here rather than as a `Step` on the row, because the row asks
    // only under the prefix and a step is unconditional. The switches ride
    // on the prompt for the same reason `d d`'s `_` arm parks them: the
    // popup closes before the answer arrives, where magit's is still open.
    if tag == crate::diff_actions::DIFF_WORKTREE && app.prefix_arg() {
        app.modal = Some(Modal::prompt(
            app.service.as_ref(),
            crate::diff_actions::WORKTREE_REV_STEPS,
            crate::dispatch_actions::DIFF_WORKTREE_REV,
            crate::modal::PromptCtx::WorktreeArgs(args),
        ));
        return Ok(());
    }
    app.modal = None;
    let query = app.diff_query(tag, answers)?;
    // The popup's rows are interactive invocations of the same commands
    // `RET` runs, so `magit-stash-show`'s and `magit-show-commit`'s own
    // interactive specs apply here too - see `App::command_args`.
    let args = app.command_args(&query, args_for(tag, args));
    app.open_diff_buffer_with(query, args)
}

/// **`magit-diff-paths` passes `nil` for `args` where every other row
/// passes the popup's**, so none of the switches just set reach that
/// buffer.
///
/// Not the same as [`DiffArgs::default`], which carries `stat: true`
/// because *on* is what the `d` popup opens with (`magit-diff-mode`'s
/// `magit-diff-default-arguments`). Nil args are not the mode's defaults:
/// `magit-buffer-diff-args` is explicitly empty here, so no `--stat`
/// reaches git and the buffer has no diffstat at all - the one diff buffer
/// in wagit that opens without one.
fn args_for(tag: u8, popup: wagit_domain::types::DiffArgs) -> wagit_domain::types::DiffArgs {
    if tag != crate::diff_actions::DIFF_PATHS {
        return popup;
    }
    wagit_domain::types::DiffArgs {
        stat: false,
        ..wagit_domain::types::DiffArgs::default()
    }
}

pub(super) fn dispatch_refresh(app: &mut App, tag: u8) -> Result<(), GitError> {
    // `magit-diff--set-value` is `(put mode 'magit-diff-current-arguments
    // args)` followed by exactly what `g` below does - the buffer's own
    // arguments, then a refresh. So `s` *is* `g` plus clause 3's write,
    // and falling through to it keeps the two from drifting.
    //
    // The mode it writes is `(or (oref obj major-mode) major-mode)`, and
    // `magit-diff-refresh-prefix` leaves that slot nil - so it is
    // **whichever buffer `D` was pressed in**, and each of the four is a
    // separate symbol with a separate property. From a revision buffer
    // magit writes `magit-revision-mode`'s, which
    // `magit-show-commit--arguments` reads back, so `D -s s` on a commit
    // makes every later `RET` on one open without a diffstat; from a
    // stash buffer it writes `magit-stash-mode`'s, which
    // `magit-stash-show` reads.
    //
    // This was gated to plain diff buffers alone until #106, on the
    // stated grounds that magit had no such carry-over. It has one - the
    // half wagit was missing was the *read*, not the write.
    if tag == crate::diff_refresh_actions::SET_DEFAULTS {
        if let (Some(Modal::DiffRefresh(t)), Some(mode)) = (
            app.modal.as_ref(),
            app.diff.as_ref().map(|diff| diff.subject.mode()),
        ) {
            app.set_diff_defaults(mode, t.options().without_file_limit());
        }
        return dispatch_refresh(app, crate::diff_refresh_actions::REFRESH_BUFFER);
    }
    if tag == crate::diff_refresh_actions::REFRESH_BUFFER {
        let Some(Modal::DiffRefresh(t)) = app.modal.as_ref() else {
            return Ok(());
        };
        let args = crate::diff_actions::args_from(t.options());
        let Some(query) = app.diff.as_ref().map(|d| d.query.clone()) else {
            app.modal = None;
            return Ok(());
        };
        app.modal = None;
        return app.open_diff_buffer_with(query, args);
    }
    // `magit-diff-toggle-file-filter`: `(if (or files suspended)
    // (cl-rotatef files suspended) (setq files (transient-infix-read
    // 'magit:--)))`, then refresh. So the *rotate* is the primary
    // behaviour - turning the filter off remembers it, and turning it
    // back on restores it rather than asking again. Only a buffer that
    // has never had one reaches the prompt.
    if tag == crate::diff_refresh_actions::TOGGLE_FILE_FILTER {
        let Some(diff) = app.diff.as_ref() else {
            app.modal = None;
            return Ok(());
        };
        if diff.args.paths.is_empty() && diff.paths_suspended.is_empty() {
            app.modal = Some(Modal::prompt(
                app.service.as_ref(),
                crate::diff_actions::FILE_FILTER_STEPS,
                crate::dispatch_actions::SET_FILE_FILTER,
                crate::modal::PromptCtx::None,
            ));
            return Ok(());
        }
        let query = diff.query.clone();
        let mut args = diff.args.clone();
        let mut suspended = diff.paths_suspended.clone();
        std::mem::swap(&mut args.paths, &mut suspended);
        app.modal = None;
        app.open_diff_buffer_with(query, args)?;
        if let Some(diff) = app.diff.as_mut() {
            diff.paths_suspended = suspended;
        }
        return Ok(());
    }
    // `magit-diff-switch-range-type` and `magit-diff-flip-revs`: pure
    // rewrites of the buffer's own range, followed by a re-read. Both
    // refuse with magit's own wording when the buffer is not showing a
    // range - its `(user-error "No range to change")`/`"No range to swap"`.
    if tag == crate::diff_refresh_actions::SWITCH_RANGE_TYPE
        || tag == crate::diff_refresh_actions::FLIP_REVS
    {
        let switching = tag == crate::diff_refresh_actions::SWITCH_RANGE_TYPE;
        app.modal = None;
        let spec = match app.diff.as_ref().map(|d| &d.query) {
            Some(crate::diff_buffer::DiffQuery::Range { spec, .. }) => spec.clone(),
            _ => return Err(no_range(switching)),
        };
        let Some(range) = wagit_domain::range::parse(&spec) else {
            return Err(no_range(switching));
        };
        let rewritten = if switching {
            range.switched()
        } else {
            range.flipped()
        };
        let args = app
            .diff
            .as_ref()
            .map(|d| d.args.clone())
            .unwrap_or_default();
        let query = app.range_query(&rewritten.text())?;
        return app.open_diff_buffer_with(query, args);
    }
    if tag == crate::diff_refresh_actions::TOGGLE_REFINE {
        app.refine_hunks = !app.refine_hunks;
        app.modal = None;
        return Ok(());
    }
    super::unhandled("diff_refresh", tag)
}

/// Magit words the two refusals differently, and the difference is the
/// only thing that says which row you pressed.
fn no_range(switching: bool) -> GitError {
    GitError::Refused(if switching {
        "No range to change".to_string()
    } else {
        "No range to swap".to_string()
    })
}
