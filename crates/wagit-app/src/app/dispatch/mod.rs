//! Routes an `Outcome::Dispatch` tag/answers pair - a popup row that hands
//! back a value instead of running a command itself, see `transient`'s own
//! doc comment on why - to the `&mut App` handler that acts on it.
//!
//! Split by popup family, one file per family, mirroring the precedent
//! `app/context.rs`/`app/git_actions.rs`/`app/view.rs` already set for
//! splitting `App`'s own `impl` blocks by concern. `Modal::Prompt`/
//! `Modal::Confirm` are reused by many unrelated features - only the tag
//! identifies which - so they route through `prompt_confirm` first, ahead
//! of the per-variant table below.
//!
//! **One handler per `Modal` variant, and therefore one table per
//! handler.** A dispatch tag is a row id relative to the table that issued
//! it, and tables number independently, so ids collide across tables
//! routinely. Those collisions are inert *because* this match sends each
//! variant somewhere different, and two tables' ids never reach the same
//! `if tag ==` ladder. Merging two arms to save a function reintroduces the
//! ambiguity and forces the handler to re-derive which popup asked by
//! inspecting `self.modal` - which the sync popups' handler did until
//! 2026-09-07. Give a new variant its own arm.
//!
//! Which pairs actually collide is deliberately not listed here: it is a
//! fact about numbering that changes whenever a row is added, and a copy
//! of it in a comment is a copy that goes stale. The worked examples live
//! in the project's architecture notes.
//!
//! Some `Modal` variants never produce a tag at all - as of this writing
//! `Commit`, `Reset`, `Bisect`, `Gitignore`, `Sparse`, `PatchCreate`,
//! `PatchApply`, `SubtreeImport`, `SubtreeExport`, `Revert` and `Run`,
//! which is whatever the `unhandled` arms below say and not this sentence:
//! every row in those popups is `Command::Immediate`/
//! `NeedsInput`/`NeedsSelection`/`Steps`, which runs its own `on_submit`
//! directly inside the `Transient`/`Prompt` engine and never produces a tag
//! for this function to see. They still get their own match arms below
//! rather than a wildcard - a row moved from `Immediate` to `Dispatch` on
//! one of these without also wiring a dispatch module would otherwise
//! vanish into a silent no-op exactly like the bug this file exists to
//! catch, just one level up from where `unhandled` catches it.

mod branch;
mod clone;
mod default_branch;
mod diff;
mod help;
mod jump;
mod log;
mod margin;
mod merge;
mod mergetool;
mod notes;
mod patch;
mod prompt_confirm;
mod rebase;
mod remote;
mod revision_jump;
mod sequence;
mod show_refs;
mod stash;
mod submodule;
mod subtree;
mod sync;
#[path = "tag.rs"]
mod tag_popup;
mod worktree;

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(crate) use rebase::Pending as PendingRebase;
pub(crate) use sequence::Args as CherryArgs;

/// The wrap-to-unset cycling algorithm every `magit--git-variable:choices`
/// row shares: the choice *after* the current one, wrapping to unset past
/// the end and to the first choice when unset - `transient-infix-read`'s
/// own rule, ported verbatim. Lives here rather than duplicated in
/// `branch`/`remote`/`push_pull`, which all need it against three
/// different `Ctx`/choice-source shapes.
pub(super) fn next_cycle_choice<S: AsRef<str>>(
    current: Option<&str>,
    choices: &[S],
) -> Option<String> {
    let strs: Vec<&str> = choices.iter().map(AsRef::as_ref).collect();
    let position = current.and_then(|c| strs.iter().position(|s| *s == c));
    match position {
        Some(i) => strs.get(i + 1).map(|s| s.to_string()),
        None => strs.first().map(|s| s.to_string()),
    }
}

/// A family's fallback arm reaches here instead of a bare `_ => Ok(())` -
/// panics in debug/test builds rather than silently doing nothing, so a
/// popup row whose tag was never wired to a handler fails loudly the
/// moment a test presses it, instead of looking handled while silently
/// not being - the exact bug class `K`/`R`/`M-1..4` each shipped once
/// before an arch-review caught it. A no-op in release, matching every
/// other unmatched-tag fallback in this codebase.
pub(super) fn unhandled(family: &str, tag: u8) -> Result<(), GitError> {
    debug_assert!(false, "dispatch: no handler for tag {tag} in {family}");
    Ok(())
}

impl App {
    /// Handles an `Outcome::Dispatch` tag from whichever popup is currently
    /// open. Tags are only meaningful relative to which table produced
    /// them, so this reads `self.modal`'s current variant first - matching
    /// on `_` bindings only, never capturing the popup's own `Ctx`, so the
    /// borrow of `self.modal` ends before each arm calls into `self`
    /// mutably (the same shape the original single-function version relied
    /// on for `Worktree`/`Jump`/`Diff`).
    pub(crate) fn dispatch_from_modal(
        &mut self,
        tag: u8,
        answers: Vec<String>,
    ) -> Result<(), GitError> {
        match &self.modal {
            Some(Modal::Prompt(_)) | Some(Modal::Confirm { .. }) => {
                prompt_confirm::dispatch(self, tag, answers)
            }
            Some(Modal::Worktree(_)) => worktree::dispatch(self, tag, &answers),
            Some(Modal::Jump(_)) => jump::dispatch(self, tag),
            Some(Modal::RevisionJump(_)) => revision_jump::dispatch(self, tag),
            Some(Modal::MarginSettings(_)) => margin::dispatch(self, tag),
            Some(Modal::Diff(_)) => diff::dispatch_diff(self, tag, &answers),
            Some(Modal::DiffRefresh(_)) => diff::dispatch_refresh(self, tag),
            Some(Modal::Remote(_)) | Some(Modal::RemoteConfigure(_)) => {
                remote::dispatch(self, tag, answers)
            }
            Some(Modal::Branch(_)) | Some(Modal::BranchConfigure(_)) => {
                branch::dispatch(self, tag, answers)
            }
            Some(Modal::Fetch(_)) => sync::dispatch_fetch(self, tag),
            Some(Modal::Pull(_)) => sync::dispatch_pull(self, tag),
            Some(Modal::Notes(_)) => notes::dispatch(self, tag, &answers),
            Some(Modal::Clone(_)) => clone::dispatch(self, tag, answers),
            Some(Modal::Patch(_)) => patch::dispatch_patch(self, tag),
            Some(Modal::Am(_)) => patch::dispatch_am(self, tag),
            Some(Modal::Subtree(_)) => subtree::dispatch(self, tag),
            Some(Modal::Submodule(_)) => submodule::dispatch(self, tag, &answers),
            Some(Modal::ShowRefs(_)) => show_refs::dispatch(self, tag, &answers),
            Some(Modal::Help(_)) => help::dispatch(self, tag, &answers),
            Some(Modal::LogRefresh(_)) => log::dispatch_refresh(self, tag),
            Some(Modal::LogMenu(_)) => log::dispatch_menu(self, tag, answers),
            Some(Modal::Shortlog(_)) => log::dispatch_shortlog(self, tag, answers),
            Some(Modal::Stash(_)) => stash::dispatch(self, tag),
            Some(Modal::Commit(_)) => unhandled("commit", tag),
            Some(Modal::Push(_)) => sync::dispatch_push(self, tag),
            Some(Modal::Merge(_)) => merge::dispatch(self, tag, answers),
            Some(Modal::Mergetool(_)) => mergetool::dispatch(self, tag, answers),
            Some(Modal::Reset(_)) => unhandled("reset", tag),
            Some(Modal::Bisect(_)) => unhandled("bisect", tag),
            Some(Modal::Gitignore(_)) => unhandled("gitignore", tag),
            Some(Modal::Sparse(_)) => unhandled("sparse", tag),
            Some(Modal::PatchCreate(_)) => unhandled("patch-create", tag),
            Some(Modal::PatchApply(_)) => unhandled("patch-apply", tag),
            Some(Modal::SubtreeImport(_)) => unhandled("subtree-import", tag),
            Some(Modal::SubtreeExport(_)) => unhandled("subtree-export", tag),
            Some(Modal::Tag(_)) => tag_popup::dispatch(self, tag, answers),
            Some(Modal::Rebase(_)) => rebase::dispatch(self, tag, answers),
            Some(Modal::CherryPick(_)) => sequence::dispatch(self, tag, answers),
            Some(Modal::Revert(_)) => unhandled("revert", tag),
            // `! m` is the run popup's one dispatching row: under a
            // prefix it opens the settings group, and otherwise reads a
            // file (#155). Every other row here runs through the engine.
            Some(Modal::Run(_)) => {
                if tag == crate::run_actions::OPEN_MERGETOOL {
                    let prefixed = self.prefix_arg();
                    self.modal = None;
                    return if prefixed {
                        self.modal = Some(Modal::mergetool_transient());
                        Ok(())
                    } else {
                        self.read_file_then_mergetool(None)
                    };
                }
                unhandled("run", tag)
            }
            None => Ok(()),
        }
    }

    /// The commit a `magit-log-select` buffer just picked, handed back to
    /// the row that asked for it (#121).
    ///
    /// `magit-log-select-pick` calls the buffer-local pick *function*;
    /// wagit's buffer carries a dispatch tag instead, so this is that
    /// call - the same entry the row's own `Command::Dispatch` reaches,
    /// with the commit supplied as the answer it would otherwise have
    /// collected from a picker. Only rebase rows open a selection today,
    /// which is why this routes there rather than through a table.
    pub(crate) fn dispatch_picked_commit(
        &mut self,
        tag: u8,
        commit: String,
        options: crate::transient::Options,
    ) -> Result<(), GitError> {
        rebase::picked(self, tag, commit, options)
    }
}

#[cfg(test)]
mod tests {
    use super::unhandled;

    /// Proves the completeness net itself fires, rather than being dead
    /// code no test ever exercises - every one of the sixteen family
    /// modules' fallback arms calls `unhandled` directly (confirmed by
    /// inspection: it's the only thing across all sixteen files with this
    /// name), so this one test covers the mechanism they all share rather
    /// than needing sixteen copies of the same proof.
    #[test]
    #[should_panic(expected = "no handler for tag 200 in test")]
    fn an_unrouted_tag_panics_in_a_debug_build() {
        let _ = unhandled("test", 200);
    }
}
