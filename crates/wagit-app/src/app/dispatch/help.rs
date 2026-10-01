//! `?`, `magit-dispatch` - every row hands a tag back naming the popup (or
//! plain action) it opens, so this is one big table from tag to `App`
//! entry point. The original grew this as two separate matches (some tags
//! guarded individually, most inside one nested match) purely from organic
//! growth - one row's tag was never routed the same way twice by design -
//! folded into one table here.

use super::App;
use wagit_domain::GitError;

/// **Every popup this opens is opened *over* `?`, not instead of it.**
/// transient sends a prefix suffix to `transient--do-stack` in every arm
/// of its dispatch table, so `q` in the popup a `?` row opens comes back
/// to `?` rather than to the buffer.
///
/// Done here, once, rather than in each of the ~28 arms: the outer popup
/// is taken before the arm runs and pushed back underneath whatever the
/// arm opened. An arm that opens nothing - the `RUN_*` rows, which act on
/// the status buffer - leaves it dropped, which is the row running and the
/// transient exiting.
pub(super) fn dispatch(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    let outer = app.take_modal();
    let result = route(app, tag, answers);
    if app.has_modal() {
        app.stack_under(outer);
    }
    result
}

fn route(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    use crate::dispatch_actions::{
        DISPLAY_BUFFER, DISPLAY_STATUS, OPEN_AM, OPEN_BISECT, OPEN_BRANCH, OPEN_CHERRY,
        OPEN_CHERRY_PICK, OPEN_CLONE, OPEN_COMMIT, OPEN_DIFF, OPEN_DIFF_REFRESH, OPEN_FETCH,
        OPEN_GITIGNORE, OPEN_INIT, OPEN_JUMP, OPEN_LOG_MENU, OPEN_LOG_REFRESH, OPEN_MERGE,
        OPEN_NOTES, OPEN_PATCH, OPEN_PULL, OPEN_PUSH, OPEN_REBASE, OPEN_REMOTE, OPEN_RESET,
        OPEN_REVERT, OPEN_RUN, OPEN_SHOW_REFS, OPEN_STASH, OPEN_SUBMODULE, OPEN_SUBTREE, OPEN_TAG,
        OPEN_WORKTREE, RUN_APPLY, RUN_BURY, RUN_DISCARD, RUN_REFRESH, RUN_REVERSE, RUN_STAGE,
        RUN_STAGE_ALL, RUN_UNSTAGE, RUN_UNSTAGE_ALL,
    };
    match tag {
        DISPLAY_BUFFER => {
            let [name] = answers else {
                unreachable!("DISPLAY_BUFFER_STEPS asks for exactly one")
            };
            app.display_buffer_named(name);
        }
        DISPLAY_STATUS => app.display_status(),
        OPEN_COMMIT => app.open_commit_transient(),
        OPEN_PUSH => app.open_push_transient(),
        OPEN_STASH => app.open_stash_transient(),
        OPEN_LOG_MENU => app.open_log_menu(),
        OPEN_DIFF => app.open_diff_transient(),
        OPEN_BRANCH => app.open_branch_transient(),
        OPEN_FETCH => app.open_fetch_transient(),
        OPEN_PULL => app.open_pull_transient(),
        OPEN_MERGE => app.open_merge_transient(),
        OPEN_RESET => app.open_reset_transient(),
        OPEN_WORKTREE => app.open_worktree_transient(),
        OPEN_JUMP => app.open_jump_transient(),
        OPEN_TAG => app.open_tag_transient(),
        OPEN_REMOTE => app.open_remote_transient(),
        OPEN_REBASE => app.open_rebase_transient(),
        OPEN_RUN => app.open_run_transient(),
        OPEN_CHERRY_PICK => app.open_cherry_pick_transient(),
        OPEN_REVERT => app.open_revert_transient(),
        OPEN_SHOW_REFS => app.open_show_refs_transient(),
        OPEN_PATCH => app.open_patch_transient(),
        OPEN_AM => app.open_am_transient(),
        OPEN_SUBTREE => app.open_subtree_transient(),
        OPEN_SUBMODULE => app.open_submodule_transient(),
        OPEN_NOTES => app.open_notes_transient(),
        OPEN_CHERRY => app.open_cherry_prompt(),
        OPEN_CLONE => app.open_clone_transient(),
        OPEN_INIT => app.open_init_prompt(),
        OPEN_BISECT => app.open_bisect_transient(),
        OPEN_GITIGNORE => app.open_gitignore_transient(),
        // Magit lists both unconditionally (bound in `magit-mode-map`, and
        // in `magit-dispatch` with no `:if-mode`), so they are enabled
        // rows here rather than gated ones.
        //
        // What they *do* elsewhere is a wagit divergence, not parity, and
        // a deliberate, recorded one: Magit's own prefixes
        // still open outside their buffer (`magit-diff-refresh` gates only
        // individual rows via `:if-mode`; `magit-log-refresh` shows a
        // reduced `[Arguments]` group that edits the status buffer's log
        // sections). wagit does not parameterise those sections, so both
        // entry points self-gate and no-op instead - exactly what pressing
        // the key directly already does, which is the point: routing them
        // through `?` to the same entry point keeps the popup row and the
        // direct key from disagreeing.
        OPEN_LOG_REFRESH => app.open_log_refresh(),
        OPEN_DIFF_REFRESH => app.open_diff_refresh(),
        // These act on the status buffer, so the popup closes first and
        // the action runs against the row the cursor is on.
        RUN_STAGE | RUN_UNSTAGE | RUN_DISCARD | RUN_STAGE_ALL | RUN_UNSTAGE_ALL | RUN_REFRESH
        | RUN_APPLY | RUN_REVERSE => {
            app.modal = None;
            return match tag {
                RUN_STAGE => app.stage(),
                RUN_UNSTAGE => app.unstage(),
                RUN_DISCARD => app.discard(),
                RUN_STAGE_ALL => app.stage_all(),
                RUN_UNSTAGE_ALL => app.unstage_all(),
                RUN_APPLY => app.apply(),
                RUN_REVERSE => app.reverse(),
                _ => app.refresh(),
            };
        }
        // The only row here that can end the session, so it answers through
        // `pending_quit` rather than a `Result` - see the field's own note.
        RUN_BURY => {
            app.modal = None;
            app.pending_quit = matches!(app.bury(), crate::transient::Flow::Quit);
        }
        _ => return super::unhandled("help", tag),
    }
    Ok(())
}
