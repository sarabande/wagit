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

use wagit_domain::types::{Commit, DiffLine, FileEntry, Hunk, LogEntry, RepoSnapshot, Stash};
use wagit_view::node::{LineKind, Node, SectionKind};

pub struct FoldState {
    pub collapsed_sections: HashSet<SectionKind>,
    pub collapsed_files: HashSet<String>,
    /// Which process-log entries have their output folded away, by
    /// position in the log. Magit's process sections start expanded.
    pub collapsed_processes: HashSet<usize>,
    /// Which refs-buffer rows show their cherry commits, by full refname.
    /// Tracked the other way round from the sets above because magit opens
    /// a ref section *hidden* - the default is folded, so this records the
    /// exceptions.
    pub expanded_refs: HashSet<String>,
}

impl FoldState {
    /// Matches Magit's own status-buffer defaults
    /// (`magit-section-initial-visibility-alist`, which only lists
    /// `(stashes . hide)`): every section header, and every unstaged/staged
    /// file's diff hunks, are expanded on open - the only thing folded by
    /// default is the Stashes section itself.
    /// No folds at all - the starting point for tests that build an
    /// outline from rows directly.
    pub fn empty() -> Self {
        FoldState {
            collapsed_sections: HashSet::new(),
            collapsed_files: HashSet::new(),
            collapsed_processes: HashSet::new(),
            expanded_refs: HashSet::new(),
        }
    }

    pub fn seeded_for(snapshot: &RepoSnapshot) -> Self {
        let mut collapsed_sections = HashSet::new();
        if !snapshot.stashes.is_empty() {
            collapsed_sections.insert(SectionKind::Stashes);
        }
        FoldState {
            collapsed_sections,
            collapsed_files: HashSet::new(),
            collapsed_processes: HashSet::new(),
            expanded_refs: HashSet::new(),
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

fn diff_line_nodes(path: &str, hunk_index: usize, hunk: &Hunk) -> Vec<Node> {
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
pub fn build_file_nodes(entry: &FileEntry, fold: &FoldState) -> Vec<Node> {
    let mut nodes = vec![Node::File {
        path: entry.path.clone(),
        kind: entry.kind,
        old_path: entry.old_path.clone(),
    }];
    if !fold.collapsed_files.contains(&entry.path) {
        for (hunk_index, hunk) in entry.hunks.iter().enumerate() {
            nodes.push(Node::Hunk {
                path: entry.path.clone(),
                hunk_index,
                header: hunk.header(),
            });
            nodes.extend(diff_line_nodes(&entry.path, hunk_index, hunk));
        }
    }
    nodes
}

fn file_section_nodes(
    title_prefix: &str,
    kind: SectionKind,
    entries: &[FileEntry],
    fold: &FoldState,
) -> Vec<Node> {
    if entries.is_empty() {
        return Vec::new();
    }
    titled_file_section_nodes(
        format!("{title_prefix} ({})", entries.len()),
        kind,
        entries,
        fold,
    )
}

/// The same rows, with the heading given verbatim rather than suffixed with
/// a count.
///
/// The stash buffer needs this: magit heads its three sections plain
/// `Unstaged`, `Staged` and `Untracked files`, where the status buffer
/// writes `Unstaged changes (1)`. Dumped from a real `magit-stash-show`,
/// not assumed to match the status buffer.
pub(crate) fn titled_file_section_nodes(
    title: String,
    kind: SectionKind,
    entries: &[FileEntry],
    fold: &FoldState,
) -> Vec<Node> {
    if entries.is_empty() {
        return Vec::new();
    }
    let expanded = !fold.collapsed_sections.contains(&kind);
    let mut nodes = vec![Node::SectionHeader { title, kind }];
    if expanded {
        for entry in entries {
            nodes.extend(build_file_nodes(entry, fold));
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
            // Magit passes `--graph` to `magit-log-mode` and to none of the
            // status commit sections, so these rows carry no lanes. The
            // log buffer builds its own rows from `LogEntry` instead.
            graph: String::new(),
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

fn stash_nodes(stashes: &[Stash]) -> Vec<Node> {
    stashes
        .iter()
        .map(|s| Node::Stash {
            index: s.index,
            message: s.message.clone(),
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

/// The log buffer's rows: one `Node::Commit` per commit, and nothing else.
///
/// A commit is a leaf, exactly as in magit - `magit-log.el` sets no washer
/// for a commit section, so `magit-section-toggle` on one reports
/// `children: 0`. `RET` (`magit-show-commit`) opens the revision buffer,
/// which is the only route to a commit's diff there and here.
///
/// `fold` is still taken so the signature matches the other builders and
/// `Context::build` can call them uniformly; a log has nothing foldable.
/// The log buffer's rows, which are per *line* rather than per commit.
///
/// This is why the log no longer shares `commit_nodes` with the status
/// sections: magit builds the log with `--graph` and the status sections
/// without it, so one carries lanes and commit-less fork/join lines and
/// the other carries neither.
pub fn build_log_nodes(entries: &[LogEntry], _fold: &FoldState) -> Vec<Node> {
    entries
        .iter()
        .map(|entry| match entry {
            LogEntry::Commit { commit, graph } => Node::Commit {
                sha: commit.sha.clone(),
                summary: commit.summary.clone(),
                decoration: commit.decoration.clone(),
                author: commit.author.clone(),
                date: commit.date,
                graph: graph.clone(),
            },
            LogEntry::Graph(graph) => Node::GraphLine {
                graph: graph.clone(),
            },
        })
        .collect()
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
                sha: "abc1234".into(),
                summary: "a commit".into(),
                decoration: None,
                author: "Test".into(),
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
        fold.collapsed_files.insert("a.txt".to_string());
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
}
