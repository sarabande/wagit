//! The popup layer: `Modal` wraps a `Transient` (commit/stash/push) or is
//! one of the two static viewers (recent-commit log, help) - see the
//! `transient` crate for the generic `Transient`/`TransientAction`
//! engine this delegates to.
//!
//! This is the state/dispatch half only - `handle_key` and the
//! constructors. The rendering half lives in `wagit-render`'s `modal_view`,
//! which reads these variants directly.

use crate::transient::{Key, KeyCode, Outcome, Transient};

use wagit_domain::GitError;
use wagit_domain::merge::{Keep, Side};
use wagit_domain::service::prelude::*;
use wagit_domain::types::{ChangeKind, ConflictReason, EntryMode, Hunk};

use crate::{branch_actions, commit_actions, push_actions, stash_actions};

use wagit_view::{CandidateList, ModalView, SwitchRow};

/// A destructive operation, captured as a value while the user is asked to
/// confirm it.
///
/// Everything needed to carry it out is captured *here*, when the prompt
/// opens - not looked up again when it is answered. That is what makes the
/// prompt honest: "Discard 2 changes" then discards exactly those two, even
/// if the repository changed underneath in the meantime.
///
/// New destructive actions (reset --hard, branch delete) become variants
/// here rather than growing their own confirmation flow.
#[derive(Clone)]
pub enum PendingAction {
    /// One path or a whole section's worth. `untracked` selects deletion
    /// (an untracked file has no committed state to restore).
    DiscardFiles {
        paths: Vec<String>,
        untracked: bool,
    },
    DiscardHunk {
        path: String,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: Hunk,
    },
    /// `v` on a hunk or file outside the working tree - a commit's diff or
    /// stash (`App::reverse`). Always confirmed, unlike `Apply`'s
    /// `PendingAction`-free run, matching `magit-reverse-hunk`/`-file`'s
    /// own `magit-confirm` call.
    ReverseHunk {
        path: String,
        kind: ChangeKind,
        mode: EntryMode,
        hunk: Hunk,
    },
    ReverseFile {
        path: String,
        kind: ChangeKind,
        mode: EntryMode,
        hunks: Vec<Hunk>,
    },
    DropStash {
        index: u32,
    },
    /// One side of a conflicted file, or the markers put back.
    ResolveConflict {
        path: String,
        reason: ConflictReason,
        side: Side,
    },
    /// `Z k`. Magit removes with `--force` (it has just confirmed) and
    /// then runs a *separate* `prune` - removal alone can leave
    /// administrative files behind.
    DeleteWorktree(String),
    /// One version of a single conflict *region*, by line.
    KeepConflictSide {
        path: String,
        line: u32,
        keep: Keep,
    },
}

/// What one answer of a `magit-read-char-case` prompt does.
///
/// Most guard a git call, which the session runs here and now. Some change
/// only what a buffer *shows* - the refs buffer's commit-count verbosity
/// is magit's own `setq-local` plus a refresh - and those hand a tag back
/// the way a popup row does, because there is no service call to make.
pub enum Answer {
    Run(PendingAction),
    /// Hands the tag back to `App`, with whatever the prompt already knew -
    /// `magit-init`'s confirmation carries the directory it just asked
    /// about, since creating the repository is only half the command and
    /// re-pointing the session is the session's own half.
    Dispatch {
        tag: u8,
        answers: Vec<String>,
    },
}

impl From<PendingAction> for Answer {
    fn from(pending: PendingAction) -> Self {
        Answer::Run(pending)
    }
}

impl PendingAction {
    fn run(&self, service: &dyn GitService) -> Result<(), GitError> {
        match self {
            PendingAction::DiscardFiles { paths, untracked } => {
                for path in paths {
                    service.discard_file(path, *untracked)?;
                }
                Ok(())
            }
            PendingAction::DiscardHunk {
                path,
                kind,
                mode,
                hunk,
            } => service.discard_hunk(path, *kind, *mode, hunk),
            PendingAction::ReverseHunk {
                path,
                kind,
                mode,
                hunk,
            } => service.reverse_hunk(path, *kind, *mode, hunk),
            PendingAction::ReverseFile {
                path,
                kind,
                mode,
                hunks,
            } => service.reverse_file(path, *kind, *mode, hunks),
            PendingAction::DropStash { index } => service.stash_drop(*index),
            PendingAction::ResolveConflict { path, reason, side } => {
                wagit_domain::merge::resolve(service, path, *reason, *side)
            }
            PendingAction::KeepConflictSide { path, line, keep } => {
                wagit_domain::merge::keep_at(service, path, *line, *keep)
            }
            PendingAction::DeleteWorktree(path) => {
                service.worktree_remove(path)?;
                service.worktree_prune()
            }
        }
    }
}

pub enum Modal {
    /// A yes/no guard in front of `pending`. Anything that is not an answer
    /// is ignored rather than treated as "no", matching Emacs's `y-or-n-p`.
    /// Magit's `magit-read-char-case`: a one-line prompt answered by one of
    /// a few named keys. `y`/`n` is the common case, but a conflicted file
    /// is offered `[o]ur stage` / `[t]heir stage` / restore `[c]onflict`,
    /// which is the same primitive with three answers instead of one.
    Confirm {
        prompt: String,
        choices: Vec<(char, Answer)>,
    },
    /// One or more prompts with nothing behind them.
    ///
    /// Most of magit's commands are transients, and their prompts are
    /// steps *inside* one - but not all of them. `magit-init` reads a
    /// directory and `magit-cherry` reads two branches, both as plain
    /// `defun`s, and rendering a popup for either would show a widget
    /// magit does not. The steps are the same `Step`s a transient's rows
    /// declare, so a picker or a prefill costs nothing extra here; the
    /// answers are handed back with `tag` once the last one is given.
    Prompt(crate::transient::Prompt<dyn GitService>),
    Commit(Transient<dyn GitService, Option<String>, GitError>),
    Stash(Transient<dyn GitService, Option<u32>, GitError>),
    Push(Transient<dyn GitService, (), GitError>),
    Fetch(Transient<dyn GitService, (), GitError>),
    Pull(Transient<dyn GitService, (), GitError>),
    Merge(Transient<dyn GitService, crate::merge_actions::Merging, GitError>),
    Reset(Transient<dyn GitService, crate::branch_actions::Current, GitError>),
    /// Magit's `magit-diff`. Every row hands a tag back rather than running
    /// anything - see `diff_actions`.
    Diff(Transient<dyn GitService, (), GitError>),
    Branch(Transient<dyn GitService, crate::branch_actions::Current, GitError>),
    LogMenu(Transient<dyn GitService, (), GitError>),
    /// Magit's `B`, `magit-bisect`.
    Bisect(Transient<dyn GitService, crate::bisect_actions::Ctx, GitError>),
    /// Magit's `i`, `magit-gitignore`.
    Gitignore(Transient<dyn GitService, crate::gitignore_actions::Ctx, GitError>),
    /// Magit's `o`, `magit-submodule`.
    Submodule(Transient<dyn GitService, crate::submodule_actions::Ctx, GitError>),
    /// Magit's `W`, `magit-patch`.
    Patch(Transient<dyn GitService, crate::patch_actions::Ctx, GitError>),
    /// `magit-patch-create`, the prefix `W c` opens.
    PatchCreate(Transient<dyn GitService, crate::patch_actions::CreateCtx, GitError>),
    /// Magit's `w`, `magit-am`.
    Am(Transient<dyn GitService, crate::am_actions::Ctx, GitError>),
    /// `magit-patch-apply`, the prefix `w a` opens.
    PatchApply(Transient<dyn GitService, crate::am_actions::ApplyCtx, GitError>),
    /// Magit's `O`, `magit-subtree` - two rows, each opening one of the
    /// two below.
    Subtree(Transient<dyn GitService, crate::subtree_actions::Ctx, GitError>),
    SubtreeImport(Transient<dyn GitService, crate::subtree_actions::Ctx, GitError>),
    SubtreeExport(Transient<dyn GitService, crate::subtree_actions::Ctx, GitError>),
    /// Magit's `T`, `magit-notes`.
    Notes(Transient<dyn GitService, crate::notes_actions::Ctx, GitError>),
    /// Magit's `C`, `magit-clone`. Every row hands a tag back: a clone
    /// ends by re-pointing the session, which is not a worker's job.
    Clone(Transient<dyn GitService, crate::clone_actions::Ctx, GitError>),
    /// Magit's `y`, `magit-show-refs`. Every row hands a tag back: what
    /// they produce is the refs buffer, which is the session's to build.
    ShowRefs(Transient<dyn GitService, crate::show_refs_actions::Ctx, GitError>),
    /// Magit's `D`, `magit-diff-refresh`.
    DiffRefresh(Transient<dyn GitService, crate::diff_refresh_actions::Ctx, GitError>),
    /// Magit's `L`, `magit-log-refresh`: the same arguments as `LogMenu`,
    /// but seeded from the showing buffer and applied back to it.
    LogRefresh(Transient<dyn GitService, (), GitError>),
    /// Magit's `magit-worktree`, opened with `Z`. Every row hands a tag
    /// back: creating, deleting and visiting all end by re-pointing the
    /// session, which is not a worker's job.
    Worktree(Transient<dyn GitService, crate::worktree_actions::Ctx, GitError>),
    /// Magit's `magit-status-jump`, opened with `j`. Nothing here touches
    /// git at all - every row moves the cursor - so like the diff popup's
    /// rows these hand a tag back rather than becoming a job.
    Jump(Transient<dyn GitService, crate::jump_actions::Sections, GitError>),
    /// Magit's `magit-run`, opened with `!` - the escape hatch for any
    /// subcommand wagit has no row for.
    Run(Transient<dyn GitService, crate::run_actions::Ctx, GitError>),
    /// Magit's `magit-rebase`, opened with `r`. Its `Ctx` is whether a
    /// rebase is half-finished, which decides the whole layout.
    Rebase(Transient<dyn GitService, crate::rebase_actions::Ctx, GitError>),
    /// Magit's `magit-cherry-pick` (`A`) and `magit-revert` (`V`) - two
    /// popups over one `.git/sequencer`, sharing a `Ctx`.
    CherryPick(Transient<dyn GitService, crate::sequence_actions::Sequencing, GitError>),
    Revert(Transient<dyn GitService, crate::sequence_actions::Sequencing, GitError>),
    /// Magit's `magit-remote`, opened with `M`. Its `Ctx` is the current
    /// branch's remote, which is the scope its Variables group is gated on.
    Remote(Transient<dyn GitService, crate::remote_actions::Ctx, GitError>),
    /// `M`'s `C`, `magit-remote-configure` - the same six variable rows as
    /// `Remote` above, headed "Configure <remote>" for whichever remote was
    /// picked at `C` (always re-prompted, never inherited from `Remote`'s
    /// own scope - see `remote_actions`' module docs).
    RemoteConfigure(Transient<dyn GitService, crate::remote_actions::Ctx, GitError>),
    /// `magit-branch-configure`, reached from `b`'s `C` (always re-prompted
    /// for a branch) or `f`/`F`'s `C` (never re-prompted - opens straight
    /// on the checked-out branch). See `branch_actions`' `OPEN_CONFIGURE`.
    BranchConfigure(Transient<dyn GitService, crate::branch_actions::Current, GitError>),
    /// Magit's `magit-tag`, opened with `t`.
    Tag(Transient<dyn GitService, crate::tag_actions::Ctx, GitError>),
    Help(Transient<dyn GitService, crate::dispatch_actions::Ctx, GitError>),
}

impl Modal {
    pub fn commit_transient(target: Option<String>) -> Self {
        Modal::Commit(Transient::new(
            target,
            commit_actions::SWITCHES,
            commit_actions::ACTIONS,
        ))
    }

    pub fn stash_transient(target: Option<u32>) -> Self {
        Modal::Stash(Transient::new(
            target,
            stash_actions::SWITCHES,
            stash_actions::ACTIONS,
        ))
    }

    /// `branch` is the currently checked-out branch, which heads the
    /// popup's first column ("Push main to") the way Magit's does - it
    /// isn't known until the popup opens, so it can't live in the static
    /// action table.
    pub fn push_transient(branch: &str) -> Self {
        Modal::Push(Transient::with_subject(
            (),
            push_actions::SWITCHES,
            push_actions::ACTIONS,
            branch,
        ))
    }

    /// Fetch has no per-branch column heading, so unlike push and pull it
    /// needs no subject.
    pub fn fetch_transient() -> Self {
        Modal::Fetch(Transient::new(
            (),
            crate::fetch_actions::SWITCHES,
            crate::fetch_actions::ACTIONS,
        ))
    }

    /// `branch` heads the target column ("Pull into main from"), which
    /// Magit builds from the checked-out branch when the popup opens.
    pub fn pull_transient(branch: &str) -> Self {
        Modal::Pull(Transient::with_subject(
            (),
            crate::pull_actions::SWITCHES,
            crate::pull_actions::ACTIONS,
            branch,
        ))
    }

    /// `branch` is the checked-out one: `b` resets a *named* branch, and
    /// which one you are standing on decides whether that moves a ref or
    /// rewinds the worktree too.
    pub fn diff_transient() -> Self {
        Modal::Diff(
            Transient::new(
                (),
                crate::diff_actions::SWITCHES,
                crate::diff_actions::ACTIONS,
            )
            .with_value_options(crate::diff_actions::VALUE_OPTIONS),
        )
    }

    /// `sections` is resolved from the status outline at open time, as
    /// Magit resolves each row's `:inapt-if-not` while laying the transient
    /// out - nothing can change the buffer underneath while it is up.
    pub fn jump_transient(sections: crate::jump_actions::Sections) -> Self {
        Modal::Jump(Transient::new(
            sections,
            crate::jump_actions::SWITCHES,
            crate::jump_actions::ACTIONS,
        ))
    }

    /// `remote` is `magit-get-current-remote`: it names the Variables
    /// group's rows (`remote.origin.url`) and decides whether that group
    /// appears at all.
    pub fn remote_transient(remote: Option<String>) -> Self {
        let subject = remote.clone().unwrap_or_default();
        Modal::Remote(
            Transient::with_subject(
                remote,
                crate::remote_actions::SWITCHES,
                crate::remote_actions::ACTIONS,
                subject,
            )
            // magit-remote's `:value '("-f")` - Fetch after add starts on.
            .with_defaults(crate::remote_actions::DEFAULTS),
        )
    }

    /// `C`'s sub-popup, always opened on a specific remote - `C` re-prompts
    /// for one every time, so unlike `remote_transient` this never sees
    /// `None`.
    pub fn remote_configure_transient(remote: Option<String>) -> Self {
        let subject = remote.clone().unwrap_or_default();
        Modal::RemoteConfigure(Transient::with_subject(
            remote,
            &[],
            crate::remote_actions::CONFIGURE_ACTIONS,
            subject,
        ))
    }

    /// `magit-branch-configure`'s own layout, always opened on a specific
    /// branch - `b`'s `C` re-prompts and `f`/`F`'s `C` resolve the
    /// checked-out one, but neither ever hands this `None`.
    pub fn branch_configure_transient(branch: String) -> Self {
        Modal::BranchConfigure(Transient::with_subject(
            branch.clone(),
            &[],
            crate::branch_actions::CONFIGURE_ACTIONS,
            branch,
        ))
    }

    pub fn run_transient() -> Self {
        Modal::Run(Transient::new(
            (),
            crate::run_actions::SWITCHES,
            crate::run_actions::ACTIONS,
        ))
    }

    /// `branch` heads the "Rebase <branch> onto" column, as it does in the
    /// push and pull popups.
    pub fn rebase_transient(in_progress: bool, branch: &str) -> Self {
        Modal::Rebase(
            Transient::with_subject(
                in_progress,
                crate::rebase_actions::switches(in_progress),
                crate::rebase_actions::ACTIONS,
                branch,
            )
            .with_defaults(crate::rebase_actions::DEFAULTS),
        )
    }

    pub fn cherry_pick_transient(ctx: crate::sequence_actions::Sequencing) -> Self {
        let switches = crate::sequence_actions::cherry_pick_switches(ctx.in_progress);
        Modal::CherryPick(
            Transient::new(ctx, switches, crate::sequence_actions::CHERRY_PICK_ACTIONS)
                .with_defaults(crate::sequence_actions::CHERRY_PICK_DEFAULTS)
                .with_incompatible(crate::sequence_actions::CHERRY_PICK_INCOMPATIBLE),
        )
    }

    pub fn revert_transient(ctx: crate::sequence_actions::Sequencing) -> Self {
        let switches = crate::sequence_actions::revert_switches(ctx.in_progress);
        Modal::Revert(
            Transient::new(ctx, switches, crate::sequence_actions::REVERT_ACTIONS)
                .with_defaults(crate::sequence_actions::REVERT_DEFAULTS),
        )
    }

    pub fn tag_transient() -> Self {
        Modal::Tag(Transient::new(
            (),
            crate::tag_actions::SWITCHES,
            crate::tag_actions::ACTIONS,
        ))
    }

    pub fn worktree_transient() -> Self {
        Modal::Worktree(Transient::new(
            (),
            crate::worktree_actions::SWITCHES,
            crate::worktree_actions::ACTIONS,
        ))
    }

    pub fn reset_transient(branch: &str) -> Self {
        Modal::Reset(Transient::new(
            branch.to_string(),
            crate::reset_actions::SWITCHES,
            crate::reset_actions::ACTIONS,
        ))
    }

    /// `merging` is resolved when the popup opens, not per keypress: Magit
    /// asks `magit-merge-in-progress-p` once while laying the popup out,
    /// and the answer can't change while it is on screen.
    pub fn merge_transient(merging: bool) -> Self {
        Modal::Merge(Transient::new(
            merging,
            crate::merge_actions::switches(merging),
            crate::merge_actions::ACTIONS,
        ))
    }

    /// `branch` heads the configure column ("Configure main"), which Magit
    /// builds dynamically from the checked-out branch.
    pub fn branch_transient(branch: &str) -> Self {
        Modal::Branch(Transient::with_subject(
            branch.to_string(),
            branch_actions::SWITCHES,
            branch_actions::ACTIONS,
            branch,
        ))
    }

    /// `status_buffer` is which buffer `?` was pressed in: Magit's dispatch
    /// popup gates its two `j` rows on the major mode, so the popup has to
    /// be told where it opened.
    pub fn dispatch_transient(status_buffer: bool) -> Self {
        Modal::Help(Transient::new(
            crate::dispatch_actions::Ctx { status_buffer },
            &[],
            crate::dispatch_actions::ACTIONS,
        ))
    }

    pub fn confirm(prompt: String, pending: PendingAction) -> Self {
        Modal::Confirm {
            prompt,
            choices: vec![('y', pending.into())],
        }
    }

    pub fn choose(prompt: String, choices: Vec<(char, PendingAction)>) -> Self {
        Modal::Confirm {
            prompt,
            choices: choices.into_iter().map(|(c, p)| (c, p.into())).collect(),
        }
    }

    /// A prompt whose answers change what the session shows rather than
    /// what the repository holds - each hands its tag to
    /// `App::dispatch_from_modal`.
    /// A bare prompt sequence, run against `service` so a step's picker and
    /// prefill can read the repository as a transient's would.
    pub fn prompt(
        service: &(dyn GitService + 'static),
        steps: &'static [crate::transient::Step<dyn GitService>],
        tag: u8,
    ) -> Self {
        Modal::Prompt(crate::transient::Prompt::open(service, steps, tag))
    }

    /// Like [`Modal::prompt`], but with the showing step's own wording
    /// overridden by something resolved before the prompt opened - a
    /// `Step`'s `prompt`/`prompt_for` can only ever see `&Env` (the
    /// service), never `Ctx`/App state, so this is the escape hatch for a
    /// prompt whose wording needs something a `Step` cannot compute
    /// itself. `magit-file-rename`'s `"Move %s to destination: "` is the
    /// one case so far.
    pub fn prompt_with(
        service: &(dyn GitService + 'static),
        steps: &'static [crate::transient::Step<dyn GitService>],
        tag: u8,
        prompt_override: String,
    ) -> Self {
        Modal::Prompt(crate::transient::Prompt::open_with_prompt(
            service,
            steps,
            tag,
            Some(prompt_override),
        ))
    }

    /// A one-answer confirmation that hands a tag *and* its data back,
    /// for a command whose second half is the session's rather than the
    /// service's.
    pub fn confirm_tagged(prompt: String, tag: u8, answers: Vec<String>) -> Self {
        Modal::Confirm {
            prompt,
            choices: vec![('y', Answer::Dispatch { tag, answers })],
        }
    }

    pub fn choose_tagged(prompt: String, choices: Vec<(char, u8)>) -> Self {
        Modal::Confirm {
            prompt,
            choices: choices
                .into_iter()
                .map(|(c, tag)| {
                    (
                        c,
                        Answer::Dispatch {
                            tag,
                            answers: Vec::new(),
                        },
                    )
                })
                .collect(),
        }
    }

    /// The popup's own heading, used to say which one just finished, and
    /// (via `view()`) what its own title bar reads.
    ///
    /// `Help`/`Jump` used to carry a second, independent copy of this
    /// string in `app/view.rs`'s old `modal_view`, and the two had already
    /// drifted ("Dispatch"/"Jump to" here vs. "Transient and dwim
    /// commands"/"Jump to section" there) - found while consolidating the
    /// two into one. Neither popup's rows ever produce `Outcome::Run` (both
    /// tables are entirely `Command::Dispatch`), so this function's old
    /// value for those two was dead text - nothing ever read it - and is
    /// corrected here to the one that was actually rendered, rather than
    /// the reverse.
    pub fn title(&self) -> &'static str {
        match self {
            Modal::Confirm { .. } => "Confirm",
            Modal::Prompt(_) => "Prompt",
            Modal::Commit(_) => "Commit",
            Modal::Stash(_) => "Stash",
            Modal::Push(_) => "Push",
            Modal::Fetch(_) => "Fetch",
            Modal::Pull(_) => "Pull",
            Modal::Merge(_) => "Merge",
            Modal::Reset(_) => "Reset",
            Modal::Diff(_) => "Diff",
            Modal::Branch(_) => "Branch",
            Modal::LogMenu(_) => "Log",
            Modal::Bisect(_) => "Bisect",
            Modal::Gitignore(_) => "Gitignore",
            Modal::ShowRefs(_) => "Show refs",
            Modal::Clone(_) => "Clone",
            Modal::Notes(_) => "Note",
            Modal::Submodule(_) => "Submodule",
            Modal::Patch(_) => "Create or apply patches",
            Modal::PatchCreate(_) => "Create patches",
            Modal::Am(_) => "Apply patches",
            Modal::PatchApply(_) => "Apply plain patch",
            Modal::Subtree(_) => "Subtree",
            Modal::SubtreeImport(_) => "Import subtrees",
            Modal::SubtreeExport(_) => "Export subtrees",
            Modal::DiffRefresh(_) => "Diff refresh",
            Modal::LogRefresh(_) => "Log refresh",
            Modal::Worktree(_) => "Worktree",
            Modal::Jump(_) => "Jump to section",
            Modal::Tag(_) => "Tag",
            Modal::Remote(_) => "Remote",
            Modal::RemoteConfigure(_) => "Configure remote",
            Modal::BranchConfigure(_) => "Configure branch",
            Modal::Rebase(_) => "Rebase",
            Modal::Run(_) => "Run",
            Modal::CherryPick(_) => "Cherry-pick",
            Modal::Revert(_) => "Revert",
            Modal::Help(_) => "Transient and dwim commands",
        }
    }

    /// Everything the renderer needs to draw the open popup, if any -
    /// consolidated here rather than read from outside: presentation used
    /// to reach into these variants directly (in `wagit-app/src/app/view.rs`),
    /// now it's the type's own responsibility, reusing `title()` rather than
    /// re-spelling every popup's name a second time.
    pub fn view(&self) -> ModalView<'_> {
        match self {
            Modal::Confirm { prompt, .. } => ModalView::Confirm { prompt },
            // The same widget a transient's own step opens - there is just
            // no popup behind this one.
            Modal::Prompt(prompt) => {
                let view = prompt.view();
                if view.chars_only {
                    ModalView::Confirm {
                        prompt: view.prompt,
                    }
                } else {
                    ModalView::Input {
                        prompt: view.prompt,
                        typed: view.typed,
                        candidates: view.candidates.map(|c| CandidateList {
                            matches: c.matches,
                            selected: c.selected,
                        }),
                    }
                }
            }
            Modal::Commit(t) => transient_view(self.title(), t),
            Modal::Stash(t) => transient_view(self.title(), t),
            Modal::Push(t) => transient_view(self.title(), t),
            Modal::Fetch(t) => transient_view(self.title(), t),
            Modal::Pull(t) => transient_view(self.title(), t),
            Modal::Merge(t) => transient_view(self.title(), t),
            Modal::Reset(t) => transient_view(self.title(), t),
            Modal::Diff(t) => transient_view(self.title(), t),
            Modal::Branch(t) => transient_view(self.title(), t),
            Modal::Help(t) => transient_view(self.title(), t),
            Modal::LogMenu(t) => transient_view(self.title(), t),
            Modal::Bisect(t) => transient_view(self.title(), t),
            Modal::Gitignore(t) => transient_view(self.title(), t),
            Modal::ShowRefs(t) => transient_view(self.title(), t),
            Modal::Clone(t) => transient_view(self.title(), t),
            Modal::Notes(t) => transient_view(self.title(), t),
            Modal::Submodule(t) => transient_view(self.title(), t),
            Modal::Patch(t) => transient_view(self.title(), t),
            Modal::PatchCreate(t) => transient_view(self.title(), t),
            Modal::Am(t) => transient_view(self.title(), t),
            Modal::PatchApply(t) => transient_view(self.title(), t),
            Modal::Subtree(t) => transient_view(self.title(), t),
            Modal::SubtreeImport(t) => transient_view(self.title(), t),
            Modal::SubtreeExport(t) => transient_view(self.title(), t),
            Modal::DiffRefresh(t) => transient_view(self.title(), t),
            Modal::LogRefresh(t) => transient_view(self.title(), t),
            Modal::Worktree(t) => transient_view(self.title(), t),
            Modal::Jump(t) => transient_view(self.title(), t),
            Modal::Tag(t) => transient_view(self.title(), t),
            Modal::Remote(t) => transient_view(self.title(), t),
            Modal::RemoteConfigure(t) => transient_view(self.title(), t),
            Modal::BranchConfigure(t) => transient_view(self.title(), t),
            Modal::Rebase(t) => transient_view(self.title(), t),
            Modal::Run(t) => transient_view(self.title(), t),
            Modal::CherryPick(t) => transient_view(self.title(), t),
            Modal::Revert(t) => transient_view(self.title(), t),
        }
    }

    pub fn log_menu() -> Self {
        Modal::LogMenu(
            Transient::new(
                (),
                crate::log_actions::SWITCHES,
                crate::log_actions::ACTIONS,
            )
            .with_value_options(crate::log_actions::VALUE_OPTIONS)
            .with_choice_options(crate::log_actions::CHOICE_OPTIONS)
            .with_defaults(crate::log_actions::DEFAULTS)
            .with_default_values(crate::log_actions::DEFAULT_VALUES),
        )
    }

    /// `B`. `in_progress` decides which of two mutually exclusive action
    /// groups is offered, resolved once when the popup opens - the same
    /// shape the cherry-pick and revert popups use.
    pub fn bisect(in_progress: bool) -> Self {
        Modal::Bisect(Transient::new(
            in_progress,
            crate::bisect_actions::switches(in_progress),
            crate::bisect_actions::ACTIONS,
        ))
    }

    /// `i`. Magit's popup has no switches at all, and its `[Skip
    /// worktree]`/`[Assume unchanged]` groups are level 7 - hidden at
    /// Doom's default verbosity, so absent here.
    pub fn gitignore(path: Option<String>) -> Self {
        Modal::Gitignore(Transient::new(path, &[], crate::gitignore_actions::ACTIONS))
    }

    /// `o`. Magit's seven switches and nine rows.
    pub fn submodule() -> Self {
        Modal::Submodule(Transient::new(
            (),
            crate::submodule_actions::SWITCHES,
            crate::submodule_actions::ACTIONS,
        ))
    }

    /// `W`. `in_diff_buffer` gates `s` alone - magit's `magit-patch-save`
    /// is a `user-error` elsewhere.
    pub fn patch(in_diff_buffer: bool) -> Self {
        Modal::Patch(Transient::new(
            in_diff_buffer,
            &[],
            crate::patch_actions::ROOT_ACTIONS,
        ))
    }

    pub fn patch_create() -> Self {
        Modal::PatchCreate(
            Transient::new(
                (),
                crate::patch_actions::CREATE_SWITCHES,
                crate::patch_actions::CREATE_ACTIONS,
            )
            .with_value_options(crate::patch_actions::CREATE_VALUE_OPTIONS)
            .with_incompatible(crate::patch_actions::CREATE_INCOMPATIBLE),
        )
    }

    /// `w`. A sequence under way replaces the rows rather than adding to
    /// them, so the state is resolved once, when the popup opens.
    pub fn am(in_progress: bool) -> Self {
        Modal::Am(
            Transient::new(
                in_progress,
                crate::am_actions::switches(in_progress),
                crate::am_actions::ACTIONS,
            )
            .with_value_options(crate::am_actions::VALUE_OPTIONS)
            .with_defaults(crate::am_actions::DEFAULTS),
        )
    }

    pub fn patch_apply() -> Self {
        Modal::PatchApply(Transient::new(
            (),
            crate::am_actions::APPLY_SWITCHES,
            crate::am_actions::APPLY_ACTIONS,
        ))
    }

    /// `O`, which carries no arguments of its own.
    pub fn subtree() -> Self {
        Modal::Subtree(Transient::new(
            (),
            &[],
            crate::subtree_actions::ROOT_ACTIONS,
        ))
    }

    pub fn subtree_import() -> Self {
        Modal::SubtreeImport(
            Transient::new(
                (),
                crate::subtree_actions::IMPORT_SWITCHES,
                crate::subtree_actions::IMPORT_ACTIONS,
            )
            .with_value_options(crate::subtree_actions::IMPORT_VALUE_OPTIONS),
        )
    }

    pub fn subtree_export() -> Self {
        Modal::SubtreeExport(
            Transient::new(
                (),
                crate::subtree_actions::EXPORT_SWITCHES,
                crate::subtree_actions::EXPORT_ACTIONS,
            )
            .with_value_options(crate::subtree_actions::EXPORT_VALUE_OPTIONS),
        )
    }

    /// `T`. A notes merge under way replaces the rows rather than adding
    /// to them, so the state is resolved once, when the popup opens.
    pub fn notes(merging: bool) -> Self {
        Modal::Notes(
            Transient::new(
                merging,
                crate::notes_actions::switches(merging),
                crate::notes_actions::ACTIONS,
            )
            .with_value_options(crate::notes_actions::VALUE_OPTIONS)
            .with_choice_options(crate::notes_actions::CHOICE_OPTIONS),
        )
    }

    /// `C`. Magit's own six switches and four rows.
    pub fn clone() -> Self {
        Modal::Clone(
            Transient::new(
                (),
                crate::clone_actions::SWITCHES,
                crate::clone_actions::ACTIONS,
            )
            .with_value_options(crate::clone_actions::VALUE_OPTIONS),
        )
    }

    /// `y`. Magit's own six switches and four actions.
    pub fn show_refs(in_refs_buffer: bool, options: crate::transient::Options) -> Self {
        Modal::ShowRefs(
            Transient::new(
                in_refs_buffer,
                crate::show_refs_actions::SWITCHES,
                crate::show_refs_actions::ACTIONS,
            )
            .with_value_options(crate::show_refs_actions::VALUE_OPTIONS)
            .with_options(options),
        )
    }

    /// `D`. Shares `SWITCHES` with the `d` popup, as magit shares one
    /// `magit-diff-infix-arguments` group between the two. `plain` is
    /// whether a plain diff is showing rather than a revision or a stash,
    /// which is the only thing any of its rows turns on.
    pub fn diff_refresh(plain: bool, options: crate::transient::Options) -> Self {
        Modal::DiffRefresh(
            Transient::new(
                plain,
                crate::diff_actions::SWITCHES,
                crate::diff_refresh_actions::ACTIONS,
            )
            .with_value_options(crate::diff_actions::VALUE_OPTIONS)
            .with_options(options),
        )
    }

    /// `L`. Shares `SWITCHES` with the `l` popup - magit shares one
    /// `magit-log-infix-arguments` group between the two - but its actions
    /// are the Refresh/Margin/Toggle rows, and it opens holding the
    /// buffer's own arguments rather than magit's defaults.
    pub fn log_refresh(options: crate::transient::Options) -> Self {
        Modal::LogRefresh(
            Transient::new(
                (),
                crate::log_actions::SWITCHES,
                crate::log_actions::REFRESH_ACTIONS,
            )
            .with_value_options(crate::log_actions::VALUE_OPTIONS)
            .with_choice_options(crate::log_actions::CHOICE_OPTIONS)
            .with_options(options),
        )
    }

    /// Routes a keypress to the active transient, or handles Esc/`q` for
    /// the two static viewers. `service` is what every transient's command
    /// closures read from - see `transient`'s doc comment on why
    /// it's a narrow `&dyn GitService` rather than `&App`.
    pub fn handle_key(
        &mut self,
        service: &(dyn GitService + 'static),
        key: Key,
        _metrics: wagit_view::Metrics,
    ) -> Outcome<dyn GitService, GitError> {
        match self {
            // An offered answer wins over the cancel keys, and has to:
            // magit's verbosity prompt offers `[n]othing`, which means set
            // it to nothing rather than abandon the prompt. Only a `n`/`q`
            // that names no answer cancels.
            Modal::Confirm { choices, .. } => match key.code {
                KeyCode::Char(c) if choices.iter().any(|(key, _)| *key == c) => {
                    match choices.iter().find(|(key, _)| *key == c) {
                        // Run here and now: everything a confirmation
                        // guards is local and fast. See `Outcome::Done`.
                        Some((_, Answer::Run(pending))) => Outcome::Done(pending.run(service)),
                        Some((_, Answer::Dispatch { tag, answers })) => Outcome::Dispatch {
                            tag: *tag,
                            answers: answers.clone(),
                        },
                        None => Outcome::None,
                    }
                }
                KeyCode::Char('n') | KeyCode::Char('q') | KeyCode::Esc => Outcome::Close,
                // Anything that isn't an offered answer is ignored rather
                // than treated as "no", matching Emacs's `y-or-n-p`.
                _ => Outcome::None,
            },
            Modal::Prompt(prompt) => prompt.handle_key(service, key),
            Modal::Commit(t) => t.handle_key(service, key),
            Modal::Stash(t) => t.handle_key(service, key),
            Modal::Push(t) => t.handle_key(service, key),
            Modal::Fetch(t) => t.handle_key(service, key),
            Modal::Pull(t) => t.handle_key(service, key),
            Modal::Merge(t) => t.handle_key(service, key),
            Modal::Reset(t) => t.handle_key(service, key),
            Modal::Diff(t) => t.handle_key(service, key),
            Modal::Branch(t) => t.handle_key(service, key),
            Modal::Help(t) => t.handle_key(service, key),
            Modal::LogMenu(t) => t.handle_key(service, key),
            Modal::Bisect(t) => t.handle_key(service, key),
            Modal::Gitignore(t) => t.handle_key(service, key),
            Modal::ShowRefs(t) => t.handle_key(service, key),
            Modal::Clone(t) => t.handle_key(service, key),
            Modal::Notes(t) => t.handle_key(service, key),
            Modal::Submodule(t) => t.handle_key(service, key),
            Modal::Patch(t) => t.handle_key(service, key),
            Modal::PatchCreate(t) => t.handle_key(service, key),
            Modal::Am(t) => t.handle_key(service, key),
            Modal::PatchApply(t) => t.handle_key(service, key),
            Modal::Subtree(t) => t.handle_key(service, key),
            Modal::SubtreeImport(t) => t.handle_key(service, key),
            Modal::SubtreeExport(t) => t.handle_key(service, key),
            Modal::DiffRefresh(t) => t.handle_key(service, key),
            Modal::LogRefresh(t) => t.handle_key(service, key),
            Modal::Worktree(t) => t.handle_key(service, key),
            Modal::Jump(t) => t.handle_key(service, key),
            Modal::Tag(t) => t.handle_key(service, key),
            Modal::Remote(t) => t.handle_key(service, key),
            Modal::RemoteConfigure(t) => t.handle_key(service, key),
            Modal::BranchConfigure(t) => t.handle_key(service, key),
            Modal::Rebase(t) => t.handle_key(service, key),
            Modal::Run(t) => t.handle_key(service, key),
            Modal::CherryPick(t) => t.handle_key(service, key),
            Modal::Revert(t) => t.handle_key(service, key),
        }
    }
}

/// A transient renders as its open input step if it has one, and as its
/// switch/action grid otherwise - the input step replaces that display
/// rather than appearing alongside it.
fn transient_view<'a, Ctx>(
    title: &'static str,
    transient: &'a Transient<dyn GitService, Ctx, GitError>,
) -> ModalView<'a>
where
    Ctx: Clone + Send + 'static,
{
    match transient.input_view() {
        // A `magit-read-char-case` step has nothing to edit, so it draws as
        // the one-line question it is - the same widget a confirmation uses,
        // which is what magit's own prompt is.
        Some(input) if input.chars_only => ModalView::Confirm {
            prompt: input.prompt,
        },
        Some(input) => ModalView::Input {
            prompt: input.prompt,
            typed: input.typed,
            candidates: input.candidates.map(|c| CandidateList {
                matches: c.matches,
                selected: c.selected,
            }),
        },
        None => {
            let options = transient.options();
            ModalView::Transient {
                title,
                // Resolve each switch's on/off here rather than shipping the
                // toggled-chord set for the renderer to cross-reference.
                switches: transient
                    .switches()
                    .iter()
                    .map(|s| SwitchRow {
                        group: s.group,
                        chord: s.key,
                        label: s.label,
                        supported: s.enabled,
                        on: options.contains(s.key),
                        value: options.value(s.key).map(str::to_string),
                    })
                    .collect(),
                groups: transient.grouped_actions(),
            }
        }
    }
}
