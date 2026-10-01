//! Flattens a `RepoSnapshot` + fold state into the `Node`s the app
//! navigates - ratatui is immediate-mode (no persistent widget tree like
//! Textual's `ListView`), so this list is rebuilt from scratch on every
//! snapshot refresh or fold toggle rather than patched in place.
//!
//! Carries no styling: `ratatui::style::Color` spans and syntax
//! highlighting are re-added by `wagit-render`'s own `Row`-building pass, so
//! this layer stays free of any rendering dependency. A commit's files and
//! hunks reuse the same `Node::File`/`Node::Hunk`/`Node::DiffLine` variants
//! a working-tree row uses, since `Node` doesn't distinguish "which
//! section" a row belongs to - that's reconstructed by the caller
//! (`wagit-app`'s `git_actions.rs`/`navigation.rs`) via `section_of()`.

use std::collections::HashSet;

use wagit_domain::types::{
    Commit, DiffLine, FileEntry, Hunk, LogEntry, RepoSnapshot, Stash, SubmoduleListEntry,
};
use wagit_view::node::{LineKind, Node, SectionKind};

/// A file row's fold identity: the section it is in, and its path. See
/// [`FoldState::collapsed_files`] for why the section half is required.
pub type FileFold = (Option<SectionKind>, String);

/// A hunk row's fold identity: the section it is in, its path, and its
/// line ranges.
///
/// The ranges rather than an ordinal, because staging an earlier hunk
/// renumbers the ones after it and the fold would then name a different
/// hunk. Magit's own identity for a hunk section, dumped as `(hunk nil
/// (1 4) (1 4))` under `(file . "a.txt")`.
pub type HunkFold = (Option<SectionKind>, String, wagit_domain::types::HunkRanges);

pub struct FoldState {
    pub collapsed_sections: HashSet<SectionKind>,
    /// Which hunks have their bodies folded away.
    ///
    /// **`TAB` on a hunk folds it in magit**, which wagit recorded as not
    /// being the case: a hunk was said to be a leaf whose body is diff-line
    /// text rather than a child section, so there was nothing to fold. A
    /// live dump says a hunk section reports `children: 0  content: t` -
    /// a leaf *with* content. A commit row is a leaf with **no** content,
    /// which is why `TAB` there really is inert; conflating the two is
    /// what removed this.
    ///
    /// Keyed like `collapsed_files` and for the same reason - one path is
    /// routinely in two sections at once - with the ranges added so two
    /// hunks of one file stay apart. See [`HunkFold`].
    pub collapsed_hunks: HashSet<HunkFold>,
    /// The log buffer's own copy, keyed by `(sha, path, ranges)`.
    /// `collapsed_log_files`' shape and for its reason: a log listing shows
    /// many commits at once, and two of them can touch the same path with
    /// the same ranges, which `collapsed_hunks`' section half cannot tell
    /// apart when the section is `None` for every log row.
    pub collapsed_log_hunks: HashSet<(String, String, wagit_domain::types::HunkRanges)>,
    /// Which files have their hunks folded away, keyed by the section
    /// they are *in* as well as their path.
    ///
    /// The section half is load-bearing, not defensive: one path is
    /// routinely in two sections at once - staged and then modified again
    /// puts it under both `Unstaged` and `Staged`, and a stash buffer's
    /// three sections collide the same way. Keyed by path alone, folding
    /// either copy folded both, where magit's two file sections are
    /// distinct objects with independent `hidden` slots. `None` is a
    /// diff or revision buffer's file, which sits at the buffer root with
    /// no enclosing section at all.
    pub collapsed_files: HashSet<FileFold>,
    /// Which process-log entries have their output folded away, by
    /// position in the log. Magit's process sections start expanded.
    pub collapsed_processes: HashSet<usize>,
    /// Which refs-buffer rows show their cherry commits, by full refname.
    /// Tracked the other way round from the sets above because magit opens
    /// a ref section *hidden* - the default is folded, so this records the
    /// exceptions.
    pub expanded_refs: HashSet<String>,
    /// Which log commits have their inline diff folded away, by sha -
    /// `--graph` off, `-p` on (#88), the one configuration where a log
    /// commit has a diff to fold at all. Keyed by sha alone rather than
    /// `(sha, path)` the way `collapsed_log_files` below is: this is
    /// "does the *commit* show its files", the log buffer's own analogue
    /// of `collapsed_sections`, whose key is likewise the thing being
    /// hidden rather than what it contains.
    pub collapsed_log_diffs: HashSet<String>,
    /// Which files of a log commit's inline diff have their hunks folded
    /// away, keyed by `(sha, path)` - a path can be touched by more than
    /// one commit shown in the same listing, so `collapsed_files`'
    /// `(section, path)` key cannot serve here: there is no `SectionKind`
    /// for "commit `abc123`'s own files" without breaking that enum's
    /// `Copy` bound. A separate set, mirroring `collapsed_files`'s own
    /// shape, keeps that bound untouched.
    pub collapsed_log_files: HashSet<(String, String)>,
    /// Which log commits have their `(diffstat)` section's file lines
    /// folded away, by sha (#89) - `collapsed_log_diffs`'s own shape, one
    /// level further in: folding a commit hides its diffstat *and* its
    /// `-p` files together (an ordinary section fold covers all of a
    /// section's children), but the diffstat section itself can also be
    /// folded independently of its sibling file sections, the same way
    /// the diff/revision buffer's global `SectionKind::DiffStat` entry in
    /// `collapsed_sections` can - checked against a real Doom Magit log
    /// buffer: `TAB` on the `(diffstat)` heading hides only its own
    /// children, leaving the commit and its `-p` file sections open. A
    /// per-sha set rather than reusing `collapsed_sections`' global one,
    /// for the same reason `collapsed_log_files` isn't keyed by path
    /// alone: more than one commit in the same listing has its own
    /// `(diffstat)` section, and folding one must not fold them all.
    pub collapsed_log_diffstats: HashSet<String>,
    /// Which of a **stash** buffer's per-section `(diffstat)` sections
    /// have their file lines folded away, by the stash section they sit
    /// in (#107) - `collapsed_log_diffstats`' own shape, keyed by
    /// `SectionKind` instead of by sha.
    ///
    /// A stash buffer draws *three* diffstats where every other diff
    /// buffer draws one, because `magit-stash-insert-section` splices
    /// `magit-buffer-diff-args` into each of its three
    /// `magit--insert-diff` calls - probed, three separate `diffstat`
    /// sections with independent `hidden` slots. Keyed globally through
    /// `collapsed_sections`' single `SectionKind::DiffStat` entry,
    /// folding any one of them folded all three: the same collision
    /// `collapsed_files`' `(section, path)` key exists to prevent.
    ///
    /// The diff/revision buffer's own diffstat keeps using
    /// `collapsed_sections`, since those buffers have exactly one.
    pub collapsed_stash_diffstats: HashSet<SectionKind>,
    /// Whether a revision buffer's `(signature)` section (`=g`, #74)
    /// shows its raw `gpg:` lines. Tracked the other way round from
    /// `collapsed_sections`, the same reason `expanded_refs` is: magit
    /// opens this one section hidden by default (checked against a real
    /// Doom Magit revision buffer - `hidden: t` where every other section
    /// there reports `nil`), so the default `false` here already matches
    /// without a separate seeding step. A plain `bool` rather than a set
    /// keyed by anything, since a revision buffer shows exactly one
    /// commit and so has at most one such section to track.
    pub signature_expanded: bool,
    /// Whether a revision buffer's `(headers)` block is folded shut
    /// (#150). A plain `bool` for `signature_expanded`'s reason exactly -
    /// a revision buffer shows one commit, so there is at most one such
    /// block - but tracked the usual way round, magit opening this
    /// section shown where it opens the signature hidden.
    ///
    /// **A bool cannot leak between buffers here, and that was checked
    /// rather than assumed from the precedent.** Every buffer owns its
    /// own `Outline` and so its own `FoldState`, and a revision buffer is
    /// only ever built through `DiffBuffer::open`, which starts from
    /// `Outline::empty()`. So folding this block, burying the buffer and
    /// opening a *different* commit starts unfolded, while `g` - which
    /// replaces the subject and rebuilds rather than reopening - keeps
    /// it. That is why no key is needed where `collapsed_sections` has
    /// one.
    ///
    /// **wagit's folded state keeps one row that magit hides.** magit's
    /// heading for this section is the refs-and-hash line, and wagit
    /// draws that as `View::header` rather than as a row, so folding
    /// every row would leave nothing to press `TAB` on to reopen it. The
    /// first identity line stays as the anchor, which is the row `^` and
    /// `p` already treat as the section (#148).
    ///
    /// **No fold marker on that row, deliberately.** magit's terminal
    /// indicator is `magit-section-visibility-indicators`' second form,
    /// `("…" . t)` - an ellipsis on the *heading* when collapsed and
    /// nothing when expanded - and this block's heading is not a row
    /// here. wagit's own `v `/`> ` markers would instead prefix every
    /// revision buffer's first line, folded or not, with something magit
    /// puts nowhere near it. The block visibly shrinking to one row is
    /// the cue.
    pub headers_collapsed: bool,
}

impl FoldState {
    /// No folds at all - the starting point for tests that build an
    /// outline from rows directly.
    pub fn empty() -> Self {
        FoldState {
            collapsed_sections: HashSet::new(),
            collapsed_files: HashSet::new(),
            collapsed_hunks: HashSet::new(),
            collapsed_log_hunks: HashSet::new(),
            collapsed_processes: HashSet::new(),
            expanded_refs: HashSet::new(),
            collapsed_log_diffs: HashSet::new(),
            collapsed_log_files: HashSet::new(),
            collapsed_log_diffstats: HashSet::new(),
            collapsed_stash_diffstats: HashSet::new(),
            signature_expanded: false,
            headers_collapsed: false,
        }
    }

    /// Matches Magit's own status-buffer defaults
    /// (`magit-section-initial-visibility-alist`, which only lists
    /// `(stashes . hide)`): every section header, every unstaged/staged
    /// file's diff hunks, and every hunk's body are expanded on open - the
    /// only thing folded by default is the Stashes section itself.
    ///
    /// This doc had been fused onto `empty()` above, leaving that function
    /// wearing two unrelated paragraphs and this one wearing none - the
    /// eighth recorded occurrence of the doc-comment trap, and pre-existing
    /// rather than introduced by the change that found it.
    pub fn seeded_for(snapshot: &RepoSnapshot) -> Self {
        let mut collapsed_sections = HashSet::new();
        if !snapshot.stashes.is_empty() {
            collapsed_sections.insert(SectionKind::Stashes);
        }
        FoldState {
            collapsed_sections,
            collapsed_files: HashSet::new(),
            collapsed_hunks: HashSet::new(),
            collapsed_log_hunks: HashSet::new(),
            collapsed_processes: HashSet::new(),
            expanded_refs: HashSet::new(),
            collapsed_log_diffs: HashSet::new(),
            collapsed_log_files: HashSet::new(),
            collapsed_log_diffstats: HashSet::new(),
            collapsed_stash_diffstats: HashSet::new(),
            signature_expanded: false,
            headers_collapsed: false,
        }
    }
}

/// Splits a `DiffLine` into the four things the row model carries. The
/// line numbers come straight off the domain type - a `Del` line exists
/// only on the old side and an `Add` only on the new, which is where the
/// `None`s come from rather than any rendering decision.
fn conflict_kind(part: wagit_domain::types::ConflictPart) -> LineKind {
    use wagit_domain::types::ConflictPart;
    match part {
        ConflictPart::OurHeading => LineKind::OurHeading,
        ConflictPart::Our => LineKind::Our,
        ConflictPart::BaseHeading => LineKind::BaseHeading,
        ConflictPart::Base => LineKind::Base,
        ConflictPart::TheirHeading => LineKind::TheirHeading,
        ConflictPart::Their => LineKind::Their,
    }
}

fn line_parts(line: &DiffLine) -> (LineKind, &str, Option<u32>, Option<u32>) {
    match line {
        DiffLine::Context {
            text,
            old_lineno,
            new_lineno,
        } => (
            LineKind::Context,
            text.as_str(),
            Some(*old_lineno),
            Some(*new_lineno),
        ),
        DiffLine::Add { text, new_lineno } => {
            (LineKind::Add, text.as_str(), None, Some(*new_lineno))
        }
        DiffLine::Del { text, old_lineno } => {
            (LineKind::Del, text.as_str(), Some(*old_lineno), None)
        }
        // A combined diff's lines exist only on the result side; which
        // parents they came from is what `part` records.
        DiffLine::Conflict {
            text,
            part,
            new_lineno,
            ..
        } => (conflict_kind(*part), text.as_str(), None, Some(*new_lineno)),
        // No number on either side: the marker occupies no line of either
        // file, and git prints none. Its text is the part after the sign
        // column, exactly as every other kind's is.
        DiffLine::NoNewline => (LineKind::NoNewline, DiffLine::NO_NEWLINE_TEXT, None, None),
    }
}

pub(crate) fn diff_line_nodes(path: &str, hunk_index: usize, hunk: &Hunk) -> Vec<Node> {
    hunk.lines
        .iter()
        .map(|line| {
            let (kind, text, old_lineno, new_lineno) = line_parts(line);
            Node::DiffLine {
                path: path.to_string(),
                hunk_index,
                kind,
                text: text.to_string(),
                old_lineno,
                new_lineno,
            }
        })
        .collect()
}

/// A file row and, unless it is folded shut, its hunks. Shared by the
/// working-tree sections and the revision buffer, which both fold by path -
/// only a commit's *inline* diff in the log needs the (sha, path) keying,
/// since one path can be expanded under two commits at once.
pub fn build_file_nodes(
    entry: &FileEntry,
    section: Option<SectionKind>,
    fold: &FoldState,
) -> Vec<Node> {
    let mut nodes = vec![Node::File {
        path: entry.path.clone(),
        kind: entry.kind,
        old_path: entry.old_path.clone(),
        merge_status: None,
        foldable: !entry.hunks.is_empty(),
    }];
    if !fold
        .collapsed_files
        .contains(&(section, entry.path.clone()))
    {
        for (hunk_index, hunk) in entry.hunks.iter().enumerate() {
            nodes.push(Node::Hunk {
                path: entry.path.clone(),
                hunk_index,
                ranges: hunk.ranges(),
                header: hunk.header(),
            });
            if !fold
                .collapsed_hunks
                .contains(&(section, entry.path.clone(), hunk.ranges()))
            {
                nodes.extend(diff_line_nodes(&entry.path, hunk_index, hunk));
            }
        }
    }
    nodes
}

/// One status-buffer file section: its heading, suffixed with a count,
/// then its files. An empty section is omitted entirely, as magit omits
/// it.
///
/// The count is the status buffer's own (`Unstaged changes (1)`). A stash
/// buffer heads its three sections plain - `Unstaged`, `Staged`,
/// `Untracked files`, dumped from a real `magit-stash-show` rather than
/// assumed to match - and builds them in `diff_buffer::stash_nodes`,
/// which also draws the per-section diffstat this has no notion of
/// (#107). There was a `titled_file_section_nodes` here that took the
/// heading verbatim for that caller; it was folded back in when the stash
/// buffer stopped using it, rather than left as a one-caller pass-through
/// whose doc still named a caller it no longer had.
fn file_section_nodes(
    title_prefix: &str,
    kind: SectionKind,
    entries: &[FileEntry],
    fold: &FoldState,
) -> Vec<Node> {
    if entries.is_empty() {
        return Vec::new();
    }
    let title = format!("{title_prefix} ({})", entries.len());
    let expanded = !fold.collapsed_sections.contains(&kind);
    let mut nodes = vec![Node::SectionHeader { title, kind }];
    if expanded {
        for entry in entries {
            nodes.extend(build_file_nodes(entry, Some(kind), fold));
        }
    }
    // Pushed unconditionally (expanded or not): wagit-render's
    // row::section_is_expanded infers a section's fold state by checking
    // whether real content follows its header, treating "header then
    // Spacer" as collapsed - changing this to a conditional push would
    // silently break that inference. Every section does this, and
    // `build_nodes` pops the one trailing Spacer at the end of the buffer.
    nodes.push(Node::Spacer);
    nodes
}

/// A commit is a leaf, as in magit: `magit-log.el` sets no washer for a
/// commit section, so it has no children in the log or the status buffer.
/// `RET` (`magit-show-commit`) opens it in the revision buffer instead.
fn commit_nodes(commits: &[Commit]) -> Vec<Node> {
    commits
        .iter()
        .map(|c| Node::Commit {
            sha: c.sha.clone(),
            summary: c.summary.clone(),
            decoration: c.decoration.clone(),
            author: c.author.clone(),
            date: c.date,
            // `magit-toggle-log-margin-style` is bound in
            // `magit-log-refresh` only, and `L` opens in the log buffer
            // alone - so a status-section commit never has one.
            shortstat: c.shortstat,
            // Magit passes `--graph` to `magit-log-mode` and to none of the
            // status commit sections, so these rows carry no lanes. The
            // log buffer builds its own rows from `LogEntry` instead.
            graph: wagit_domain::types::GraphArt::default(),
            // The status sections are built without `--graph` and without
            // `%G?`; only the log buffer's `=S` asks for a verdict.
            signature: None,
        })
        .collect()
}

/// A commit section - heading, its commits unless folded shut, and the
/// trailing `Spacer` every section carries. Omitted entirely when empty, as
/// magit omits a section whose body inserted nothing.
fn commit_section_nodes(
    title: String,
    kind: SectionKind,
    commits: &[Commit],
    fold: &FoldState,
) -> Vec<Node> {
    if commits.is_empty() {
        return Vec::new();
    }
    let mut nodes = vec![Node::SectionHeader { title, kind }];
    if !fold.collapsed_sections.contains(&kind) {
        nodes.extend(commit_nodes(commits));
    }
    nodes.push(Node::Spacer); // see the Spacer comment in file_section_nodes
    nodes
}

/// Shared by the status buffer's Stashes section and the stashes buffer
/// `z l` opens - magit washes both with the same `stash` style, so a row
/// is the same row in both.
pub fn stash_nodes(stashes: &[Stash]) -> Vec<Node> {
    stashes
        .iter()
        .map(|s| Node::Stash {
            index: s.index,
            message: s.message.clone(),
            author: s.author.clone(),
            date: s.date,
        })
        .collect()
}

/// The modules-list buffer (`o l`, `magit-list-submodules`) - sorted
/// ascending by path, matching `magit-submodule-list-sort-key`'s own
/// default. Populated-only filtering already happened at the read
/// (`SubmoduleOps::submodule_list_entries`, magit's own
/// `magit-submodule-list-refresh` filter): every entry here is shown.
pub fn submodule_nodes(entries: &[SubmoduleListEntry]) -> Vec<Node> {
    let mut sorted: Vec<&SubmoduleListEntry> = entries.iter().collect();
    sorted.sort_by(|a, b| a.path.cmp(&b.path));
    sorted
        .into_iter()
        .map(|entry| Node::Submodule {
            path: entry.path.clone(),
            branch: entry.branch.clone(),
            version: entry.version.clone(),
            unpulled_from_push_remote: entry.unpulled_from_push_remote,
            unpulled_from_upstream: entry.unpulled_from_upstream,
            unpushed_to_push_remote: entry.unpushed_to_push_remote,
            unpushed_to_upstream: entry.unpushed_to_upstream,
            stash_count: entry.stash_count,
            branch_count: entry.branch_count,
        })
        .collect()
}

pub fn build_nodes(snapshot: &RepoSnapshot, fold: &FoldState) -> Vec<Node> {
    let mut nodes = Vec::new();

    // Magit puts this first, right under the header: it is the only thing
    // in the buffer that says a merge is underway at all.
    if let Some(merge) = &snapshot.merging {
        let title = format!(
            "Merging {} ({})",
            merge.heads.join(", "),
            merge.commits.len()
        );
        nodes.push(Node::SectionHeader {
            title,
            kind: SectionKind::Merging,
        });
        if !fold.collapsed_sections.contains(&SectionKind::Merging) {
            nodes.extend(commit_nodes(&merge.commits));
        }
        nodes.push(Node::Spacer); // see the Spacer comment in file_section_nodes
    }

    nodes.extend(file_section_nodes(
        "Untracked files",
        SectionKind::Untracked,
        &snapshot.untracked,
        fold,
    ));
    nodes.extend(file_section_nodes(
        "Unstaged changes",
        SectionKind::Unstaged,
        &snapshot.unstaged,
        fold,
    ));
    nodes.extend(file_section_nodes(
        "Staged changes",
        SectionKind::Staged,
        &snapshot.staged,
        fold,
    ));

    if !snapshot.stashes.is_empty() {
        let expanded = !fold.collapsed_sections.contains(&SectionKind::Stashes);
        nodes.push(Node::SectionHeader {
            title: format!("Stashes ({})", snapshot.stashes.len()),
            kind: SectionKind::Stashes,
        });
        if expanded {
            nodes.extend(stash_nodes(&snapshot.stashes));
        }
        nodes.push(Node::Spacer); // see the Spacer comment in file_section_nodes
    }

    // The four unpushed/unpulled sections, in the order the default
    // `magit-status-sections-hook` lists them: push-remote unpushed, then
    // upstream unpushed (which is `recent_commits`, under either of its two
    // headings), then push-remote unpulled, then upstream unpulled. That is
    // not symmetry for its own sake - it is the hook's order, dumped.
    let push_remote = snapshot.branch.push_remote.as_deref().unwrap_or_default();
    let upstream = snapshot.branch.upstream.as_deref().unwrap_or_default();
    nodes.extend(commit_section_nodes(
        format!(
            "Unpushed to {push_remote} ({})",
            snapshot.unpushed_to_push_remote.len()
        ),
        SectionKind::UnpushedToPushRemote,
        &snapshot.unpushed_to_push_remote,
        fold,
    ));
    nodes.extend(commit_section_nodes(
        snapshot.recent_commits_heading.clone(),
        SectionKind::RecentCommits,
        &snapshot.recent_commits,
        fold,
    ));
    nodes.extend(commit_section_nodes(
        format!(
            "Unpulled from {push_remote} ({})",
            snapshot.unpulled_from_push_remote.len()
        ),
        SectionKind::UnpulledFromPushRemote,
        &snapshot.unpulled_from_push_remote,
        fold,
    ));
    nodes.extend(commit_section_nodes(
        format!(
            "Unpulled from {upstream} ({})",
            snapshot.unpulled_from_upstream.len()
        ),
        SectionKind::UnpulledFromUpstream,
        &snapshot.unpulled_from_upstream,
        fold,
    ));

    // Every section pushes a trailing Spacer, so `section_is_expanded` can
    // read "header then Spacer" as collapsed uniformly. Only the *last* one
    // in the buffer must not, and which section that is now depends on the
    // repository - RecentCommits used to be last unconditionally, and used
    // to be special-cased for it.
    if matches!(nodes.last(), Some(Node::Spacer)) {
        nodes.pop();
    }

    nodes
}

/// The `$` process buffer's rows: every `git` wagit ran, newest last, each
/// with its output beneath it.
pub fn build_process_nodes(
    entries: &[wagit_domain::types::ProcessEntry],
    fold: &FoldState,
) -> Vec<Node> {
    let mut nodes = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let expanded = !fold.collapsed_processes.contains(&index);
        nodes.push(Node::Process {
            code: entry.code,
            command: entry.command.clone(),
            expanded,
        });
        if expanded {
            nodes.extend(entry.output.lines().map(|line| Node::Output {
                text: line.to_string(),
            }));
        }
    }
    nodes
}

/// A log commit's inline file row and, unless folded shut, its hunks -
/// `build_file_nodes`'s own shape, with a `(sha, path)` fold key instead
/// of `(section, path)`: see `FoldState::collapsed_log_files` for why a
/// log listing needs the sha half that a diff/revision buffer's single
/// subject does not.
fn log_commit_file_nodes(sha: &str, entry: &FileEntry, fold: &FoldState) -> Vec<Node> {
    let mut nodes = vec![Node::File {
        path: entry.path.clone(),
        kind: entry.kind,
        old_path: entry.old_path.clone(),
        merge_status: None,
        foldable: !entry.hunks.is_empty(),
    }];
    if !fold
        .collapsed_log_files
        .contains(&(sha.to_string(), entry.path.clone()))
    {
        for (hunk_index, hunk) in entry.hunks.iter().enumerate() {
            nodes.push(Node::Hunk {
                path: entry.path.clone(),
                hunk_index,
                ranges: hunk.ranges(),
                header: hunk.header(),
            });
            if !fold.collapsed_log_hunks.contains(&(
                sha.to_string(),
                entry.path.clone(),
                hunk.ranges(),
            )) {
                nodes.extend(diff_line_nodes(&entry.path, hunk_index, hunk));
            }
        }
    }
    nodes
}

/// A log commit's `(diffstat)` section: the summary as its heading, then
/// one line per file, unless folded shut (#89) - `diffstat_nodes`'s own
/// shape in the diff/revision buffer, keyed by sha instead of the global
/// `SectionKind::DiffStat` entry since more than one commit's diffstat can
/// be on screen at once. Reuses `diffstat_summary` for the heading text
/// rather than a second copy of the wording rules.
fn log_commit_diffstat_nodes(
    sha: &str,
    diffstat: &[(String, usize, usize)],
    fold: &FoldState,
) -> Vec<Node> {
    let mut nodes = vec![Node::SectionHeader {
        title: crate::diff_buffer::diffstat_summary(diffstat),
        kind: SectionKind::DiffStat,
    }];
    if !fold.collapsed_log_diffstats.contains(sha) {
        nodes.extend(
            diffstat
                .iter()
                .map(|(path, added, removed)| Node::DiffStatFile {
                    path: path.clone(),
                    added: *added,
                    removed: *removed,
                }),
        );
    }
    nodes
}

/// The log buffer's rows, one per *line* rather than per commit (`--graph`
/// emits commit-less fork/join lines a commit doesn't own).
///
/// **A commit is a leaf exactly as in magit, except in one configuration**
/// (#88, #89): `--graph` off and `-p`/`-s` on is the one read where
/// `magit-log-wash-rev`'s own washing branch fires, turning a commit's
/// raw diff/diffstat text into real `diffstat`/`file`/`hunk` sections
/// rather than the flat body rows #87's `--graph`-on rendering keeps -
/// `log::entries` is what decides which shape a given read's
/// `LogEntry::Commit`'s `diff`/`diffstat` fields carry (structured, or
/// empty and left to `LogEntry::Header`), so this builder only has to ask
/// whether either is non-empty rather than re-deriving the condition
/// itself. The diffstat is drawn *first*, sibling to the file sections
/// rather than nested under them - checked against a real Doom Magit log
/// buffer with both switches on: `commit -> diffstat -> file`.
pub fn build_log_nodes(entries: &[LogEntry], limit: Option<usize>, fold: &FoldState) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut commit_count = 0usize;
    for entry in entries {
        match entry {
            LogEntry::Commit {
                commit,
                graph,
                diff,
                diffstat,
            } => {
                commit_count += 1;
                nodes.push(Node::Commit {
                    sha: commit.sha.clone(),
                    signature: commit.signature,
                    summary: commit.summary.clone(),
                    decoration: commit.decoration.clone(),
                    author: commit.author.clone(),
                    date: commit.date,
                    shortstat: commit.shortstat,
                    graph: graph.clone(),
                });
                let has_children = !diff.is_empty() || !diffstat.is_empty();
                if has_children && !fold.collapsed_log_diffs.contains(&commit.sha) {
                    if !diffstat.is_empty() {
                        nodes.extend(log_commit_diffstat_nodes(&commit.sha, diffstat, fold));
                    }
                    for file in diff {
                        nodes.extend(log_commit_file_nodes(&commit.sha, file, fold));
                    }
                }
            }
            LogEntry::Graph(graph) => nodes.push(Node::GraphLine {
                graph: graph.clone(),
            }),
            LogEntry::Header { graph, text } => nodes.push(Node::HeaderLine {
                graph: graph.clone(),
                text: text.clone(),
            }),
        }
    }
    // `(when (eq magit-log-count (magit-log-get-commit-limit)) ...)` -
    // `magit-log-count` is the washer's own per-commit counter, which is
    // why this counts `LogEntry::Commit` rather than `entries.len()`:
    // `--graph`'s fork/join lines and `++header`'s body lines are rows
    // but not commits, and would make an under-the-limit log with a
    // merge look like it had reached its limit.
    if limit == Some(commit_count) {
        nodes.push(Node::LogLimitReached);
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;
    use wagit_domain::types::{Branch, ChangeKind};

    fn branch() -> Branch {
        Branch {
            name: "main".into(),
            unborn: false,
            upstream: None,
            ahead: 0,
            behind: 0,
            head_summary: None,
            upstream_summary: None,
            upstream_rebase: false,
            push_remote: None,
            push_summary: None,
            tag: None,
            next_tag: None,
        }
    }

    fn file(path: &str) -> FileEntry {
        FileEntry {
            path: path.into(),
            mode: wagit_domain::types::EntryMode::Regular,
            old_path: None,
            kind: ChangeKind::Modified,
            hunks: Vec::new(),
        }
    }

    fn snapshot() -> RepoSnapshot {
        RepoSnapshot {
            branch: branch(),
            merging: None,
            untracked: vec![file("new.txt")],
            unstaged: vec![file("a.txt")],
            staged: Vec::new(),
            recent_commits: vec![Commit {
                signature: None,
                sha: "abc1234".into(),
                summary: "a commit".into(),
                decoration: None,
                author: "Test".into(),
                shortstat: None,
                date: 0,
            }],
            stashes: Vec::new(),
            recent_commits_heading: "Recent commits".into(),
            unpushed_to_push_remote: Vec::new(),
            unpulled_from_push_remote: Vec::new(),
            unpulled_from_upstream: Vec::new(),
        }
    }

    #[test]
    fn untracked_section_is_expanded_by_default_and_shows_its_file() {
        let snap = snapshot();
        let fold = FoldState::seeded_for(&snap);
        let nodes = build_nodes(&snap, &fold);

        assert!(matches!(
            &nodes[0],
            Node::SectionHeader {
                kind: SectionKind::Untracked,
                ..
            }
        ));
        assert!(
            nodes
                .iter()
                .any(|n| matches!(n, Node::File { path, .. } if path == "new.txt"))
        );
    }

    /// **A file row is marked foldable only if it has hunks**, which is
    /// magit's `magit-section-content-p` gate on the fold indicator. Dumped
    /// live: an untracked file's section reports `children=0 content=nil`
    /// where a modified file's reports `children=2 content=t`, so magit
    /// draws an indicator on the second and none on the first.
    ///
    /// The renderer cannot work this out for itself. It reads "is this file
    /// open" by looking at the row below, and a collapsed file and a file
    /// with no hunks both have no hunk row below them - the ambiguity a
    /// section heading does not have, since an empty section is omitted
    /// outright rather than drawn childless.
    #[test]
    fn only_a_file_with_hunks_is_marked_foldable() {
        // The shared `file()` helper builds hunk-less entries, so this
        // test supplies its own hunked one rather than changing a fixture
        // half the module depends on.
        let mut snap = snapshot();
        snap.unstaged.push(FileEntry {
            path: "hunked.txt".into(),
            mode: wagit_domain::types::EntryMode::Regular,
            old_path: None,
            kind: ChangeKind::Modified,
            hunks: vec![wagit_domain::types::Hunk {
                old_start: 1,
                old_count: 1,
                new_start: 1,
                new_count: 1,
                lines: Vec::new(),
            }],
        });
        let fold = FoldState::seeded_for(&snap);
        let nodes = build_nodes(&snap, &fold);

        let foldable_of = |want: &str| {
            nodes
                .iter()
                .find_map(|n| match n {
                    Node::File { path, foldable, .. } if path == want => Some(*foldable),
                    _ => None,
                })
                .unwrap_or_else(|| panic!("a row for {want}"))
        };

        assert!(
            !foldable_of("new.txt"),
            "an untracked file has no hunks, so no fold marker"
        );
        assert!(
            foldable_of("hunked.txt"),
            "a file with hunks does, so it wears one"
        );
    }

    /// **A hunk row carries the ranges the diff read produced**, which is
    /// what lets a fold key name a hunk across a rebuild (#138). Magit's
    /// own identity for a hunk section is those two ranges rather than an
    /// ordinal - `(hunk nil (1 4) (1 4))` under `(file . "a.txt")`, dumped
    /// from Magit 4.6.0 - because staging an earlier hunk renumbers the
    /// ones after it.
    ///
    /// Without this the field is set and never read, which passes every
    /// test in the workspace and proves nothing.
    #[test]
    fn a_hunk_row_carries_the_ranges_it_was_read_with() {
        let mut snap = snapshot();
        snap.unstaged.push(FileEntry {
            path: "ranged.txt".into(),
            mode: wagit_domain::types::EntryMode::Regular,
            old_path: None,
            kind: ChangeKind::Modified,
            hunks: vec![wagit_domain::types::Hunk {
                old_start: 12,
                old_count: 4,
                new_start: 15,
                new_count: 7,
                lines: Vec::new(),
            }],
        });
        let fold = FoldState::seeded_for(&snap);
        let nodes = build_nodes(&snap, &fold);

        let ranges = nodes
            .iter()
            .find_map(|n| match n {
                Node::Hunk { path, ranges, .. } if path == "ranged.txt" => Some(*ranges),
                _ => None,
            })
            .expect("a hunk row for ranged.txt");

        assert_eq!(
            ranges,
            wagit_domain::types::HunkRanges {
                old_start: 12,
                old_count: 4,
                new_start: 15,
                new_count: 7,
            },
            "all four numbers reach the row, not just the pair the header \
             happens to render first"
        );
    }

    #[test]
    fn collapsing_untracked_section_hides_its_file() {
        let snap = snapshot();
        let mut fold = FoldState::seeded_for(&snap);
        fold.collapsed_sections.insert(SectionKind::Untracked);
        let nodes = build_nodes(&snap, &fold);

        assert!(
            !nodes
                .iter()
                .any(|n| matches!(n, Node::File { path, .. } if path == "new.txt"))
        );
    }

    #[test]
    fn unstaged_file_hunks_are_expanded_by_default() {
        let mut snap = snapshot();
        snap.unstaged[0].hunks = vec![Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            lines: Vec::new(),
        }];
        let fold = FoldState::seeded_for(&snap);
        let nodes = build_nodes(&snap, &fold);

        assert!(nodes.iter().any(|n| matches!(n, Node::Hunk { .. })));
    }

    #[test]
    fn folding_a_file_hides_its_hunks() {
        let mut snap = snapshot();
        snap.unstaged[0].hunks = vec![Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            lines: Vec::new(),
        }];
        let mut fold = FoldState::seeded_for(&snap);
        fold.collapsed_files
            .insert((Some(SectionKind::Unstaged), "a.txt".to_string()));
        let nodes = build_nodes(&snap, &fold);

        assert!(
            !nodes
                .iter()
                .any(|n| matches!(n, Node::Hunk { path, .. } if path == "a.txt"))
        );
    }

    #[test]
    fn recent_commits_are_expanded_by_default_but_collapsible() {
        let snap = snapshot();
        let mut fold = FoldState::seeded_for(&snap);
        let nodes = build_nodes(&snap, &fold);
        assert!(
            nodes
                .iter()
                .any(|n| matches!(n, Node::Commit { sha, .. } if sha == "abc1234"))
        );

        fold.collapsed_sections.insert(SectionKind::RecentCommits);
        let nodes = build_nodes(&snap, &fold);
        assert!(!nodes.iter().any(|n| matches!(n, Node::Commit { .. })));
    }

    #[test]
    fn empty_sections_are_omitted_entirely() {
        let snap = snapshot();
        let fold = FoldState::seeded_for(&snap);
        let nodes = build_nodes(&snap, &fold);

        assert!(!nodes.iter().any(|n| matches!(
            n,
            Node::SectionHeader {
                kind: SectionKind::Staged,
                ..
            }
        )));
    }

    // Note: an earlier version of this module also had a test asserting a
    // diff line's syntax-highlighting spans reproduce its text
    // (`a_diff_lines_syntax_spans_are_colored_by_the_files_extension...`).
    // `Node::DiffLine` deliberately carries no styling (spans/color), so
    // that assertion has no equivalent here - it lives in wagit-render's own
    // Row-building tests instead.

    #[test]
    fn submodule_nodes_sorts_by_path_and_carries_branch_and_version() {
        // Populated-only filtering happens at the read (`SubmoduleOps::
        // submodule_list_entries`, pinned in wagit-git's own usecases
        // test) - every entry that reaches this function is shown.
        let entries = vec![
            wagit_domain::types::SubmoduleListEntry {
                path: "vendor/z".into(),
                branch: Some("main".into()),
                version: None,
                ..Default::default()
            },
            wagit_domain::types::SubmoduleListEntry {
                path: "vendor/a".into(),
                branch: None,
                version: Some("v1.0".into()),
                ..Default::default()
            },
        ];

        let nodes = submodule_nodes(&entries);

        let rows: Vec<(&str, Option<&str>, Option<&str>)> = nodes
            .iter()
            .map(|n| match n {
                Node::Submodule {
                    path,
                    branch,
                    version,
                    ..
                } => (path.as_str(), branch.as_deref(), version.as_deref()),
                other => panic!("expected a Node::Submodule, got {other:?}"),
            })
            .collect();
        assert_eq!(
            rows,
            vec![
                ("vendor/a", None, Some("v1.0")),
                ("vendor/z", Some("main"), None),
            ]
        );
    }

    #[test]
    fn submodule_nodes_carries_the_six_count_columns_blank_and_zero_alike() {
        let entries = vec![wagit_domain::types::SubmoduleListEntry {
            path: "mod".into(),
            unpulled_from_push_remote: None,
            unpulled_from_upstream: Some(0),
            unpushed_to_push_remote: None,
            unpushed_to_upstream: Some(2),
            stash_count: 0,
            branch_count: 1,
            ..Default::default()
        }];

        let nodes = submodule_nodes(&entries);

        let Node::Submodule {
            unpulled_from_push_remote,
            unpulled_from_upstream,
            unpushed_to_push_remote,
            unpushed_to_upstream,
            stash_count,
            branch_count,
            ..
        } = &nodes[0]
        else {
            panic!("expected a Node::Submodule");
        };
        assert_eq!(*unpulled_from_push_remote, None);
        assert_eq!(*unpulled_from_upstream, Some(0));
        assert_eq!(*unpushed_to_push_remote, None);
        assert_eq!(*unpushed_to_upstream, Some(2));
        assert_eq!(*stash_count, 0);
        assert_eq!(*branch_count, 1);
    }
}
