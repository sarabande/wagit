//! The popup layer: `Modal` wraps a `Transient` (commit/stash/push) or is
//! one of the two static viewers (recent-commit log, help) - see the
//! `transient` crate for the generic `Transient`/`TransientAction`
//! engine this delegates to.
//!
//! This is the state/dispatch half only - `handle_key` and the
//! constructors. The rendering half lives in `wagit-render`'s `modal_view`,
//! which reads these variants directly.

use crate::transient::{Key, KeyCode, Outcome, Transient};
use std::borrow::Cow;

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
    /// `K` over a region (#128). Plural because magit's own body runs one
    /// `git rm` for the whole selection, unlike `DiscardFiles` above,
    /// which really does loop.
    UntrackFiles {
        paths: Vec<String>,
        force: bool,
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
    /// `magit-update-default-branch`'s write half, behind its `y-or-n-p`.
    /// Local and fast (a rename plus a few `--set-upstream-to` calls), so
    /// it runs straight through like every other confirmed action rather
    /// than being handed to a worker - the slow part, the fetch, already
    /// happened before the question was asked.
    UpdateDefaultBranch {
        remote: String,
        newname: String,
        oldname: String,
    },
    /// `m a` Absorb, behind `magit--merge-absorb`'s `yes-or-no-p` - which
    /// it asks only when the branch being absorbed is the main branch.
    /// `switches` rides along because the popup's arguments are read when
    /// the row runs, and the question is asked in between.
    AbsorbBranch {
        branch: String,
        ff_only: bool,
        no_ff: bool,
        strategy: Option<String>,
    },
    DropStash {
        index: u32,
    },
    /// `z k` over a region (#132). A **loop**, unlike `DeleteTags` beside
    /// it - `magit-stash-drop`'s body really does run one `git stash drop`
    /// per stash - and the order is the caller's, already reversed: a
    /// stash is named by its position, so dropping `stash@{0}` renumbers
    /// every stash above it.
    DropStashes {
        indices: Vec<u32>,
    },
    /// One side of a conflicted file, or the markers put back.
    ResolveConflict {
        path: String,
        reason: ConflictReason,
        side: Side,
    },
    /// `t k` over a region (#132). Plural because `magit-tag-delete`'s
    /// body is one `git tag -d TAGS` for whatever the region marked -
    /// `UntrackFiles`' shape rather than `DiscardFiles`' loop.
    DeleteTags {
        names: Vec<String>,
    },
    /// `b k` over a region, and the answer to its unmerged question
    /// (#131). One `git branch -d`/`-D` for the whole set, as magit's own
    /// body runs - so a set git refuses is refused as a set.
    DeleteBranches {
        names: Vec<String>,
        force: bool,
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
    /// `pub(crate)` rather than private: a row whose confirmation is
    /// *conditional* has to be able to run the same action unguarded when
    /// the condition does not hold, so the merge popup's absorb/dissolve
    /// dispatch calls this directly.
    pub(crate) fn run(&self, service: &dyn GitService) -> Result<(), GitError> {
        match self {
            PendingAction::DiscardFiles { paths, untracked } => {
                for path in paths {
                    service.discard_file(path, *untracked)?;
                }
                Ok(())
            }
            PendingAction::UntrackFiles { paths, force } => {
                let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                service.untrack_files(&refs, *force)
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
            PendingAction::UpdateDefaultBranch {
                remote,
                newname,
                oldname,
            } => wagit_domain::default_branch::set(service, remote, newname, oldname),
            PendingAction::AbsorbBranch {
                branch,
                ff_only,
                no_ff,
                strategy,
            } => wagit_domain::merge::absorb(
                service,
                branch,
                wagit_domain::merge::Switches {
                    ff_only: *ff_only,
                    no_ff: *no_ff,
                    strategy: strategy.as_deref(),
                },
            ),
            PendingAction::DropStash { index } => service.stash_drop(*index),
            PendingAction::DropStashes { indices } => {
                for index in indices {
                    service.stash_drop(*index)?;
                }
                Ok(())
            }
            // One `git tag -d TAGS` for the whole set, as
            // `magit-tag-delete`'s own body is - not a loop.
            PendingAction::DeleteTags { names } => service.delete_tags(names),
            PendingAction::DeleteBranches { names, force } => {
                wagit_domain::branch::delete(service, names, *force)
            }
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

/// What a bare prompt was opened *on*.
///
/// [`crate::transient::Prompt`] has carried a `ctx` slot since it was
/// written, and `Modal::Prompt` pinned it to `()` - so seven flows parked
/// their payload in a one-shot cell on `App` instead, set in one place and
/// taken in another with nothing pairing the two. This is that slot, used.
///
/// **`None` is spelled out rather than defaulted.** The type has no
/// `Default`, so every prompt says what it was opened on - the same call
/// `EntryMode` and `Match` make, and for the same reason: a payload that
/// can be omitted without thinking about it is one somebody will omit.
///
/// **Only `Modal::Prompt` carries it.** Every flow converted here opens a
/// prompt; none is answered by a `Modal::Confirm`, so giving `Confirm` the
/// same field would be a channel with no user. It extends there the day one
/// needs it.
#[derive(Debug)]
pub enum PromptCtx {
    /// The prompt carries nothing of its own.
    None,
    /// `R` (`magit-file-rename`) - the file being moved.
    Rename(String),
    /// `j`'s revision read (#161) - the DEF its picker opens holding.
    ///
    /// Resolved before the prompt opens because magit's is not a constant:
    /// `(or (and$ (magit-commit-at-point) (magit-rev-fixup-target $))
    /// (magit-get-current-branch))` needs the row under point and a git
    /// read over it, neither of which a step table can do for itself.
    JumpToRevision { default: String },
    /// `d d`'s `_` arm - the diff arguments the popup was holding when it
    /// closed, which magit reads inside the transient's own extent.
    DwimArgs(wagit_domain::types::DiffArgs),
    /// `C s` under a prefix argument - everything the clone already
    /// answered, parked while the depth is read (#155).
    ///
    /// magit asks the depth *last*, inside the same command invocation,
    /// so nothing has to be carried there. wagit's steps are done and the
    /// popup closed by then, so the three answers and the switches ride
    /// here - ADR 0006 again.
    CloneDepth {
        repository: String,
        directory: String,
        args: wagit_domain::types::CloneArgs,
    },
    /// `! m`'s `--tool=`, parked while the file is read (#155). The
    /// settings popup is closed by then, as `d d`'s is.
    MergetoolTool(Option<String>),
    /// `d w` under a prefix argument - the same parking, for the same
    /// reason: the popup is gone by the time the revision is answered, so
    /// the switches it was holding ride on the prompt.
    ///
    /// Deliberately *not* merged with [`Self::DwimArgs`] though the payload
    /// matches. They are answered by different tags reaching different
    /// reads - `d d` resolves a range, this a single revision - and a
    /// shared variant would leave the tag as the only thing keeping them
    /// apart, which is the ambiguity `push_pull` paid for and
    /// `dispatch/sync.rs` undid.
    WorktreeArgs(wagit_domain::types::DiffArgs),
    /// `t r` (`magit-tag-release`) - whether the tag is forced, and the
    /// question magit composed for it: its two asking cases word it
    /// differently and one names the previous tag, so the wording is a
    /// runtime value like any other.
    TagRelease { force: bool, prompt: String },
    /// `b l`'s third arm - the branch about to be created, asked before
    /// its starting point.
    NewBranch(String),
    /// `u` - the branch whose upstream is being set, and whether `b`'s own
    /// popup or `C`'s sub-popup asked, so the right one is reopened.
    Upstream { branch: String, is_configure: bool },
    /// `magit-update-default-branch`'s two reading branches - the remote
    /// and the name it now uses.
    DefaultBranch { remote: String, newname: String },
    /// `x` (`magit-reset-quickly`) - whether the prefix argument was armed
    /// when the row ran, which is `magit-reset-quickly`'s own `hard`
    /// parameter (#123).
    ///
    /// It rides here rather than being re-read when the answer comes back,
    /// because by then it is gone: the flag is spent by the keypress that
    /// opened this prompt. ADR 0006 is exactly this case.
    ResetQuickly { hard: bool },
    /// `A h`'s conditional second read - the commit, where it is going, and
    /// the popup's switches.
    ///
    /// `args` is `pub(crate)`-only, but an enum variant's fields always
    /// share the enum's own visibility (`E0449` - there is no narrower
    /// modifier to give one field) and `PromptCtx` has to stay `pub` for
    /// the variants other tests do match on. Nothing outside the crate
    /// ever names `Cherry` or its field, so the leak is real but inert.
    #[allow(private_interfaces)]
    Cherry {
        commit: String,
        dst: String,
        args: crate::app::dispatch::CherryArgs,
    },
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
    Prompt(crate::transient::Prompt<dyn GitService, PromptCtx>),
    Commit(Transient<dyn GitService, Option<String>, GitError>),
    Stash(Transient<dyn GitService, stash_actions::Ctx, GitError>),
    Push(Transient<dyn GitService, (), GitError>),
    Fetch(Transient<dyn GitService, (), GitError>),
    Pull(Transient<dyn GitService, (), GitError>),
    Merge(Transient<dyn GitService, crate::merge_actions::Merging, GitError>),
    /// `magit-git-mergetool`'s `["Settings"]` group, which `! m` opens
    /// under a prefix argument - see `crate::mergetool_actions`.
    Mergetool(Transient<dyn GitService, crate::mergetool_actions::Ctx, GitError>),
    Reset(Transient<dyn GitService, crate::branch_actions::Current, GitError>),
    /// Magit's `magit-diff`. Every row hands a tag back rather than running
    /// anything - see `diff_actions`.
    Diff(Transient<dyn GitService, (), GitError>),
    Branch(Transient<dyn GitService, crate::branch_actions::Current, GitError>),
    LogMenu(Transient<dyn GitService, crate::log_actions::Ctx, GitError>),
    /// Magit's `magit-shortlog`, opened by `l s`.
    Shortlog(Transient<dyn GitService, crate::shortlog_actions::Ctx, GitError>),
    /// Magit's `B`, `magit-bisect`.
    Bisect(Transient<dyn GitService, crate::bisect_actions::Ctx, GitError>),
    /// Magit's `i`, `magit-gitignore`.
    Gitignore(Transient<dyn GitService, crate::gitignore_actions::Ctx, GitError>),
    /// Magit's `>`, `magit-sparse-checkout`.
    Sparse(Transient<dyn GitService, crate::sparse_actions::Ctx, GitError>),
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
    /// but seeded from the showing buffer and applied back to it. Its own
    /// `Ctx` is [`crate::log_actions::RefreshBuffer`] - deliberately not
    /// `crate::log_actions::Ctx` - which of the three buffers `L` reaches
    /// (#166), needed by two of its rows.
    LogRefresh(Transient<dyn GitService, crate::log_actions::RefreshBuffer, GitError>),
    /// Magit's `magit-worktree`, opened with `Z`. Every row hands a tag
    /// back: creating, deleting and visiting all end by re-pointing the
    /// session, which is not a worker's job.
    Worktree(Transient<dyn GitService, crate::worktree_actions::Ctx, GitError>),
    /// Magit's `magit-status-jump`, opened with `j`. Nothing here touches
    /// git at all - every row moves the cursor - so like the diff popup's
    /// rows these hand a tag back rather than becoming a job.
    Jump(Transient<dyn GitService, crate::jump_actions::Sections, GitError>),
    /// `magit-revision-jump` (#163), the menu `j` opens in a revision
    /// buffer for anything but a plain file row - `magit-diff-mode-map`'s
    /// own `j` degrades to `magit-jump-to-diffstat-or-diff` there
    /// instead. Every row moves the cursor, so like `Jump` above these
    /// hand a tag back rather than becoming a job.
    RevisionJump(Transient<dyn GitService, crate::revision_jump_actions::Ctx, GitError>),
    /// `magit-margin-settings`, which `L` opens in every buffer whose
    /// own map overrides `magit-mode-map`'s `L` (#159).
    MarginSettings(Transient<dyn GitService, crate::margin_actions::Ctx, GitError>),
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
        Modal::Commit(
            Transient::new(target, commit_actions::SWITCHES, commit_actions::ACTIONS)
                .with_value_options(commit_actions::VALUE_OPTIONS)
                .with_value_readers(commit_actions::VALUE_READERS),
        )
    }

    pub fn stash_transient(ctx: stash_actions::Ctx) -> Self {
        Modal::Stash(Transient::new(
            ctx,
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
        Modal::Pull(
            Transient::with_subject(
                (),
                crate::pull_actions::SWITCHES,
                crate::pull_actions::ACTIONS,
                branch,
            )
            .with_incompatible(crate::pull_actions::INCOMPATIBLE),
        )
    }

    /// `branch` is the checked-out one: `b` resets a *named* branch, and
    /// which one you are standing on decides whether that moves a ref or
    /// rewinds the worktree too.
    /// `options` is `magit-diff--get-value`'s answer when one of its
    /// buffer or session clauses fired, and `None` when it fell through
    /// to the mode's own defaults - which `with_defaults` below already
    /// applies, so clause 5 stays declared in one place.
    pub fn diff_transient(options: Option<crate::transient::Options>) -> Self {
        let transient = Transient::new(
            (),
            crate::diff_actions::SWITCHES,
            crate::diff_actions::ACTIONS,
        )
        .with_value_options(crate::diff_actions::VALUE_OPTIONS)
        .with_empty_value_options(crate::diff_actions::EMPTY_VALUE_OPTIONS)
        .with_value_readers(crate::diff_actions::VALUE_READERS)
        .with_defaults(crate::diff_actions::DEFAULTS);
        Modal::Diff(match options {
            Some(options) => transient.with_options(options),
            None => transient,
        })
    }

    /// `sections` is resolved from the status outline at open time, as
    /// Magit resolves each row's `:inapt-if-not` while laying the transient
    /// out - nothing can change the buffer underneath while it is up.
    /// `in_refs_buffer` is `v`'s `:if-derived magit-refs-mode`, resolved
    /// when the popup opens - the same call every other predicate here
    /// makes, and enough because a popup cannot outlive its buffer.
    pub fn margin_settings(in_refs_buffer: bool) -> Self {
        Modal::MarginSettings(Transient::new(
            in_refs_buffer,
            crate::margin_actions::SWITCHES,
            crate::margin_actions::ACTIONS,
        ))
    }

    pub fn jump_transient(sections: crate::jump_actions::Sections) -> Self {
        Modal::Jump(Transient::new(
            sections,
            crate::jump_actions::SWITCHES,
            crate::jump_actions::ACTIONS,
        ))
    }

    /// `ctx` is resolved from the revision buffer's own outline at open
    /// time - which sections it actually drew - the same moment Magit's
    /// `:inapt-if-not` predicates are resolved while laying the transient
    /// out.
    pub fn revision_jump(ctx: crate::revision_jump_actions::Ctx) -> Self {
        Modal::RevisionJump(Transient::new(
            ctx,
            crate::revision_jump_actions::SWITCHES,
            crate::revision_jump_actions::ACTIONS,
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
            branch_actions::Current::on(&branch),
            &[],
            crate::branch_actions::CONFIGURE_ACTIONS,
            branch,
        ))
    }

    pub fn run_transient(ctx: crate::run_actions::Ctx) -> Self {
        Modal::Run(Transient::new(
            ctx,
            crate::run_actions::SWITCHES,
            crate::run_actions::ACTIONS,
        ))
    }

    /// `branch` heads the "Rebase <branch> onto" column, as it does in the
    /// push and pull popups.
    pub fn rebase_transient(ctx: crate::rebase_actions::Rebasing, branch: &str) -> Self {
        let switches = crate::rebase_actions::switches(ctx.in_progress);
        Modal::Rebase(
            Transient::with_subject(ctx, switches, crate::rebase_actions::ACTIONS, branch)
                .with_defaults(crate::rebase_actions::DEFAULTS)
                .with_value_options(crate::rebase_actions::VALUE_OPTIONS)
                .with_value_readers(crate::rebase_actions::VALUE_READERS),
        )
    }

    pub fn cherry_pick_transient(ctx: crate::sequence_actions::Sequencing) -> Self {
        let switches = crate::sequence_actions::cherry_pick_switches(ctx.in_progress);
        Modal::CherryPick(
            Transient::new(ctx, switches, crate::sequence_actions::CHERRY_PICK_ACTIONS)
                .with_defaults(crate::sequence_actions::CHERRY_PICK_DEFAULTS)
                .with_incompatible(crate::sequence_actions::CHERRY_PICK_INCOMPATIBLE)
                .with_value_options(crate::sequence_actions::VALUE_OPTIONS)
                .with_value_readers(crate::sequence_actions::VALUE_READERS),
        )
    }

    pub fn revert_transient(ctx: crate::sequence_actions::Sequencing) -> Self {
        let switches = crate::sequence_actions::revert_switches(ctx.in_progress);
        Modal::Revert(
            Transient::new(ctx, switches, crate::sequence_actions::REVERT_ACTIONS)
                .with_defaults(crate::sequence_actions::REVERT_DEFAULTS)
                .with_value_options(crate::sequence_actions::VALUE_OPTIONS)
                .with_value_readers(crate::sequence_actions::VALUE_READERS),
        )
    }

    /// `t`. The region rides on the popup, as every other popup's scope
    /// does: `magit-tag-delete` reads it in the `interactive` spec that
    /// runs when its row fires, and nothing can change it while the popup
    /// is up.
    pub fn tag_transient(ctx: crate::tag_actions::Ctx) -> Self {
        Modal::Tag(Transient::new(
            ctx,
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
            branch_actions::Current::on(branch),
            crate::reset_actions::SWITCHES,
            crate::reset_actions::ACTIONS,
        ))
    }

    /// `magit-git-mergetool`'s `["Settings"]` group.
    pub fn mergetool_transient() -> Self {
        Modal::Mergetool(
            Transient::new(
                (),
                crate::mergetool_actions::SWITCHES,
                crate::mergetool_actions::ACTIONS,
            )
            .with_value_options(crate::mergetool_actions::VALUE_OPTIONS)
            .with_value_readers(crate::mergetool_actions::VALUE_READERS),
        )
    }

    /// `merging` is resolved when the popup opens, not per keypress: Magit
    /// asks `magit-merge-in-progress-p` once while laying the popup out,
    /// and the answer can't change while it is on screen.
    pub fn merge_transient(merging: bool) -> Self {
        Modal::Merge(
            Transient::new(
                merging,
                crate::merge_actions::switches(merging),
                crate::merge_actions::ACTIONS,
            )
            .with_value_options(crate::merge_actions::VALUE_OPTIONS)
            .with_value_readers(crate::merge_actions::VALUE_READERS)
            .with_incompatible(crate::merge_actions::INCOMPATIBLE),
        )
    }

    /// `branch` heads the configure column ("Configure main"), which Magit
    /// builds dynamically from the checked-out branch.
    /// `b`. The region rides on the popup, as every other popup's scope
    /// does - `magit-branch-delete` reads it in the `interactive` spec
    /// that runs when its row fires, and nothing can change it while the
    /// popup is up.
    pub fn branch_transient(ctx: branch_actions::Current, branch: &str) -> Self {
        Modal::Branch(Transient::with_subject(
            ctx,
            branch_actions::SWITCHES,
            branch_actions::ACTIONS,
            branch,
        ))
    }

    /// `status_buffer` is which buffer `?` was pressed in: Magit's dispatch
    /// popup gates its two `j` rows on the major mode, so the popup has to
    /// be told where it opened.
    pub fn dispatch_transient(status_buffer: bool, open_buffers: Vec<&'static str>) -> Self {
        Modal::Help(Transient::new(
            crate::dispatch_actions::Ctx {
                status_buffer,
                open_buffers,
            },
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
        steps: &'static [crate::transient::Step<dyn GitService, PromptCtx>],
        tag: u8,
        ctx: PromptCtx,
    ) -> Self {
        Modal::Prompt(crate::transient::Prompt::open(service, ctx, steps, tag))
    }

    /// Like [`Modal::prompt`], but over candidates the caller computed -
    /// see [`crate::transient::Prompt::open_over`].
    pub fn prompt_over(
        service: &(dyn GitService + 'static),
        steps: &'static [crate::transient::Step<dyn GitService, PromptCtx>],
        tag: u8,
        items: Vec<String>,
        ctx: PromptCtx,
    ) -> Self {
        Modal::Prompt(crate::transient::Prompt::open_over(
            service, ctx, steps, tag, items,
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
            Modal::Mergetool(_) => "Mergetool",
            Modal::Reset(_) => "Reset",
            Modal::Diff(_) => "Diff",
            Modal::Branch(_) => "Branch",
            Modal::LogMenu(_) => "Log",
            Modal::Bisect(_) => "Bisect",
            Modal::Gitignore(_) => "Gitignore",
            Modal::Sparse(_) => "Sparse checkout",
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
            Modal::RevisionJump(_) => "Jump to section",
            Modal::MarginSettings(_) => "Margin",
            Modal::Tag(_) => "Tag",
            Modal::Remote(_) => "Remote",
            Modal::RemoteConfigure(_) => "Configure remote",
            Modal::BranchConfigure(_) => "Configure branch",
            Modal::Shortlog(_) => "Shortlog",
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
            Modal::Confirm { prompt, .. } => ModalView::Confirm {
                prompt: Cow::Borrowed(prompt),
            },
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
            Modal::Mergetool(t) => transient_view(self.title(), t),
            Modal::Reset(t) => transient_view(self.title(), t),
            Modal::Diff(t) => transient_view(self.title(), t),
            Modal::Branch(t) => transient_view(self.title(), t),
            Modal::Help(t) => transient_view(self.title(), t),
            Modal::LogMenu(t) => transient_view(self.title(), t),
            Modal::Bisect(t) => transient_view(self.title(), t),
            Modal::Gitignore(t) => transient_view(self.title(), t),
            Modal::Sparse(t) => transient_view(self.title(), t),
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
            Modal::RevisionJump(t) => transient_view(self.title(), t),
            Modal::MarginSettings(t) => transient_view(self.title(), t),
            Modal::Tag(t) => transient_view(self.title(), t),
            Modal::Remote(t) => transient_view(self.title(), t),
            Modal::RemoteConfigure(t) => transient_view(self.title(), t),
            Modal::BranchConfigure(t) => transient_view(self.title(), t),
            Modal::Shortlog(t) => transient_view(self.title(), t),
            Modal::Rebase(t) => transient_view(self.title(), t),
            Modal::Run(t) => transient_view(self.title(), t),
            Modal::CherryPick(t) => transient_view(self.title(), t),
            Modal::Revert(t) => transient_view(self.title(), t),
        }
    }

    /// `l s`, `magit-shortlog` - a prefix opened from a prefix, so it
    /// arrives through `App::open_sub_transient` and `q` returns to `l`.
    pub fn shortlog(at_point: crate::shortlog_actions::Ctx) -> Self {
        Modal::Shortlog(
            Transient::new(
                at_point,
                crate::shortlog_actions::SWITCHES,
                crate::shortlog_actions::ACTIONS,
            )
            .with_defaults(crate::shortlog_actions::DEFAULTS)
            .with_value_options(crate::shortlog_actions::VALUE_OPTIONS)
            .with_value_readers(crate::shortlog_actions::VALUE_READERS),
        )
    }

    /// `options` is `magit-log--get-value`'s answer when one of its
    /// buffer or session clauses fired - see [`crate::app::App`]'s
    /// `prefix_options`. `None` falls through to the mode defaults the
    /// two builder calls below apply.
    pub fn log_menu(
        at_point: crate::log_actions::Ctx,
        options: Option<crate::transient::Options>,
    ) -> Self {
        let transient = Transient::new(
            at_point,
            crate::log_actions::SWITCHES,
            crate::log_actions::ACTIONS,
        )
        .with_value_options(crate::log_actions::VALUE_OPTIONS)
        .with_choice_options(crate::log_actions::CHOICE_OPTIONS)
        .with_defaults(crate::log_actions::DEFAULTS)
        .with_default_values(crate::log_actions::DEFAULT_VALUES);
        Modal::LogMenu(match options {
            Some(options) => transient.with_options(options),
            None => transient,
        })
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

    /// `>`. `enabled` decides which of two mutually exclusive action
    /// groups is offered *and* whether the `[Arguments for enabling]`
    /// group exists at all - magit nests the latter inside the `:if-not`
    /// half. Resolved once when the popup opens, as `B` resolves its own.
    pub fn sparse(enabled: bool) -> Self {
        Modal::Sparse(Transient::new(
            enabled,
            crate::sparse_actions::switches(enabled),
            crate::sparse_actions::ACTIONS,
        ))
    }

    /// `i`. Magit's popup has no switches at all, and its `[Skip
    /// worktree]`/`[Assume unchanged]` groups are level 7 - hidden at
    /// Doom's default verbosity, so absent here.
    pub fn gitignore(ctx: crate::gitignore_actions::Ctx) -> Self {
        // `g`'s label carries a `{}` that magit computes from
        // `core.excludesFile`; the subject is what fills it.
        let subject = crate::gitignore_actions::excludes_label(&ctx);
        Modal::Gitignore(Transient::with_subject(
            ctx,
            &[],
            crate::gitignore_actions::ACTIONS,
            subject,
        ))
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

    /// `W c`. The region is resolved by the caller and rides on the popup,
    /// as `A`/`V`'s does (#130) - `magit-patch-create` reads it in the
    /// `interactive` spec that runs when its row fires, and nothing can
    /// change it while the popup is up.
    pub fn patch_create(region: Vec<String>) -> Self {
        Modal::PatchCreate(
            Transient::new(
                crate::patch_actions::CreateCtx { region },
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
    /// to them, so the state is resolved once, when the popup opens - and
    /// so is the revision at point, which is what `T T`/`T r`'s prompt
    /// opens on.
    pub fn notes(merging: bool, at_point: Option<String>) -> Self {
        Modal::Notes(
            Transient::new(
                crate::notes_actions::Ctx { merging, at_point },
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
            .with_empty_value_options(crate::diff_actions::EMPTY_VALUE_OPTIONS)
            .with_value_readers(crate::diff_actions::VALUE_READERS)
            .with_options(options),
        )
    }

    /// `L`. Shares `SWITCHES` with the `l` popup - magit shares one
    /// `magit-log-infix-arguments` group between the two - but its actions
    /// are the Refresh/Margin/Toggle rows, and it opens holding the
    /// buffer's own arguments rather than magit's defaults.
    /// `buffer` says which of magit's three reachable buffers (#166)
    /// opened this. The log buffer draws the shared `[Arguments]` groups;
    /// the other two draw the reduced five-row group instead
    /// (`:if-not-mode magit-log-mode`, #168) - live over log-select, whose
    /// `LogArgs` takes all five, dim over status, whose commit sections
    /// cannot yet.
    pub fn log_refresh(
        buffer: crate::log_actions::RefreshBuffer,
        options: crate::transient::Options,
    ) -> Self {
        use crate::log_actions::RefreshBuffer;
        let switches: &'static [crate::transient::Switch] = match buffer {
            RefreshBuffer::Log => crate::log_actions::SWITCHES,
            RefreshBuffer::LogSelect => crate::log_actions::REDUCED_SWITCHES,
            RefreshBuffer::Status => crate::log_actions::REDUCED_SWITCHES_UNWIRED,
        };
        let mut transient = Transient::new(buffer, switches, crate::log_actions::REFRESH_ACTIONS);
        if buffer != RefreshBuffer::Status {
            transient = transient
                .with_value_options(crate::log_actions::VALUE_OPTIONS)
                .with_choice_options(crate::log_actions::CHOICE_OPTIONS);
        }
        Modal::LogRefresh(transient.with_options(options))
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
        prefix: bool,
    ) -> Outcome<dyn GitService, GitError> {
        match self {
            // An offered answer wins over the cancel keys, and has to:
            // magit's verbosity prompt offers `[n]othing`, which means set
            // it to nothing rather than abandon the prompt. Only a `n`/`q`
            // that names no answer cancels.
            // A modified key is not an answer (#156) - the argument is at
            // [`Key::is_unmodified`]. **Both `Char` arms need the guard
            // separately**: the offered answers and the `n`/`q` cancels
            // are different patterns, and each has its own killed mutant.
            Modal::Confirm { choices, .. } => match key.code {
                KeyCode::Char(c)
                    if key.is_unmodified() && choices.iter().any(|(answer, _)| *answer == c) =>
                {
                    match choices.iter().find(|(answer, _)| *answer == c) {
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
                KeyCode::Char('n') | KeyCode::Char('q') if key.is_unmodified() => Outcome::Close,
                KeyCode::Esc => Outcome::Close,
                // Anything that isn't an offered answer is ignored rather
                // than treated as "no", matching Emacs's `y-or-n-p`.
                _ => Outcome::None,
            },
            Modal::Prompt(prompt) => prompt.handle_key(service, key),
            Modal::Commit(t) => t.handle_key(service, key, prefix),
            Modal::Stash(t) => t.handle_key(service, key, prefix),
            Modal::Push(t) => t.handle_key(service, key, prefix),
            Modal::Fetch(t) => t.handle_key(service, key, prefix),
            Modal::Pull(t) => t.handle_key(service, key, prefix),
            Modal::Merge(t) => t.handle_key(service, key, prefix),
            Modal::Mergetool(t) => t.handle_key(service, key, prefix),
            Modal::Reset(t) => t.handle_key(service, key, prefix),
            Modal::Diff(t) => t.handle_key(service, key, prefix),
            Modal::Branch(t) => t.handle_key(service, key, prefix),
            Modal::Help(t) => t.handle_key(service, key, prefix),
            Modal::LogMenu(t) => t.handle_key(service, key, prefix),
            Modal::Bisect(t) => t.handle_key(service, key, prefix),
            Modal::Gitignore(t) => t.handle_key(service, key, prefix),
            Modal::Sparse(t) => t.handle_key(service, key, prefix),
            Modal::ShowRefs(t) => t.handle_key(service, key, prefix),
            Modal::Clone(t) => t.handle_key(service, key, prefix),
            Modal::Notes(t) => t.handle_key(service, key, prefix),
            Modal::Submodule(t) => t.handle_key(service, key, prefix),
            Modal::Patch(t) => t.handle_key(service, key, prefix),
            Modal::PatchCreate(t) => t.handle_key(service, key, prefix),
            Modal::Am(t) => t.handle_key(service, key, prefix),
            Modal::PatchApply(t) => t.handle_key(service, key, prefix),
            Modal::Subtree(t) => t.handle_key(service, key, prefix),
            Modal::SubtreeImport(t) => t.handle_key(service, key, prefix),
            Modal::SubtreeExport(t) => t.handle_key(service, key, prefix),
            Modal::DiffRefresh(t) => t.handle_key(service, key, prefix),
            Modal::LogRefresh(t) => t.handle_key(service, key, prefix),
            Modal::Worktree(t) => t.handle_key(service, key, prefix),
            Modal::Jump(t) => t.handle_key(service, key, prefix),
            Modal::RevisionJump(t) => t.handle_key(service, key, prefix),
            Modal::MarginSettings(t) => t.handle_key(service, key, prefix),
            Modal::Tag(t) => t.handle_key(service, key, prefix),
            Modal::Remote(t) => t.handle_key(service, key, prefix),
            Modal::RemoteConfigure(t) => t.handle_key(service, key, prefix),
            Modal::BranchConfigure(t) => t.handle_key(service, key, prefix),
            Modal::Shortlog(t) => t.handle_key(service, key, prefix),
            Modal::Rebase(t) => t.handle_key(service, key, prefix),
            Modal::Run(t) => t.handle_key(service, key, prefix),
            Modal::CherryPick(t) => t.handle_key(service, key, prefix),
            Modal::Revert(t) => t.handle_key(service, key, prefix),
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
