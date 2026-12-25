//! Everything that turns "what's at point" into a `GitService` call:
//! stage/unstage/discard, visiting a commit's diff, and opening the log.
//! Nothing here touches rendering or cursor movement. "What's at point"
//! itself is resolved by `ContextProvider` (`super::context`) - this module
//! only calls it and dispatches the result.

use wagit_domain::GitError;

/// Which version a conflict line belongs to, and what to call it. `None`
/// for a marker line or an ordinary diff line - neither is *inside* a
/// version.
/// `LineKind::NoNewline` reaches the `_` arm and answers "no side", which
/// is right by construction rather than by luck: a combined diff is the
/// only thing that produces conflict rows, and `git diff --cc` emits no
/// `\ No newline at end of file` even for a conflicted file that
/// genuinely ends mid-line - checked against a real merge conflict, and
/// the reason `combined.rs` never builds that variant at all.
fn conflict_side(kind: LineKind) -> Option<(Keep, &'static str)> {
    match kind {
        LineKind::Our => Some((Keep::Ours, "ours")),
        LineKind::Base => Some((Keep::Base, "the base")),
        LineKind::Their => Some((Keep::Theirs, "theirs")),
        _ => None,
    }
}

fn is_conflict_marker(kind: LineKind) -> bool {
    matches!(
        kind,
        LineKind::OurHeading | LineKind::BaseHeading | LineKind::TheirHeading
    )
}

/// The section names the prompt uses - the same words the header shows.
fn section_title(section: Section) -> &'static str {
    match section {
        Section::Untracked => "Untracked files",
        Section::Unstaged => "Unstaged changes",
        Section::Staged => "Staged changes",
    }
}

/// Whether a `Plain` diff buffer's own query permits `op` - mirrors real
/// Magit's `magit-diff-type` resolution for `magit-diff-mode` buffers.
/// Checked live (`emacs -Q --batch`, `magit-diff-type` after each of
/// `magit-diff-working-tree`/`-staged`/`-unstaged`/`-range`), not assumed:
/// each of Magit's own diff-buffer entry points passes its type
/// *explicitly* to `magit-diff-setup-buffer` rather than deriving it from
/// the range at read time, so the type is a property of *which command
/// opened the buffer*, not of the range text. `magit-diff-working-tree`
/// and `magit-diff-range` both pass `'committed`; `-staged` passes
/// `'staged`; `-unstaged` passes `'unstaged`. `magit-apply` refuses
/// `'unstaged`/`'staged` outright; `magit-reverse` refuses only
/// `'unstaged`/`'untracked` (a `Plain` subject never carries untracked
/// rows - that is the stash buffer's own section), so `'staged` allows a
/// reverse but not an apply.
///
/// `d t` used to have a `CommitFiles` variant listed here; it builds
/// `DiffQuery::Stash` now (#108), which is not a `Plain` subject at all
/// and so never reaches this function - a stash buffer is unconditionally
/// `'committed` by `magit-diff-type`'s first clause.
fn plain_diff_allows(query: &crate::diff_buffer::DiffQuery, op: ApplyOp) -> bool {
    use crate::diff_buffer::DiffQuery;
    match query {
        DiffQuery::Unstaged | DiffQuery::SnapshotUnstaged => false,
        DiffQuery::Staged | DiffQuery::SnapshotStaged => op == ApplyOp::Reverse,
        DiffQuery::Worktree { .. } | DiffQuery::Range { .. } => true,
        // `d p` is `'undefined`, which `magit-diff-type` returns for a
        // `--no-index` typearg and which *neither* `magit-apply` nor
        // `magit-reverse` refuses - they name `'unstaged`/`'staged` and
        // `'unstaged`/`'untracked` respectively. So magit lets the press
        // through and `git apply` is what objects, the patch naming two
        // absolute paths that are no repository's. Reproduced as magit has
        // it rather than refused earlier: the refusal is git's to make.
        DiffQuery::NoIndex { .. } => true,
        DiffQuery::Revision(_) | DiffQuery::Stash(_) | DiffQuery::MergePreview { .. } => {
            unreachable!("a Plain subject's query is never Revision, Stash or MergePreview")
        }
    }
}

use super::context::{ActionTarget, Basis, ContextProvider, Scope, Section};

/// `magit-diff-dwim`'s commit arm: `magit-diff-range "<v>^..<v>"`.
///
/// A **root commit** has no `^`, and magit refuses rather than opening
/// anything: `magit-commit-oid` signals `"<rev> cannot be dereferenced as
/// a commit"` before the buffer is created (checked live). Without the
/// guard gix's own message reaches the status row, crates.io path and all.
fn commit_range(
    service: &dyn wagit_domain::service::GitService,
    sha: &str,
) -> Result<crate::diff_buffer::DiffQuery, GitError> {
    let parent = format!("{sha}^");
    if !service.rev_verify(&parent) {
        return Err(GitError::Refused(format!(
            "{parent} cannot be dereferenced as a commit"
        )));
    }
    Ok(crate::diff_buffer::DiffQuery::Range {
        spec: format!("{sha}^..{sha}"),
        from: parent,
        to: sha.to_string(),
    })
}

use super::{App, Buffer};
use crate::focus::{ActionId, Focus};
use crate::modal::{Modal, PendingAction};
use wagit_domain::merge::{Keep, Side};
use wagit_domain::types::Hunk;
use wagit_view::node::{LineKind, Node};

/// Which of the two operations `apply_target` is being asked to permit -
/// only a `Plain` diff subject needs this: real Magit's `magit-diff-type`
/// resolves *per buffer* for `magit-diff-mode` (unlike the revision/stash
/// buffers' unconditional `'committed`), and `magit-apply`/`magit-reverse`
/// disagree about which of those resolved types they refuse.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ApplyOp {
    Apply,
    Reverse,
}

/// What `a`/`v` act on - see `App::apply_target`.
enum ApplyTarget {
    File {
        path: String,
        kind: wagit_domain::types::ChangeKind,
        mode: wagit_domain::types::EntryMode,
        hunks: Vec<Hunk>,
    },
    Hunk {
        path: String,
        kind: wagit_domain::types::ChangeKind,
        mode: wagit_domain::types::EntryMode,
        hunk: Hunk,
    },
}

/// `magit-remote-prune-refspecs`' all-stale prompt, rendered as
/// `magit-read-char-case` renders it: the clause labels joined with
/// commas, the last one behind "or".
///
/// **The labels and the keys disagree, and that is magit's own.** Its
/// clauses are `?s`, `?r` and `?a` while the first one *reads*
/// `[d]efault` - so the key that replaces the refspecs is `s`, and
/// pressing the advertised `d` does nothing. Reproduced rather than
/// quietly fixed: a wagit that answered `d` would be a different program
/// from the one this is a port of.
fn all_stale_prompt(remote: &str) -> String {
    format!(
        "All of {remote}'s refspecs are stale.  \
         replace with [d]efault refspec, [r]emove remote, or [a]abort"
    )
}

/// The ordinary prune's one confirmation, in magit's own two shapes: a
/// single stale refspec names itself, several are counted.
///
/// `None` where `magit-confirm` asks nothing at all - a lone stale refspec
/// with no tracking refs left, which reaches its `user-error` instead.
fn prune_refspecs_prompt(stale: &[wagit_domain::refspec::Stale]) -> Option<String> {
    match stale {
        [] => None,
        [one] => match one.tracking.as_slice() {
            [] => None,
            [branch] => Some(format!(
                "Prune stale refspec {} and branch {branch}? (y or n)",
                one.refspec
            )),
            many => Some(format!(
                "Prune stale refspec {} and {} branches? (y or n)",
                one.refspec,
                many.len()
            )),
        },
        many => Some(format!(
            "Prune {} stale refspecs and {} branches? (y or n)",
            many.len(),
            many.iter().map(|entry| entry.tracking.len()).sum::<usize>()
        )),
    }
}

/// `magit-tag-prune`'s two confirmations, whose wording it passes as a
/// singular/plural pair: `"Delete %s locally"` beside `"Delete %d tags
/// locally"`. `None` for an empty list, which magit's `magit-confirm`
/// leaves unasked and answers no.
///
/// Magit lists the tags above the plural question (`magit-confirm` joins
/// them with newlines); wagit's confirmation is one line, so it counts
/// them the way its own multi-file discard does.
fn prune_prompt(tags: &[String], where_: &str) -> Option<String> {
    match tags {
        [] => None,
        [tag] => Some(format!("Delete {tag} {where_}? (y or n)")),
        many => Some(format!("Delete {} tags {where_}? (y or n)", many.len())),
    }
}

impl App {
    /// `l`: recent commit history regardless of push state, unlike the
    /// outline's own Recent-commits/Unmerged-into-upstream section, which
    /// switches to unpushed-only once you're ahead - same idea as magit's
    /// separate `l` log view, decoupled from the status buffer's summary.
    pub fn open_log(&mut self) -> Result<(), GitError> {
        // `l` is `magit-log-setup-buffer`, which re-runs the mode.
        self.open_log_with(wagit_domain::types::LogArgs::default(), false)
    }

    /// Opens `magit-log-select`'s buffer: a log you navigate and pick a
    /// commit from, on behalf of the row named by `tag` (#121).
    ///
    /// **The arguments are `LogArgs::default()`, and that is read rather
    /// than inherited.** `magit-log-select-mode` carries its own
    /// `magit-log-default-arguments`, probed as `("--graph" "-n256"
    /// "--decorate")` - byte-identical to `magit-log-mode`'s, but its own
    /// property. Reusing the `l` buffer's live arguments would be wrong on
    /// both counts: they are a different buffer's, and that buffer may
    /// never have been opened.
    ///
    /// Magit reads `(or branch (magit-get-current-branch) "HEAD")` for the
    /// revisions; every wagit caller passes no branch, so this is the
    /// current branch's log - which is what `LogArgs::default()` already
    /// reads.
    pub(crate) fn open_log_select(
        &mut self,
        tag: u8,
        msg: Option<&str>,
        options: crate::transient::Options,
        initial: Option<&str>,
    ) -> Result<(), GitError> {
        let args = wagit_domain::types::LogArgs::default();
        let entries = self.service.log_entries(&args, false)?;
        let subject = crate::log_buffer::header_line_sentence(&args, &self.snapshot.branch.name);
        // Where point starts - `magit-log-select`'s own two rules, the
        // commit the popup was opened on or a walk forward over
        // autosquash commits. See `log_buffer::initial_row`.
        let row = crate::log_buffer::initial_row(&entries, initial);
        let mut log = crate::log_buffer::LogBuffer::open(entries, args, subject);
        // After `open`, which selects row 0 and would otherwise win.
        log.outline.select(row);
        let usage = crate::log_buffer::usage_message(msg);
        // Where `q` and a finished pick come back to. `r` is bound
        // globally, so a selection can be opened from the log buffer as
        // easily as from status, and `magit-mode-bury-buffer` restores the
        // previous buffer rather than a fixed one.
        let return_to = self.active;
        self.log_select = Some(crate::log_buffer::LogSelectBuffer::open(
            log, tag, usage, options, return_to,
        ));
        self.active = crate::app::Buffer::LogSelect;
        Ok(())
    }

    /// `magit-read-unmerged-file` then `git mergetool --gui`, the read
    /// both routes to `! m` share (#155).
    ///
    /// A prompt rather than the row's own step, because the row now has
    /// to decide between this and the settings group first - and that
    /// decision is the handler's, not the engine's.
    pub(crate) fn read_file_then_mergetool(
        &mut self,
        tool: Option<String>,
    ) -> Result<(), GitError> {
        self.modal = Some(crate::modal::Modal::prompt(
            self.service.as_ref(),
            crate::run_actions::RESOLVE_STEPS,
            crate::dispatch_actions::MERGETOOL_FILE,
            crate::modal::PromptCtx::MergetoolTool(tool),
        ));
        Ok(())
    }

    /// `magit-log-select-pick`: take the commit at point and act on it.
    ///
    /// **Buries before it acts**, which is magit's order -
    /// `(magit-mode-bury-buffer 'kill)` and only then `(funcall fun rev)`.
    /// It matters: the row this hands to may open a confirmation of its
    /// own, and that must land over the buffer it returns to rather than
    /// over the selection it has finished with.
    ///
    /// A row that is not a commit picks nothing rather than guessing -
    /// `magit-commit-at-point` is nil on a graph-only line, and magit's
    /// pick then calls its function with nil.
    pub fn log_select_pick(&mut self) -> Result<(), GitError> {
        // Bound globally because wagit's keymap has one table, so the
        // buffer gate is here - the shape `j`'s status-only jump already
        // uses. Magit needs no equivalent: these keys live in
        // `magit-log-select-mode-map` and do not exist elsewhere.
        if self.active != crate::app::Buffer::LogSelect {
            return Ok(());
        }
        let Some(wagit_view::Node::Commit { sha, .. }) = self.focused_node() else {
            return Ok(());
        };
        let commit = sha.clone();
        let (tag, options) = {
            let select = self.log_select();
            (select.tag, select.options.clone())
        };
        let return_to = self.log_select().return_to;
        self.log_select = None;
        self.active = return_to;
        self.dispatch_picked_commit(tag, commit, options)
    }

    /// The log buffer, read with `args` - magit's switches are the buffer's
    /// arguments, so `l` and `L` differ only in where the arguments come
    /// from (the popup's defaults, or the buffer's own).
    ///
    /// `keep_shortstat` is which magit call this is standing in for, and
    /// the two really do differ. `magit-log` goes through
    /// `magit-setup-buffer-internal`, which **reuses** the log buffer and
    /// re-runs its major mode - and `define-derived-mode` begins with
    /// `kill-all-local-variables`, so every buffer-local that is not
    /// marked `permanent-local` is wiped. `magit-log-refresh`'s own `g`
    /// instead assigns `magit-buffer-log-args` and calls `magit-refresh`,
    /// which re-runs no mode and wipes nothing. So `l` resets the
    /// shortstat margin and `L g` keeps it.
    ///
    /// The other three margin fields are on the *other* side of that line
    /// and survive both, because `magit--right-margin-config` - which
    /// `magit-toggle-margin`, `magit-cycle-margin-style` and
    /// `magit-toggle-margin-details` all mutate - carries
    /// `(put ... 'permanent-local t)` (magit-margin.el:57), where
    /// `magit-log-margin-show-shortstat` (magit-log.el:1670) does not.
    /// That asymmetry is invisible in a layout dump and is the reason
    /// this is a parameter rather than one uniform carry-over.
    pub fn open_log_with(
        &mut self,
        args: wagit_domain::types::LogArgs,
        keep_shortstat: bool,
    ) -> Result<(), GitError> {
        let shortstat = keep_shortstat && self.log.as_ref().is_some_and(|log| log.margin_shortstat);
        let entries = self.service.log_entries(&args, shortstat)?;
        let subject = crate::log_buffer::header_line_sentence(&args, &self.snapshot.branch.name);
        // Magit's margin settings are buffer-local and survive a refresh,
        // so re-reading must not quietly put the margin back.
        // Only carry them over from a buffer that exists; a first `l`
        // takes `open`'s own defaults, which are the same values
        // `LogBuffer::empty` used to hand over here.
        let previous = self.log.as_ref().map(|log| log.margin);
        let mut log = crate::log_buffer::LogBuffer::open(entries, args, subject);
        // Through the same `carry_margin` the other four buffers use, so
        // `permanent-local` has one expression rather than five. Carrying
        // the whole of `magit--right-margin-config` as one value is the
        // point of holding it as one: none of the three can be forgotten
        // here individually, and the style *was* forgotten until the
        // shortstat margin landed.
        Self::carry_margin(previous, &mut log.margin);
        log.margin_shortstat = shortstat;
        self.log = Some(log);
        self.active = Buffer::Log;
        Ok(())
    }

    /// `-`, `+` and `=` - `magit-log-set-commit-limit` (magit-log.el:916),
    /// which rewrites the *showing* buffer's `-n` and refreshes, whichever
    /// of magit's four buffers that is.
    ///
    /// **All three keys are bound in `magit-log-mode-map` rather than in
    /// the shared parent - but `magit-log-mode-map` is itself a
    /// **parent**, and #158 asked only what it descends *from*, stopping
    /// one level short.** `magit-log-select-mode-map` (magit-log.el:1756)
    /// and `magit-reflog-mode-map` (magit-reflog.el:133) both carry
    /// `:parent magit-log-mode-map` and `undefined` only their own `C-c`
    /// chords; `magit-stashes-mode` derives from the reflog, inheriting
    /// them a third time. So magit has these live in **four** buffers;
    /// this reaches three of them (#165) - see below for the fourth.
    ///
    /// **The stashes buffer is a recorded divergence, not an oversight,
    /// and it is the one case in the family where implementing the key
    /// would be indistinguishable from leaving it unbound.**
    /// `magit-stashes-refresh-buffer` (magit-stash.el:558) reads
    /// `(reflog magit-buffer-refname)` with **no `-n` anywhere in the
    /// call** - unlike the reflog buffer's own refresh, it never consults
    /// `magit-buffer-log-args` at all, so pressing `+`/`-`/`=` there
    /// mutates a buffer-local variable that is never read back. A real
    /// Magit's stashes list is therefore unbounded regardless of these
    /// keys, and wagit's `StashesBuffer` already reads every stash
    /// unconditionally - so there is nothing to widen, and adding a limit
    /// field with no reader would be exactly the "approximately right"
    /// shape the standing parity rule forbids. This doc used to claim
    /// otherwise ("the other three would each need a mutable limit of
    /// their own") - checking the actual git invocation, not just the
    /// keymap, is what corrected it.
    ///
    /// **`keep_shortstat` on the log buffer's own path is true** because
    /// magit ends this with `(magit-refresh)` - `L g`'s call, which
    /// re-runs no major mode - and not with `magit-log-setup-buffer`,
    /// which does and would wipe `magit-log-margin-show-shortstat` along
    /// with it. The reflog and log-select buffers have no such margin
    /// state riding on a similar asymmetry, so their own re-reads
    /// (`refresh_buffer`) need no equivalent flag.
    pub fn set_commit_limit(
        &mut self,
        change: wagit_domain::log::LimitChange,
    ) -> Result<(), GitError> {
        use wagit_domain::log::commit_limit_after;
        match self.active {
            Buffer::Log => {
                let mut args = self.log().args.clone();
                args.limit = commit_limit_after(args.limit, change);
                self.open_log_with(args, true)
            }
            Buffer::Reflog => {
                self.reflog_mut().limit = commit_limit_after(self.reflog().limit, change);
                self.refresh_buffer(Buffer::Reflog)
            }
            // The candidates a rebase's `k`/`m`/`w`/`select other` is
            // choosing among - re-reading them must not disturb the
            // pending pick, which lives on `tag`/`usage`/`options`/
            // `return_to` rather than on `log`, so `refresh_buffer`
            // leaving those untouched is exactly right.
            Buffer::LogSelect => {
                let mut args = self.log_select().log.args.clone();
                args.limit = commit_limit_after(args.limit, change);
                self.log_select_mut().log.args = args;
                self.refresh_buffer(Buffer::LogSelect)
            }
            _ => Ok(()),
        }
    }

    /// `M P`, `magit-remote-prune-refspecs`: drop the fetch refspecs that
    /// no longer match anything on the remote, and the tracking refs that
    /// existed only because of them.
    ///
    /// Three outcomes, and magit picks between them rather than asking one
    /// question three ways - see `wagit_domain::refspec::Plan`.
    pub(crate) fn begin_prune_refspecs(&mut self, remote: String) -> Result<(), GitError> {
        let variable = format!("remote.{remote}.fetch");
        let refspecs = self.service.config_get_all(&variable);
        // The network read, which is why this is not done while the picker
        // is still open.
        let remote_refs = self.service.remote_refs(&remote)?;
        let tracking = self.service.remote_tracking_refs(&remote)?;
        match wagit_domain::refspec::plan(&refspecs, &remote_refs, &tracking) {
            wagit_domain::refspec::Plan::Nothing => {
                // Magit's `message`, `%S` and all - which is why the
                // remote is quoted.
                self.status = crate::app::Status::Message(format!(
                    "No stale refspecs for remote \"{remote}\""
                ));
                Ok(())
            }
            wagit_domain::refspec::Plan::AllStale => {
                self.pending_prune_refspecs = Some((remote.clone(), Vec::new()));
                self.modal = Some(crate::modal::Modal::choose_tagged(
                    all_stale_prompt(&remote),
                    vec![
                        ('s', crate::dispatch_actions::PRUNE_REFSPECS_DEFAULT),
                        ('r', crate::dispatch_actions::PRUNE_REFSPECS_REMOVE),
                        ('a', crate::dispatch_actions::PRUNE_REFSPECS_ABORT),
                    ],
                ));
                Ok(())
            }
            wagit_domain::refspec::Plan::Prune(stale) => {
                let Some(prompt) = prune_refspecs_prompt(&stale) else {
                    // One stale refspec whose tracking refs are already
                    // gone. `magit-confirm` asks nothing when its item
                    // list is empty and - with no `noabort` here, unlike
                    // `magit-tag-prune`'s two questions - raises
                    // `user-error`, so the command ends without touching
                    // the config.
                    self.status = crate::app::Status::Error("Abort".to_string());
                    return Ok(());
                };
                self.pending_prune_refspecs = Some((remote, stale));
                self.modal = Some(crate::modal::Modal::choose_tagged(
                    prompt,
                    vec![('y', crate::dispatch_actions::PRUNE_REFSPECS_CONFIRMED)],
                ));
                Ok(())
            }
        }
    }

    /// The confirmed prune, and the two ways out of the all-stale prompt.
    pub(crate) fn finish_prune_refspecs(&mut self, tag: u8) -> Result<(), GitError> {
        self.modal = None;
        let Some((remote, stale)) = self.pending_prune_refspecs.take() else {
            return Ok(());
        };
        match tag {
            crate::dispatch_actions::PRUNE_REFSPECS_CONFIRMED => {
                wagit_domain::refspec::prune(self.service.as_ref(), &remote, &stale)?;
            }
            crate::dispatch_actions::PRUNE_REFSPECS_DEFAULT => {
                wagit_domain::refspec::restore_default_refspec(self.service.as_ref(), &remote)?;
            }
            crate::dispatch_actions::PRUNE_REFSPECS_REMOVE => {
                wagit_domain::refspec::remove_remote(self.service.as_ref(), &remote)?;
            }
            // `[a]abort`, which magit spells `user-error`.
            _ => {
                self.status = crate::app::Status::Error("Abort".to_string());
                return Ok(());
            }
        }
        self.refresh()
    }

    /// `t p`, `magit-tag-prune`: compare the local tags against a
    /// remote's, then offer each difference for deletion *separately*.
    ///
    /// Both questions carry magit's `'noabort`, so declining one still
    /// asks the other - which is why this is a small state machine over
    /// `pending_tag_prune` rather than one confirmation.
    pub(crate) fn begin_tag_prune(&mut self, remote: String) -> Result<(), GitError> {
        let local = self.service.list_tags()?;
        let remote_tags = self.service.remote_tags(&remote)?;
        let plan = wagit_domain::tag::prune_plan(&local, &remote_tags);
        if plan.is_empty() {
            // Magit's own `message`, and the whole of what it does here.
            self.status =
                crate::app::Status::Message("Same tags exist locally and remotely".to_string());
            return Ok(());
        }
        self.pending_tag_prune = Some((remote, plan));
        self.ask_tag_prune_local();
        Ok(())
    }

    /// The first question, or straight past it when the remote has every
    /// local tag: `magit-confirm` with an empty list asks nothing and
    /// answers no.
    fn ask_tag_prune_local(&mut self) {
        let Some((_, plan)) = self.pending_tag_prune.as_ref() else {
            return;
        };
        let Some(prompt) = prune_prompt(&plan.local_only, "locally") else {
            return self.ask_tag_prune_remote();
        };
        self.modal = Some(crate::modal::Modal::choose_tagged(
            prompt,
            vec![
                ('y', crate::dispatch_actions::PRUNE_TAGS_LOCAL_YES),
                ('n', crate::dispatch_actions::PRUNE_TAGS_LOCAL_NO),
            ],
        ));
    }

    /// The second question, and then the writes.
    pub(crate) fn ask_tag_prune_remote(&mut self) {
        let Some((_, plan)) = self.pending_tag_prune.as_ref() else {
            return;
        };
        let Some(prompt) = prune_prompt(&plan.remote_only, "from remote") else {
            self.modal = None;
            return;
        };
        self.modal = Some(crate::modal::Modal::choose_tagged(
            prompt,
            vec![
                ('y', crate::dispatch_actions::PRUNE_TAGS_REMOTE_YES),
                ('n', crate::dispatch_actions::PRUNE_TAGS_REMOTE_NO),
            ],
        ));
    }

    /// Runs whatever survived the two questions. Nothing at all if both
    /// were declined, which is magit's own outcome: it clears each list
    /// and then guards both calls on being non-empty.
    pub(crate) fn run_tag_prune(&mut self) -> Result<(), GitError> {
        self.modal = None;
        let Some((remote, plan)) = self.pending_tag_prune.take() else {
            return Ok(());
        };
        if plan.is_empty() {
            return Ok(());
        }
        wagit_domain::tag::prune(self.service.as_ref(), &remote, &plan)?;
        self.refresh()
    }

    /// `t r`'s write half: the tag, and then the refs buffer.
    ///
    /// Opening that buffer is not a flourish - `magit-tag-release` sets a
    /// process sentinel that runs `magit-refs-setup-buffer "HEAD"` once
    /// `git tag` exits, so a release lands you looking at the refs.
    /// Lightweight: `magit-tag-release` passes only its own `-f`, never
    /// the create row's `--annotate`/`--sign`, so there is nothing here to
    /// ask the user for. `HEAD` because that is what the command tags.
    pub(crate) fn create_release_tag(&mut self, name: &str, force: bool) -> Result<(), GitError> {
        self.service
            .create_tag(&wagit_domain::service::TagOptions {
                name,
                rev: "HEAD",
                force,
                edit: false,
                annotate: false,
                sign: false,
                local_user: None,
            })?;
        self.refresh()?;
        self.open_refs_buffer("HEAD".to_string(), Default::default())
    }

    /// "What's at point" is asked of whichever buffer is showing. Nothing
    /// else changes: a log row's `File` path isn't in any working-tree
    /// section, so `section_of` returns `None` and stage/unstage/discard
    /// decline on their own - which is magit's behaviour there too.
    pub(super) fn context(&self) -> ContextProvider<'_> {
        let outline = self.active_outline();
        ContextProvider::new(
            outline.nodes(),
            outline.selected(),
            &self.snapshot,
            outline.region_rows(),
        )
    }

    /// Magit's `S`: stage every *tracked* modification. Untracked files are
    /// deliberately left alone - `magit-stage-modified` does the same, so
    /// "stage all" never sweeps in files you haven't decided to track.
    pub fn stage_all(&mut self) -> Result<(), GitError> {
        let paths = self.context().paths_in(Section::Unstaged);
        if paths.is_empty() {
            return Ok(());
        }
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        self.service.stage_files(&refs)?;
        self.refresh()
    }

    /// Magit's `U`.
    pub fn unstage_all(&mut self) -> Result<(), GitError> {
        let paths = self.context().paths_in(Section::Staged);
        if paths.is_empty() {
            return Ok(());
        }
        let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
        self.service.unstage_files(&refs)?;
        self.refresh()
    }

    /// The file rows a region covers, each with **its own** section, or
    /// `None` when there is no region at all - which is what makes every
    /// command fall through to the row at point, as magit's do (#127).
    ///
    /// Replaces #125's `App::region_file_paths`; why that had to go is
    /// recorded on `ContextProvider::action_targets` and not repeated
    /// here. A review of this change found the reason written in both
    /// places and the two halves reading as though they disagreed.
    fn region_files(&self) -> Option<Vec<(String, Section)>> {
        if self.active_outline().region_rows().is_empty() {
            return None;
        }
        Some(
            self.context()
                .action_targets()
                .into_iter()
                .filter_map(|target| match target {
                    ActionTarget::File { path, section } => Some((path, section)),
                    _ => None,
                })
                .collect(),
        )
    }

    pub fn stage(&mut self) -> Result<(), GitError> {
        // A region of file rows stages every one of them in **one**
        // invocation, which is magit's own shape - measured with its git
        // calls trapped: `("add" "-u" ("--" "a.txt" "b.txt" "c.txt"))`,
        // not one call per file (#125).
        if let Some(files) = self.region_files()
            && !files.is_empty()
            && files
                .iter()
                .all(|(_, section)| matches!(section, Section::Untracked | Section::Unstaged))
        {
            let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
            self.service.stage_files(&paths)?;
            return self.refresh();
        }
        match self.context().action_target() {
            // Magit's `s` on a section header stages everything in it.
            Some(ActionTarget::Section {
                section: section @ (Section::Untracked | Section::Unstaged),
            }) => {
                let paths = self.context().paths_in(section);
                let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                self.service.stage_files(&refs)?;
                self.refresh()
            }
            Some(ActionTarget::File {
                path,
                section: Section::Untracked | Section::Unstaged,
            }) => {
                self.service.stage_file(&path)?;
                self.refresh()
            }
            Some(ActionTarget::Hunk {
                path,
                section: Section::Unstaged,
                hunk_index,
            }) => {
                let Some((kind, mode, hunk)) =
                    self.context()
                        .find_hunk(&path, Section::Unstaged, hunk_index)
                else {
                    return Ok(());
                };
                self.service.stage_hunk(&path, kind, mode, &hunk)?;
                self.refresh()
            }
            _ => Ok(()),
        }
    }

    pub fn unstage(&mut self) -> Result<(), GitError> {
        // The mirror of `stage`'s region arm - magit runs
        // `("reset" "HEAD" "--" ("d.txt" "e.txt"))`, one call carrying
        // every path (#125).
        if let Some(files) = self.region_files()
            && !files.is_empty()
            && files
                .iter()
                .all(|(_, section)| matches!(section, Section::Staged))
        {
            let paths: Vec<&str> = files.iter().map(|(path, _)| path.as_str()).collect();
            self.service.unstage_files(&paths)?;
            return self.refresh();
        }
        match self.context().action_target() {
            Some(ActionTarget::Section {
                section: Section::Staged,
            }) => {
                let paths = self.context().paths_in(Section::Staged);
                let refs: Vec<&str> = paths.iter().map(String::as_str).collect();
                self.service.unstage_files(&refs)?;
                self.refresh()
            }
            Some(ActionTarget::File {
                path,
                section: Section::Staged,
            }) => {
                self.service.unstage_file(&path)?;
                self.refresh()
            }
            Some(ActionTarget::Hunk {
                path,
                section: Section::Staged,
                hunk_index,
            }) => {
                let Some((kind, mode, hunk)) =
                    self.context().find_hunk(&path, Section::Staged, hunk_index)
                else {
                    return Ok(());
                };
                self.service.unstage_hunk(&path, kind, mode, &hunk)?;
                self.refresh()
            }
            _ => Ok(()),
        }
    }

    /// `K`, `magit-file-untrack` - `git rm --cached` on the file at point,
    /// or on **every file a region covers** (#128).
    ///
    /// magit's own two branches (magit-files.el:637) fall out of one
    /// `match` because `current_files_to_untrack` already carries the
    /// fallback: with no region it answers for the row at point, and
    /// being all-or-nothing (#127) it answers *nothing* for a region
    /// reaching a row `K` declines - an Untracked one, or a hunk. So
    ///
    /// - `[]` is "no file here, or a region containing something that is
    ///   not one" - magit's reader offers no such candidate either;
    /// - `[one]` is `magit-read-tracked-file`'s branch, which confirms
    ///   nothing;
    /// - `many` is `magit-confirm-files`, one question for the set.
    ///
    /// There is no `[one]`-from-a-region case to worry about:
    /// `Outline::region` refuses a one-row region outright, which is
    /// magit's MULTIPLE argument.
    ///
    /// The prefix argument is read here, where the row runs, as magit's
    /// `interactive` spec reads `current-prefix-arg`. No `PromptCtx`: the
    /// single-file branch asks nothing so the flag is still armed, and the
    /// region branch copies it onto the confirmation, which is answered
    /// before the flag would be spent.
    pub fn untrack(&mut self) -> Result<(), GitError> {
        let force = self.prefix_arg();
        match self.context().current_files_to_untrack().as_slice() {
            [] => Ok(()),
            [one] => {
                self.service.untrack_files(&[one.as_str()], force)?;
                self.refresh()
            }
            many => {
                let prompt = format!(
                    "{}\n\nUntrack {} files? (y or n)",
                    many.join("\n"),
                    many.len()
                );
                self.modal = Some(Modal::confirm(
                    prompt,
                    PendingAction::UntrackFiles {
                        paths: many.to_vec(),
                        force,
                    },
                ));
                Ok(())
            }
        }
    }

    /// `a`, `magit-apply` - applies the change at point to the worktree
    /// without touching the index. Never confirms: `magit-apply` itself
    /// has no `magit-confirm` call, unlike `magit-reverse`.
    pub fn apply(&mut self) -> Result<(), GitError> {
        match self.apply_target(ApplyOp::Apply) {
            Some(ApplyTarget::File {
                path,
                kind,
                mode,
                hunks,
            }) => self.service.apply_file(&path, kind, mode, &hunks)?,
            Some(ApplyTarget::Hunk {
                path,
                kind,
                mode,
                hunk,
            }) => self.service.apply_hunk(&path, kind, mode, &hunk)?,
            None => return Ok(()),
        }
        self.refresh()
    }

    /// `v`, `magit-reverse`. Opens a confirmation rather than reversing
    /// outright - `magit-reverse-hunk`/`-file` both call `magit-confirm`,
    /// unlike `magit-apply`.
    pub fn reverse(&mut self) -> Result<(), GitError> {
        let Some(target) = self.apply_target(ApplyOp::Reverse) else {
            return Ok(());
        };
        let (prompt, pending) = match target {
            ApplyTarget::File {
                path,
                kind,
                mode,
                hunks,
            } => (
                format!("Reverse changes in {path}? (y or n)"),
                PendingAction::ReverseFile {
                    path,
                    kind,
                    mode,
                    hunks,
                },
            ),
            ApplyTarget::Hunk {
                path,
                kind,
                mode,
                hunk,
            } => (
                format!("Reverse hunk in {path}? (y or n)"),
                PendingAction::ReverseHunk {
                    path,
                    kind,
                    mode,
                    hunk,
                },
            ),
        };
        self.modal = Some(crate::modal::Modal::confirm(prompt, pending));
        Ok(())
    }

    /// What `a`/`v` act on, resolved against the *showing diff buffer's*
    /// own subject rather than `self.snapshot`: both exist for content
    /// `s`/`u`/`k` cannot reach at all (a past commit's diff has no index
    /// entry to stage against), so there is no working-tree `Section` to
    /// route through here the way `ContextProvider::action_target` does.
    ///
    /// Real Magit's `magit-diff-type` resolves `'committed` unconditionally
    /// for the *whole* revision and stash buffers (checked against the
    /// source, not assumed - both are gated on `derived-mode-p` before
    /// section type is even considered), which is what makes `a`/`v`
    /// available on *every* row of either - including a stash's own
    /// "Untracked files" section, unlike `K`'s exclusion of the status
    /// buffer's Untracked section: that predicate is about `K` specifically
    /// (`magit-read-tracked-file`'s candidate list), not about `'committed`
    /// diff type, which a stash's Untracked rows carry the same as its
    /// other two. A `Plain` subject's type is not uniform, though - see
    /// `plain_diff_allows`.
    fn apply_target(&self, op: ApplyOp) -> Option<ApplyTarget> {
        if self.active != Buffer::Diff {
            return None;
        }
        // A stash's Unstaged/Staged/Untracked sections can share a path
        // (a file staged and then dirtied again appears in two of them,
        // carrying different content), so the entry has to be found in *this row's own*
        // section's list, never by scanning the combined three flattened
        // together. `enclosing_section_kind` is the diff buffer's own
        // outline positional lookup, reused rather than a naive `find`.
        let entries: &[wagit_domain::types::FileEntry] = match &self.diff().subject {
            crate::diff_buffer::DiffSubject::Revision(detail) => &detail.diff,
            // Nothing to apply or reverse: the merge has not happened, so
            // there is no patch here that any tree would take.
            crate::diff_buffer::DiffSubject::MergePreview { .. } => return None,
            crate::diff_buffer::DiffSubject::Stash { diff, .. } => {
                match self
                    .active_outline()
                    .selected()
                    .and_then(|i| self.active_outline().enclosing_section_kind(i))?
                {
                    wagit_view::node::SectionKind::Unstaged => &diff.unstaged,
                    wagit_view::node::SectionKind::Staged => &diff.staged,
                    wagit_view::node::SectionKind::Untracked => &diff.untracked,
                    _ => return None,
                }
            }
            crate::diff_buffer::DiffSubject::Plain { files, .. } => {
                if !plain_diff_allows(&self.diff().query, op) {
                    return None;
                }
                files
            }
        };
        let node = self.active_outline().focused_node()?;
        // Gated on `Focus` rather than re-deriving "which node kinds carry
        // a hunk/file" from a second match - `available_actions()` is the
        // single source of truth for that, same as every resolver in
        // `context.rs`. `Apply`/`Reverse` are offered by the identical set
        // of kinds today, so either tag says the same thing here.
        if !node.available_actions().contains(&ActionId::Apply) {
            return None;
        }
        match node {
            Node::File { path, .. } => {
                let entry = entries.iter().find(|e| &e.path == path)?;
                Some(ApplyTarget::File {
                    path: path.clone(),
                    kind: entry.kind,
                    mode: entry.mode,
                    hunks: entry.hunks.clone(),
                })
            }
            Node::Hunk {
                path, hunk_index, ..
            }
            | Node::DiffLine {
                path, hunk_index, ..
            } => {
                let entry = entries.iter().find(|e| &e.path == path)?;
                let hunk = entry.hunks.get(*hunk_index)?.clone();
                Some(ApplyTarget::Hunk {
                    path: path.clone(),
                    kind: entry.kind,
                    mode: entry.mode,
                    hunk,
                })
            }
            _ => None,
        }
    }

    /// Opens a confirmation rather than discarding. Everything needed is
    /// captured into the `PendingAction` now, so the prompt's wording and
    /// what actually gets discarded cannot disagree.
    pub fn discard(&mut self) -> Result<(), GitError> {
        let Some((prompt, choices)) = self.pending_discard() else {
            return Ok(());
        };
        self.modal = Some(crate::modal::Modal::choose(prompt, choices));
        Ok(())
    }

    /// The prompt `k` raises and the answers it accepts.
    ///
    /// Usually one answer, `y`. On a conflicted file it is three, because
    /// magit routes `k` there to `magit-checkout-stage` rather than to a
    /// discard: throwing away a conflict means choosing a side, and the
    /// question is which.
    fn pending_discard(&self) -> Option<(String, Vec<(char, PendingAction)>)> {
        let context = self.context();
        // Magit's `magit-discard-hunk` checks whether the file is `UU` and,
        // if so, resolves the conflict at point instead of applying a
        // reverse patch. It confirms first either way, which is why this
        // still comes back as a prompt.
        if let Some(Node::DiffLine {
            kind,
            new_lineno: Some(line),
            path,
            ..
        }) = context.focused_node()
        {
            if let Some((keep, side)) = conflict_side(*kind) {
                let prompt = format!("Keep {side} for this conflict in {path}? (y or n)");
                let pending = PendingAction::KeepConflictSide {
                    path: path.clone(),
                    line: *line,
                    keep,
                };
                return Some((prompt, vec![('y', pending)]));
            }
            if is_conflict_marker(*kind) {
                // Point is on a marker rather than inside a version, so
                // there is no current side. Magit asks, in these words.
                let prompt = format!("Keep side in {path}: [o]urs/upper, [b]ase, [t]heirs/lower");
                let of = |keep| PendingAction::KeepConflictSide {
                    path: path.clone(),
                    line: *line,
                    keep,
                };
                return Some((
                    prompt,
                    vec![
                        ('o', of(Keep::Ours)),
                        ('b', of(Keep::Base)),
                        ('t', of(Keep::Theirs)),
                    ],
                ));
            }
        }
        match context.action_target()? {
            ActionTarget::Section {
                section: section @ (Section::Untracked | Section::Unstaged),
            } => {
                let paths = context.paths_in(section);
                if paths.is_empty() {
                    return None;
                }
                let prompt = format!(
                    "Discard {} change{} in {}? (y or n)",
                    paths.len(),
                    if paths.len() == 1 { "" } else { "s" },
                    section_title(section),
                );
                Some((
                    prompt,
                    vec![(
                        'y',
                        PendingAction::DiscardFiles {
                            paths,
                            untracked: section == Section::Untracked,
                        },
                    )],
                ))
            }
            ActionTarget::File {
                path,
                section: section @ (Section::Untracked | Section::Unstaged),
            } => {
                // A conflicted path is not discarded, it is resolved -
                // magit routes `k` there to `magit-checkout-stage` and asks
                // which side to keep, wording included.
                if let Some(reason) = context.conflict_reason(&path) {
                    let prompt = format!(
                        "For {path} checkout: [o]ur stage, [t]heir stage, restore [c]onflict"
                    );
                    return Some((
                        prompt,
                        vec![
                            (
                                'o',
                                PendingAction::ResolveConflict {
                                    path: path.clone(),
                                    reason,
                                    side: Side::Ours,
                                },
                            ),
                            (
                                't',
                                PendingAction::ResolveConflict {
                                    path: path.clone(),
                                    reason,
                                    side: Side::Theirs,
                                },
                            ),
                            (
                                'c',
                                PendingAction::ResolveConflict {
                                    path,
                                    reason,
                                    side: Side::Conflict,
                                },
                            ),
                        ],
                    ));
                }
                let prompt = format!("Discard changes in {path}? (y or n)");
                Some((
                    prompt,
                    vec![(
                        'y',
                        PendingAction::DiscardFiles {
                            paths: vec![path],
                            untracked: section == Section::Untracked,
                        },
                    )],
                ))
            }
            ActionTarget::Hunk {
                path,
                section: Section::Unstaged,
                hunk_index,
            } => {
                let (kind, mode, hunk) = context.find_hunk(&path, Section::Unstaged, hunk_index)?;
                let prompt = format!("Discard hunk in {path}? (y or n)");
                Some((
                    prompt,
                    vec![(
                        'y',
                        PendingAction::DiscardHunk {
                            path,
                            kind,
                            mode,
                            hunk,
                        },
                    )],
                ))
            }
            _ => None,
        }
    }

    /// `d d` - `magit-diff-dwim`'s resolver (`magit-diff--dwim`) folded
    /// together with the `pcase` that turns its answer into a buffer.
    ///
    /// **`None` means magit's own `_` arm**: `(call-interactively
    /// #'magit-diff-range)`, which *asks* rather than doing nothing.
    ///
    /// Deliberately not `visit`'s resolver, though the node kinds overlap:
    /// on a commit this is `magit-diff-range "<v>^..<v>"` where `RET` is
    /// `magit-show-commit`, so one row yields a range diff here and the
    /// revision buffer there.
    ///
    /// **The buffer decides before the cursor does.** `magit-diff--dwim`
    /// tests `magit-buffer-revision` and `magit-diff-mode` *above* its
    /// section-case, so in a revision buffer every row answers with that
    /// commit and in a plain diff buffer every row answers with the
    /// buffer's own type - the cursor is not consulted at all. Skipping
    /// that made `d d` ask for a range in three buffers where magit never
    /// asks.
    ///
    /// **The section arms are `[* unstaged]`/`[* staged]`, which match any
    /// section *inside* those** - a file row, a hunk, a diff line. So this
    /// asks `enclosing_section` (positional) rather than
    /// `section_to_visit`, which is `RET`'s header-only resolver gated on
    /// `ActionId::VisitSection`. Borrowing that gate meant `d d` prompted
    /// for a range on the commonest cursor position in the status buffer.
    pub(crate) fn diff_dwim_query(
        &self,
    ) -> Result<Option<crate::diff_buffer::DiffQuery>, GitError> {
        use crate::diff_buffer::DiffQuery;
        use wagit_view::node::SectionKind;

        // The region clause, which is `magit-diff--dwim`'s **first** and
        // so precedes every buffer arm below (magit-diff.el:1342):
        //
        // ```elisp
        // ([commits (magit-region-values '(commit branch) t)]
        //  (deactivate-mark)
        //  (concat (car (last commits)) ".." (car commits)))
        // ```
        //
        // The endpoints, oldest first: a log lists newest at the top, so
        // the region's *last* row is the base. That is the same order
        // `A`/`V` read the region in (#129) - one answer to "what are the
        // region's commits", not two.
        //
        // wagit does not reproduce the `(deactivate-mark)`: no wagit
        // command drops the mark after acting (#125's model), and doing it
        // here alone would make `d d` behave unlike `s`/`u`/`K`/`A`/`V`.
        let region = self.context().region_revs();
        if let (Some(first), Some(last)) = (region.first(), region.last()) {
            return self.range_query(&format!("{last}..{first}")).map(Some);
        }

        // `magit-buffer-revision` and the `magit-diff-mode` arm, both of
        // which precede the section-case.
        //
        // The buffer that answers is the one *showing*, which is why this
        // asks `active` rather than whether a diff buffer exists at all:
        // wagit parks one in `self.diff` when you leave it by any route
        // but `q` (open the log from a diff, bury *that*, and the diff is
        // still held), where magit's own test is on the current buffer's
        // mode. `apply_target` gates on `active` for the same reason.
        if self.active == Buffer::Diff {
            let diff = self.diff();
            return Ok(Some(match &diff.query {
                DiffQuery::Revision(rev) => commit_range(self.service.as_ref(), rev)?,
                // `magit-buffer-diff-type` is a property of which command
                // opened the buffer, not of the range - the same mapping
                // `plain_diff_allows` documents. `'committed` answers with
                // the buffer's range; the other two answer with themselves.
                DiffQuery::Unstaged | DiffQuery::SnapshotUnstaged => DiffQuery::Unstaged,
                DiffQuery::Staged | DiffQuery::SnapshotStaged => DiffQuery::Staged,
                DiffQuery::Stash(index) => DiffQuery::Stash(*index),
                other => other.clone(),
            }));
        }

        if let Some(sha) = self.context().current_commit() {
            return commit_range(self.service.as_ref(), &sha).map(Some);
        }
        // `(stash . value)` dispatches to `magit-stash-show`, the same
        // command `d t` runs - so both rows must produce the same buffer.
        if let Some(index) = self.context().current_stash() {
            return Ok(Some(DiffQuery::Stash(index)));
        }
        // The `unpushed`/`unpulled` arms, which diff the range the section
        // carries: `(magit-diff--range-to-endpoints (oref it value))`.
        // That rewrite is the separator swap - `..` for `...` and back -
        // which `D r` (`magit-diff-switch-range-type`) already performs,
        // so `Range::switched` serves both rather than being written out
        // twice.
        if let Some(value) = self.context().log_section_range() {
            return self.range_query(&value.switched().text()).map(Some);
        }
        // The `branch` arm, whose cond is written out below in its own
        // order. Reachable from the refs buffer alone: `RET` on a branch
        // row is `magit-visit-ref` (`magit-branch-section-map` remaps it),
        // so `d d` is the only key that arrives here, and magit's other
        // `branch` section - the status buffer's `Head:` line - is drawn
        // as a header rather than a row in wagit, so no cursor reaches it.
        if let Some(at_point) = self.context().branch_at_point() {
            let branch = &self.snapshot.branch;
            // Magit's `(or current "HEAD")` for a detached head, which
            // `branch.name` already spells that way.
            let current = branch.name.clone();
            return if at_point != current {
                self.range_query(&format!("{current}...{at_point}"))
                    .map(Some)
            } else if let Some(upstream) = branch.upstream.as_deref() {
                self.range_query(&format!("{upstream}...{current}"))
                    .map(Some)
            } else if wagit_domain::branch::anything_modified(self.service.as_ref())? {
                // A bare revision, which `magit-diff-range` reads as the
                // worktree against it rather than as `<rev>..HEAD`
                // (checked live). The revision is the *current* branch
                // here, so its tree is HEAD's and this is exactly the read
                // `d w` makes.
                Ok(Some(DiffQuery::Worktree { rev: None }))
            } else {
                commit_range(self.service.as_ref(), &current).map(Some)
            };
        }
        Ok(match self.context().enclosing_section() {
            Some(SectionKind::Unstaged) => Some(DiffQuery::Unstaged),
            Some(SectionKind::Staged) => Some(DiffQuery::Staged),
            _ => None,
        })
    }

    /// What a hunk or diff line's numbers count in the buffer `RET` was
    /// pressed in (#184). The status buffer asks the section; a diff buffer
    /// knows from its query; everything else has no translation built.
    fn editor_scope(&self) -> Scope {
        use crate::diff_buffer::DiffQuery as Q;
        match self.active {
            Buffer::Status => Scope::Sectioned,
            Buffer::Diff => match &self.diff().query {
                Q::Unstaged | Q::SnapshotUnstaged | Q::Worktree { .. } => {
                    Scope::Fixed(Basis::Worktree)
                }
                Q::Staged | Q::SnapshotStaged => Scope::Fixed(Basis::Index),
                Q::Revision(sha) => Scope::Fixed(Basis::Revision(sha.clone())),
                _ => Scope::Inert,
            },
            _ => Scope::Inert,
        }
    }

    /// The worktree line a diff line has become (#181, #184) - what `RET`
    /// has to ask, because the numbers a row carries are the worktree's,
    /// the index's or a commit's and the editor opens the file on disk.
    ///
    /// A live read of the diff from that basis to the worktree, as magit's
    /// `magit-diff-visit--offset` runs its own `git diff`, so an edit made
    /// since the last refresh is accounted for. A path with no edits maps
    /// to itself.
    fn worktree_line(&self, path: &str, basis: &Basis, line: u32) -> Result<u32, GitError> {
        let args = wagit_domain::types::DiffArgs::default();
        let edits = match basis {
            Basis::Worktree => return Ok(line),
            Basis::Index => self.service.diff_unstaged(&args)?,
            Basis::Revision(sha) => self.service.diff_worktree(Some(sha), &args)?,
        };
        let hunks = edits
            .iter()
            .find(|entry| entry.path == path)
            .map_or(&[][..], |entry| entry.hunks.as_slice());
        Ok(wagit_domain::visit::through_edits(hunks, line))
    }

    /// magit's `RET`, which dispatches on the section at point rather than
    /// meaning one thing.
    ///
    /// Only the rows whose magit binding wagit can reproduce *exactly* are
    /// bound. A file, hunk or diff line is `magit-diff-visit-file`, and
    /// since #180/#181 it opens the worktree file in `wagit.editor`
    /// (default `meowr`) - at the row's line, as `+N`.
    ///
    /// **What the line is** (`new_side_line`): a diff line's new-side
    /// number, a hunk's first changed line, a deleted line the line that now
    /// follows it. What that number *counts* is the buffer's call
    /// ([`Self::editor_scope`], #184): the worktree (already the answer),
    /// the index, or a commit's tree - the last two are translated by
    /// [`Self::worktree_line`] through a diff against the worktree, the
    /// idea of `magit-diff-visit--offset` (magit-diff.el:2010), not a probed
    /// copy of it. A file row has no line and opens at the top.
    ///
    /// **Where it does not apply**: a hunk or diff line in a range, stash or
    /// other diff buffer stays inert - no translation from those numbers to
    /// the worktree is built, and opening line 40 of a file where the change
    /// is at line 12 would be the half-parity the standing rule forbids. A
    /// file row in those buffers still opens, at the top.
    ///
    /// The log sections' headers are `magit-diff-dwim` - not a second
    /// binding but the whole command, which `magit-log-section-map` remaps
    /// `magit-visit-thing` to - so they run the same resolver `d d` does.
    pub fn visit(&mut self) -> Result<(), GitError> {
        use crate::diff_buffer::DiffQuery;
        // A diffstat entry in a revision buffer: `RET` goes straight to
        // that file's section in the diff (the same move as `j` there).
        if self.active == Buffer::Diff
            && matches!(
                self.diff().subject,
                crate::diff_buffer::DiffSubject::Revision(_)
            )
            && matches!(self.focused_node(), Some(Node::DiffStatFile { .. }))
        {
            return self.jump_to_diffstat_or_diff();
        }
        // A file row opens the worktree file in the editor (#180): a
        // deliberate divergence from magit's line-aware visit, recorded on
        // `ActionId::VisitFile`.
        let target = self.context().editor_target(self.editor_scope());
        tracing::debug!(
            buffer = ?self.active,
            node = ?self.focused_node(),
            target = ?target.as_ref().map(|t| (&t.path, &t.line)),
            "visit: editor target"
        );
        if let Some(target) = target {
            let line = match &target.line {
                Some((n, basis)) => Some(self.worktree_line(&target.path, basis, *n)?),
                None => None,
            };
            let path = target.path;
            self.start_job(
                "editor",
                Box::new(move |service| service.open_in_editor(&path, line)),
                true,
            );
            return Ok(());
        }
        if let Some(sha) = self.context().current_commit() {
            return self.open_diff_buffer(DiffQuery::Revision(sha));
        }
        if let Some(sha) = self.context().ref_to_visit() {
            return self.open_diff_buffer(DiffQuery::Revision(sha));
        }
        if let Some(index) = self.context().stash_to_visit() {
            return self.open_diff_buffer(DiffQuery::Stash(index));
        }
        // `magit-repolist-status` - the one `RET` here that opens no
        // buffer over *this* repository but re-points the session at
        // another one, through the same mechanism the worktree and clone
        // visits use. The module's path is relative to the superproject,
        // and `take_reopen`'s consumer opens what it is given directly.
        if let Some(module) = self.context().module_to_visit() {
            let root = std::path::PathBuf::from(self.service.worktree_root());
            self.pending_reopen = Some(root.join(module));
            return Ok(());
        }
        // **A stash buffer's headings are `commit` sections** (#107), so
        // `RET` there is `magit-show-commit` on the rev that section is
        // valued with - the same command a `Node::Commit` row runs above,
        // reached from a row that merely looks like the status buffer's.
        // `stash_section_rev` is where the three revs are named; see it
        // for why `Staged` is `^2` rather than the heading's own name.
        //
        // Gated on the *query* rather than on the subject, so the rev-spec
        // is built from the index the buffer was opened with rather than
        // re-derived from what the read returned.
        if self.active == Buffer::Diff
            && let DiffQuery::Stash(index) = self.diff().query
            && let Some(kind) = self.context().stash_section_to_visit()
            && let Some(rev) = crate::diff_buffer::stash_section_rev(index, kind)
        {
            return self.open_diff_buffer(DiffQuery::Revision(rev));
        }
        // **Status buffer only, and the gate is load-bearing rather than
        // tidiness.** `magit-insert-unstaged-changes`/`-staged-changes`
        // run in the status buffer alone, so an `unstaged`/`staged`
        // section exists nowhere else in magit. wagit draws headings with
        // those kinds in a **stash** buffer too - and a stash buffer's
        // are not the same sections at all: `magit-stash-insert-section`
        // (magit-stash.el:642) wraps each block in `(magit-insert-section
        // (commit rev) ...)` valued `stash@{0}`/`^2`/`^3`, and
        // `magit-commit-section-map` remaps `magit-visit-thing` to
        // `magit-show-commit`.
        //
        // Probed against a real magit, and the probe is what found this:
        // ungated, `RET` on a stash's "Unstaged changes" ran a live
        // `git diff` of the **working tree** from inside a frozen stash -
        // wagit's own invention wearing magit's key, which is the
        // half-parity the standing rule exists to prevent. What magit
        // does there instead - open the stash ref as a revision - is a
        // binding wagit has not got, and is filed as issue #107 rather
        // than guessed.
        if self.active == Buffer::Status
            && let Some(kind) = self.context().section_to_visit()
        {
            // A live read, not the snapshot: magit re-runs `git diff` for
            // these, so a change on disk since the last refresh shows up
            // here. The `d u`/`d s` popup rows deliberately do not - which
            // is why those are separate `DiffQuery` variants rather than
            // the same one served twice.
            let query = match kind {
                wagit_view::node::SectionKind::Unstaged => DiffQuery::Unstaged,
                wagit_view::node::SectionKind::Staged => DiffQuery::Staged,
                _ => return Ok(()),
            };
            return self.open_diff_buffer(query);
        }
        // A log section's header is the one place `RET` is remapped, and
        // what it is remapped to is the whole `magit-diff-dwim` command -
        // so the row decides whether dwim runs, and dwim itself decides
        // what it answers. Asking the resolver for *every* remaining row
        // instead would bind `RET` on a file inside `Unstaged`, which
        // magit gives `magit-diff-visit-file` and wagit leaves inert.
        if self.context().log_section_range().is_some() {
            if let Some(query) = self.diff_dwim_query()? {
                return self.open_diff_buffer(query);
            }
        }
        Ok(())
    }
}
