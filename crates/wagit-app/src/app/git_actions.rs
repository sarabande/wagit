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
/// reverse but not an apply. `DiffQuery::CommitFiles` has no literal Magit
/// counterpart of its own - `d t` opens `magit-stash-mode` there, which is
/// unconditionally `'committed` the same first-clause way revision/stash
/// buffers are - so it is grouped with `Worktree`/`Range` rather than
/// given a fabricated type: all three are a diff against some other
/// commit, never the index.
fn plain_diff_allows(query: &crate::diff_buffer::DiffQuery, op: ApplyOp) -> bool {
    use crate::diff_buffer::DiffQuery;
    match query {
        DiffQuery::Unstaged | DiffQuery::SnapshotUnstaged => false,
        DiffQuery::Staged | DiffQuery::SnapshotStaged => op == ApplyOp::Reverse,
        DiffQuery::Worktree | DiffQuery::Range { .. } | DiffQuery::CommitFiles { .. } => true,
        DiffQuery::Revision(_) | DiffQuery::Stash(_) => {
            unreachable!("a Plain subject's query is never Revision or Stash")
        }
    }
}

use super::context::{ActionTarget, ContextProvider, Section};
use super::{App, Buffer};
use crate::focus::{ActionId, Focus};
use crate::modal::PendingAction;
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

impl App {
    /// `l`: recent commit history regardless of push state, unlike the
    /// outline's own Recent-commits/Unmerged-into-upstream section, which
    /// switches to unpushed-only once you're ahead - same idea as magit's
    /// separate `l` log view, decoupled from the status buffer's summary.
    pub fn open_log(&mut self) -> Result<(), GitError> {
        self.open_log_with(wagit_domain::types::LogArgs::default())
    }

    /// The log buffer, read with `args` - magit's switches are the buffer's
    /// arguments, so `l` and `L` differ only in where the arguments come
    /// from (the popup's defaults, or the buffer's own).
    pub fn open_log_with(&mut self, args: wagit_domain::types::LogArgs) -> Result<(), GitError> {
        let entries = self.service.log_entries(&args)?;
        let subject = format!("Commits in {}", self.snapshot.branch.name);
        // Magit's margin settings are buffer-local and survive a refresh,
        // so re-reading must not quietly put the margin back.
        // Only carry them over from a buffer that exists; a first `l`
        // takes `open`'s own defaults, which are the same values
        // `LogBuffer::empty` used to hand over here.
        let previous = self
            .log
            .as_ref()
            .map(|log| (log.margin_visible, log.margin_details));
        let mut log = crate::log_buffer::LogBuffer::open(entries, args, subject);
        if let Some((visible, details)) = previous {
            log.margin_visible = visible;
            log.margin_details = details;
        }
        self.log = Some(log);
        self.active = Buffer::Log;
        Ok(())
    }

    /// "What's at point" is asked of whichever buffer is showing. Nothing
    /// else changes: a log row's `File` path isn't in any working-tree
    /// section, so `section_of` returns `None` and stage/unstage/discard
    /// decline on their own - which is magit's behaviour there too.
    pub(super) fn context(&self) -> ContextProvider<'_> {
        let outline = self.active_outline();
        ContextProvider::new(outline.nodes(), outline.selected(), &self.snapshot)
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

    pub fn stage(&mut self) -> Result<(), GitError> {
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

    /// `K`, `magit-file-untrack`. Never confirms - real Magit only does
    /// via `magit-confirm-files` on a *region* selecting several files,
    /// which wagit has no equivalent of (no multi-select cursor); its
    /// single-file read has no confirmation step at all.
    pub fn untrack(&mut self) -> Result<(), GitError> {
        let Some(path) = self.context().current_file_to_untrack() else {
            return Ok(());
        };
        self.service.untrack_file(&path)?;
        self.refresh()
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

    /// RET on a commit row: toggles that commit's diff open inline right
    /// under it (Magit's `RET`-on-a-log-entry behavior), fetching (and
    /// caching) it on first visit - matches `status_screen.py`'s `visit`
    /// handler and `show_commit_diff`/`hide`.
    /// `RET`. Magit splits this from `TAB` because it has windows to put a
    /// revision buffer in; with one pane the two collapse onto the same
    /// "expand this commit's diff where it is" meaning.
    /// `RET` on a commit: magit's `magit-show-commit`, which opens the
    /// commit in full rather than expanding its diff where you stand.
    /// `TAB` is what expands it in place, and the two used to do the same
    /// thing here - in magit they never did.
    /// magit's `RET`, which dispatches on the section at point rather than
    /// meaning one thing.
    ///
    /// Only the rows whose magit binding wagit can reproduce *exactly* are
    /// bound. A file or hunk is `magit-diff-visit-file`, which visits the
    /// index or HEAD blob (visiting the worktree file is `C-j`, a different
    /// command); the Recent-commits header is `magit-diff-dwim`, which has
    /// no exact specification. Both stay inert rather than approximated.
    pub fn visit(&mut self) -> Result<(), GitError> {
        use crate::diff_buffer::DiffQuery;
        if let Some(sha) = self.context().current_commit() {
            return self.open_diff_buffer(DiffQuery::Revision(sha));
        }
        if let Some(sha) = self.context().ref_to_visit() {
            return self.open_diff_buffer(DiffQuery::Revision(sha));
        }
        if let Some(index) = self.context().stash_to_visit() {
            return self.open_diff_buffer(DiffQuery::Stash(index));
        }
        if let Some(kind) = self.context().section_to_visit() {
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
        Ok(())
    }
}
