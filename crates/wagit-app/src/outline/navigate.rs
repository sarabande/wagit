//! Cursor movement and folding: `n`/`p`/sibling motion, page/line
//! scrolling, and section/file/commit-file folding. Nothing here talks to
//! git - it walks `Outline::nodes` and mutates `Outline::fold`/`selected`.

use std::collections::HashSet;

use crate::focus::{ActionId, Focus};
use wagit_view::node::{Node, SectionKind};

use super::{Context, Outline};

/// The parent group a row's `alt+n`/`alt+p` siblings are drawn from.
///
/// `Node::File`/`Node::Hunk` don't carry which section or which commit they
/// belong to, so it is reconstructed: by looking the path up in the
/// snapshot for working-tree rows, and - for rows that aren't working-tree
/// files - by scanning back to the `Node::Commit` they sit under.
///
/// That backward scan replaced an earlier inference that any non-worktree
/// `File` row belonged to "the visited commit", which was only sound while
/// a single commit could be expanded at a time. The log buffer expands as
/// many as you like, so two open commits touching the same path would
/// otherwise have shared a sibling group.
#[derive(PartialEq, Eq)]
enum SiblingScope {
    Root,
    Section(SectionKind),
    File(SectionKind, String),
    /// Every file row of a diff buffer (revision or plain). Unlike the
    /// commit-scoped variant this replaces, it needs no sha: a diff buffer
    /// shows one subject, so there is nothing to disambiguate.
    DiffFiles,
    /// The hunks of one file inside a diff buffer.
    DiffFileHunks(String),
    /// The cherry commits of one ref in the refs buffer, by full refname.
    RefCherries(String),
}

impl Outline {
    /// Every row Magit would treat as a "section" - i.e. everything except
    /// raw diff-line content, which is just a hunk's body, not a section of
    /// its own. `n`/`p` (`move_next`/`move_prev`) walk this single list in
    /// one pre-order pass - files *and* their hunks alike - matching real
    /// Magit's `magit-section-forward`/`-backward` rather than treating
    /// hunks as a separate navigation mode.
    /// The revision buffer's headers and message are **one section each**,
    /// not one per line. `magit-insert-revision-headers` opens a single
    /// `(headers)` section covering `Author:` through `Precedes:` - the
    /// blank line inside it included - and
    /// `magit-insert-revision-message` a single `(commit-message)` one. So
    /// `n` there goes headers -> message -> the diff, in two presses.
    ///
    /// Treating every line as its own stop made navigation useless rather
    /// than merely wrong: a commit with a thirty-line message needed forty
    /// presses of `n` to reach the first file, which reads as `n` not being
    /// bound at all.
    fn navigable_stops(&self) -> Vec<usize> {
        let mut seen_header = false;
        let mut seen_message = false;
        let mut stops = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let stop = match node {
                // A diffstat line is body text of the one `(diffstat)`
                // section, not a section of its own: `magit-diff-wash-diffstat`
                // inserts those lines *inside* that section rather than
                // opening a child per file.
                // A `--graph` fork/join line is likewise body text of the
                // commit section above it: `magit-log-wash-rev` loops over
                // those lines *inside* the enclosing `(commit)` section and
                // opens no heading, so `n` steps commit to commit over them.
                Node::DiffLine { .. }
                | Node::Output { .. }
                | Node::Spacer
                | Node::GraphLine { .. }
                | Node::DiffStatFile { .. } => false,
                // Only the first line of each block opens its section.
                Node::RevisionField { .. } => !std::mem::replace(&mut seen_header, true),
                Node::MessageLine { .. } => !std::mem::replace(&mut seen_message, true),
                _ => true,
            };
            if stop {
                stops.push(index);
            }
        }
        stops
    }

    /// Stops at buffer boundaries rather than wrapping - Magit's `n` at the
    /// last section (or `p` at the first) is a no-op, not a jump back
    /// around.
    pub fn move_next(&mut self) {
        let current = self.selected.unwrap_or(usize::MAX);
        let Some(&next) = self
            .navigable_stops()
            .iter()
            .find(|&&i| i > current || current == usize::MAX)
        else {
            return;
        };
        self.selected = Some(next);
    }

    pub fn move_prev(&mut self) {
        let current = self.selected.unwrap_or(0);
        let Some(&prev) = self.navigable_stops().iter().rev().find(|&&i| i < current) else {
            return;
        };
        self.selected = Some(prev);
    }

    /// Plain line-at-a-time movement, unlike `move_next`/`move_prev` - lands
    /// on any row including raw diff-line content, matching Emacs's own
    /// `next-line`/`previous-line` still working underneath Magit's section
    /// motions in a real Magit buffer.
    pub fn move_line(&mut self, forward: bool) {
        if self.nodes.is_empty() {
            return;
        }
        let current = self.selected.unwrap_or(0);
        let next = if forward {
            current.saturating_add(1).min(self.nodes.len() - 1)
        } else {
            current.saturating_sub(1)
        };
        self.selected = Some(next);
    }

    /// Page-at-a-time movement, sized to the list area's height on the last
    /// render - matches Emacs's `scroll-up-command`/`scroll-down-command`
    /// (bound to `C-v`/`M-v`) moving point along by roughly a screenful.
    pub fn move_page(&mut self, forward: bool) {
        if self.nodes.is_empty() {
            return;
        }
        let page = self.list_height.max(1) as usize;
        let current = self.selected.unwrap_or(0);
        let next = if forward {
            current.saturating_add(page).min(self.nodes.len() - 1)
        } else {
            current.saturating_sub(page)
        };
        self.selected = Some(next);
    }

    /// Which group of same-level siblings a row belongs to, for
    /// `alt+n`/`alt+p` (`magit-section-forward-sibling`/`-backward-sibling`
    /// in real Magit): jump over a section's children to the next section
    /// at the *same* nesting depth under the *same* parent, e.g. file to
    /// file (skipping its hunks) or hunk to hunk (within the same file).
    /// Content rows (diff lines, spacers) have no siblings of their own.
    fn sibling_scope(&self, _ctx: &Context, index: usize) -> Option<SiblingScope> {
        match self.nodes.get(index)? {
            Node::SectionHeader { .. } => Some(SiblingScope::Root),
            Node::File { .. } => match self.working_tree_section(index) {
                Some(kind) => Some(SiblingScope::Section(kind)),
                None => Some(SiblingScope::DiffFiles),
            },
            Node::Hunk { path, .. } => match self.working_tree_section(index) {
                Some(kind) => Some(SiblingScope::File(kind, path.clone())),
                None => Some(SiblingScope::DiffFileHunks(path.clone())),
            },
            Node::Commit { .. } => Some(SiblingScope::Section(SectionKind::RecentCommits)),
            // Refs are siblings within the section that holds them, and the
            // refs buffer has three kinds of those - one of which repeats,
            // so the scope has to come from the enclosing header rather
            // than from the row's own `RefKind`.
            Node::Ref { .. } => self.enclosing_section_kind(index).map(SiblingScope::Section),
            // A cherry belongs to the ref row above it, and magit puts it
            // in that section - so `M-n` steps ref to ref over them, the
            // same relationship a hunk has to its file.
            Node::Cherry { .. } => self
                .enclosing_ref(index)
                .map(|id| SiblingScope::RefCherries(id)),
            Node::Stash { .. } => Some(SiblingScope::Section(SectionKind::Stashes)),
            // The diffstat's lines are siblings of each other, under the
            // one section that holds them.
            Node::DiffStatFile { .. } => Some(SiblingScope::Section(SectionKind::DiffStat)),
            Node::Process { .. } => Some(SiblingScope::Root),
            Node::DiffLine { .. }
            | Node::Output { .. }
            | Node::Spacer
            | Node::RevisionField { .. }
            | Node::MessageLine { .. }
            // A fork/join line belongs to the commit above it - magit emits
            // it inside that section, so it has no siblings of its own.
            | Node::GraphLine { .. }
            | Node::Empty => None,
        }
    }

    /// The working-tree section `index` sits in, or `None` if it is under a
    /// section that lists history rather than files - or in a diff buffer,
    /// which has no section headers at all.
    ///
    /// By position, never by path: a conflicted path is listed in Unstaged
    /// *and* Staged, so the path alone cannot say which row you are on.
    fn working_tree_section(&self, index: usize) -> Option<SectionKind> {
        let kind = self.enclosing_section_kind(index)?;
        matches!(
            kind,
            SectionKind::Untracked | SectionKind::Unstaged | SectionKind::Staged
        )
        .then_some(kind)
    }

    /// The nearest section header at or above `index`, by position - never
    /// by looking anything up, for the reason this repo keeps relearning:
    /// a lookup answers "where does this appear", not "where am I".
    ///
    /// `pub(crate)` rather than the usual private: `App::apply_target`
    /// (`git_actions.rs`) needs the identical positional resolution for
    /// a stash buffer's three sections (Unstaged/Staged/Untracked share
    /// paths across them, so a naive flat lookup by path alone would
    /// silently resolve the wrong entry's hunks) - reusing this rather
    /// than a third copy of the same five-line scan.
    pub(crate) fn enclosing_section_kind(&self, index: usize) -> Option<SectionKind> {
        self.nodes[..=index.min(self.nodes.len().saturating_sub(1))]
            .iter()
            .rev()
            .find_map(|node| match node {
                Node::SectionHeader { kind, .. } => Some(*kind),
                _ => None,
            })
    }

    /// The refs-buffer row a cherry belongs to, by position - the nearest
    /// `Node::Ref` above it.
    fn enclosing_ref(&self, index: usize) -> Option<String> {
        self.nodes[..=index.min(self.nodes.len().saturating_sub(1))]
            .iter()
            .rev()
            .find_map(|node| match node {
                Node::Ref { id, .. } => Some(id.clone()),
                _ => None,
            })
    }

    fn sibling_stops(&self, ctx: &Context, scope: &SiblingScope) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&i| self.sibling_scope(ctx, i).as_ref() == Some(scope))
            .collect()
    }

    /// Like `move_next`/`move_prev`, but scoped to same-level siblings and
    /// never crossing into the parent's own siblings - the last file in
    /// "Unstaged changes" doesn't fall through to "Staged changes" here,
    /// matching Magit's sibling motion stopping dead at the end of its
    /// sibling group rather than climbing back out.
    /// Which sections the buffer is currently showing, in row order - what
    /// `magit-status-jump` needs to know to grey out a row whose section
    /// isn't there (`:inapt-if-not (magit-get-section ...)`).
    pub fn section_kinds(&self) -> Vec<SectionKind> {
        self.nodes
            .iter()
            .filter_map(|node| match node {
                Node::SectionHeader { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect()
    }

    /// Puts point on `kind`'s header row, if the buffer has one.
    ///
    /// Magit's jumpers are `(goto-char (oref section start))` and nothing
    /// else: without a prefix argument they do not expand the section they
    /// land on, so a collapsed one stays collapsed with point on its
    /// heading. Returns whether the section was found, so a caller can tell
    /// a jump that happened from one that had nowhere to go.
    pub fn jump_to_section(&mut self, kind: SectionKind) -> bool {
        let found = self
            .nodes
            .iter()
            .position(|node| matches!(node, Node::SectionHeader { kind: k, .. } if *k == kind));
        if let Some(index) = found {
            self.selected = Some(index);
        }
        found.is_some()
    }

    /// The row `^` (`magit-section-up`) lands on: the parent of the
    /// section *containing* `index`, never that section's own heading.
    /// Real Magit resolves `magit-current-section` first - the innermost
    /// section whose region contains point, which is the same section
    /// whether point sits on its heading or deep in its body - and only
    /// then walks to *that* section's parent. So a diff line's `^` lands
    /// on its file (skipping the hunk, which is the current section, not
    /// its parent), and a hunk heading's `^` lands there too: both have
    /// the hunk as their current section. A row with no parent - a
    /// section header, a stash, a process entry, anything a revision
    /// buffer draws directly under its root - returns `None`, matching
    /// Magit's "No parent section" being a no-op here rather than an
    /// error dialog.
    fn parent_index(&self, index: usize) -> Option<usize> {
        let nearest = |from: usize, pred: &dyn Fn(&Node) -> bool| {
            self.nodes[..=from].iter().rposition(|n| pred(n))
        };
        match &self.nodes[index] {
            Node::Hunk { path, .. } => nearest(
                index,
                &|n| matches!(n, Node::File { path: p, .. } if p == path),
            ),
            Node::DiffLine { .. } => {
                let hunk = nearest(index, &|n| matches!(n, Node::Hunk { .. }))?;
                self.parent_index(hunk)
            }
            // Whether a file's parent is a working-tree section header or
            // nothing at all (a diff/revision buffer's files, siblings of
            // its diffstat under the root rather than nested inside it)
            // follows `working_tree_section`'s own rule - the same
            // positional check `M-n`'s sibling scope already relies on.
            Node::File { .. } => self.working_tree_section(index).and_then(|kind| {
                nearest(
                    index,
                    &|n| matches!(n, Node::SectionHeader { kind: k, .. } if *k == kind),
                )
            }),
            Node::Commit { .. } | Node::Ref { .. } | Node::Stash { .. } => {
                nearest(index, &|n| matches!(n, Node::SectionHeader { .. }))
            }
            Node::GraphLine { .. } => {
                let commit = nearest(index, &|n| matches!(n, Node::Commit { .. }))?;
                self.parent_index(commit)
            }
            // A cherry's parent is a `Node::Ref` in the refs buffer (`y`,
            // its cherries folded open under the ref they belong to) but a
            // plain `Node::SectionHeader` in the cherry buffer (`Y`,
            // `magit-cherry-mode`, which has no ref rows at all - just one
            // "Cherry commits" header over every row) - so this has to take
            // whichever is actually nearest, not assume the refs buffer's
            // shape unconditionally.
            Node::Cherry { .. } => nearest(index, &|n| {
                matches!(n, Node::Ref { .. } | Node::SectionHeader { .. })
            }),
            // A diffstat's file lines are body text of the `(diffstat)`
            // section, not sections of their own - so their current
            // section is the diffstat header, and `^` from one of them
            // goes to *its* parent (root, always), not to the header.
            Node::DiffStatFile { .. } => {
                let header = nearest(index, &|n| {
                    matches!(
                        n,
                        Node::SectionHeader {
                            kind: SectionKind::DiffStat,
                            ..
                        }
                    )
                })?;
                self.parent_index(header)
            }
            _ => None,
        }
    }

    pub fn move_parent(&mut self) {
        let Some(current) = self.selected else { return };
        if let Some(parent) = self.parent_index(current) {
            self.selected = Some(parent);
        }
    }

    pub fn move_sibling(&mut self, ctx: &Context, forward: bool) {
        let Some(index) = self.selected else { return };
        let Some(scope) = self.sibling_scope(ctx, index) else {
            return;
        };
        let stops = self.sibling_stops(ctx, &scope);
        let next = if forward {
            stops.iter().find(|&&i| i > index).copied()
        } else {
            stops.iter().rev().find(|&&i| i < index).copied()
        };
        let Some(next) = next else { return };
        self.selected = Some(next);
    }

    pub fn toggle(&mut self, ctx: &Context) {
        let Some(index) = self.selected else { return };
        if !self.nodes[index]
            .available_actions()
            .contains(&ActionId::Fold)
        {
            return;
        }
        match &self.nodes[index] {
            Node::SectionHeader { kind, .. } => {
                let id = *kind;
                if self.fold.collapsed_sections.contains(&id) {
                    self.fold.collapsed_sections.remove(&id);
                } else {
                    self.fold.collapsed_sections.insert(id);
                }
                self.rebuild(ctx);
            }
            // Every `File` row folds by path now: a commit is a leaf, so
            // the only rows outside a working-tree section are a diff
            // buffer's, and a diff buffer shows one subject - there is no
            // second commit whose copy of the path could collide.
            Node::File { path, .. } => {
                let path = path.clone();
                if !self.fold.collapsed_files.remove(&path) {
                    self.fold.collapsed_files.insert(path);
                }
                self.rebuild(ctx);
            }
            // Tracked the other way round from the sets above: magit opens
            // a ref section hidden, so this records what has been opened.
            // The detached-HEAD pseudo-row has no ref and folds nowhere.
            Node::Ref { id, .. } if !id.is_empty() => {
                let id = id.clone();
                if !self.fold.expanded_refs.remove(&id) {
                    self.fold.expanded_refs.insert(id);
                }
                self.rebuild(ctx);
            }
            _ => {}
        }
    }

    /// Collapse or expand every section header and every file's hunks at
    /// once - Magit's buffer-wide fold cycle, as opposed to `toggle()`
    /// above, which only ever affects the row at point. If anything at all
    /// is currently folded, this opens everything; otherwise it closes
    /// everything.
    pub fn toggle_all(&mut self, ctx: &Context) {
        let all_sections: HashSet<SectionKind> = self
            .nodes
            .iter()
            .filter_map(|r| match r {
                Node::SectionHeader { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect();
        let all_files: HashSet<String> = ctx.foldable_files().into_iter().collect();

        let anything_collapsed =
            !self.fold.collapsed_sections.is_empty() || !self.fold.collapsed_files.is_empty();
        if anything_collapsed {
            self.fold.collapsed_sections.clear();
            self.fold.collapsed_files.clear();
        } else {
            self.fold.collapsed_sections = all_sections;
            self.fold.collapsed_files = all_files;
        }
        self.rebuild(ctx);
    }

    /// `M-1`..`M-4`, `magit-section-show-level-N-all` - folds every
    /// section to a uniform depth across the *whole* buffer, unlike
    /// `toggle`/`toggle_all`'s binary open-or-shut. Real Magit's own
    /// `magit-section-show-children-1` only ever touches the level it's
    /// asked for, leaving deeper hidden-flags exactly as they were rather
    /// than resetting them - so level 1 here leaves `collapsed_files`
    /// untouched (irrelevant while every section is folded, but not
    /// erased either), matching that.
    ///
    /// Level 3 and level 4 produce the same result: wagit has no
    /// per-hunk fold state at all (`TAB` does nothing on a `Node::Hunk`),
    /// which is not an approximation - a status buffer's own tree
    /// bottoms out at the same depth in real Magit too, a hunk's body
    /// being diff-line text rather than a child section.
    ///
    /// The plain (non-`-all`) `1`-`4` are deliberately not implemented:
    /// Magit's own algorithm for those is positional, walking the
    /// *ancestor chain of point* and touching only that one branch of the
    /// tree - a different and harder operation than this uniform one,
    /// not merely this one plus a cursor offset.
    pub fn show_level(&mut self, ctx: &Context, level: u8) {
        let all_sections: HashSet<SectionKind> = self
            .nodes
            .iter()
            .filter_map(|r| match r {
                Node::SectionHeader { kind, .. } => Some(*kind),
                _ => None,
            })
            .collect();
        match level {
            1 => {
                self.fold.collapsed_sections = all_sections;
            }
            2 => {
                self.fold.collapsed_sections.clear();
                self.fold.collapsed_files = ctx.foldable_files().into_iter().collect();
            }
            _ => {
                self.fold.collapsed_sections.clear();
                self.fold.collapsed_files.clear();
            }
        }
        self.rebuild(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outline::Outline;
    use crate::outline::fixture::snapshot;

    /// No repository, no `GitService`, no terminal - the whole point of
    /// splitting `Outline` out of `App`. These used to require a real git
    /// repo on disk to assert cursor arithmetic.
    fn outline() -> (Outline, wagit_domain::types::RepoSnapshot) {
        let snap = snapshot();
        (Outline::new(&snap), snap)
    }

    fn ctx(snap: &wagit_domain::types::RepoSnapshot) -> Context<'_> {
        Context::Status { snapshot: snap }
    }

    #[test]
    fn move_next_never_lands_on_a_diff_line() {
        let (mut o, snap) = outline();
        let _ = &snap;
        for _ in 0..o.nodes().len() {
            o.move_next();
            if let Some(node) = o.focused_node() {
                assert!(
                    !matches!(node, Node::DiffLine { .. }),
                    "section motion skips diff-line content"
                );
            }
        }
    }

    #[test]
    fn move_next_stops_at_the_last_row_rather_than_wrapping() {
        let (mut o, _snap) = outline();
        for _ in 0..o.nodes().len() * 2 {
            o.move_next();
        }
        let last = o.selected().expect("a row is selected");
        o.move_next();
        assert_eq!(
            o.selected(),
            Some(last),
            "n at the last section is a no-op, not a jump to the top"
        );
    }

    #[test]
    fn move_prev_stops_at_the_first_row_rather_than_wrapping() {
        let (mut o, _snap) = outline();
        o.move_prev();
        assert_eq!(o.selected(), Some(0));
    }

    #[test]
    fn move_line_can_land_on_a_diff_line_unlike_section_motion() {
        let (mut o, _snap) = outline();
        let landed_on_content = (0..o.nodes().len()).any(|_| {
            o.move_line(true);
            matches!(o.focused_node(), Some(Node::DiffLine { .. }))
        });
        assert!(
            landed_on_content,
            "line motion walks every row, including hunk bodies"
        );
    }

    #[test]
    fn move_page_advances_by_the_last_rendered_height_and_clamps() {
        let (mut o, _snap) = outline();
        o.set_list_height(3);
        o.move_page(true);
        assert_eq!(o.selected(), Some(3));
        for _ in 0..o.nodes().len() {
            o.move_page(true);
        }
        assert_eq!(
            o.selected(),
            Some(o.nodes().len() - 1),
            "paging clamps instead of overshooting"
        );
    }

    #[test]
    fn move_parent_from_a_hunk_lands_on_its_file() {
        let (mut o, _snap) = outline();
        let hunk = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { path, .. } if path == "a.txt"))
            .expect("a.txt has a hunk row");
        o.select(hunk);
        o.move_parent();
        assert!(
            matches!(o.focused_node(), Some(Node::File { path, .. }) if path == "a.txt"),
            "a hunk's parent is the file it belongs to"
        );
    }

    #[test]
    fn move_parent_from_a_diff_line_skips_the_hunk_and_lands_on_its_file() {
        let (mut o, _snap) = outline();
        let line = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::DiffLine { path, .. } if path == "a.txt"))
            .expect("a.txt has diff-line content");
        o.select(line);
        o.move_parent();
        assert!(
            matches!(o.focused_node(), Some(Node::File { path, .. }) if path == "a.txt"),
            "the current section for a diff line is its hunk, so `^` skips \
             past the hunk itself to the hunk's own parent - the file - \
             never landing on the hunk's `@@` heading"
        );
    }

    #[test]
    fn move_parent_from_a_file_lands_on_its_section_header() {
        let (mut o, _snap) = outline();
        let file = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { path, .. } if path == "a.txt"))
            .expect("a file row");
        o.select(file);
        o.move_parent();
        assert!(
            matches!(o.focused_node(), Some(Node::SectionHeader { kind, .. })
                if *kind == SectionKind::Unstaged),
            "a.txt's parent is the Unstaged changes header"
        );
    }

    #[test]
    fn move_parent_from_a_commit_lands_on_its_section_header() {
        let (mut o, _snap) = outline();
        let commit = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Commit { .. }))
            .expect("a commit row");
        o.select(commit);
        o.move_parent();
        assert!(
            matches!(o.focused_node(), Some(Node::SectionHeader { .. })),
            "a commit's parent is the section header above it"
        );
    }

    #[test]
    fn move_parent_from_a_section_header_is_a_no_op() {
        let (mut o, _snap) = outline();
        let header = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::SectionHeader { .. }))
            .expect("a header");
        o.select(header);
        o.move_parent();
        assert_eq!(
            o.selected(),
            Some(header),
            "a top-level section has no parent - Magit's \
             \"No parent section\" is a no-op here, not an error"
        );
    }

    /// The cherry buffer (`Y`, `magit-cherry-mode`) has no `Node::Ref` at
    /// all - just one "Cherry commits" header over every row - unlike the
    /// refs buffer (`y`), whose cherries fold open under the ref they
    /// belong to. `parent_index`'s `Node::Cherry` arm has to find whichever
    /// of those two enclosing kinds is actually nearest, not assume the
    /// refs buffer's shape.
    #[test]
    fn move_parent_from_a_cherry_in_the_cherry_buffer_lands_on_its_section_header() {
        use wagit_domain::types::{CherryCommit, CherryListing};

        let listing = CherryListing {
            head: "main".into(),
            head_summary: "a commit".into(),
            upstream: "origin/main".into(),
            upstream_summary: "an upstream commit".into(),
            commits: vec![CherryCommit {
                equivalent: false,
                sha: "abc1234".into(),
                summary: "a cherry".into(),
                author: "Test".into(),
                date: 0,
            }],
        };
        let mut o = Outline::empty();
        o.rebuild(&Context::Cherry { listing: &listing });
        let cherry = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Cherry { .. }))
            .expect("a cherry row");
        o.select(cherry);

        o.move_parent();

        assert!(
            matches!(o.focused_node(), Some(Node::SectionHeader { .. })),
            "a cherry buffer's row has no Ref above it - its parent is the \
             \"Cherry commits\" header directly"
        );
    }

    #[test]
    fn move_sibling_steps_file_to_file_skipping_hunks() {
        let (mut o, snap) = outline();
        let first_file = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { .. }))
            .expect("a file row");
        o.select(first_file);
        o.move_sibling(&ctx(&snap), true);

        let Some(Node::File { path, .. }) = o.focused_node() else {
            panic!("sibling motion lands on the next file")
        };
        assert_eq!(path, "b.txt", "it skipped a.txt's two hunks");
    }

    #[test]
    fn move_sibling_stops_at_its_group_boundary_instead_of_climbing_out() {
        let (mut o, snap) = outline();
        let last_file = o
            .nodes()
            .iter()
            .rposition(|n| matches!(n, Node::File { .. }))
            .expect("a file row");
        o.select(last_file);
        o.move_sibling(&ctx(&snap), true);
        assert_eq!(
            o.selected(),
            Some(last_file),
            "the last file does not fall through into another section"
        );
    }

    #[test]
    fn toggling_a_section_header_hides_and_restores_its_rows() {
        let (mut o, snap) = outline();
        let full = o.nodes().len();
        let header = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::SectionHeader { .. }))
            .expect("a header");

        o.select(header);
        o.toggle(&ctx(&snap));
        assert!(
            o.nodes().len() < full,
            "collapsing hides the section's rows"
        );

        o.select(header);
        o.toggle(&ctx(&snap));
        assert_eq!(
            o.nodes().len(),
            full,
            "expanding restores exactly what was hidden"
        );
    }

    #[test]
    fn toggle_all_closes_everything_then_opens_everything() {
        let (mut o, snap) = outline();
        let full = o.nodes().len();

        o.toggle_all(&ctx(&snap));
        let collapsed = o.nodes().len();
        assert!(collapsed < full);

        o.toggle_all(&ctx(&snap));
        assert_eq!(o.nodes().len(), full);
    }

    #[test]
    fn show_level_1_collapses_every_section_to_its_heading() {
        let (mut o, snap) = outline();

        o.show_level(&ctx(&snap), 1);

        assert!(
            o.nodes()
                .iter()
                .all(|n| matches!(n, Node::SectionHeader { .. } | Node::Spacer)),
            "nothing below a section header survives"
        );
    }

    #[test]
    fn show_level_2_shows_files_but_folds_their_hunks() {
        let (mut o, snap) = outline();

        o.show_level(&ctx(&snap), 2);

        assert!(
            o.nodes().iter().any(|n| matches!(n, Node::File { .. })),
            "files are shown at level 2"
        );
        assert!(
            !o.nodes().iter().any(|n| matches!(n, Node::Hunk { .. })),
            "but their hunks are folded away"
        );
    }

    #[test]
    fn show_level_3_shows_everything() {
        let (mut o, snap) = outline();
        let full = o.nodes().len();

        o.show_level(&ctx(&snap), 1); // fold first, so level 3 has work to do
        o.show_level(&ctx(&snap), 3);

        assert_eq!(o.nodes().len(), full);
    }

    /// Level 4 lands on the same result as level 3: wagit has no
    /// per-hunk fold state to reach a fourth level with, and neither
    /// does real Magit's own status buffer - a hunk's body is diff-line
    /// text, not a child section, in both.
    #[test]
    fn show_level_4_matches_show_level_3() {
        let (mut o3, snap) = outline();
        o3.show_level(&ctx(&snap), 3);
        let (mut o4, _) = outline();
        o4.show_level(&ctx(&snap), 4);

        assert_eq!(o3.nodes().len(), o4.nodes().len());
    }

    /// Real Magit's own algorithm never touches a level it doesn't
    /// reach - level 1 leaves deeper fold state exactly as it was rather
    /// than resetting it, so a file folded before pressing `M-1` is still
    /// folded once `M-2` reveals files again.
    #[test]
    fn show_level_1_leaves_deeper_fold_state_untouched() {
        let (mut o, snap) = outline();
        let first_file = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { .. }))
            .expect("a file row");
        o.select(first_file);
        o.toggle(&ctx(&snap)); // fold a.txt's hunks specifically

        o.show_level(&ctx(&snap), 1);
        // Reveal files again *without* going through `show_level(2)`,
        // which would itself set every foldable file into
        // `collapsed_files` and so could pass this assertion even if
        // level 1 had wrongly reset the set - a section header's own
        // `toggle` only ever flips `collapsed_sections` (checked against
        // its `Node::SectionHeader` arm), so this isolates level 1's own
        // effect on `collapsed_files` from level 2's.
        let header = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::SectionHeader { .. }))
            .expect("a header");
        o.select(header);
        o.toggle(&ctx(&snap));

        let a_txt_hunks = o
            .nodes()
            .iter()
            .any(|n| matches!(n, Node::Hunk { path, .. } if path == "a.txt"));
        let b_txt_hunks = o
            .nodes()
            .iter()
            .any(|n| matches!(n, Node::Hunk { path, .. } if path == "b.txt"));
        assert!(
            !a_txt_hunks,
            "a.txt was folded before M-1, and M-1 never reaches that \
             level - it must still be folded"
        );
        assert!(
            b_txt_hunks,
            "b.txt was never individually folded, so it should still \
             show its hunks - proving collapsed_files was left alone \
             rather than, say, cleared or set to everything"
        );
    }

    #[test]
    fn the_cursor_is_clamped_when_a_rebuild_shortens_the_list() {
        let (mut o, snap) = outline();
        o.select(o.nodes().len() - 1);

        let mut shorter = snap.clone();
        shorter.unstaged.clear();
        o.rebuild(&Context::Status { snapshot: &shorter });

        assert!(
            o.selected().expect("still selected") < o.nodes().len(),
            "cursor never points past the end"
        );
    }
}
