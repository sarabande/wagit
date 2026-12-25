//! Cursor movement and folding: `n`/`p`/sibling motion, page/line
//! scrolling, and section/file/commit-file folding. Nothing here talks to
//! git - it walks `Outline::nodes` and mutates `Outline::fold`/`selected`.

use std::collections::HashSet;

use crate::focus::{ActionId, Focus};
use wagit_view::node::{LineKind, Node, SectionKind};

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
    /// The file lines of one log commit's `(diffstat)` section, by sha
    /// (#89) - `DiffFileHunks`'s own shape, for the identical reason:
    /// `Section(SectionKind::DiffStat)` alone would treat every commit's
    /// diffstat file rows in the whole listing as one sibling group,
    /// jumping `M-n` from one commit's diffstat into the next commit's.
    ///
    /// **The grouping is right; the reason once given for it was not.**
    /// This used to add "a diffstat with a single file has, from a real
    /// Magit's perspective, no siblings at all to jump to". Dumped from
    /// Magit 4.6.0, a diffstat's rows are `file` sections nested under
    /// `(diffstat)` - `((file . "a.txt") (diffstat) (commitbuf))` - so
    /// they are siblings of each other exactly as they are here, and the
    /// per-commit scope is what keeps two commits' blocks apart. What
    /// follows from the dump and is *not* fixed here is that such a row
    /// is a section in Magit rather than body text, which is a claim
    /// about `n`/`p`, `^` and `TAB` as much as sibling motion: #143.
    LogDiffStat(String),
}

/// `Outline::enclosing_section_kind` over an arbitrary node list, so it can
/// be asked of a list that is not the one currently on screen - which
/// `all_hunk_folds` needs, since the hunks a level command must fold are
/// the ones the buffer *would* show, not the ones it happens to show now.
fn section_kind_at(nodes: &[Node], index: usize) -> Option<SectionKind> {
    nodes[..=index.min(nodes.len().saturating_sub(1))]
        .iter()
        .rev()
        .find_map(|node| match node {
            Node::SectionHeader {
                kind: SectionKind::DiffStat | SectionKind::Signature { .. },
                ..
            } => None,
            Node::SectionHeader { kind, .. } => Some(*kind),
            _ => None,
        })
}

/// Every hunk this buffer can show, as fold keys.
///
/// Built from a fully-expanded node list rather than from the rows on
/// screen, because a level command has to reach hunks that are currently
/// hidden behind a folded file - exactly the case `M-3` from a `M-1` state
/// has to handle. One extra build, in a call that rebuilds anyway.
fn all_hunk_folds(ctx: &Context) -> HashSet<crate::outline::HunkFold> {
    let nodes = ctx.build(&crate::outline::FoldState::empty());
    nodes
        .iter()
        .enumerate()
        .filter_map(|(i, node)| match node {
            Node::Hunk { path, ranges, .. } => {
                Some((section_kind_at(&nodes, i), path.clone(), *ranges))
            }
            _ => None,
        })
        .collect()
}

/// The section magit falls back to when this one has vanished -
/// `magit-section-goto-successor--related-1`'s first clause.
///
/// **Only `staged`/`unstaged`, though magit's `pcase` also names
/// `unpushed`/`unpulled`.** Those two arms cannot fire: the clause looks
/// its target up as `((,type) (status))`, an ident carrying *no* value,
/// while a real unpushed section's ident is `(unpushed . "@{upstream}..")`
/// - dumped from Magit 4.6.0, where `unstaged` and `staged` really do come
///   back as `((unstaged) (status))` and `((staged) (status))` with a nil
///   value. Reproducing the other two would be inventing behaviour rather
///   than porting it.
fn swapped_section(kind: SectionKind) -> Option<SectionKind> {
    match kind {
        SectionKind::Staged => Some(SectionKind::Unstaged),
        SectionKind::Unstaged => Some(SectionKind::Staged),
        _ => None,
    }
}

/// A row named rather than numbered, so point can be put back on it after
/// the node list is rebuilt.
///
/// This is magit's `magit-section-ident` in miniature. Magit restores point
/// after a refresh by recording the section it was in and finding *that*
/// section in the new tree (`magit-section-goto-successor--same`); the
/// absolute buffer position is never what is restored. Every rebuild here
/// goes through the same idea - see [`Outline::rebuild`].
///
/// Only the kinds point can actually come to rest on need naming. `n`/`p`
/// stop on the rows `navigable_stops` admits, and the content rows it
/// skips - diff lines, spacers, a `--graph` fork/join line and a
/// `++header` block's lines - are reachable only by `move_line`, resolve
/// to no identity here, and fall back to the clamp.
///
/// **This list named diffstat lines until #143 made them sections**, and
/// a revision buffer's header lines are only half in it: the four
/// identity lines share the one `Headers` name, and each line that opens
/// a child section of `(headers)` carries its own (#148). The rule is
/// unchanged - it is the set `navigable_stops` admits that grew twice.
#[derive(PartialEq, Eq)]
pub(super) enum RowAnchor {
    Section(SectionKind),
    File(Option<SectionKind>, String),
    /// A hunk is named by its *ranges*, never its ordinal: staging an
    /// earlier hunk renumbers the ones after it, so an ordinal would find
    /// a different hunk. Magit's own identity for one, `(hunk nil (1 4)
    /// (1 4))` under its file (#135).
    Hunk(Option<SectionKind>, String, wagit_domain::types::HunkRanges),
    Commit(String),
    Stash(u32),
    Ref(String),
    Cherry(String),
    Reflog(usize),
    Submodule(String),
    /// By position among the process rows, which is how the process log's
    /// own fold state is keyed - those entries have no id of their own.
    Process(usize),
    /// A diffstat row, by its log commit where it has one and its path.
    DiffStatFile(Option<String>, String),
    /// The `(headers)` section itself, which needs only a marker: the
    /// four identity lines it is made of share one stop between them.
    Headers,
    /// One of `(headers)`'s *child* sections - a `Parent:`, `Merged:`,
    /// `Contained:`, `Follows:` or `Precedes:` line (#148).
    ///
    /// Named by magit's own `magit-section-ident` value, dumped rather
    /// than invented, which has one consequence worth stating: `Merged:`
    /// and `Contained:` both ident as `(related-refs)` carrying nothing,
    /// so with both lines present point on the second is restored to the
    /// first. That is what magit does, and improving on it here would put
    /// point somewhere magit does not.
    RevisionField(wagit_view::node::RevisionSection),
    /// The revision buffer's message is one section, so it needs only a
    /// marker too.
    Message,
    Empty,
}

impl Outline {
    /// Every row Magit would treat as a "section" - i.e. everything except
    /// raw diff-line content, which is just a hunk's body, not a section of
    /// its own. `n`/`p` (`move_next`/`move_prev`) walk this single list in
    /// one pre-order pass - files *and* their hunks alike - matching real
    /// Magit's `magit-section-forward`/`-backward` rather than treating
    /// hunks as a separate navigation mode.
    /// The revision buffer's message is **one section**, not one per line:
    /// `magit-insert-revision-message` opens a single `(commit-message)`.
    /// Treating every line as its own stop made navigation useless rather
    /// than merely wrong - a commit with a thirty-line message needed forty
    /// presses of `n` to reach the first file, which reads as `n` not being
    /// bound at all.
    ///
    /// **Its headers are not one section, and this used to say they were**
    /// (#148). `magit-insert-revision-headers` opens `(headers)` over the
    /// whole block, but `Parent:`, `Merged:`, `Contained:`, `Follows:` and
    /// `Precedes:` are *child sections* inside it - so `n` stops on each of
    /// them, and the recorded claim that it "goes headers -> message -> the
    /// diff, in two presses" was wrong in both directions at once. Only
    /// `Author:`/`AuthorDate:`/`Commit:`/`CommitDate:` are body text, and
    /// the first of them stands in for `(headers)` itself - whose own
    /// heading is the refs-and-hash line wagit draws as the buffer header
    /// rather than as a row, leaving nowhere else for point to rest.
    ///
    /// Walked with `magit-section-forward` through a real Magit 4.6.0
    /// buffer, over a commit carrying all four kinds of line at once.
    fn navigable_stops(&self) -> Vec<usize> {
        let mut seen_header = false;
        let mut seen_message = false;
        let mut stops = Vec::new();
        for (index, node) in self.nodes.iter().enumerate() {
            let stop = match node {
                // A `--graph` fork/join line is body text of the
                // commit section above it: `magit-log-wash-rev` loops over
                // those lines *inside* the enclosing `(commit)` section and
                // opens no heading, so `n` steps commit to commit over them.
                Node::DiffLine { .. }
                | Node::Output { .. }
                | Node::Spacer
                | Node::GraphLine { .. }
                | Node::HeaderLine { .. } => false,
                // **A diffstat line is a stop**, being a section of its
                // own - `magit-diff-wash-diffstat` opens a child per file,
                // and a dump of Magit 4.6.0 gives each the ident
                // `((file . "a.txt") (diffstat) (commitbuf))`, with the
                // log buffer's the same shape one level deeper. This used
                // to claim the opposite and skip them (#143); it falls
                // through to the `_` arm now rather than being listed.
                //
                // A header line carrying a section opens one of its own and
                // is always a stop; the body lines share the one `(headers)`
                // stop between them, which the first of them stands in for.
                Node::RevisionField {
                    section: Some(_), ..
                } => true,
                Node::RevisionField { section: None, .. } => {
                    !std::mem::replace(&mut seen_header, true)
                }
                // Only the first line of the message opens its section.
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

    /// Jump to the next/previous file row. Not a magit binding (magit has
    /// only `^` then `M-n`); an extension on keys magit leaves free.
    /// Folded files are still file rows, so this walks them like any other.
    pub fn move_file(&mut self, forward: bool) {
        let stops = self.stops_where(|nodes, i| matches!(nodes[i], Node::File { .. }));
        self.jump_among(&stops, forward);
    }

    /// Jump to the first row of the next/previous *change* - a run of added
    /// or removed lines, so context lines and the rest of the run are skipped.
    /// Only visible rows exist in `nodes`, so a folded hunk has none to land on.
    pub fn move_change(&mut self, forward: bool) {
        let is_change = |node: &Node| {
            matches!(
                node,
                Node::DiffLine {
                    kind: LineKind::Add | LineKind::Del,
                    ..
                }
            )
        };
        let stops = self
            .stops_where(|nodes, i| is_change(&nodes[i]) && (i == 0 || !is_change(&nodes[i - 1])));
        self.jump_among(&stops, forward);
    }

    fn stops_where(&self, pred: impl Fn(&[Node], usize) -> bool) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|&i| pred(&self.nodes, i))
            .collect()
    }

    /// Nearest stop strictly after/before point; no stop is a no-op.
    fn jump_among(&mut self, stops: &[usize], forward: bool) {
        let current = self.selected.unwrap_or(0);
        let target = if forward {
            stops.iter().find(|&&i| i > current)
        } else {
            stops.iter().rev().find(|&&i| i < current)
        };
        if let Some(&t) = target {
            self.selected = Some(t);
        }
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
    /// `magit-region-sections` (magit-section.el:2201), as a row range.
    ///
    /// Returns the rows the region covers when it is a **valid section
    /// selection**, and `None` otherwise - in which case every caller acts
    /// on the row at point instead, which is magit's own fallback.
    ///
    /// The validity rule was **probed against a real Magit 4.6.0 buffer**
    /// rather than read, and the rule #125 was filed with ("refuses a
    /// region spanning sections of different types") turned out to be
    /// wrong. Magit's own condition is:
    ///
    /// - both ends sit on a section's **heading**, and
    /// - the two sections are **siblings**, and
    /// - the run is every sibling between them, filled in.
    ///
    /// So different *types* select together happily when they share a
    /// parent - a region from the `Untracked files` heading to the
    /// `Staged changes` heading returns all three top-level sections - and
    /// the same type is refused when they do not: `c.txt` in Unstaged to
    /// `d.txt` in Staged is NIL.
    ///
    /// Both halves are already answered by [`Self::sibling_scope`], which
    /// `M-n` built: equal scopes *is* siblinghood, and a row that is body
    /// text rather than a heading (`DiffLine`, `GraphLine`) has no scope at
    /// all. So this adds no predicate, only the mark.
    ///
    /// The final length check is magit's MULTIPLE argument, which `s`/`u`
    /// pass: a region resolving to one section is not a selection. Measured
    /// rather than assumed - a one-row region and no region produce
    /// byte-identical git invocations in magit.
    /// **Takes no [`Context`]**, unlike its neighbours, because
    /// [`Self::sibling_scope`] does not read one - its parameter is
    /// `_ctx`. That is what lets `App::view` ask for the region through
    /// `&self` rather than duplicating `with_outline`'s per-buffer match
    /// immutably. If a buffer ever needs the context to answer what a
    /// row's siblings are, this has to take one again.
    pub(crate) fn region(&self) -> Option<Vec<usize>> {
        let (mark, point) = (self.mark?, self.selected?);
        let (lo, hi) = (mark.min(point), mark.max(point));
        let scope = self.scope_of(lo)?;
        if self.scope_of(hi)? != scope {
            return None;
        }
        let rows: Vec<usize> = (lo..=hi)
            .filter(|&i| self.scope_of(i).as_ref() == Some(&scope))
            .collect();
        (rows.len() > 1).then_some(rows)
    }

    /// The rows a region covers, or empty - the shape `wagit_view::View`
    /// wants, since "no region" and "an invalid span" are one thing to a
    /// renderer.
    pub(crate) fn region_rows(&self) -> Vec<usize> {
        self.region().unwrap_or_default()
    }

    /// `set-mark-command`: plant the mark on the row at point.
    pub(crate) fn set_mark(&mut self) {
        self.mark = self.selected;
    }

    /// `deactivate-mark`. Also what every command that *acted* on a region
    /// does afterwards, so the next keypress is not still holding one.
    pub(crate) fn clear_mark(&mut self) {
        self.mark = None;
    }

    /// Whether the mark is planted on the row point is on - Emacs' own
    /// `C-SPC C-SPC` drops the mark, and without this there is no way to
    /// leave a region except by moving point.
    pub(crate) fn mark_is_at_point(&self) -> bool {
        self.mark.is_some() && self.mark == self.selected
    }

    fn sibling_scope(&self, _ctx: &Context, index: usize) -> Option<SiblingScope> {
        self.scope_of(index)
    }

    /// The context-free half of [`Self::sibling_scope`] - see
    /// [`Self::region`] for why the split exists.
    fn scope_of(&self, index: usize) -> Option<SiblingScope> {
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
            // A reflog buffer has no sections at all - magit's
            // `reflogbuf` carries no heading - so its rows are siblings at
            // the root, the way a diff buffer's files are.
            Node::Reflog { .. } => Some(SiblingScope::Root),
            // The modules-list buffer is a flat `tabulated-list-mode`
            // listing too - no sections, so every row is a root sibling.
            Node::Submodule { .. } => Some(SiblingScope::Root),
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
                .map(SiblingScope::RefCherries),
            Node::Stash { .. } => Some(SiblingScope::Section(SectionKind::Stashes)),
            // The diffstat's lines are siblings of each other, under the
            // one section that holds them - scoped to the enclosing log
            // commit when there is one (#89), the same split `Node::File`/
            // `Node::Hunk` already make via `working_tree_section`: a log
            // buffer can show more than one commit's diffstat at once,
            // where a diff/revision buffer has exactly one to disambiguate
            // nothing against.
            Node::DiffStatFile { .. } => match self.enclosing_log_commit_sha(index) {
                Some(sha) => Some(SiblingScope::LogDiffStat(sha)),
                None => Some(SiblingScope::Section(SectionKind::DiffStat)),
            },
            Node::Process { .. } => Some(SiblingScope::Root),
            // **A header line's `None` is load-bearing, not incidental.**
            // The lines below the blank really are sibling child sections
            // of `(headers)` (#148), so magit's `M-n`/`M-p` does step
            // between them - but `move_sibling` falls through to
            // `move_next`/`move_prev` when a scope yields nothing (#133),
            // and here that fallthrough already *is* magit's answer:
            // the children are consecutive `n` stops, so stepping to the
            // next stop and stepping to the next sibling coincide.
            //
            // They coincide at both ends too, which is the part worth
            // checking rather than assuming. Dumped: `M-n` from the last
            // child leaves the group for `commit-message`, and `M-p` from
            // the first lands on `headers` - which are exactly the next
            // and previous `n` stops. A `SiblingScope` variant would
            // recompute what the fallthrough already gets right.
            //
            // Pinned by a test, because the coincidence is what makes this
            // correct: were a header child ever to stop being an `n` stop,
            // or a non-child row to become one between them, this arm
            // would need a scope of its own and nothing else would say so.
            Node::RevisionField { .. }
            | Node::DiffLine { .. }
            | Node::Output { .. }
            | Node::Spacer
            | Node::MessageLine { .. }
            // A fork/join line belongs to the commit above it - magit emits
            // it inside that section, so it has no siblings of its own.
            | Node::GraphLine { .. }
            | Node::HeaderLine { .. }
            // The last row in the buffer, with nothing to be a sibling of.
            | Node::LogLimitReached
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
    ///
    /// **A `(diffstat)` or `(signature)` heading is skipped**, because
    /// neither ever *contains* another row - each is a leaf whose body is
    /// its own summary or `gpg:` lines. Probed against a real magit, which
    /// is unambiguous: in a stash buffer the diffstat and the file rows
    /// are *siblings*, both children of the section heading above them.
    ///
    /// ```text
    ///   2 | sec=diffstat  val=nil    | PARENT sec=commit   val=stash@{0}
    ///   6 | sec=file      val=f.txt  | PARENT sec=commit   val=stash@{0}
    /// ```
    ///
    /// Without the skip, drawing a diffstat inside a section (#107) put a
    /// header between a section's heading and its files, and every
    /// positional question below it answered `DiffStat`: `a`/`v` resolved
    /// no section and refused, `TAB`'s `(section, path)` fold key stopped
    /// matching the one the builder wrote, and `M-n` treated the last file
    /// of one section and the first of the next as siblings.
    ///
    /// `Signature` goes with it for the same reason rather than by
    /// analogy - a revision buffer draws it directly above the diffstat,
    /// so it is the next header the walk would reach.
    pub(crate) fn enclosing_section_kind(&self, index: usize) -> Option<SectionKind> {
        section_kind_at(&self.nodes, index)
    }

    /// The stash section a **diffstat heading** at `index` sits inside, by
    /// position (#107).
    ///
    /// A stash buffer draws a `(diffstat)` under each of its three
    /// sections, where every other diff buffer has one at the buffer root
    /// - so this is the question "does this diffstat have a parent at
    ///   all", and it is asked twice: by `toggle`, which folds it through
    ///   its own per-section key, and by `parent_index`, which sends `^` to
    ///   the heading it belongs to.
    ///
    /// Strictly *above* `index`, because `enclosing_section_kind` is
    /// inclusive and would answer `DiffStat` on the heading itself. The
    /// nearest heading of *any* kind is taken and then checked, rather
    /// than searching for a stash kind directly: skipping past an
    /// intervening section of another kind would claim a parent that is
    /// not the enclosing one.
    ///
    /// `None` for every other buffer's diffstat - a revision buffer's
    /// (whose nearest heading above may be a `(signature)` section) and a
    /// plain diff buffer's (which has no heading above it at all) both
    /// sit at the root, and a log commit's is answered by
    /// `enclosing_log_commit_sha` instead.
    fn enclosing_stash_section(&self, index: usize) -> Option<usize> {
        let above = index.checked_sub(1)?;
        let header = self.nodes[..=above]
            .iter()
            .rposition(|n| matches!(n, Node::SectionHeader { .. }))?;
        match &self.nodes[header] {
            Node::SectionHeader {
                kind: SectionKind::Unstaged | SectionKind::Staged | SectionKind::Untracked,
                ..
            } => Some(header),
            _ => None,
        }
    }

    /// The nearest `Node::Commit` at or above `index`, by position - a log
    /// buffer's own analogue of `enclosing_section_kind`, needed for #88's
    /// inline diffs and #89's inline diffstats alike: a `File` row or a
    /// `(diffstat)` `SectionHeader` there has no *other* `SectionHeader`
    /// above it at all (the log buffer draws none), so without this a
    /// file's fold key would collapse to `(None, path)` and collide
    /// across every commit in the listing that happens to touch the same
    /// path - exactly the collision `collapsed_log_files`'s `(sha, path)`
    /// key exists to avoid - and a diffstat header's fold would have
    /// nothing to key by at all. Unambiguous to a log buffer: no other
    /// buffer interleaves `Node::Commit` with `File`/diffstat-`SectionHeader`
    /// rows this way (a revision buffer shows one commit and never puts
    /// it in a `Commit` row at all).
    fn enclosing_log_commit_sha(&self, index: usize) -> Option<String> {
        self.nodes[..=index.min(self.nodes.len().saturating_sub(1))]
            .iter()
            .rev()
            .find_map(|node| match node {
                Node::Commit { sha, .. } => Some(sha.clone()),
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
    /// Magit's jumpers are `(goto-char (oref section start))` and, under a
    /// prefix argument, `(magit-section-show section)` as well
    /// (`magit-define-section-jumper`, magit-section.el:919) - so a
    /// collapsed section stays collapsed with point on its heading unless
    /// `expand`. Returns whether the section was found, so a caller can
    /// tell a jump that happened from one that had nowhere to go.
    ///
    /// **`(recenter 0)` rides along with magit's expand and is not
    /// reproduced.** It scrolls the landed-on row to the top of the
    /// window, and wagit's scroll is not the session's to command: it
    /// lives entirely in the renderer's `ListState`, deliberately, so
    /// honouring it would mean widening the app↔render contract with a
    /// scroll request for one row. That is the presentation half of the
    /// standing parity rule - match the shape, not the algorithm - and the
    /// shape is already met, minimal scroll keeping the selection visible.
    pub fn jump_to_section(&mut self, ctx: &Context, kind: SectionKind, expand: bool) -> bool {
        let found = self
            .nodes
            .iter()
            .position(|node| matches!(node, Node::SectionHeader { kind: k, .. } if *k == kind));
        if let Some(index) = found {
            self.jump_to_row(ctx, index, expand);
        }
        found.is_some()
    }

    /// The mechanics every section jumper shares once its own row is
    /// found - `magit-define-section-jumper`'s `(goto-char (oref section
    /// start)) (when expand (with-local-quit (magit-section-show
    /// section)) (recenter 0))`, minus the recenter (see `jump_to_section`
    /// above). Used by that one and by the revision-jump popup's rows
    /// (#163), which resolve their own target index by different means -
    /// a section kind there, a node kind or a path here - but finish
    /// identically.
    pub fn jump_to_row(&mut self, ctx: &Context, index: usize, expand: bool) {
        // Point moves *first*, so a rebuild below has this row as its
        // identity anchor and lands back on it rather than on whatever row
        // the unfold pushed into that position.
        self.selected = Some(index);
        // `magit-section-show` unhides *this* section and then re-applies
        // each child's own `hidden` slot, so a child folded before the
        // jump stays folded - which is what clearing this one row's fold,
        // rather than its subtree's, reproduces.
        if expand {
            self.set_folded(index, false);
            self.rebuild(ctx);
        }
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
        let nearest =
            |from: usize, pred: &dyn Fn(&Node) -> bool| self.nodes[..=from].iter().rposition(pred);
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
            // `++header`'s lines take the same route as a fork/join line:
            // both are body text of the commit above, so `^` goes where
            // that commit's own `^` goes rather than to the commit itself.
            Node::GraphLine { .. } | Node::HeaderLine { .. } => {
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
            // A header line that opens a section of its own is a *child*
            // of `(headers)`, so `^` there lands on that section - dumped
            // from each of `Parent:`, `Contained:`, `Follows:` and
            // `Precedes:`, every one of which reported `[headers]` (#148).
            //
            // The identity lines themselves fall through to `None` below,
            // which is right: `(headers)` sits at the buffer root, and
            // magit's `^` there is its "No parent section" no-op.
            Node::RevisionField {
                section: Some(_), ..
            } => self.headers_row(index),
            // A diffstat's file lines *are* sections, nested under the
            // `(diffstat)` one - ident `((file . "a.txt") (diffstat)
            // (commitbuf))`, dumped from Magit 4.6.0 - so `^` from one
            // lands on that heading, which is its parent.
            //
            // This used to skip past the heading to *its* parent, on the
            // recorded theory that a stat line was body text and the
            // heading was therefore its own current section. A live dump
            // of `magit-section-up` lands on `[diffstat]`.
            Node::DiffStatFile { .. } => nearest(index, &|n| {
                matches!(
                    n,
                    Node::SectionHeader {
                        kind: SectionKind::DiffStat,
                        ..
                    }
                )
            }),
            // A **stash** buffer's per-section `(diffstat)` heading (#107)
            // is the one section header here that *has* a parent: it sits
            // inside the `commit` section its heading row draws, where
            // every other diffstat sits at the buffer root. Probed - a
            // real magit reports the diffstat section's parent as the
            // `commit` section valued `stash@{0}`.
            //
            // Every other `SectionHeader` still falls through to `None`
            // below, which is magit's "No parent section" no-op.
            Node::SectionHeader {
                kind: SectionKind::DiffStat,
                ..
            } => self.enclosing_stash_section(index),
            _ => None,
        }
    }

    /// The row standing in for the `(headers)` section a revision buffer's
    /// header block opens - the **first** of its identity lines, scanning
    /// back from a row inside the block.
    ///
    /// The first rather than the nearest, because magit puts point at a
    /// section's start and `(headers)`' own heading is the refs-and-hash
    /// line, which wagit draws as the buffer header rather than as a row.
    /// The top of the block is therefore as close as point can get.
    fn headers_row(&self, index: usize) -> Option<usize> {
        let identity = |n: &Node| matches!(n, Node::RevisionField { section: None, .. });
        let inside = self.nodes[..=index].iter().rposition(identity)?;
        Some(
            self.nodes[..=inside]
                .iter()
                .rposition(|n| !identity(n))
                .map_or(0, |above| above + 1),
        )
    }

    pub fn move_parent(&mut self) {
        let Some(current) = self.selected else { return };
        if let Some(parent) = self.parent_index(current) {
            self.selected = Some(parent);
        }
    }

    /// **With no sibling to move to, this falls through to plain section
    /// motion**, which is `magit-section-forward-sibling`'s own third
    /// clause: `((magit-section-forward))` after the sibling lookup fails,
    /// and symmetrically for `-backward-sibling`. Without it `M-n` is a
    /// dead key at the end of every group - traced against a live Magit
    /// 4.6.0, where the last hunk of a file lands on the next file and the
    /// last file of a section climbs two levels onto the next heading.
    ///
    /// **One clause covers a second gap, and not by coincidence.** A diff
    /// line has no siblings of its own, so it takes the same fallback -
    /// and lands where Magit lands, because Magit resolves point on a diff
    /// line to the *hunk* containing it (`magit-current-section`, the same
    /// resolution `^` already honours) and asks for that hunk's next
    /// sibling. wagit's navigable stops are exactly Magit's sections, so
    /// "the next stop after this diff line" and "the hunk's next sibling"
    /// are the same row - including at the end of a hunk group, where both
    /// climb out to the next file.
    pub fn move_sibling(&mut self, ctx: &Context, forward: bool) {
        let Some(index) = self.selected else { return };
        let next = self.sibling_scope(ctx, index).and_then(|scope| {
            let stops = self.sibling_stops(ctx, &scope);
            if forward {
                stops.iter().find(|&&i| i > index).copied()
            } else {
                stops.iter().rev().find(|&&i| i < index).copied()
            }
        });
        match next {
            Some(next) => self.selected = Some(next),
            None if forward => self.move_next(),
            None => self.move_prev(),
        }
    }

    pub fn toggle(&mut self, ctx: &Context) {
        let Some(index) = self.selected else { return };
        if !self.nodes[index]
            .available_actions()
            .contains(&ActionId::Fold)
        {
            return;
        }
        // A `File` row's or a diffstat header's enclosing commit, resolved
        // once: a log commit's own inline file (#88) or `(diffstat)`
        // header (#89) has no `SectionHeader` above it to fall back to at
        // all (the log buffer draws none), so each folds through its own
        // per-sha set instead of the global one a diff/revision buffer's
        // identical node kinds use. The two sources are mutually
        // exclusive positionally: a row is either inside a log commit's
        // diff or under a working-tree/diff-buffer section, never both.
        let enclosing_log_commit = matches!(
            &self.nodes[index],
            Node::File { .. }
                | Node::SectionHeader {
                    kind: SectionKind::DiffStat,
                    ..
                }
        )
        .then(|| self.enclosing_log_commit_sha(index))
        .flatten();
        // And the stash-buffer equivalent (#107), resolved once here for
        // the same reason: a match guard cannot bind, so computing it in
        // the arm would mean calling it twice with an `expect` between.
        let enclosing_stash_diffstat = matches!(
            &self.nodes[index],
            Node::SectionHeader {
                kind: SectionKind::DiffStat,
                ..
            }
        )
        .then(|| self.enclosing_stash_section(index))
        .flatten();
        match &self.nodes[index] {
            // A log commit's own `(diffstat)` heading (#89) - keyed by
            // sha rather than the global `collapsed_sections` a diff/
            // revision buffer's identical `SectionKind::DiffStat` header
            // uses, since more than one commit's diffstat can be on
            // screen in the same listing. Guarded ahead of the generic
            // `SectionHeader` arm below, which still handles the diff/
            // revision buffer's own diffstat header (there
            // `enclosing_log_commit` is always `None`: those buffers draw
            // no `Node::Commit` rows for it to find).
            Node::SectionHeader {
                kind: SectionKind::DiffStat,
                ..
            } if enclosing_log_commit.is_some() => {
                let sha = enclosing_log_commit.clone().expect("checked above");
                if !self.fold.collapsed_log_diffstats.remove(&sha) {
                    self.fold.collapsed_log_diffstats.insert(sha);
                }
                self.rebuild(ctx);
            }
            // A **stash** buffer's per-section `(diffstat)` heading
            // (#107), keyed by the section it sits in rather than by the
            // global `collapsed_sections` entry the generic arm below
            // uses: a stash draws three of these and folding one must not
            // fold them all.
            //
            // Resolved positionally, like every other row question here -
            // see `enclosing_stash_section`, which also says why only a
            // stash's three kinds qualify: a revision buffer's diffstat
            // under a `(signature)` heading, and a plain diff buffer's
            // with no heading above it at all, both fall through to the
            // generic arm.
            Node::SectionHeader {
                kind: SectionKind::DiffStat,
                ..
            } if enclosing_stash_diffstat.is_some() => {
                let header = enclosing_stash_diffstat.expect("checked above");
                let Node::SectionHeader { kind: section, .. } = self.nodes[header] else {
                    unreachable!("`enclosing_stash_section` returns a header")
                };
                if !self.fold.collapsed_stash_diffstats.remove(&section) {
                    self.fold.collapsed_stash_diffstats.insert(section);
                }
                self.rebuild(ctx);
            }
            // A revision buffer's `(signature)` heading (#74) - tracked as
            // the opposite of `collapsed_sections`' sense, the same way
            // `expanded_refs` is: real Magit opens this one section
            // hidden by default, where every other `SectionHeader` here
            // starts shown. `FoldState::signature_expanded` is a plain
            // bool rather than a set, since a revision buffer shows
            // exactly one commit and so has at most one such section.
            Node::SectionHeader {
                kind: SectionKind::Signature { .. },
                ..
            } => {
                self.fold.signature_expanded = !self.fold.signature_expanded;
                self.rebuild(ctx);
            }
            // A revision buffer's `(headers)` block (#150). Any of the
            // four identity lines folds it, each of them resolving to
            // that section as body text - dumped, `magit-section-toggle`
            // from each produced exactly one invisible overlay.
            //
            // A *child* line falls through to the catch-all below and
            // does nothing, which is magit's own answer rather than an
            // omission: those rows are `content: nil`, and
            // `magit-section-hide` only builds an overlay `(when-let
            // ((beg (oref section content))))`. That is the same
            // leaf-without-content rule #143 settled for a diffstat row.
            Node::RevisionField { section: None, .. } => {
                self.fold.headers_collapsed = !self.fold.headers_collapsed;
                self.rebuild(ctx);
            }
            Node::SectionHeader { kind, .. } => {
                let id = *kind;
                if self.fold.collapsed_sections.contains(&id) {
                    self.fold.collapsed_sections.remove(&id);
                } else {
                    self.fold.collapsed_sections.insert(id);
                }
                self.rebuild(ctx);
            }
            Node::File { path, .. } => {
                if let Some(sha) = enclosing_log_commit {
                    let key = (sha, path.clone());
                    if !self.fold.collapsed_log_files.remove(&key) {
                        self.fold.collapsed_log_files.insert(key);
                    }
                } else {
                    // Keyed by the section point is *in* as well as the
                    // path, resolved positionally like every other row
                    // question here. A path alone does not identify a
                    // file row: staged and then modified again puts one
                    // under both `Unstaged` and `Staged`, and folding
                    // either used to fold both.
                    let key = (self.enclosing_section_kind(index), path.clone());
                    if !self.fold.collapsed_files.remove(&key) {
                        self.fold.collapsed_files.insert(key);
                    }
                }
                self.rebuild(ctx);
            }
            // A hunk, or a diff line inside one. Magit folds a hunk's body
            // away (`children: 0  content: t` in a live dump - a leaf
            // *with* content, unlike a commit row), and resolves point on a
            // line to the hunk containing it.
            Node::Hunk { .. } | Node::DiffLine { .. } => {
                let Some(at) = self.enclosing_hunk(index) else {
                    return;
                };
                let Node::Hunk { path, ranges, .. } = &self.nodes[at] else {
                    return;
                };
                let (path, ranges) = (path.clone(), *ranges);
                if let Some(sha) = self.enclosing_log_commit_sha(at) {
                    let key = (sha, path, ranges);
                    if !self.fold.collapsed_log_hunks.remove(&key) {
                        self.fold.collapsed_log_hunks.insert(key);
                    }
                } else {
                    let key = (self.enclosing_section_kind(at), path, ranges);
                    if !self.fold.collapsed_hunks.remove(&key) {
                        self.fold.collapsed_hunks.insert(key);
                    }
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
            // A log commit read with `--graph` off and `-p`/`-s` on (#88,
            // #89) - anywhere else `log_commit_diff`/`log_commit_diffstat`
            // answer `None` or an empty slice, and this is a deliberate
            // no-op rather than an `available_actions` refusal, matching
            // how `Node::Commit` offers `Fold` unconditionally
            // (kind-level) and this is the context-level check that
            // actually decides.
            Node::Commit { sha, .. }
                if ctx
                    .log_commit_diff(sha)
                    .is_some_and(|diff| !diff.is_empty())
                    || ctx
                        .log_commit_diffstat(sha)
                        .is_some_and(|diffstat| !diffstat.is_empty()) =>
            {
                let sha = sha.clone();
                if !self.fold.collapsed_log_diffs.remove(&sha) {
                    self.fold.collapsed_log_diffs.insert(sha);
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
        let all_files: HashSet<crate::outline::FileFold> =
            ctx.foldable_files().into_iter().collect();

        // **Hunk folds count here.** With only a hunk folded this used to
        // answer "nothing is collapsed" and *close* the buffer - the
        // opposite of what the key does. Magit counts them:
        // `magit-section-hidden-body` recurses over descendants, so a
        // hidden hunk makes the buffer partly folded.
        let anything_collapsed = !self.fold.collapsed_sections.is_empty()
            || !self.fold.collapsed_files.is_empty()
            || !self.fold.collapsed_hunks.is_empty();
        if anything_collapsed {
            self.fold.collapsed_sections.clear();
            self.fold.collapsed_files.clear();
            // Cleared on the way open, or a close-then-open cycle leaves a
            // hunk folded behind a buffer claiming to be fully open -
            // magit's show step unhides recursively.
            self.fold.collapsed_hunks.clear();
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
    /// **Level 3 and level 4 still produce the same result here, and that
    /// is now a gap rather than parity.** This used to say wagit had no
    /// per-hunk fold state and that magit's status tree "bottoms out at
    /// the same depth", a hunk's body being diff-line text rather than a
    /// child section. Both halves are false. A live dump of `M-3` shows
    /// every hunk heading with every body hidden, against `M-4`'s full
    /// expansion, and a hunk section reports `children: 0  content: t` -
    /// a leaf *with* content. Per-hunk fold state exists as of #138;
    /// teaching these two levels to use it is #139.
    ///
    /// Level 1 and level 2 leave hunk state untouched, per the rule above
    /// that a level never touches a depth it does not reach.
    ///
    /// The plain (non-`-all`) `1`-`4` follow the same shape one branch of
    /// the tree at a time - Magit's own algorithm for those is positional,
    /// walking the *ancestor chain of point* rather than the whole
    /// buffer,
    /// not merely this one plus a cursor offset.
    /// The section point is in, and its depth in the status buffer's
    /// tree - magit's `magit-current-section` plus the length of its
    /// `magit-section-ident`, which counts the root: root 0, section
    /// header 1, file/commit/stash 2, hunk 3.
    ///
    /// A diff line resolves to its *hunk*, not to itself: magit's hunk
    /// body is diff-line text rather than a child section, which is the
    /// same fact `parent_index` already relies on to send `^` from a diff
    /// line to its file.
    fn current_section(&self, index: usize) -> Option<(usize, u8)> {
        let nearest =
            |from: usize, pred: &dyn Fn(&Node) -> bool| self.nodes[..=from].iter().rposition(pred);
        // Which row *is* the current section, and then how deep it sits -
        // asked separately, because only the first depends on the row's
        // kind. The depth comes from the tree (`depth_of`), not from a
        // table: it used to read header 1, file 2, hunk 3, which is the
        // status buffer's shape and would be wrong by one in every diff
        // buffer (#141).
        let at = match &self.nodes[index] {
            Node::SectionHeader { .. }
            | Node::File { .. }
            | Node::Commit { .. }
            | Node::Stash { .. }
            | Node::Hunk { .. }
            | Node::DiffStatFile { .. } => Some(index),
            Node::DiffLine { .. } => nearest(index, &|n| matches!(n, Node::Hunk { .. })),
            // A revision buffer's header rows are their own sections: an
            // identity line *is* `(headers)` (it is that section's body
            // text, and point there resolves to it), and a child line is
            // its own child section (#148, #150).
            //
            // Dumped: plain `1` from a `Parent:` row hides `(headers)` and
            // nothing else, exactly as `magit-section-show-level`'s walk
            // predicts - that row's ident is 3 long, so `i` is 2, one
            // above the level, and the walk stops at its parent. `2`
            // leaves the buffer fully shown, the row being *at* depth 2
            // and having no content to hide.
            //
            // This arm read "the level keys do nothing on them, and that
            // needs a feature rather than an arm" until #150 built the
            // feature: `(headers)` carries fold state now, so `set_folded`
            // has somewhere to put the answer.
            Node::RevisionField { section, .. } => match section {
                Some(_) => Some(index),
                None => self.headers_row(index),
            },
            // A spacer or any other body row belongs to the section above
            // it, as it does for every other positional question here.
            _ => nearest(index, &|n| matches!(n, Node::SectionHeader { .. })),
        }?;
        Some((at, self.depth_of(at)))
    }

    /// `magit-section-hide` / `-show` on one node, by depth rather than by
    /// keypress - what the level commands are built from.
    ///
    /// A row with no fold state of its own is a no-op rather than a
    /// missing case: a commit row and a diffstat line are both leaves that
    /// carry nothing, which a live dump reports as `content: nil` and
    /// which is why `TAB` on either is inert too.
    fn set_folded(&mut self, index: usize, folded: bool) {
        match &self.nodes[index] {
            Node::SectionHeader { kind, .. } => {
                let kind = *kind;
                if folded {
                    self.fold.collapsed_sections.insert(kind);
                } else {
                    self.fold.collapsed_sections.remove(&kind);
                }
            }
            // An identity line *is* `(headers)` (#150). A child line is a
            // leaf with no content and falls through to the no-op below,
            // which is the same answer `TAB` gives it.
            Node::RevisionField { section: None, .. } => {
                self.fold.headers_collapsed = folded;
            }
            Node::File { path, .. } => {
                let path = path.clone();
                if let Some(sha) = self.enclosing_log_commit_sha(index) {
                    let key = (sha, path);
                    if folded {
                        self.fold.collapsed_log_files.insert(key);
                    } else {
                        self.fold.collapsed_log_files.remove(&key);
                    }
                } else {
                    let key = (self.enclosing_section_kind(index), path);
                    if folded {
                        self.fold.collapsed_files.insert(key);
                    } else {
                        self.fold.collapsed_files.remove(&key);
                    }
                }
            }
            Node::Hunk { path, ranges, .. } => {
                let (path, ranges) = (path.clone(), *ranges);
                if let Some(sha) = self.enclosing_log_commit_sha(index) {
                    let key = (sha, path, ranges);
                    if folded {
                        self.fold.collapsed_log_hunks.insert(key);
                    } else {
                        self.fold.collapsed_log_hunks.remove(&key);
                    }
                } else {
                    let key = (self.enclosing_section_kind(index), path, ranges);
                    if folded {
                        self.fold.collapsed_hunks.insert(key);
                    } else {
                        self.fold.collapsed_hunks.remove(&key);
                    }
                }
            }
            _ => {}
        }
    }

    fn hide_one(&mut self, index: usize) {
        self.set_folded(index, true);
    }

    /// How deep a row sits in its buffer's own tree, counting from 1 -
    /// magit's `(1- (length (magit-section-ident s)))`.
    ///
    /// **Derived from the tree rather than from a table.** This used to be
    /// a hardcoded mapping (header 1, file 2, hunk 3), which is the
    /// *status* buffer's shape and the reason the level commands were
    /// gated to it. Every buffer's shape differs: dumped from Magit 4.6.0,
    /// a revision buffer's file is `((file . "a.txt") (commitbuf))` where
    /// the status buffer's is `((file . "a.txt") (unstaged) (status))`, so
    /// a file sits one level shallower and `M-2` there does what `M-3`
    /// does here.
    ///
    /// `parent_index` already answers this per buffer - it is the same
    /// walk `^` makes - so the chain's length *is* the depth.
    fn depth_of(&self, index: usize) -> u8 {
        let mut depth = 1;
        let mut at = index;
        while let Some(parent) = self.parent_index(at) {
            at = parent;
            depth += 1;
        }
        depth
    }

    /// `magit-section-show-children-1`: unhide `index`, then unhide each
    /// child and either recurse into it (`depth > 0`) or hide it again.
    ///
    /// Three levels carry fold state now - a section, a file and a hunk -
    /// so level 3 leaves hunk bodies hidden where level 4 shows them
    /// (#138, #139). This doc claimed 3 and 4 were identical, which was
    /// true only while a hunk carried no fold state.
    fn show_children_at(&mut self, ctx: &Context, index: usize, depth: u8) {
        match &self.nodes[index] {
            Node::SectionHeader { kind, .. } => {
                let kind = *kind;
                self.fold.collapsed_sections.remove(&kind);
                let files: Vec<crate::outline::FileFold> = ctx
                    .foldable_files()
                    .into_iter()
                    .filter(|(section, _)| *section == Some(kind))
                    .collect();
                for key in files {
                    if depth > 0 {
                        self.fold.collapsed_files.remove(&key);
                        // ...and on into that file's hunks, one level
                        // shallower - magit's `magit-section-show-
                        // children-1` recursing rather than stopping at
                        // the depth it was asked for.
                        self.apply_hunks(ctx, Some(kind), &key.1, depth - 1);
                    } else {
                        self.fold.collapsed_files.insert(key);
                    }
                }
            }
            Node::File { path, .. } => {
                // Cloned before the mutable borrow: `path` points into
                // `self.nodes`, which `apply_hunks` needs `&mut self` past.
                let path = path.clone();
                let section = self.enclosing_section_kind(index);
                self.fold.collapsed_files.remove(&(section, path.clone()));
                self.apply_hunks(ctx, section, &path, depth);
            }
            // A revision buffer's `(headers)` block (#150). `depth` is not
            // consulted, and that is the behaviour rather than a shortcut:
            // its children are leaves carrying no fold state, so there is
            // nothing to recurse into at `depth > 0` and nothing to
            // re-hide at `depth == 0`. Dumped from a folded buffer, one
            // fresh buffer per level - `2`, `3` and `4` all simply reopen
            // it, and `1` never reaches here at all, being the block's own
            // depth and so taking `set_folded` instead.
            //
            // Without this arm the block could be folded by a level
            // command and only unfolded by `TAB` or the `-all` family,
            // which is an asymmetry #150 introduced and a review caught.
            Node::RevisionField { section: None, .. } => {
                self.fold.headers_collapsed = false;
            }
            _ => {}
        }
    }

    /// Shows or hides one file's hunks, according to whether the level
    /// being applied reaches past them. `depth > 0` means "this level goes
    /// deeper than the hunk heading", so the bodies stay; `0` means the
    /// heading is the deepest thing shown and the bodies are re-hidden -
    /// which is `magit-section-show-children-1`'s own else-branch.
    fn apply_hunks(&mut self, ctx: &Context, section: Option<SectionKind>, path: &str, depth: u8) {
        let keys: Vec<_> = all_hunk_folds(ctx)
            .into_iter()
            .filter(|(s, p, _)| *s == section && p == path)
            .collect();
        for key in keys {
            if depth > 0 {
                self.fold.collapsed_hunks.remove(&key);
            } else {
                self.fold.collapsed_hunks.insert(key);
            }
        }
    }

    /// `1`-`4`, `magit-section-show-level-N` - the *positional* siblings of
    /// `M-1`-`M-4`. Where those fold the whole buffer to a uniform depth,
    /// these walk the ancestor chain of point and touch only that branch,
    /// leaving every other section exactly as it was.
    ///
    /// `magit-section-show-level`'s positive-level branch (`magit-section.el:1116`)
    /// walks up from the current section while its depth exceeds LEVEL,
    /// then either hides the ancestor that sits *at* LEVEL or - if point
    /// started shallower than LEVEL - shows children downward to fill the
    /// gap. It ends with `magit-section-goto`, so point lands on whatever
    /// it acted on; without that, collapsing the section point is inside
    /// would strand the cursor on a row that no longer exists.
    pub fn show_level_at(&mut self, ctx: &Context, level: u8) {
        let Some(index) = self.selected else { return };
        let Some((mut node, mut depth)) = self.current_section(index) else {
            return;
        };
        while depth > level {
            let Some(parent) = self.parent_index(node) else {
                break;
            };
            node = parent;
            depth -= 1;
        }
        let anchor = self.anchor_of(node);
        match depth.cmp(&level) {
            std::cmp::Ordering::Equal => self.hide_one(node),
            std::cmp::Ordering::Less => self.show_children_at(ctx, node, level - depth - 1),
            // The chain ran out before reaching that level - nothing to do,
            // as magit's own loop simply falls off the root.
            std::cmp::Ordering::Greater => return,
        }
        self.rebuild(ctx);
        if let Some(anchor) = anchor {
            self.select_anchor(&anchor);
        }
    }

    /// A row identity that survives `rebuild`, so point can be put back on
    /// the section that was acted on. Indices cannot be reused: folding a
    /// section removes every row beneath it.
    pub(super) fn anchor_of(&self, index: usize) -> Option<RowAnchor> {
        Some(match self.nodes.get(index)? {
            Node::SectionHeader { kind, .. } => RowAnchor::Section(*kind),
            Node::File { path, .. } => {
                RowAnchor::File(self.enclosing_section_kind(index), path.clone())
            }
            Node::Hunk { path, ranges, .. } => {
                RowAnchor::Hunk(self.enclosing_section_kind(index), path.clone(), *ranges)
            }
            Node::Commit { sha, .. } => RowAnchor::Commit(sha.clone()),
            Node::Stash { index, .. } => RowAnchor::Stash(*index),
            Node::Ref { id, .. } => RowAnchor::Ref(id.clone()),
            Node::Cherry { sha, .. } => RowAnchor::Cherry(sha.clone()),
            Node::Reflog { index, .. } => RowAnchor::Reflog(*index),
            Node::Submodule { path, .. } => RowAnchor::Submodule(path.clone()),
            Node::Process { .. } => RowAnchor::Process(
                self.nodes[..index]
                    .iter()
                    .filter(|n| matches!(n, Node::Process { .. }))
                    .count(),
            ),
            Node::RevisionField { section, .. } => match section {
                Some(section) => RowAnchor::RevisionField(section.clone()),
                None => RowAnchor::Headers,
            },
            Node::MessageLine { .. } => RowAnchor::Message,
            Node::Empty => RowAnchor::Empty,
            // Scoped by its log commit where there is one, since a log
            // listing can show several commits' diffstats at once.
            Node::DiffStatFile { path, .. } => {
                RowAnchor::DiffStatFile(self.enclosing_log_commit_sha(index), path.clone())
            }
            // Content rows, reachable only by `move_line`. They have no
            // identity of their own and fall back to the clamp. The "Type
            // + to show more history" row is the same shape: it can
            // vanish outright once `+`/`-` changes whether the read is
            // still at its limit, so there is no identity worth chasing
            // across a rebuild.
            Node::DiffLine { .. }
            | Node::Output { .. }
            | Node::Spacer
            | Node::GraphLine { .. }
            | Node::HeaderLine { .. }
            | Node::LogLimitReached => return None,
        })
    }

    /// The hunk row at or above `index` - the row itself when it is a
    /// hunk, and otherwise the hunk whose body this line belongs to.
    ///
    /// Positional, like every other row question here. A diff line only
    /// ever sits under its own hunk heading, so the nearest hunk above is
    /// the one it belongs to.
    fn enclosing_hunk(&self, index: usize) -> Option<usize> {
        match self.nodes.get(index)? {
            Node::Hunk { .. } => Some(index),
            Node::DiffLine { .. } => self.nodes[..index]
                .iter()
                .rposition(|n| matches!(n, Node::Hunk { .. })),
            _ => None,
        }
    }

    /// Where point should go when the row it was on is gone, as an ordered
    /// list of candidates - magit's `magit-section-goto-successor--related-1`.
    ///
    /// Computed from the tree that is about to be *replaced*, because that
    /// is the only place the vanished row's siblings and parent still
    /// exist. Magit does the same: the function walks the old section
    /// object and looks each candidate up by ident in the new tree.
    ///
    /// The order is magit's: the section type's opposite, then the next
    /// sibling, then the previous, then the parent - and if the parent is
    /// gone too, the parent's own related row, recursively. Magit spells
    /// that last step `(or (get parent) (recurse parent))`; a flat list
    /// with the parent pushed ahead of its own candidates has the same
    /// effect, since the first one found wins.
    pub(super) fn related_anchors(&self, ctx: &Context, index: usize) -> Vec<RowAnchor> {
        let mut out = Vec::new();
        self.push_related(ctx, index, &mut out);
        out
    }

    fn push_related(&self, ctx: &Context, index: usize, out: &mut Vec<RowAnchor>) {
        if let Some(Node::SectionHeader { kind, .. }) = self.nodes.get(index)
            && let Some(swapped) = swapped_section(*kind)
        {
            out.push(RowAnchor::Section(swapped));
        }
        if let Some(scope) = self.sibling_scope(ctx, index) {
            let stops = self.sibling_stops(ctx, &scope);
            let next = stops.iter().find(|&&i| i > index).copied();
            let prev = stops.iter().rev().find(|&&i| i < index).copied();
            out.extend(next.and_then(|i| self.anchor_of(i)));
            out.extend(prev.and_then(|i| self.anchor_of(i)));
        }
        if let Some(parent) = self.parent_index(index) {
            out.extend(self.anchor_of(parent));
            self.push_related(ctx, parent, out);
        }
    }

    /// The row `anchor` names in the current node list, if it is still
    /// there. `Headers`/`Message` resolve to the *first* row of their
    /// block, which is where `navigable_stops` puts the one stop each of
    /// those sections gets.
    pub(super) fn find_anchor(&self, anchor: &RowAnchor) -> Option<usize> {
        (0..self.nodes.len()).find(|&i| self.anchor_of(i).as_ref() == Some(anchor))
    }

    fn select_anchor(&mut self, anchor: &RowAnchor) {
        if let Some(index) = self.find_anchor(anchor) {
            self.selected = Some(index);
        }
    }

    pub fn show_level(&mut self, ctx: &Context, level: u8) {
        // **A node at exactly `level` is folded; everything shallower is
        // unfolded; anything deeper is left alone.** That last clause is
        // magit's own rule - a level never touches a depth it does not
        // reach - and the first two are what
        // `magit-section-show-children-1` does as it recurses.
        //
        // Reproduces the status buffer's four levels exactly (1 headings,
        // 2 + files, 3 + hunk headings, 4 everything) without naming any
        // of them, which is what lets it serve every other buffer too.
        //
        // Walked over a *fully expanded* build rather than the rows on
        // screen: a level command has to reach nodes hidden behind a
        // folded ancestor, and those rows are not in the current list.
        // Swapping them in is safe because nothing observes the node list
        // between here and the rebuild below.
        let showing = std::mem::replace(
            &mut self.nodes,
            ctx.build(&crate::outline::FoldState::empty()),
        );
        let depths: Vec<u8> = (0..self.nodes.len()).map(|i| self.depth_of(i)).collect();
        for (index, depth) in depths.into_iter().enumerate() {
            match depth.cmp(&level) {
                std::cmp::Ordering::Less => self.set_folded(index, false),
                std::cmp::Ordering::Equal => self.set_folded(index, true),
                std::cmp::Ordering::Greater => {}
            }
        }
        self.nodes = showing;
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

    /// `magit-section-forward-sibling`'s third clause: with no next sibling
    /// it falls through to `magit-section-forward`, which climbs out. Traced
    /// against a live Magit 4.6.0 - the last hunk of a file lands on the
    /// next file, and the last file of a section lands on the next section.
    ///
    /// This replaced a test asserting the opposite, whose *name* read as a
    /// recorded decision rather than the bug it was pinning.
    #[test]
    fn move_sibling_from_the_last_hunk_falls_through_to_the_next_file() {
        let (mut o, snap) = outline();
        let hunks: Vec<usize> = o
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, Node::Hunk { .. }))
            .map(|(i, _)| i)
            .collect();
        // a.txt's second hunk - the last of its group, since the fixture
        // gives every file two.
        o.select(hunks[1]);
        o.move_sibling(&ctx(&snap), true);

        let Some(Node::File { path, .. }) = o.focused_node() else {
            panic!("it climbs out of the hunk group onto a file row")
        };
        assert_eq!(path, "b.txt", "the next file, not a no-op");
    }

    /// **Where the last file of a section goes depends on whether it is
    /// folded**, and reasoning got this wrong before a trace settled it.
    /// `magit-section-forward`'s first clause takes the current section's
    /// first *visible* child, so an expanded file descends into its own
    /// first hunk and only a collapsed one climbs out to the next section.
    /// Both readings dumped from a live Magit 4.6.0.
    #[test]
    fn move_sibling_from_an_expanded_last_file_descends_into_its_own_hunks() {
        let (mut o, snap) = outline();
        let last_file = o
            .nodes()
            .iter()
            .rposition(|n| matches!(n, Node::File { .. }))
            .expect("a file row");
        o.select(last_file);
        o.move_sibling(&ctx(&snap), true);

        assert!(
            matches!(o.focused_node(), Some(Node::Hunk { .. })),
            "an expanded file's own first hunk is the next visible section"
        );
        // Same trap as the diff-line case: the previous file's last hunk is
        // also a hunk, so the kind alone does not pin the direction.
        assert!(
            o.selected().is_some_and(|i| i > last_file),
            "and it is this file's own hunk, below it, not the previous file's"
        );
    }

    #[test]
    fn move_sibling_from_a_collapsed_last_file_falls_through_to_the_next_section() {
        let (mut o, snap) = outline();
        let last_file = o
            .nodes()
            .iter()
            .rposition(|n| matches!(n, Node::File { .. }))
            .expect("a file row");
        o.select(last_file);
        // Fold it away, so there is no child left to descend into - the
        // only condition under which Magit climbs out here.
        o.toggle(&ctx(&snap));
        o.move_sibling(&ctx(&snap), true);

        assert!(
            matches!(o.focused_node(), Some(Node::SectionHeader { .. })),
            "with its hunks hidden it climbs out to the next section's \
             heading, where it used to sit still"
        );
    }

    #[test]
    fn move_sibling_backward_falls_through_to_the_previous_section() {
        let (mut o, snap) = outline();
        let first_file = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { .. }))
            .expect("a file row");
        o.select(first_file);
        o.move_sibling(&ctx(&snap), false);

        assert!(
            matches!(o.focused_node(), Some(Node::SectionHeader { .. })),
            "`magit-section-backward-sibling` is symmetric - it falls \
             through to plain backward section motion"
        );
    }

    /// A diff line has no siblings of its own, and Magit resolves point
    /// there to the *hunk* it is inside (`magit-current-section`), so `M-n`
    /// steps to the next hunk rather than doing nothing. wagit reaches the
    /// same row by the same fall-through: a diff line is not a navigable
    /// stop, so plain section motion from it lands on the next hunk.
    #[test]
    fn move_sibling_from_a_diff_line_steps_to_the_next_hunk() {
        let (mut o, snap) = outline();
        let line = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::DiffLine { .. }))
            .expect("a diff line");
        o.select(line);
        o.move_sibling(&ctx(&snap), true);

        assert!(
            matches!(o.focused_node(), Some(Node::Hunk { .. })),
            "a diff line resolves to its hunk, whose next sibling is a hunk"
        );
        // The row *above* a diff line is a hunk too, so "landed on a hunk"
        // alone survives a mutation that moves backward instead - checked,
        // and it did.
        assert!(
            o.selected().is_some_and(|i| i > line),
            "and it moved forward to reach it"
        );
    }

    #[test]
    fn move_sibling_at_the_end_of_the_buffer_is_still_a_no_op() {
        let (mut o, snap) = outline();
        let last = o.nodes().len() - 1;
        o.select(last);
        o.move_sibling(&ctx(&snap), true);
        assert_eq!(
            o.selected(),
            Some(last),
            "falling through still stops at the buffer's end rather than wrapping"
        );
    }

    /// **Point survives a rebuild by identity, not by row number.** Magit
    /// records the section point was in and finds *that* section again
    /// after a refresh (`magit-section-goto-successor--same`, keyed on
    /// `magit-section-ident`); the absolute position is never what is
    /// restored. wagit kept the raw index and clamped it, so anything that
    /// changed how many rows there are - a refresh, a fold elsewhere, a
    /// background job finishing - left point on whatever row had inherited
    /// that number.
    #[test]
    fn a_rebuild_keeps_point_on_the_row_it_was_on() {
        let (mut o, snap) = outline();
        // `b.txt`, deliberately *not* the last row: with the target at the
        // end of the buffer a clamp lands on it by accident and the test
        // passes without any of this working. Checked - the first cut used
        // the commit row and did exactly that.
        let target = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { path, .. } if path == "b.txt"))
            .expect("a row for b.txt");
        o.select(target);

        // Folding the file *above* it away removes that file's hunks, so
        // every row from here down shifts up.
        o.fold
            .collapsed_files
            .insert((Some(SectionKind::Unstaged), "a.txt".to_string()));
        o.rebuild(&ctx(&snap));

        match o.focused_node() {
            Some(Node::File { path, .. }) => {
                assert_eq!(path, "b.txt", "point is still on the same file")
            }
            other => panic!("point left the row it was on: {other:?}"),
        }
        assert_ne!(
            o.selected(),
            Some(target),
            "and the row really did move - otherwise this passes for the \
             wrong reason"
        );
    }

    /// **`S-TAB` counts a folded hunk.** Its test is "is anything folded",
    /// and with only a hunk folded it answered no and *closed* the buffer -
    /// the opposite of what the key is for. Magit counts it:
    /// `magit-section-hidden-body` recurses over descendants, so a hidden
    /// hunk makes the buffer count as partly folded.
    #[test]
    fn toggle_all_opens_a_buffer_whose_only_fold_is_a_hunk() {
        let (mut o, snap) = outline();
        let hunk = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { .. }))
            .expect("a hunk row");
        let full = o.nodes().len();
        o.select(hunk);
        o.toggle(&ctx(&snap));
        assert!(
            o.nodes().len() < full,
            "one hunk is folded and nothing else"
        );

        o.toggle_all(&ctx(&snap));

        assert_eq!(
            o.nodes().len(),
            full,
            "it opened the buffer rather than closing it"
        );
    }

    /// And the opening step clears hunk folds, or a close-then-open cycle
    /// leaves one folded behind a buffer claiming to be fully open. Magit's
    /// show step is `magit-section-show-children` on the root, which
    /// unhides recursively.
    #[test]
    fn toggle_all_opening_clears_a_hunk_fold_too() {
        let (mut o, snap) = outline();
        let full = o.nodes().len();
        let hunk = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { .. }))
            .expect("a hunk row");
        o.select(hunk);
        o.toggle(&ctx(&snap));

        // Close everything, then open everything.
        o.toggle_all(&ctx(&snap));
        o.toggle_all(&ctx(&snap));
        o.toggle_all(&ctx(&snap));

        assert_eq!(
            o.nodes().len(),
            full,
            "nothing is left folded, the hunk included"
        );
    }

    /// **`TAB` on a hunk folds its body away.** Magit does: a hunk section
    /// reports `children: 0  content: t` in a live dump, and
    /// `magit-section-toggle` on one sets `hidden`. A *commit* row is a
    /// leaf with **no** content, which is why `TAB` there really is inert -
    /// conflating the two is what left this unimplemented, recorded as
    /// though it were parity.
    #[test]
    fn tab_on_a_hunk_folds_its_body_away() {
        let (mut o, snap) = outline();
        let hunk = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { .. }))
            .expect("a hunk row");
        let lines_of = |o: &Outline, at: usize| {
            o.nodes()[at + 1..]
                .iter()
                .take_while(|n| matches!(n, Node::DiffLine { .. }))
                .count()
        };
        assert!(lines_of(&o, hunk) > 0, "it starts open");

        o.select(hunk);
        o.toggle(&ctx(&snap));

        let now = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { .. }))
            .expect("the hunk row survives, only its body goes");
        assert_eq!(lines_of(&o, now), 0, "its lines are gone");

        o.toggle(&ctx(&snap));
        let back = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { .. }))
            .expect("a hunk row");
        assert!(lines_of(&o, back) > 0, "and come back");
    }

    /// `TAB` on a diff *line* folds the hunk that line is inside. Magit
    /// resolves point there to the hunk (`magit-current-section`) - the
    /// same resolution `^` already honours - and a live dump confirms the
    /// toggle hides it.
    #[test]
    fn tab_on_a_diff_line_folds_the_hunk_it_is_inside() {
        let (mut o, snap) = outline();
        let line = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::DiffLine { .. }))
            .expect("a diff line");
        o.select(line);
        o.toggle(&ctx(&snap));

        let hunk = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { .. }))
            .expect("a hunk row");
        assert!(
            !matches!(o.nodes().get(hunk + 1), Some(Node::DiffLine { .. })),
            "the hunk that line belonged to is folded"
        );
    }

    /// The fold key carries the section, as a file's does, so the same
    /// path in two sections folds independently. Magit's two file sections
    /// are distinct objects with independent `hidden` slots, and a hunk
    /// under each is likewise distinct.
    #[test]
    fn the_same_hunk_in_two_sections_folds_independently() {
        use crate::outline::fixture::{file_with_hunks, snapshot_of};
        let snap = snapshot_of(
            vec![],
            vec![file_with_hunks("a.txt", 1)],
            vec![file_with_hunks("a.txt", 1)],
        );
        let mut o = Outline::new(&snap);

        let hunks: Vec<usize> = o
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, Node::Hunk { .. }))
            .map(|(i, _)| i)
            .collect();
        assert_eq!(hunks.len(), 2, "the same path under both sections");

        o.select(hunks[0]);
        o.toggle(&ctx(&snap));

        let still_open = o
            .nodes()
            .iter()
            .enumerate()
            .filter(|(i, n)| {
                matches!(n, Node::Hunk { .. })
                    && matches!(o.nodes().get(i + 1), Some(Node::DiffLine { .. }))
            })
            .count();
        assert_eq!(
            still_open, 1,
            "folding one section's copy leaves the other open"
        );
    }

    /// **The type swap: staging everything leaves point on the Unstaged
    /// heading**, not adrift. Magit tries this before siblings -
    /// `magit-section-goto-successor--related-1`'s first clause maps
    /// `staged` to `unstaged` and back.
    ///
    /// **Only that pair, and the dump is why.** The same clause also maps
    /// `unpushed` to `unpulled`, but looks its target up as `((,type)
    /// (status))` - an ident with *no* value - while a real unpushed
    /// section's ident is `(unpushed . "@{upstream}..")`. Those two arms
    /// therefore never match anything in magit either, so reproducing them
    /// would be inventing behaviour rather than porting it. The
    /// `unstaged`/`staged` idents really are `((unstaged) (status))` and
    /// `((staged) (status))`, value nil, which is what makes this pair the
    /// live half.
    #[test]
    fn staging_the_last_unstaged_file_lands_on_the_unstaged_heading() {
        use crate::outline::fixture::{file_with_hunks, snapshot_of, untracked};
        let before = snapshot_of(
            vec![untracked("u1.txt"), untracked("u2.txt")],
            vec![file_with_hunks("a.txt", 1)],
            vec![],
        );
        let after = snapshot_of(
            vec![untracked("u1.txt")],
            vec![],
            vec![file_with_hunks("a.txt", 1)],
        );

        let mut o = Outline::new(&before);
        let header = o
            .nodes()
            .iter()
            .position(|n| {
                matches!(
                    n,
                    Node::SectionHeader {
                        kind: SectionKind::Unstaged,
                        ..
                    }
                )
            })
            .expect("an Unstaged heading");
        o.select(header);

        o.rebuild(&ctx(&after));

        assert!(
            matches!(
                o.focused_node(),
                Some(Node::SectionHeader {
                    kind: SectionKind::Staged,
                    ..
                })
            ),
            "the section it swapped into is where magit puts point"
        );
    }

    /// Step 2: the vanished row's next sibling, looked up in the new tree.
    #[test]
    fn a_vanished_row_lands_on_its_next_sibling() {
        use crate::outline::fixture::{file_with_hunks, snapshot_of, untracked};
        let before = snapshot_of(
            vec![untracked("u1.txt"), untracked("u2.txt")],
            vec![file_with_hunks("a.txt", 1), file_with_hunks("b.txt", 1)],
            vec![],
        );
        let after = snapshot_of(
            vec![untracked("u1.txt")],
            vec![file_with_hunks("b.txt", 1)],
            vec![],
        );

        let mut o = Outline::new(&before);
        let a = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { path, .. } if path == "a.txt"))
            .expect("a.txt");
        o.select(a);

        o.rebuild(&ctx(&after));

        assert!(
            matches!(o.focused_node(), Some(Node::File { path, .. }) if path == "b.txt"),
            "a.txt is gone, so its next sibling takes point"
        );
    }

    /// Step 3: with no next sibling, the previous one.
    #[test]
    fn a_vanished_last_row_lands_on_its_previous_sibling() {
        use crate::outline::fixture::{file_with_hunks, snapshot_of, untracked};
        let before = snapshot_of(
            vec![untracked("u1.txt"), untracked("u2.txt")],
            vec![file_with_hunks("a.txt", 1), file_with_hunks("b.txt", 1)],
            vec![],
        );
        let after = snapshot_of(
            vec![untracked("u1.txt")],
            vec![file_with_hunks("a.txt", 1)],
            vec![],
        );

        let mut o = Outline::new(&before);
        let b = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::File { path, .. } if path == "b.txt"))
            .expect("b.txt");
        o.select(b);

        o.rebuild(&ctx(&after));

        assert!(
            matches!(o.focused_node(), Some(Node::File { path, .. }) if path == "a.txt"),
            "no next sibling, so the previous one takes point"
        );
    }

    /// Step 4: the parent, and when the parent is gone too, the parent's
    /// own related row. This is the case the live trace walked - point on
    /// a hunk of `a.txt`, `a.txt` staged away, and magit lands on `b.txt`:
    /// the hunk's siblings are gone, its parent is gone, and the recursion
    /// finds the parent's next sibling.
    #[test]
    fn a_vanished_hunk_recurses_through_its_missing_file() {
        use crate::outline::fixture::{file_with_hunks, snapshot_of, untracked};
        let before = snapshot_of(
            vec![untracked("u1.txt"), untracked("u2.txt")],
            vec![file_with_hunks("a.txt", 1), file_with_hunks("b.txt", 1)],
            vec![],
        );
        let after = snapshot_of(
            vec![untracked("u1.txt")],
            vec![file_with_hunks("b.txt", 1)],
            vec![],
        );

        let mut o = Outline::new(&before);
        let hunk = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { path, .. } if path == "a.txt"))
            .expect("a hunk of a.txt");
        o.select(hunk);

        o.rebuild(&ctx(&after));

        assert!(
            matches!(o.focused_node(), Some(Node::File { path, .. }) if path == "b.txt"),
            "the hunk, its siblings and its file are all gone, so the \
             recursion lands on the file's next sibling"
        );
    }

    /// The fallback when the row point was on is gone. Landing where magit
    /// lands in that case is #137; until then it clamps, which must at
    /// least stay in range rather than panicking or selecting nothing.
    #[test]
    fn a_rebuild_falls_back_to_a_clamp_when_the_row_is_gone() {
        let (mut o, snap) = outline();
        let hunk = o
            .nodes()
            .iter()
            .position(|n| matches!(n, Node::Hunk { .. }))
            .expect("a hunk row");
        o.select(hunk);

        // Fold that hunk's own file away: the row point is on stops
        // existing entirely.
        let path = match &o.nodes()[hunk] {
            Node::Hunk { path, .. } => path.clone(),
            _ => unreachable!(),
        };
        o.fold
            .collapsed_files
            .insert((Some(SectionKind::Unstaged), path));
        o.rebuild(&ctx(&snap));

        let selected = o.selected().expect("something is still selected");
        assert!(
            selected < o.nodes().len(),
            "the clamp keeps point inside the buffer"
        );
    }

    /// A hunk is anchored by its ranges rather than its ordinal (#135), so
    /// folding an *earlier* hunk's file away - which renumbers nothing but
    /// moves every later row up - still finds the same hunk.
    #[test]
    fn a_hunk_keeps_point_across_a_rebuild_that_moves_it() {
        let (mut o, snap) = outline();
        let hunks: Vec<usize> = o
            .nodes()
            .iter()
            .enumerate()
            .filter(|(_, n)| matches!(n, Node::Hunk { .. }))
            .map(|(i, _)| i)
            .collect();
        // A hunk of the *second* file, so folding the first moves it.
        let target = *hunks.last().expect("a hunk row");
        let ranges = match &o.nodes()[target] {
            Node::Hunk { ranges, .. } => *ranges,
            _ => unreachable!(),
        };
        o.select(target);

        o.fold
            .collapsed_files
            .insert((Some(SectionKind::Unstaged), "a.txt".to_string()));
        o.rebuild(&ctx(&snap));

        match o.focused_node() {
            Some(Node::Hunk { ranges: now, .. }) => assert_eq!(
                *now, ranges,
                "the same hunk, found by its ranges rather than its position"
            ),
            other => panic!("point left the hunk it was on: {other:?}"),
        }
        assert_ne!(o.selected(), Some(target), "and it really did move");
    }

    #[test]
    fn move_sibling_at_the_start_of_the_buffer_is_still_a_no_op() {
        let (mut o, snap) = outline();
        o.select(0);
        o.move_sibling(&ctx(&snap), false);
        assert_eq!(
            o.selected(),
            Some(0),
            "and symmetrically at the start - `move_prev` has nowhere to go, \
             so the fall-through leaves point where it was"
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

    /// **Level 3 shows every hunk *heading* with every body hidden**, and
    /// level 4 expands them - they are not the same buffer, though wagit
    /// produced the same one for both until #139. Dumped from Magit 4.6.0:
    ///
    /// ```text
    /// ===== M-3 =====            ===== M-4 =====
    ///   modified   a.txt           modified   a.txt
    ///   @@ -1,4 +1,4 @@            @@ -1,4 +1,4 @@
    ///   @@ -12,4 +12,4 @@ a11      -a1
    ///                              +A1 ...
    /// ```
    ///
    /// This is the survey state the whole effort is for: one keypress
    /// reduces a long diff to its `@@` lines, `n` walks them, `TAB` opens
    /// the one you want.
    #[test]
    fn show_level_3_shows_hunk_headings_with_their_bodies_hidden() {
        let (mut o, snap) = outline();
        o.show_level(&ctx(&snap), 1); // fold first, so level 3 has work to do
        o.show_level(&ctx(&snap), 3);

        assert!(
            o.nodes().iter().any(|n| matches!(n, Node::File { .. })),
            "files are listed"
        );
        assert!(
            o.nodes().iter().any(|n| matches!(n, Node::Hunk { .. })),
            "and so are their hunk headings"
        );
        assert!(
            !o.nodes().iter().any(|n| matches!(n, Node::DiffLine { .. })),
            "but no hunk body is on screen"
        );
    }

    #[test]
    fn show_level_4_expands_what_level_3_left_folded() {
        let (mut o, snap) = outline();
        let full = o.nodes().len();

        o.show_level(&ctx(&snap), 3);
        let at_three = o.nodes().len();
        o.show_level(&ctx(&snap), 4);

        assert!(at_three < full, "level 3 hid the bodies");
        assert_eq!(o.nodes().len(), full, "level 4 brings them back");
        assert!(
            o.nodes().iter().any(|n| matches!(n, Node::DiffLine { .. })),
            "the bodies really are on screen again"
        );
    }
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

    // ---- `1`-`4`, the positional siblings of `M-1`-`M-4` --------------

    /// Two sections that both have foldable content, which the shared
    /// fixture does not: the whole point of the plain keys is that one
    /// section folds and its siblings do not, and a buffer with only one
    /// foldable section cannot tell that from folding everything.
    fn two_sections() -> (Outline, wagit_domain::types::RepoSnapshot) {
        let mut snap = snapshot();
        snap.staged = vec![crate::outline::fixture::file_with_hunks("c.txt", 2)];
        let outline = Outline::new(&snap);
        (outline, snap)
    }

    fn hunks_under(o: &Outline, want: SectionKind) -> usize {
        let mut section = None;
        let mut count = 0;
        for node in o.nodes() {
            match node {
                Node::SectionHeader { kind, .. } => section = Some(*kind),
                Node::Hunk { .. } if section == Some(want) => count += 1,
                _ => {}
            }
        }
        count
    }

    fn select_first(o: &mut Outline, want: SectionKind, pick: fn(&Node) -> bool) {
        let mut section = None;
        let index = o
            .nodes()
            .iter()
            .enumerate()
            .find(|(_, node)| {
                if let Node::SectionHeader { kind, .. } = node {
                    section = Some(*kind);
                }
                section == Some(want) && pick(node)
            })
            .map(|(i, _)| i)
            .expect("a matching row");
        o.select(index);
    }

    /// The defining difference from `M-1`: point's own section collapses
    /// and every sibling is left exactly as it was.
    #[test]
    fn show_level_at_1_collapses_only_the_section_point_is_in() {
        let (mut o, snap) = two_sections();
        select_first(&mut o, SectionKind::Unstaged, |n| {
            matches!(n, Node::Hunk { .. })
        });

        o.show_level_at(&ctx(&snap), 1);

        assert_eq!(
            hunks_under(&o, SectionKind::Unstaged),
            0,
            "the section point was in is shut"
        );
        assert_eq!(
            hunks_under(&o, SectionKind::Staged),
            2,
            "and its sibling is untouched - `M-1` would have shut this too"
        );
    }

    /// `magit-section-show-level` ends in `magit-section-goto`. Without it
    /// the cursor would be stranded on a row the fold just removed.
    ///
    /// Deliberately started from a **diff line**, the deepest row there
    /// is: magit's hunk body is diff-line text rather than a child
    /// section, so a diff line's current section is its hunk (depth 3),
    /// not a level of its own. A first cut let this test settle on
    /// whichever of hunk-or-diff-line came first - always the hunk - and
    /// a mutation giving diff lines their own depth survived the whole
    /// suite as a result.
    #[test]
    fn show_level_at_1_from_a_diff_line_shuts_its_section_and_moves_point() {
        let (mut o, snap) = two_sections();
        select_first(&mut o, SectionKind::Unstaged, |n| {
            matches!(n, Node::DiffLine { .. })
        });

        o.show_level_at(&ctx(&snap), 1);

        assert_eq!(
            hunks_under(&o, SectionKind::Unstaged),
            0,
            "the walk reached the section header from three levels down"
        );
        assert!(
            matches!(
                o.focused_node(),
                Some(Node::SectionHeader {
                    kind: SectionKind::Unstaged,
                    ..
                })
            ),
            "point follows the section it acted on, got {:?}",
            o.focused_node()
        );
    }

    /// Point shallower than the level expands downward instead of hiding:
    /// `show-children` with `depth 0` unhides the files and re-hides their
    /// bodies.
    #[test]
    fn show_level_at_2_from_a_header_shows_files_with_their_hunks_folded() {
        let (mut o, snap) = two_sections();
        o.show_level_at(&ctx(&snap), 1); // shut Unstaged first
        select_first(&mut o, SectionKind::Unstaged, |n| {
            matches!(n, Node::SectionHeader { .. })
        });

        o.show_level_at(&ctx(&snap), 2);

        let files = o
            .nodes()
            .iter()
            .filter(|n| matches!(n, Node::File { .. }))
            .count();
        assert!(files >= 2, "the section's files are back: {files}");
        assert_eq!(
            hunks_under(&o, SectionKind::Unstaged),
            0,
            "but their hunks stay folded at level 2"
        );
        assert_eq!(
            hunks_under(&o, SectionKind::Staged),
            2,
            "and the sibling section is still untouched"
        );
    }

    /// At level 2 point's own *file* is the thing at that depth, so only
    /// that file folds - the file beside it in the same section does not.
    #[test]
    fn show_level_at_2_from_a_file_folds_that_file_alone() {
        let (mut o, snap) = two_sections();
        select_first(&mut o, SectionKind::Unstaged, |n| {
            matches!(n, Node::File { .. })
        });

        o.show_level_at(&ctx(&snap), 2);

        assert_eq!(
            hunks_under(&o, SectionKind::Unstaged),
            2,
            "a.txt's two hunks are gone, b.txt's two remain"
        );
    }

    /// **The positional levels split at 3 too**, the same way `M-3`/`M-4`
    /// do: both reopen the section's hunk *headings*, and only level 4
    /// shows their bodies. This test's name used to say the two were
    /// identical, on the claim that wagit's tree had nothing below a hunk
    /// to distinguish them at - which #138 falsified.
    #[test]
    fn show_level_at_3_shows_hunk_headings_and_4_shows_their_bodies() {
        for level in [3, 4] {
            let (mut o, snap) = two_sections();
            o.show_level_at(&ctx(&snap), 1);
            select_first(&mut o, SectionKind::Unstaged, |n| {
                matches!(n, Node::SectionHeader { .. })
            });

            o.show_level_at(&ctx(&snap), level);

            assert_eq!(
                hunks_under(&o, SectionKind::Unstaged),
                4,
                "level {level} reopens both files' hunk headings"
            );
            // Scoped to the section point is in: `show_level_at` touches
            // that branch alone, so the *other* section's bodies are still
            // on screen and counting the whole buffer proves nothing.
            let mut section = None;
            let mut bodies = 0;
            for node in o.nodes() {
                match node {
                    Node::SectionHeader { kind, .. } => section = Some(*kind),
                    Node::DiffLine { .. } if section == Some(SectionKind::Unstaged) => bodies += 1,
                    _ => {}
                }
            }
            if level == 3 {
                assert_eq!(bodies, 0, "level 3 leaves every body hidden");
            } else {
                assert!(bodies > 0, "level 4 shows them");
            }
        }
    }

    // ---- the region (#125) ----

    /// Two unstaged files, two staged, so a span can cross the boundary.
    fn regionable() -> wagit_domain::types::RepoSnapshot {
        use crate::outline::fixture::{file_with_hunks, snapshot_of};
        snapshot_of(
            Vec::new(),
            vec![
                file_with_hunks("a.txt", 1),
                file_with_hunks("b.txt", 1),
                file_with_hunks("c.txt", 1),
            ],
            vec![file_with_hunks("d.txt", 1), file_with_hunks("e.txt", 1)],
        )
    }

    /// The row index of a `File` row by path - hardcoding numbers here
    /// would make every test in this block hostage to the builder's
    /// spacing.
    fn file_row(o: &Outline, path: &str) -> usize {
        o.nodes()
            .iter()
            .position(|n| matches!(n, Node::File { path: p, .. } if p == path))
            .unwrap_or_else(|| panic!("no file row for {path}"))
    }

    fn paths(o: &Outline, rows: &[usize]) -> Vec<String> {
        rows.iter()
            .map(|&i| match &o.nodes()[i] {
                Node::File { path, .. } => path.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    /// Dumped from Magit 4.6.0: a region from `a.txt`'s heading to
    /// `b.txt`'s returns `(file:a.txt file:b.txt)`.
    #[test]
    fn a_region_over_two_file_rows_selects_both() {
        let snap = regionable();
        let mut o = Outline::new(&snap);
        o.select(file_row(&o, "a.txt"));
        o.set_mark();
        o.select(file_row(&o, "b.txt"));

        let rows = o.region().expect("a valid two-row selection");
        assert_eq!(paths(&o, &rows), vec!["a.txt", "b.txt"]);
    }

    /// `a.txt` -> `c.txt` returns **three** sections: magit collects the
    /// inclusive run of siblings, filling in the one in between, and the
    /// hunks belonging to each are not sections of this group.
    #[test]
    fn a_region_fills_in_the_siblings_between_its_ends() {
        let snap = regionable();
        let mut o = Outline::new(&snap);
        o.select(file_row(&o, "a.txt"));
        o.set_mark();
        o.select(file_row(&o, "c.txt"));

        let rows = o.region().expect("a valid selection");
        assert_eq!(paths(&o, &rows), vec!["a.txt", "b.txt", "c.txt"]);
    }

    /// **The refusal that separates magit's region from a marked set.**
    /// `c.txt` (Unstaged) to `d.txt` (Staged) is refused - dumped as NIL -
    /// even though both rows are the same *kind*. The rule is a shared
    /// parent, not a shared type.
    #[test]
    fn a_region_across_a_section_boundary_is_refused() {
        let snap = regionable();
        let mut o = Outline::new(&snap);
        o.select(file_row(&o, "c.txt"));
        o.set_mark();
        o.select(file_row(&o, "d.txt"));

        assert_eq!(
            o.region(),
            None,
            "same kind, different parent - magit returns NIL here"
        );
    }

    /// **The refusal the length check cannot make**, and the reason the
    /// explicit scope comparison earns its place.
    ///
    /// `c.txt` -> `d.txt` is refused by the run coming out one row long,
    /// so it passes with the comparison deleted - a surviving mutation
    /// caught that. `a.txt` -> `d.txt` does not: the Unstaged run between
    /// them is three rows, so without the comparison this returns
    /// `[a, b, c]` where magit returns **NIL**. Probed on that exact span
    /// rather than assumed.
    #[test]
    fn a_region_reaching_past_the_last_sibling_is_refused() {
        let snap = regionable();
        let mut o = Outline::new(&snap);
        o.select(file_row(&o, "a.txt"));
        o.set_mark();
        o.select(file_row(&o, "d.txt"));

        assert_eq!(
            o.region(),
            None,
            "the end is not a sibling of the start, so there is no selection \
             at all - not the part of the run that happens to match"
        );
    }

    /// `magit-region-values nil t` passes MULTIPLE, which refuses a region
    /// beginning and ending in one section. Measured: a one-row region and
    /// no region at all produce byte-identical git invocations.
    #[test]
    fn a_region_of_one_section_is_not_a_selection() {
        let snap = regionable();
        let mut o = Outline::new(&snap);
        let a = file_row(&o, "a.txt");
        o.select(a);
        o.set_mark();

        assert_eq!(o.region(), None, "mark and point on one row");

        // ...and neither is point inside that row's own hunk: a child is
        // not a sibling, which magit refuses too.
        o.select(a + 1);
        assert_eq!(o.region(), None, "a hunk is a child, not a sibling");
    }

    /// Direction-independent, and reported in row order - magit derives the
    /// run from `region-beginning`/`region-end`, not from which end the
    /// mark is on.
    #[test]
    fn a_region_is_the_same_whichever_end_the_mark_is_on() {
        let snap = regionable();
        let mut o = Outline::new(&snap);
        o.select(file_row(&o, "c.txt"));
        o.set_mark();
        o.select(file_row(&o, "a.txt"));

        let rows = o.region().expect("a valid selection");
        assert_eq!(paths(&o, &rows), vec!["a.txt", "b.txt", "c.txt"]);
    }

    /// With no mark there is no region, which is what makes every command
    /// fall back to the row at point.
    #[test]
    fn there_is_no_region_without_a_mark() {
        let snap = regionable();
        let mut o = Outline::new(&snap);
        o.select(file_row(&o, "a.txt"));
        assert_eq!(o.region(), None);
    }
}
