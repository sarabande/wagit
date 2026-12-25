//! `ContextProvider`: resolves "what's at point" - the current outline
//! selection plus the live `RepoSnapshot` - into the typed target that an
//! action handler (`stage`/`unstage`/`discard`, or a transient's `target`)
//! actually needs. This is the application layer's read side; nothing here
//! mutates `App` or talks to `GitService`.

use crate::focus::{ActionId, Focus};
use wagit_domain::types::{ConflictReason, Hunk, RepoSnapshot};
use wagit_view::node::{LineKind, Node, RevisionSection, SectionKind};

/// `Node::File`/`Node::Hunk` no longer carry which of the 4 status
/// sections they're in (that distinction lives in `RepoSnapshot`'s own
/// `untracked`/`unmerged`/`unstaged`/`staged` field layout, not the node
/// itself) - reconstructed here by walking `RepoSnapshot`'s membership,
/// mirroring which field `build_nodes` drew a given row from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Untracked,
    Unstaged,
    Staged,
}

pub(super) enum ActionTarget {
    /// A whole section, from its header row.
    Section {
        section: Section,
    },
    File {
        path: String,
        section: Section,
    },
    Hunk {
        path: String,
        section: Section,
        hunk_index: usize,
    },
}

/// The working-tree sections a header can act on. `Stashes` and
/// `RecentCommits` have no stage/unstage meaning.
fn section_for_kind(kind: SectionKind) -> Option<Section> {
    match kind {
        SectionKind::Untracked => Some(Section::Untracked),
        SectionKind::Unstaged => Some(Section::Unstaged),
        SectionKind::Staged => Some(Section::Staged),
        // The rest list commits or stashes, not working-tree files.
        SectionKind::Merging
        | SectionKind::Stashes
        | SectionKind::UnpushedToPushRemote
        | SectionKind::RecentCommits
        | SectionKind::UnpulledFromPushRemote
        | SectionKind::UnpulledFromUpstream
        // The refs buffer lists references, which have no working-tree
        // content to stage at all.
        | SectionKind::LocalBranches
        | SectionKind::RemoteBranches(_)
        | SectionKind::Tags
        | SectionKind::CherryCommits
        // The diffstat is a summary of a diff, not a place to stage from.
        | SectionKind::DiffStat
        // A GPG verification block has no working-tree content either.
        | SectionKind::Signature { .. } => None,
    }
}

/// What a diff row's new-side line numbers count (#181, #184) - and so what
/// has to be done to turn one into a line of the file on disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Basis {
    /// The worktree itself: already the answer.
    Worktree,
    /// The index: translated through the index-to-worktree diff.
    Index,
    /// A commit's tree: translated through that commit's diff against the
    /// worktree.
    Revision(String),
}

/// Where a hunk or diff line's numbers come from, which the *buffer* decides
/// and the context cannot know.
pub(super) enum Scope {
    /// The status buffer: the enclosing section says (Unstaged or Staged).
    Sectioned,
    /// A buffer whose every row counts the same thing.
    Fixed(Basis),
    /// A buffer with no translation built (a range, a stash): lines stay
    /// inert, file rows still open.
    Inert,
}

/// What `RET` hands an editor (#181): a file, and - for a hunk or diff line -
/// the line in the row's own diff and what that line counts.
pub(super) struct EditorTarget {
    pub path: String,
    /// `None` for a file row, which opens at the top.
    pub line: Option<(u32, Basis)>,
}

pub(super) struct ContextProvider<'a> {
    nodes: &'a [Node],
    selected: Option<usize>,
    snapshot: &'a RepoSnapshot,
    /// The rows a valid region covers (#125), empty when there is none.
    ///
    /// Owned rather than borrowed because `Outline::region` computes it -
    /// there is no `Vec` on the outline to lend, and a provider is built
    /// per call anyway.
    region: Vec<usize>,
}

impl<'a> ContextProvider<'a> {
    pub(super) fn new(
        nodes: &'a [Node],
        selected: Option<usize>,
        snapshot: &'a RepoSnapshot,
        region: Vec<usize>,
    ) -> Self {
        Self {
            nodes,
            selected,
            snapshot,
            region,
        }
    }

    /// The rows a set-returning resolver answers over: the region when
    /// there is one, else the row at point alone (#127).
    ///
    /// That fallback is what makes a set form and its singular
    /// counterpart agree on the common path, which is every keypress that
    /// is not a region - and it is magit's own shape, its commands testing
    /// for a region first and falling through to the item at point. A
    /// **one-row** region never reaches here as a region at all:
    /// `Outline::region` refuses one uniformly, for every caller.
    ///
    /// **That uniformity is wagit's own choice, not a blanket mirror of
    /// magit's MULTIPLE argument.** Only some of magit's readers pass it
    /// (`b k`'s `'branch t`, dwim's `'(commit branch) t`, `W c`'s `'commit
    /// t`) - `t k`'s `(magit-region-values 'tag)` and `z k`'s `'stash`
    /// pass none, and `magit-region-sections` without MULTIPLE accepts a
    /// mark planted and never moved as a valid one-item region. So real
    /// magit's tag/stash delete would confirm a "region" of one where
    /// wagit's shared model here does not - a narrow, disclosed gap (see
    /// `app::dispatch::tag`/`stash`'s own delete handlers), not something
    /// this resolver can see or fix: it has no notion of which caller is
    /// asking, only whether `Outline::region` found one.
    fn target_rows(&self) -> Vec<usize> {
        if self.region.is_empty() {
            self.selected.into_iter().collect()
        } else {
            self.region.clone()
        }
    }

    /// Maps a singular, **index-taking** extraction over [`Self::target_rows`].
    ///
    /// Index rather than `&Node`, which is the whole design of this
    /// prefactor: several resolvers consult where a row *is* and not only
    /// what kind it is - `action_target` needs the section enclosing it,
    /// `current_file_to_untrack` refuses inside Untracked - so a node
    /// alone cannot answer them. Keying on the index keeps every set form
    /// positional, which is #127's own criterion, and lets the singular
    /// and plural forms share one gate and one match rather than the
    /// second copy criterion 4 forbids.
    /// **All-or-nothing, not a filter.** `magit-region-sections` ends
    ///
    /// ```elisp
    /// (and (or (not condition)
    ///          (all (##magit-section-match condition %) sections))
    ///      sections)
    /// ```
    ///
    /// so one section failing CONDITION returns **nil** rather than the
    /// subset that matched (magit-section.el:2254). That is the reader
    /// every typed downstream row uses - `(magit-region-values 'commit)`
    /// for #129, `'branch` for #131, `'tag` for #132 - so a `filter_map`
    /// here would be inherited five times over. A first cut of this was
    /// a `filter_map`, and both review axes caught it independently.
    ///
    /// Unreachable through the application today, every row of a valid
    /// region sharing a `sibling_scope`, but it is this resolver's
    /// contract rather than the model's and the two are separate layers.
    fn over_rows<T>(&self, extract: impl Fn(&Self, usize) -> Option<T>) -> Vec<T> {
        let rows = self.target_rows();
        let mut answers = Vec::with_capacity(rows.len());
        for index in rows {
            match extract(self, index) {
                Some(answer) => answers.push(answer),
                None => return Vec::new(),
            }
        }
        answers
    }

    /// The row at `index`, for the index-taking half of each resolver.
    fn node_at(&self, index: usize) -> Option<&'a Node> {
        self.nodes.get(index)
    }

    pub(super) fn focused_node(&self) -> Option<&'a Node> {
        self.selected.and_then(|i| self.nodes.get(i))
    }

    /// Current row's Commit sha, if any - `CommitPopup`'s target.
    ///
    /// The gate and the match are in [`Self::commit_at`], which this and
    /// the set form share. Gated on `Focus` rather than on the
    /// `Node::Commit` match alone, for the same reason `action_target`
    /// is: which node kinds answer here is `available_actions`' call, not
    /// a second copy of that knowledge.
    pub(super) fn current_commit(&self) -> Option<String> {
        self.commit_at(self.selected?)
    }

    /// magit's `(magit-region-values 'commit)` - the region's commits, or
    /// empty when there is no region (#129).
    ///
    /// **No point fallback**, unlike the `*_to_untrack` form below, and
    /// the difference is a rule rather than an inconsistency. magit never
    /// folds a fallback into `magit-region-values`; every `or` is written
    /// at the call site. wagit may fold one in exactly where it
    /// *substitutes point for a magit reader it does not implement* -
    /// `K` has no completing-read, so the row at point is wagit's reader.
    /// Where wagit does implement the read, as `A`/`V` do with a real
    /// prompt, folding it in makes the region look permanently present
    /// and the prompt never open. That is not hypothetical: it is what a
    /// first cut of #129 did, and two pre-existing tests caught it.
    pub(super) fn region_commits(&self) -> Vec<String> {
        if self.region.is_empty() {
            return Vec::new();
        }
        self.over_rows(Self::commit_at)
    }

    /// The index-taking half of [`Self::current_commit`], which both it
    /// and [`Self::region_commits`] call - see that doc for the gate and
    /// the match, recorded there rather than in both places.
    fn commit_at(&self, index: usize) -> Option<String> {
        let node = self.node_at(index)?;
        if !node.available_actions().contains(&ActionId::VisitCommit) {
            return None;
        }
        // Every row magit makes a `commit` section answers here: a log or
        // status commit row, a refs buffer's cherry, a reflog row, and a
        // revision buffer's `Parent:` line. This comment counted "two"
        // and was already wrong when the reflog landed - name the set,
        // or don't count it.
        match node {
            Node::Commit { sha, .. } | Node::Cherry { sha, .. } | Node::Reflog { sha, .. } => {
                Some(sha.clone())
            }
            // A revision buffer's `Parent:` line is a `commit` section too
            // (#148), so `RET` there is `magit-show-commit` on the commit
            // it names (#151) - dumped from a live buffer, where the ref
            // and identity lines reported the unremapped placeholder.
            //
            // The sha is the abbreviated one wagit shows, where magit's
            // ident carries the full one. git chose that abbreviation and
            // so it is unambiguous in this repository, which is all a
            // revision spec needs.
            Node::RevisionField {
                section: Some(RevisionSection::Commit(sha)),
                ..
            } => Some(sha.clone()),
            _ => None,
        }
    }

    /// `magit-branch-or-commit-at-point`'s `branch`/`tag` arm: the name a
    /// ref row carries. The `commit` arm is [`Self::current_commit`], and
    /// the `(or (magit-name-branch rev) rev)` step magit applies to it is
    /// the caller's - that one is a git read, and this module talks to no
    /// service.
    pub(super) fn ref_name_at_point(&self) -> Option<String> {
        self.ref_name_at(self.selected?)
    }

    /// magit's `(magit-region-values 'tag)` - the *tag* rows a region
    /// covers, or empty when there is no region (#132).
    ///
    /// **Not `ref_name_at` over the region**, which is what #127 provided
    /// and this replaces. That one is
    /// `magit-branch-or-commit-at-point`'s branch-*or*-tag arm, and its
    /// breadth is right for its own caller; `t k`'s condition is the bare
    /// `'tag`, so a branch row must answer nothing and leave the read to
    /// open. The refs buffer draws both as `Node::Ref`, so the `RefKind`
    /// is the whole of the distinction - and without it `t k` would offer
    /// to delete a branch as a tag, on a name the user never typed.
    ///
    /// **No point fallback**, for [`Self::region_commits`]' reason: the
    /// row's own read is a picker over the existing tags, and folding
    /// point in would stop it ever opening.
    pub(super) fn region_tags(&self) -> Vec<String> {
        if self.region.is_empty() {
            return Vec::new();
        }
        self.over_rows(Self::tag_at)
    }

    /// The index-taking half of [`Self::region_tags`].
    fn tag_at(&self, index: usize) -> Option<String> {
        use wagit_domain::types::RefKind;

        match self.node_at(index)? {
            Node::Ref {
                kind: RefKind::Tag, ..
            } => self.ref_name_at(index),
            _ => None,
        }
    }

    /// The index-taking half of [`Self::ref_name_at_point`], which both it
    /// and [`Self::tag_at`] call - see that doc for the gate and the
    /// match, recorded there rather than in both places.
    fn ref_name_at(&self, index: usize) -> Option<String> {
        let node = self.node_at(index)?;
        // Which node kinds answer here is `available_actions`' call, the
        // same as for `current_commit` and `ref_to_visit` - and it is
        // `VisitRef` because it is the same row answering both.
        if !node.available_actions().contains(&ActionId::VisitRef) {
            return None;
        }
        match node {
            // The emptiness check is **not** a second copy of that gate.
            // The refs buffer's detached-HEAD row is a `Node::Ref` like
            // any other and carries a real sha, but its name is
            // `local.name.unwrap_or_default()` - there is no branch there
            // for `magit-branch-or-commit-at-point`'s branch arm to name.
            Node::Ref { name, .. } if !name.is_empty() => Some(name.clone()),
            _ => None,
        }
    }

    /// The commit `RET` opens from a refs-buffer row - magit's
    /// `magit-visit-ref`, which with `magit-visit-ref-behavior` at its
    /// default `nil` falls through to `magit-show-commit`. Separate from
    /// `current_commit` because the row kinds are disjoint and so are the
    /// magit commands, even though both end in the revision buffer.
    pub(super) fn ref_to_visit(&self) -> Option<String> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitRef) {
            return None;
        }
        match node {
            Node::Ref { sha, .. } => Some(sha.clone()),
            // A revision buffer's `Follows:`/`Precedes:` lines are `tag`
            // sections (#148), whose `RET` is `magit-visit-ref` (#151).
            //
            // In *this* buffer that is unconditionally `magit-show-commit`
            // and never consults `magit-visit-ref-behavior`: the command's
            // first clause is `(not (and (derived-mode-p 'magit-refs-mode)
            // ...))`, and a revision buffer is not that mode. So the tag
            // name is handed on as a revision spec, exactly as
            // `magit-branch-or-commit-at-point`'s `tag` arm hands it on.
            //
            // The name rather than a sha, unlike `Node::Ref` above, is
            // simply what this row carries - and resolving a tag is the
            // read's business rather than this module's, which talks to no
            // service.
            Node::RevisionField {
                section: Some(RevisionSection::Tag(name)),
                ..
            } => Some(name.clone()),
            _ => None,
        }
    }

    /// Which section header `RET` opens a diff for *directly*, when magit
    /// binds one.
    ///
    /// Untracked and the log sections are absent on purpose, and the match
    /// below is what enforces it: `magit-untracked-section-map` carries no
    /// visit remap at all, and the log section's is `magit-diff-dwim`
    /// (`magit-log.el:1944`, whose keymap is also the parent of the
    /// unpulled/unpushed/unmerged ones). Both were dumped from a real
    /// magit rather than assumed. The log sections answer through
    /// `log_section_range` below instead, which is dwim's own arm rather
    /// than a second binding.
    ///
    /// **Answers in any buffer that draws such a heading, and only the
    /// status buffer should act on it** - the caller applies that gate,
    /// as `apply_target` applies its own. See `App::visit`.
    pub(super) fn section_to_visit(&self) -> Option<SectionKind> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitSection) {
            return None;
        }
        match node {
            Node::SectionHeader { kind, .. }
                if matches!(kind, SectionKind::Unstaged | SectionKind::Staged) =>
            {
                Some(*kind)
            }
            _ => None,
        }
    }

    /// Which of a **stash** buffer's three headings point is on (#107).
    ///
    /// A separate resolver from `section_to_visit` rather than a widening
    /// of it, because the two answer different magit questions about rows
    /// that merely look alike. The status buffer's `Unstaged`/`Staged` are
    /// `unstaged`/`staged` sections whose keymap binds
    /// `magit-diff-unstaged`/`-staged`; a stash's are `commit` sections
    /// (`magit-stash-insert-section`, magit-stash.el:642) whose keymap
    /// remaps `magit-visit-thing` to `magit-show-commit`. Conflating them
    /// is exactly what #106 had to undo.
    ///
    /// `Untracked` is one of them and deliberately is **not** answered by
    /// `section_to_visit`: the status buffer's untracked section carries
    /// no visit remap at all, where a stash's third block is the
    /// `stash@{N}^3` commit like the other two.
    ///
    /// **Which kinds map to a rev is `diff_buffer::stash_section_rev`'s
    /// to say, not this function's.** Any section heading is handed over;
    /// that one is the single home of the mapping and answers `None` for
    /// a heading that names no stash ref. Filtering here as well left its
    /// fallback arm unreachable, which by this repo's own rule is not a
    /// guard at all - and the reachable case is real: with `-s` on, a
    /// stash section's own `(diffstat)` heading is a row `RET` can land
    /// on. Probed, and it is inert there: there is no
    /// `magit-diffstat-section-map`, so `RET` is the unremapped
    /// `magit-visit-thing` rather than the enclosing commit section's
    /// `magit-show-commit`.
    ///
    /// **Answers in any buffer that draws such a heading** - the caller
    /// gates it to a stash buffer, as `section_to_visit`'s caller gates
    /// that one to the status buffer.
    pub(super) fn stash_section_to_visit(&self) -> Option<SectionKind> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitSection) {
            return None;
        }
        match node {
            Node::SectionHeader { kind, .. } => Some(*kind),
            _ => None,
        }
    }

    /// The range a log section carries as its own value - what
    /// `magit-diff--dwim`'s `unpushed`/`unpulled` arms read off it, and
    /// **before** the endpoint swap those arms then apply.
    ///
    /// Dumped from a real magit rather than derived. `@{upstream}` is
    /// literal there; the push-remote sections name the branch, because
    /// `magit-insert-unpushed-to-pushremote` builds `(concat target "..")`
    /// out of `magit-get-push-branch`. (`@{push}` appears only in
    /// `magit-section-ident-value`, which is the visibility cache's key -
    /// no diff is ever read from it.)
    ///
    /// ```text
    /// Unpushed to fork/main       unpushed  "fork/main.."
    /// Unmerged into origin/main   unpushed  "@{upstream}.."
    /// Recent commits              unpushed  "@{upstream}.."
    /// Unpulled from fork/main     unpulled  "..fork/main"
    /// Unpulled from origin/main   unpulled  "..@{upstream}"
    /// ```
    ///
    /// `Recent commits` carries the upstream range too, in a repository
    /// with no upstream at all: it is the same section under a different
    /// heading (`magit-insert-unpushed-to-upstream-or-recent` passes
    /// `'unpushed "@{upstream}.."` down either branch), which is why one
    /// `SectionKind` answers for both.
    ///
    /// Header-only, unlike the `Unstaged`/`Staged` arms: those are spelled
    /// `[* unstaged]`/`[* staged]` and match any section inside, where
    /// these are a bare `unpushed`/`unpulled` and match only the section
    /// itself. A commit row inside one is a `commit` section in magit, and
    /// answers through that arm here too. Gated on `VisitSection` because
    /// `RET` reaching this at all is `magit-log-section-map`'s remap of
    /// `magit-visit-thing`.
    pub(super) fn log_section_range(&self) -> Option<wagit_domain::range::Range> {
        use wagit_domain::range::{Range, Separator};

        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitSection) {
            return None;
        }
        let Node::SectionHeader { kind, .. } = node else {
            return None;
        };
        let ends = |beg: Option<String>, end: Option<String>| Range {
            beg,
            separator: Separator::DotDot,
            end,
        };
        let upstream = || Some("@{upstream}".to_string());
        let push = || self.snapshot.branch.push_remote.clone();
        match kind {
            SectionKind::RecentCommits => Some(ends(upstream(), None)),
            SectionKind::UnpulledFromUpstream => Some(ends(None, upstream())),
            SectionKind::UnpushedToPushRemote => Some(ends(Some(push()?), None)),
            SectionKind::UnpulledFromPushRemote => Some(ends(None, Some(push()?))),
            _ => None,
        }
    }

    /// The branch a refs-buffer row names, as magit's `branch` section
    /// carries it - `(oref it value)`, which `magit-diff--dwim`'s `branch`
    /// arm reads.
    ///
    /// Taken from the *refname*, not from the row's own `name`: a remote
    /// branch's section value is the prefixed `origin/main` (dumped), where
    /// the row displays it with the remote stripped. A tag is a different
    /// section class (`tag`) that dwim has no arm for at all, and the
    /// detached-HEAD pseudo-row carries no refname to name.
    pub(super) fn branch_at_point(&self) -> Option<String> {
        self.branch_at(self.selected?)
    }

    /// magit's `(magit-region-values 'branch t)` - the branch rows a
    /// region covers, or empty when there is no region (#131).
    ///
    /// **Local branch rows only**, where magit's condition is the bare
    /// `'branch` and matches its remote-tracking sections too. That is a
    /// deliberate narrowing, not an oversight: the body's *first* arm for
    /// a remote ref is `git push --delete` plus a sentinel that cleans up
    /// the tracking refs when the remote turns out not to have them, and
    /// wagit ports none of it. Answering here would send `origin/main` to
    /// `git branch -d`, which fails on a name the user never typed; a
    /// picker that opens instead is the "exactly, or not at all" rule
    /// applied to one arm of one row.
    ///
    /// **No point fallback**, for [`Self::region_commits`]' reason - `b k`
    /// has a picker of its own, and folding point in would stop it
    /// opening.
    pub(super) fn region_branches(&self) -> Vec<String> {
        if self.region.is_empty() {
            return Vec::new();
        }
        self.over_rows(Self::local_branch_at)
    }

    /// The index-taking half of [`Self::region_branches`].
    fn local_branch_at(&self, index: usize) -> Option<String> {
        use wagit_domain::types::RefKind;

        match self.node_at(index)? {
            Node::Ref {
                kind: RefKind::Local,
                ..
            } => self.branch_at(index),
            _ => None,
        }
    }

    /// The index-taking half of [`Self::branch_at_point`], which both it
    /// and the set form call - see that doc for the gate and the
    /// match, recorded there rather than in both places.
    fn branch_at(&self, index: usize) -> Option<String> {
        use wagit_domain::types::RefKind;

        let node = self.node_at(index)?;
        if !node.available_actions().contains(&ActionId::VisitRef) {
            return None;
        }
        match node {
            Node::Ref {
                kind: RefKind::Local,
                id,
                ..
            } => id.strip_prefix("refs/heads/"),
            Node::Ref {
                kind: RefKind::Remote,
                id,
                ..
            } => id.strip_prefix("refs/remotes/"),
            _ => None,
        }
        .map(str::to_string)
    }

    /// magit's `(magit-region-values '(commit branch) t)` - the region's
    /// commits *or* branches, or empty when there is no region (#130).
    ///
    /// One reader over two section types, which is what the condition
    /// list spells: `magit-diff--dwim`'s first clause accepts either, so a
    /// region of refs-buffer branch rows answers `d d` exactly as a region
    /// of log commits does. Per row rather than per region, because the
    /// condition is a disjunction - and still all-or-nothing across the
    /// region, because [`Self::over_rows`] is (a tag row matches neither,
    /// so a region of tags answers nothing at all).
    ///
    /// **No point fallback**, for [`Self::region_commits`]' reason: `d d`
    /// has its own arms for the row at point, and folding one in here
    /// would shadow every one of them.
    ///
    /// Deliberately *not* what `W c` reads. `magit-patch-create`'s own
    /// reader is `(magit-region-values 'commit t)` - commits only - so
    /// that row calls `region_commits` and a region of branch rows leaves
    /// its prompt to open.
    pub(super) fn region_revs(&self) -> Vec<String> {
        if self.region.is_empty() {
            return Vec::new();
        }
        self.over_rows(Self::rev_at)
    }

    /// The index-taking half of [`Self::region_revs`]: magit's `commit`
    /// arm, else its `branch` one.
    fn rev_at(&self, index: usize) -> Option<String> {
        self.commit_at(index).or_else(|| self.branch_at(index))
    }

    /// The module `RET` should visit - magit's `magit-repolist-status`,
    /// which opens a status buffer for the repository at point. The path
    /// is the module's, relative to the superproject; resolving it against
    /// a worktree root is the caller's job, since this module talks to no
    /// service and knows no path.
    pub(super) fn module_to_visit(&self) -> Option<String> {
        self.module_at(self.selected?)
    }

    /// The index-taking half of [`Self::module_to_visit`].
    ///
    /// There is no set form beside it, and its absence is the finding of
    /// #132 rather than an omission: magit's module region branch is
    /// **unreachable** under this configuration, so building one here
    /// would be wagit inventing behaviour. `magit-module-confirm` reads
    /// `(magit-region-values 'module)`, and a `module` section exists in
    /// exactly two places - `magit-insert-modules`, which its own
    /// docstring says "isn't part of `magit-status-sections-hook`'s
    /// default value", and nowhere else. The modules-list buffer is
    /// `magit-submodule-list-mode`, deriving from `tabulated-list-mode`,
    /// which has no sections at all. wagit draws that listing as an
    /// outline because it has no table widget, so a region *is* selectable
    /// there - which is precisely why the reader must not exist. #127's
    /// prefactor left one here on the ticket's say-so; it went with the
    /// rest of the guess.
    fn module_at(&self, index: usize) -> Option<String> {
        let node = self.node_at(index)?;
        if !node.available_actions().contains(&ActionId::VisitModule) {
            return None;
        }
        match node {
            Node::Submodule { path, .. } => Some(path.clone()),
            _ => None,
        }
    }

    /// The stash `RET` should show - magit's `magit-stash-show`. Separate
    /// from `current_stash` below because they answer different questions:
    /// this one is "what does RET open", that one is "what does the stash
    /// popup act on", and a node kind could offer either without the other.
    pub(super) fn stash_to_visit(&self) -> Option<u32> {
        let node = self.focused_node()?;
        if !node.available_actions().contains(&ActionId::VisitStash) {
            return None;
        }
        match node {
            Node::Stash { index, .. } => Some(*index),
            _ => None,
        }
    }

    /// Current row's Stash index, if any - `StashPopup`'s target. Gated on
    /// `Focus` for the same reason as `current_commit`.
    pub(super) fn current_stash(&self) -> Option<u32> {
        self.stash_at(self.selected?)
    }

    /// magit's `(magit-region-values 'stash)` - the stashes a region
    /// covers, or empty when there is no region (#132).
    ///
    /// **No point fallback**, unlike the form #127 left here. `z k` has a
    /// read of its own - wagit's stand-in for `magit-read-stash` is the
    /// stash at point, confirmed singly - so a folded-in fallback made
    /// every press look like a one-stash *region* and ask "Drop 1
    /// stashes?". Same wrinkle #129 found and for the same reason: magit
    /// never folds a fallback into `magit-region-values`, every `or` being
    /// written at the call site.
    pub(super) fn region_stashes(&self) -> Vec<u32> {
        if self.region.is_empty() {
            return Vec::new();
        }
        self.over_rows(Self::stash_at)
    }

    /// The index-taking half of [`Self::current_stash`], which both it
    /// and the set form call - see that doc for the gate and the
    /// match, recorded there rather than in both places.
    fn stash_at(&self, index: usize) -> Option<u32> {
        let node = self.node_at(index)?;
        if !node.available_actions().contains(&ActionId::ApplyStash) {
            return None;
        }
        match node {
            Node::Stash { index, .. } => Some(*index),
            _ => None,
        }
    }

    /// Which section the row at point is *in*, found by scanning back to
    /// the nearest header.
    ///
    /// By position, never by path. A `File` row carries a path and nothing
    /// else, and one path can appear in several places at once: dirty in
    /// the working tree *and* inside a commit's diff, or - once conflicts
    /// are listed the way magit lists them - in both Unstaged and Staged.
    /// Looking the path up answers "where does this path appear", which is
    /// a different question from "where am I standing".
    ///
    /// Magit has no such problem: one of its sections knows its own parent.
    /// wagit's flat row list has to reconstruct it, as
    /// `Outline::enclosing_commit` does for folding.
    pub(super) fn enclosing_section(&self) -> Option<SectionKind> {
        self.enclosing_section_at(self.selected?)
    }

    /// [`Self::enclosing_section`] for an arbitrary row, so a set form
    /// resolves each row's section from **that row's** position rather
    /// than from point's (#127).
    ///
    /// Within a valid region the two agree by construction - every row of
    /// one shares a `sibling_scope`, and for a file row that scope *is*
    /// its section - so no test here can tell them apart. Written the
    /// general way anyway, and recorded rather than propped up with a
    /// test that cannot fail: it is the correct form if the region model
    /// ever widens, and it costs nothing.
    fn enclosing_section_at(&self, index: usize) -> Option<SectionKind> {
        self.nodes[..=index.min(self.nodes.len().saturating_sub(1))]
            .iter()
            .rev()
            .find_map(|node| match node {
                Node::SectionHeader { kind, .. } => Some(*kind),
                _ => None,
            })
    }

    /// What the cursor is currently on, reduced to just what stage/unstage/
    /// discard need to dispatch.
    ///
    /// The gate and the match are in [`Self::action_target_at`], which
    /// this and [`Self::action_targets`] share. Gated on
    /// `Node::available_actions` (the `Focus` impl) rather than
    /// re-deriving "which node kinds support staging" from a second
    /// `match` - `Focus` is the single source of truth for that,
    /// `section_of` alone decides which of stage/unstage/discard is
    /// actually valid given current git state.
    pub(super) fn action_target(&self) -> Option<ActionTarget> {
        self.action_target_at(self.selected?)
    }

    /// Every target the region covers, or the one at point (#127) -
    /// what `s`/`u` read for a region of file rows.
    ///
    /// This is what retired `App::region_file_paths` (#125), and the
    /// single home for why - two halves of this reasoning used to sit
    /// here and in `App::region_files`, reading as though they disagreed.
    ///
    /// That version matched `Node::File` directly and then took the
    /// *section* from the row at point. **The section half was harmless**:
    /// every row of a valid region shares a `sibling_scope`, and for a
    /// file row that scope *is* its section, so point's answer and the
    /// row's own always agree. **The missing `ActionId` gate was not.**
    /// A log buffer draws inline file rows under `-p`
    /// (`outline::build::log_commit_file_nodes`, which is why
    /// `FoldState::collapsed_log_files` exists), and that buffer has no
    /// section headers at all - so the gate plus the per-row section
    /// lookup is what makes `s` decline there, where a bare `Node::File`
    /// match hands back the path.
    ///
    /// A review of this change asserted the log buffer emits no
    /// `Node::File`; it does, and the builder above is where.
    pub(super) fn action_targets(&self) -> Vec<ActionTarget> {
        self.over_rows(Self::action_target_at)
    }

    /// The index-taking half of [`Self::action_target`], which both it
    /// and the set form call - see that doc for the gate and the
    /// match, recorded there rather than in both places.
    fn action_target_at(&self, index: usize) -> Option<ActionTarget> {
        let node = self.node_at(index)?;
        if let Node::SectionHeader { kind, .. } = node {
            return section_for_kind(*kind).map(|section| ActionTarget::Section { section });
        }
        if !node.available_actions().contains(&ActionId::StageFile) {
            return None;
        }
        // `None` for a row in a commit's diff, in the Stashes section, or in
        // the log buffer, which has no headers at all - history is not the
        // working tree, whatever its paths are called.
        let section = section_for_kind(self.enclosing_section_at(index)?)?;
        match node {
            Node::File { path, .. } => Some(ActionTarget::File {
                path: path.clone(),
                section,
            }),
            Node::Hunk {
                path, hunk_index, ..
            }
            | Node::DiffLine {
                path, hunk_index, ..
            } => Some(ActionTarget::Hunk {
                path: path.clone(),
                section,
                hunk_index: *hunk_index,
            }),
            _ => None,
        }
    }

    /// The path under point, whatever section it is in - magit's
    /// `magit-current-file`, which `i` offers as the pattern to ignore and
    /// `K` as the file to untrack. Both gate on their own `ActionId` (the
    /// same `IgnoreFile`/`UntrackFile` split every other pair of similarly-
    /// shaped resolvers keeps, e.g. `StageFile`/`DiscardFile`) even though
    /// the extraction itself is identical either way.
    ///
    /// Unlike `action_target` this does not require a working-tree
    /// section: neither ignoring nor untracking is a thing you do to a
    /// staged or unstaged *change*, and the Untracked rows are `i`'s usual
    /// target - a diff/revision buffer's rows are `K`'s.
    fn current_file_for(&self, action: ActionId) -> Option<String> {
        self.file_at(self.selected?, action)
    }

    /// The index-taking half of [`Self::current_file_for`], which both it
    /// and the set form call - see that doc for the gate and the
    /// match, recorded there rather than in both places.
    fn file_at(&self, index: usize, action: ActionId) -> Option<String> {
        let node = self.node_at(index)?;
        if !node.available_actions().contains(&action) {
            return None;
        }
        match node {
            Node::File { path, .. } | Node::Hunk { path, .. } | Node::DiffLine { path, .. } => {
                Some(path.clone())
            }
            _ => None,
        }
    }

    /// What `RET` opens in an editor (#180, #181): the row's file, and - for
    /// a hunk or diff line - the line it stands for in its own diff.
    ///
    /// A **file row** answers in any buffer, at no line. A hunk or diff line
    /// answers per [`Scope`] (#184): in the status buffer the enclosing
    /// section says what its numbers count; a diff buffer says it for every
    /// row; a buffer with no translation built answers none.
    pub(super) fn editor_target(&self, scope: Scope) -> Option<EditorTarget> {
        let index = self.selected?;
        let path = self.file_at(index, ActionId::VisitFile)?;
        // A row with no line of its own - a file - opens at the top, in any
        // buffer; one with a line needs the section that says what it counts.
        let Some(line) = self.new_side_line(index) else {
            return Some(EditorTarget { path, line: None });
        };
        let basis = match scope {
            Scope::Inert => return None,
            Scope::Fixed(basis) => basis,
            Scope::Sectioned => match self.enclosing_section_at(index)? {
                SectionKind::Unstaged => Basis::Worktree,
                SectionKind::Staged => Basis::Index,
                _ => return None,
            },
        };
        Some(EditorTarget {
            path,
            line: Some((line, basis)),
        })
    }

    /// The line a hunk or diff line stands for on its diff's new side;
    /// `None` for any other row. These rules are **chosen, not probed
    /// against a live magit** - a hunk is its first changed line, a deleted line the
    /// line that now follows it - so they are not claimed as parity.
    ///
    /// A hunk is its first line. A deleted line has no new number, so it is
    /// the line that now follows it: the next row's, else the previous
    /// row's plus one, else the hunk's start.
    fn new_side_line(&self, index: usize) -> Option<u32> {
        let run = |nodes: &mut dyn Iterator<Item = &Node>| {
            nodes
                .map_while(|n| match n {
                    Node::DiffLine { new_lineno, .. } => Some(*new_lineno),
                    _ => None,
                })
                .flatten()
                .next()
        };
        match self.node_at(index)? {
            // The first changed line, not the hunk's own start: that is up to
            // three lines of context above the change. A hunk with no change
            // row (cannot happen from git) falls back to its start.
            Node::Hunk { ranges, .. } => self.nodes[index + 1..]
                .iter()
                .take_while(|n| matches!(n, Node::DiffLine { .. }))
                .position(|n| {
                    matches!(
                        n,
                        Node::DiffLine {
                            kind: LineKind::Add | LineKind::Del,
                            ..
                        }
                    )
                })
                .and_then(|offset| self.new_side_line(index + 1 + offset))
                .or(Some(ranges.new_start.max(1))),
            Node::DiffLine {
                new_lineno: Some(n),
                ..
            } => Some(*n),
            Node::DiffLine { .. } => run(&mut self.nodes[index + 1..].iter())
                .or_else(|| run(&mut self.nodes[..index].iter().rev()).map(|n| n + 1))
                .or_else(|| {
                    self.nodes[..index].iter().rev().find_map(|n| match n {
                        Node::Hunk { ranges, .. } => Some(ranges.new_start.max(1)),
                        _ => None,
                    })
                }),
            _ => None,
        }
    }

    pub(super) fn current_file_path(&self) -> Option<String> {
        self.current_file_for(ActionId::IgnoreFile)
    }

    /// Every file the region covers that `K` may untrack, or the one at
    /// point (#127) - `App::untrack` reads it (#128).
    pub(super) fn current_files_to_untrack(&self) -> Vec<String> {
        self.over_rows(Self::file_to_untrack_at)
    }

    /// `K`'s target - magit's `magit-file-untrack` reads one path via
    /// `magit-read-tracked-file` -> `magit-read-file prompt t`, whose
    /// candidate list is `(magit-list-files)` with `tracked-only` set -
    /// `(magit-untracked-files)` is explicitly excluded (checked against
    /// `magit-files.el`, not assumed). So an Untracked row's path is never
    /// even a valid answer there, and its default (`magit-section-value-if
    /// '(file submodule)`) only ever matches the section *at point* with
    /// no ancestor walk - a hunk or diff-line section is class `hunk`, not
    /// `file`, so real Magit opens with **no default** from inside one
    /// rather than resolving to the enclosing file the way `i`'s
    /// `magit-current-file` does. wagit has no completing-read to hand
    /// either "no default" case to, so both come out as declining rather
    /// than guessing: `ActionId::UntrackFile` is offered on `Node::File`
    /// only (not `Hunk`/`DiffLine` - see `focus.rs`), and this still
    /// excludes the Untracked section explicitly, since a stash buffer's
    /// own "Untracked files" section shows a *frozen* path that may not
    /// even name the same file live - `git rm --cached` on it would
    /// silently act on whatever unrelated tracked file sits there today.
    ///
    /// **magit's own live check is deliberately not ported.** Its region
    /// branch runs `(magit-file-tracked-p (car files))` and raises
    /// `user-error "Already untracked"` - the *first* file only, read
    /// against the index. wagit substitutes the positional exclusion
    /// above, which is stricter where it matters: it covers every row
    /// rather than the first, and it is what a stash buffer's frozen
    /// Untracked section needs, that being a case magit's live read gets
    /// *wrong* rather than merely differently. The window it leaves - a
    /// stale diff-buffer row for a path since untracked - ends in
    /// `git rm --cached` failing with git's own message, which is the
    /// same "let git complain" call `--force` already makes. So #128's
    /// criterion 5 ("resolved live per file") is knowingly unmet for `K`;
    /// it is met for `R`, whose `rename_file` really does probe the index.
    ///
    /// The singular `current_file_to_untrack` wrapper is **gone**: #128
    /// moved `K` onto the set form, whose fallback answers for the row at
    /// point and so *is* the single-file path. Leaving the wrapper would
    /// have been a second entry point with no caller, which is the
    /// `CherryBuffer::empty()` trap - the next reader picks the one
    /// nothing exercises.
    fn file_to_untrack_at(&self, index: usize) -> Option<String> {
        let path = self.file_at(index, ActionId::UntrackFile)?;
        // Per row, not per point - see `enclosing_section_at`.
        if self.enclosing_section_at(index) == Some(SectionKind::Untracked) {
            return None;
        }
        Some(path)
    }

    /// `R`'s source file - `magit-file-rename` reads it via
    /// `magit-read-file "Rename file"`, called *without* `tracked-only`,
    /// so (unlike `K`'s `current_file_to_untrack`) the Untracked section
    /// is a legitimate answer here: `magit-file-rename` falls back to a
    /// plain filesystem rename for one. The same restriction to
    /// `Node::File` alone still applies - `ActionId::RenameFile` isn't
    /// offered on `Hunk`/`DiffLine`, for the identical reason `K`'s isn't.
    /// **There is no plural form of this, and that is deliberate** (#128).
    /// `magit-file-rename`'s interactive spec is a bare
    /// `(magit-read-file "Rename file")` - it has no region branch, and
    /// `magit-region-values` appears nowhere near rename anywhere in
    /// magit. #128 was filed expecting one ("R is the same shape with a
    /// different reader"); the shape it was recalling is
    /// `magit-file-delete`, which does have one and which wagit does not
    /// bind. A `current_files_to_rename` was written for that ticket and
    /// deleted once the spec was read, rather than left warm for a caller
    /// that cannot arrive.
    pub(super) fn current_file_to_rename(&self) -> Option<String> {
        self.current_file_for(ActionId::RenameFile)
    }

    /// Why `path` is conflicted, if it is - the resolution needs it to
    /// know whether the side you picked even has content for this path.
    pub(super) fn conflict_reason(&self, path: &str) -> Option<ConflictReason> {
        // Every conflicted path is in `staged` - a path deleted on one side
        // has no worktree content and so appears nowhere else.
        self.snapshot
            .staged
            .iter()
            .find(|e| e.path == path)
            .and_then(|e| match e.kind {
                wagit_domain::types::ChangeKind::Conflict(reason) => Some(reason),
                _ => None,
            })
    }

    /// Every path currently in `section`, in the order the outline shows
    /// them - what staging or unstaging the whole section acts on.
    pub(super) fn paths_in(&self, section: Section) -> Vec<String> {
        let entries = match section {
            Section::Untracked => &self.snapshot.untracked,
            Section::Unstaged => &self.snapshot.unstaged,
            Section::Staged => &self.snapshot.staged,
        };
        entries.iter().map(|e| e.path.clone()).collect()
    }

    /// Conflicted paths are excluded: their diff is a *combined* one, with
    /// a prefix column per parent, which `git apply` cannot take. Resolving
    /// happens at file level (`k`), not by staging half a conflict.
    /// The file's own `ChangeKind` rides along with the hunk: `git apply`
    /// needs to know whether the file exists on the old/new side at all
    /// (`--- /dev/null`/`new file mode` for an added file, the mirror for
    /// a deleted one) to build a patch it will actually accept - see
    /// `wagit-git`'s `patch_preamble`.
    pub(super) fn find_hunk(
        &self,
        path: &str,
        section: Section,
        hunk_index: usize,
    ) -> Option<(
        wagit_domain::types::ChangeKind,
        wagit_domain::types::EntryMode,
        Hunk,
    )> {
        if self.conflict_reason(path).is_some() {
            return None;
        }
        let entries = match section {
            Section::Unstaged => &self.snapshot.unstaged,
            Section::Staged => &self.snapshot.staged,
            // Conflicted files only support whole-file stage (mark
            // resolved) - hunk-level staging against a conflict's "ours"
            // pseudo-diff can't be applied back cleanly with `git apply`.
            Section::Untracked => return None,
        };
        let entry = entries.iter().find(|e| e.path == path)?;
        let hunk = entry.hunks.get(hunk_index)?.clone();
        Some((entry.kind, entry.mode, hunk))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::{Outline, fixture};
    use wagit_domain::types::Commit;

    fn commit(sha: &str) -> Commit {
        Commit {
            signature: None,
            sha: sha.into(),
            summary: format!("summary for {sha}"),
            decoration: None,
            author: "Test".into(),
            date: 0,
            shortstat: None,
        }
    }

    /// Three unstaged files and three commits - enough of each to select a
    /// run of two and leave a third out, which is what tells "the region"
    /// from "everything of that kind".
    fn snap() -> wagit_domain::types::RepoSnapshot {
        wagit_domain::types::RepoSnapshot {
            recent_commits: vec![commit("aaa1111"), commit("bbb2222"), commit("ccc3333")],
            ..fixture::snapshot_of(
                Vec::new(),
                vec![
                    fixture::file_with_hunks("a.txt", 1),
                    fixture::file_with_hunks("b.txt", 1),
                    fixture::file_with_hunks("c.txt", 1),
                ],
                Vec::new(),
            )
        }
    }

    fn row_of(o: &Outline, pred: impl Fn(&Node) -> bool) -> usize {
        o.nodes().iter().position(pred).expect("row exists")
    }

    fn commit_row(o: &Outline, sha: &str) -> usize {
        row_of(o, |n| matches!(n, Node::Commit { sha: s, .. } if s == sha))
    }

    fn file_row(o: &Outline, path: &str) -> usize {
        row_of(o, |n| matches!(n, Node::File { path: p, .. } if p == path))
    }

    /// Builds the provider the way `App::context` does, with an explicit
    /// region rather than one derived from a mark - the mark's own rules
    /// are `Outline::region`'s and are tested there.
    fn provider<'a>(
        o: &'a Outline,
        snapshot: &'a wagit_domain::types::RepoSnapshot,
        point: usize,
        region: Vec<usize>,
    ) -> ContextProvider<'a> {
        ContextProvider::new(o.nodes(), Some(point), snapshot, region)
    }

    /// The set form answers for every row the region covers, not just the
    /// one at point.
    #[test]
    fn the_set_form_answers_for_every_row_the_region_covers() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let (first, second) = (commit_row(&o, "aaa1111"), commit_row(&o, "bbb2222"));
        let ctx = provider(&o, &snapshot, second, vec![first, second]);

        assert_eq!(
            ctx.region_commits(),
            vec!["aaa1111".to_string(), "bbb2222".to_string()],
            "both rows, in row order - and not the third commit"
        );
    }

    /// **#127's criterion 3**, on a resolver that still folds the point
    /// fallback in - `current_files_to_untrack`, where the row at point is
    /// wagit's substitute for a completing-read it does not have.
    ///
    /// It moved here from `current_commits`, which #129 deleted: `A`/`V`
    /// implement their read, so folding a fallback in made the region look
    /// permanently present. See `region_commits` for the rule.
    #[test]
    fn where_a_set_form_folds_the_fallback_in_it_answers_for_the_row_at_point() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let point = file_row(&o, "b.txt");
        let ctx = provider(&o, &snapshot, point, Vec::new());

        assert_eq!(
            ctx.current_files_to_untrack(),
            vec!["b.txt".to_string()],
            "no region, so the row at point - and exactly one answer"
        );
    }

    /// The region-only form does the opposite, which is what makes the two
    /// rules distinguishable rather than a matter of taste.
    #[test]
    fn the_region_only_form_answers_nothing_without_a_region() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let point = commit_row(&o, "bbb2222");
        let ctx = provider(&o, &snapshot, point, Vec::new());

        assert!(
            ctx.region_commits().is_empty(),
            "point is on a commit, but there is no region"
        );
        assert_eq!(
            ctx.current_commit().as_deref(),
            Some("bbb2222"),
            "the singular form still answers for it"
        );
    }

    /// The `ActionId` gate runs **per row**, not once for the row at
    /// point: a region covering rows that do not answer contributes
    /// nothing rather than the point row's answer repeated.
    #[test]
    fn a_row_that_does_not_qualify_contributes_nothing() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let (a, b) = (file_row(&o, "a.txt"), file_row(&o, "b.txt"));
        let ctx = provider(&o, &snapshot, a, vec![a, b]);

        assert!(
            ctx.region_commits().is_empty(),
            "file rows are not commits, whatever the region covers"
        );
    }

    /// **A region is all-or-nothing, not a filter** - magit's own
    /// `magit-region-sections` ends
    ///
    /// ```elisp
    /// (and (or (not condition)
    ///          (all (##magit-section-match condition %) sections))
    ///      sections)
    /// ```
    ///
    /// so one section failing CONDITION returns **nil**, not the subset
    /// that matched. That is the reader every typed downstream row uses -
    /// `(magit-region-values 'commit)` for #129, `'branch` for #131,
    /// `'tag` for #132 - so getting it wrong here is inherited five times.
    ///
    /// The region built below is one `Outline::region` cannot currently
    /// produce, every row of a valid one sharing a `sibling_scope`. It is
    /// the resolver's contract that is under test, not the model's: the
    /// two are separate layers, and this one must not start returning a
    /// subset if the model ever widens.
    #[test]
    fn a_region_where_one_row_does_not_qualify_answers_nothing() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let commit = commit_row(&o, "aaa1111");
        let file = file_row(&o, "a.txt");
        let ctx = provider(&o, &snapshot, commit, vec![file, commit]);

        assert!(
            ctx.region_commits().is_empty(),
            "one row that is not a commit voids the whole selection, as \
             magit's CONDITION does - it does not quietly drop that row"
        );
    }

    /// The other half of criterion 3. `Outline::region` refuses a one-row
    /// region outright (magit's MULTIPLE), so this shape never reaches a
    /// resolver through the application - but the provider takes a region
    /// as a parameter, so the contract is asserted here rather than left
    /// resting on the layer above.
    #[test]
    fn a_one_row_region_answers_as_that_row_alone() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let point = commit_row(&o, "ccc3333");
        let one = commit_row(&o, "bbb2222");
        let ctx = provider(&o, &snapshot, point, vec![one]);

        assert_eq!(
            ctx.region_commits(),
            vec!["bbb2222".to_string()],
            "the row the region names, not the row point is on"
        );
    }

    /// **The gate runs per row, and this is the input that proves it.**
    ///
    /// `file_at`'s match accepts `File`, `Hunk` and `DiffLine` - they all
    /// carry a path - but `ActionId::UntrackFile` is offered on
    /// `Node::File` alone, because magit's own reader resolves no default
    /// from inside a hunk (`magit-section-value-if` does not walk up). So
    /// a hunk row is the case where the kind matches and the gate does
    /// not, and deleting the gate returns its path where wagit must
    /// decline.
    ///
    /// The commit resolver has no such input - every kind its match
    /// accepts also offers `VisitCommit` - so dropping *that* gate is an
    /// equivalent mutant today. It stays regardless: it is the link that
    /// keeps `focus.rs` the single source of truth for which kinds answer,
    /// which is the whole reason these resolvers gate at all.
    #[test]
    fn a_hunk_row_is_refused_by_the_gate_though_its_kind_carries_a_path() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let hunk = row_of(&o, |n| matches!(n, Node::Hunk { .. }));
        let ctx = provider(&o, &snapshot, hunk, Vec::new());

        assert!(
            ctx.current_files_to_untrack().is_empty(),
            "`K` declines inside a hunk, as magit opens with no default there"
        );
        // ...and the same row does answer for a resolver whose id *is*
        // offered on a hunk, so the emptiness above is the gate rather
        // than the row being unreachable.
        assert!(
            !ctx.action_targets().is_empty(),
            "the row itself resolves fine for staging"
        );
    }

    /// An empty buffer, or a row that answers nothing, gives an empty set
    /// rather than a panic - the singular form's `None`.
    #[test]
    fn nothing_at_point_and_no_region_is_an_empty_set() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let ctx = ContextProvider::new(o.nodes(), None, &snapshot, Vec::new());
        assert!(ctx.region_commits().is_empty());
        assert!(ctx.action_targets().is_empty());
    }

    /// `action_targets` is what `s`/`u` read, and it carries the section
    /// each row is in - resolved positionally per row, as the singular
    /// form resolves it for the row at point.
    #[test]
    fn action_targets_answers_for_every_file_the_region_covers() {
        let snapshot = snap();
        let o = Outline::new(&snapshot);
        let (a, c) = (file_row(&o, "a.txt"), file_row(&o, "c.txt"));
        // Two file rows, not the span between them: `over_rows` is
        // all-or-nothing, so including the hunks in between would void
        // the whole selection rather than resolve them as hunks.
        let ctx = provider(&o, &snapshot, c, vec![a, c]);

        let paths: Vec<String> = ctx
            .action_targets()
            .into_iter()
            .filter_map(|target| match target {
                ActionTarget::File { path, .. } => Some(path),
                _ => None,
            })
            .collect();
        assert_eq!(paths, vec!["a.txt".to_string(), "c.txt".to_string()]);
    }
}
