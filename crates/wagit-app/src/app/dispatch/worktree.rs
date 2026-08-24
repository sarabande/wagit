//! The worktree popup's rows (`Z`).
//!
//! `b`/`c` create and then *visit*, because magit's
//! `magit-worktree-checkout`/`-branch` both end in
//! `magit-diff-visit-directory`; `g` only visits. `k` confirms first, with
//! wording that escalates when the target has uncommitted work.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    use crate::worktree_actions::{
        CREATE_BRANCH_WORKTREE, CREATE_WORKTREE, DELETE_WORKTREE, VISIT_WORKTREE,
    };
    app.modal = None;
    match tag {
        VISIT_WORKTREE => {
            let [path] = answers else {
                return Ok(());
            };
            app.pending_reopen = Some(std::path::PathBuf::from(path));
            Ok(())
        }
        CREATE_WORKTREE => {
            let [commit, dir] = answers else {
                return Ok(());
            };
            app.service.worktree_add(dir, commit)?;
            app.pending_reopen = Some(std::path::PathBuf::from(dir));
            app.refresh()
        }
        CREATE_BRANCH_WORKTREE => {
            let [branch, start, dir] = answers else {
                return Ok(());
            };
            app.service.worktree_add_branch(dir, branch, start)?;
            app.pending_reopen = Some(std::path::PathBuf::from(dir));
            app.refresh()
        }
        DELETE_WORKTREE => {
            let [path] = answers else {
                return Ok(());
            };
            // Magit reads the target worktree before prompting and says
            // "despite uncommitted changes" when there is anything there -
            // the confirmation is not the same sentence twice.
            let dirty = app.service.worktree_is_dirty(path).unwrap_or(false);
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(path.as_str());
            let prompt = if dirty {
                format!("Delete worktree \"{name}\" despite uncommitted changes? (y/n)")
            } else {
                format!("Delete worktree \"{name}\"? (y/n)")
            };
            app.modal = Some(Modal::Confirm {
                prompt,
                choices: vec![(
                    'y',
                    crate::modal::PendingAction::DeleteWorktree(path.clone()).into(),
                )],
            });
            Ok(())
        }
        _ => super::unhandled("worktree", tag),
    }
}
