//! Line-level diffing between two texts, producing wagit's `Hunk`/
//! `DiffLine` model - used by `status` to attach hunks to unstaged and
//! staged file entries once it has resolved the two sides' content
//! (worktree/index blob for unstaged, index/HEAD blob for staged).
//!
//! Deliberately independent of gix's own `blob-diff` resource-cache
//! machinery (textconv/external-diff drivers): none of that applies here,
//! we always have two known in-memory buffers already. `imara_diff`'s
//! `Diff::unified_diff` renders git's own hunk text format directly, which
//! is then parsed into `Hunk`/`DiffLine` - the same two-step shape as
//! Python's `parse_diff`, just per-pair-of-buffers instead of per whole
//! `git diff` text blob.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use imara_diff::{Algorithm, Diff, InternedInput, Interner};

use wagit_domain::types::{DiffArgs, DiffLine, Hunk, Whitespace};

/// One line, compared by a normalised form and printed as written.
///
/// That split is the whole of `-w`/`-b`: git decides whether two lines
/// *differ* with whitespace folded away, and then prints them unfolded.
/// Interning keyed on the normalised form gives both at once - two lines
/// differing only in whitespace share a token, and the token carries a
/// real line's text.
#[derive(Clone, Copy)]
struct Line<'a> {
    text: &'a str,
    mode: Whitespace,
}

impl<'a> Line<'a> {
    /// What equality and hashing actually compare. `Cow` because
    /// `Significant` - the overwhelmingly common case - needs no
    /// allocation at all.
    fn key(&self) -> Cow<'a, str> {
        match self.mode {
            Whitespace::Significant => Cow::Borrowed(self.text),
            Whitespace::IgnoreAll => {
                Cow::Owned(self.text.chars().filter(|c| !c.is_whitespace()).collect())
            }
            // Trailing whitespace goes, and every remaining run collapses
            // to one space - so `"a  b"` and `"a	b"` match while `"ab"`
            // still does not.
            Whitespace::IgnoreChange => {
                let trimmed = self.text.trim_end();
                let mut out = String::with_capacity(trimmed.len());
                let mut in_space = false;
                for c in trimmed.chars() {
                    if c.is_whitespace() {
                        in_space = true;
                    } else {
                        if in_space {
                            out.push(' ');
                            in_space = false;
                        }
                        out.push(c);
                    }
                }
                if in_space {
                    out.push(' ');
                }
                Cow::Owned(out)
            }
        }
    }
}

impl Hash for Line<'_> {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl PartialEq for Line<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for Line<'_> {}

/// `postprocess_lines` scores a line's indentation to decide where to
/// slide a hunk boundary, and reads it through `AsRef<[u8]>`. It gets the
/// *stored* text, which is the line as written - the same thing it would
/// see without `-w`.
impl AsRef<[u8]> for Line<'_> {
    fn as_ref(&self) -> &[u8] {
        self.text.as_bytes()
    }
}

/// Where one group of changes sits in the two texts, with its context
/// already clamped to the files' ends.
struct Span {
    before: std::ops::Range<usize>,
    after: std::ops::Range<usize>,
}

/// Which sides end without a final newline - the fact git spells
/// `\ No newline at end of file`.
///
/// It is read off the *texts*, not off the diff: a line's own text cannot
/// answer it once `-w` is in play, where the interner may hand a token
/// the first-seen spelling of a line that differs only in whitespace. The
/// two sides are independent - adding the missing newline marks the old
/// side alone.
#[derive(Clone, Copy)]
struct Unterminated {
    old: bool,
    new: bool,
}

impl Unterminated {
    /// An *empty* side reports `true` here, and deliberately needs no
    /// guard for it: it contributes no line to any hunk - not even a
    /// context line, which by definition exists on both sides - so
    /// `mark_unterminated` finds nothing to attach a marker to and emits
    /// none, which is what git does. An explicit `!text.is_empty()` test
    /// was written first and then removed: no mutation could tell it from
    /// its absence, which is the definition of a branch that isn't there.
    fn of(old: &str, new: &str) -> Self {
        let unterminated = |text: &str| !text.ends_with('\n');
        Self {
            old: unterminated(old),
            new: unterminated(new),
        }
    }
}

/// Puts the marker after the last line of each side that lacks a final
/// newline, which is where git puts it - after the last `-` for the old
/// side and after the last `+` for the new one, or once after the trailing
/// context line when that single line is the last of both.
///
/// **A trailing context row speaks for the new side, not for both**, and
/// that is checked against a real `git diff -w`, not inferred: with the
/// old side unterminated and the new side ending in a newline, git prints
/// *no* marker after the shared context line; with the states swapped it
/// prints one. So the old side's marker is kept only when it lands on a
/// `Del` row of its own - a context row is left to the new side's rule,
/// which fires exactly when git's does.
///
/// Under the default whitespace mode this distinction cannot arise: a
/// context row's token carries its own terminator, so a shared last line
/// means both sides end the same way and the two rules agree. `-w`/`-b`
/// fold `"c"` and `"c\n"` into one token, and there the sides genuinely
/// differ - a first cut marked such a row from the old side and produced
/// a patch `git apply` accepts *silently*, dropping the trailing newline
/// the new side really has. That is the same silent corruption this
/// marker exists to prevent, arriving by the other door.
///
/// Both positions are collected before either insertion, since inserting
/// shifts every index after it; deduplicating is what turns the
/// shared-context case into one marker rather than two.
fn mark_unterminated(lines: &mut Vec<DiffLine>, old: bool, new: bool) {
    let last = |wanted: fn(&DiffLine) -> bool| lines.iter().rposition(wanted);
    let old_side = old
        .then(|| last(|line| matches!(line, DiffLine::Del { .. } | DiffLine::Context { .. })))
        .flatten()
        .filter(|&at| matches!(lines[at], DiffLine::Del { .. }));
    let new_side = new
        .then(|| last(|line| matches!(line, DiffLine::Add { .. } | DiffLine::Context { .. })))
        .flatten();

    let mut at: Vec<usize> = [old_side, new_side].into_iter().flatten().collect();
    at.sort_unstable();
    at.dedup();
    for index in at.into_iter().rev() {
        lines.insert(index + 1, DiffLine::NoNewline);
    }
}

/// `args.context` is magit's `-U`, the number of unchanged lines kept
/// either side of a change. Git's own default is 3, and it is a *buffer*
/// argument: the status buffer's sections and a diff buffer keep separate
/// sets (`magit-diff-section-arguments` against `magit-diff-arguments`),
/// so this is a parameter rather than a constant here.
///
/// **The after side is interned first, and that is not arbitrary.** The
/// interner keeps whichever line it saw first as a token's text, and git
/// prints the *new* version of a line that differs only in whitespace -
/// checked against `git diff -w`, which shows the new indentation on a
/// context line. Interning `before` first would show the old one.
pub fn hunks_from_texts(old: &str, new: &str, args: &DiffArgs) -> Vec<Hunk> {
    let line = |text| Line {
        text,
        mode: args.whitespace,
    };
    // Built by hand rather than with `default()`: that derive demands
    // `Line: Default`, which a borrowed line cannot be.
    let mut input: InternedInput<Line> = InternedInput {
        before: Vec::new(),
        after: Vec::new(),
        interner: Interner::new(0),
    };
    input.update_after(imara_diff::sources::lines(new).map(line));
    input.update_before(imara_diff::sources::lines(old).map(line));

    let mut diff = Diff::compute(Algorithm::Histogram, &input);
    diff.postprocess_lines(&input);

    let unterminated = Unterminated::of(old, new);
    grouped(&diff, args.context)
        .into_iter()
        .map(|(span, changes)| build_hunk(&input, span, &changes, unterminated))
        .collect()
}

/// Groups imara's per-change ranges into the blocks git renders as one
/// `@@` hunk: two changes share a hunk when at most `2 * context`
/// unchanged lines separate them, since their contexts would otherwise
/// overlap or touch.
///
/// wagit walks the changes itself rather than rendering imara's unified
/// diff and parsing it back. That used to be the shape here, and it
/// carried imara 0.2.0's own off-by-one: `UnifiedDiff`'s `Display` starts
/// its cursor at 0 while seeding the header's start at
/// `first.start - context`, so a first change beginning in
/// `(context, 2 * context]` got a header naming a line the content did not
/// start at - and wagit's line-number gutter showed every row in that hunk
/// off by one. Building the rows directly is both correct and one pass
/// fewer.
fn grouped(diff: &Diff, context: u32) -> Vec<(Span, Vec<imara_diff::Hunk>)> {
    let mut out: Vec<(Span, Vec<imara_diff::Hunk>)> = Vec::new();
    let mut current: Vec<imara_diff::Hunk> = Vec::new();
    for change in diff.hunks() {
        let joins = current.last().is_none_or(|prev: &imara_diff::Hunk| {
            change.before.start - prev.before.end <= 2 * context
        });
        if !joins {
            out.push((span_of(&current, context), std::mem::take(&mut current)));
        }
        current.push(change);
    }
    if !current.is_empty() {
        out.push((span_of(&current, context), current));
    }
    out
}

/// The context-padded extent of one group. Clamping to the file's end is
/// left to `build_hunk`, which is where the token counts are known.
fn span_of(group: &[imara_diff::Hunk], context: u32) -> Span {
    let first = group.first().expect("a group is never empty");
    let last = group.last().expect("a group is never empty");
    Span {
        before: first.before.start.saturating_sub(context) as usize
            ..(last.before.end + context) as usize,
        after: first.after.start.saturating_sub(context) as usize
            ..(last.after.end + context) as usize,
    }
}

fn build_hunk(
    input: &InternedInput<Line>,
    span: Span,
    changes: &[imara_diff::Hunk],
    unterminated: Unterminated,
) -> Hunk {
    let before_end = span.before.end.min(input.before.len());
    let after_end = span.after.end.min(input.after.len());
    let text = |token| {
        input.interner[token]
            .text
            .trim_end_matches(['\n', '\r'])
            .to_string()
    };

    let mut lines = Vec::new();
    let mut old_lineno = span.before.start as u32 + 1;
    let mut new_lineno = span.after.start as u32 + 1;
    let mut cursor = span.before.start;

    let context_up_to = |limit: usize,
                         lines: &mut Vec<DiffLine>,
                         cursor: &mut usize,
                         old: &mut u32,
                         new: &mut u32| {
        while *cursor < limit {
            lines.push(DiffLine::Context {
                text: text(input.before[*cursor]),
                old_lineno: *old,
                new_lineno: *new,
            });
            *cursor += 1;
            *old += 1;
            *new += 1;
        }
    };

    for change in changes {
        context_up_to(
            change.before.start as usize,
            &mut lines,
            &mut cursor,
            &mut old_lineno,
            &mut new_lineno,
        );
        for &token in &input.before[change.before.start as usize..change.before.end as usize] {
            lines.push(DiffLine::Del {
                text: text(token),
                old_lineno,
            });
            old_lineno += 1;
        }
        for &token in &input.after[change.after.start as usize..change.after.end as usize] {
            lines.push(DiffLine::Add {
                text: text(token),
                new_lineno,
            });
            new_lineno += 1;
        }
        cursor = change.before.end as usize;
    }
    context_up_to(
        before_end,
        &mut lines,
        &mut cursor,
        &mut old_lineno,
        &mut new_lineno,
    );

    // Only the hunk that reaches a side's end can say anything about how
    // that side ends.
    mark_unterminated(
        &mut lines,
        unterminated.old && before_end == input.before.len(),
        unterminated.new && after_end == input.after.len(),
    );

    Hunk {
        old_start: span.before.start as u32 + 1,
        old_count: (before_end - span.before.start) as u32,
        new_start: span.after.start as u32 + 1,
        new_count: (after_end - span.after.start) as u32,
        lines,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wagit_domain::types::{DiffArgs, DiffLine, Whitespace};

    #[test]
    fn produces_a_single_hunk_for_a_one_line_change() {
        let hunks = hunks_from_texts(
            "line1\nline2\nline3\n",
            "line1\nCHANGED\nline3\n",
            &DiffArgs::default(),
        );

        assert_eq!(hunks.len(), 1);
        let hunk = &hunks[0];
        assert_eq!(
            (
                hunk.old_start,
                hunk.old_count,
                hunk.new_start,
                hunk.new_count
            ),
            (1, 3, 1, 3)
        );
        assert_eq!(
            hunk.lines,
            vec![
                DiffLine::Context {
                    text: "line1".into(),
                    old_lineno: 1,
                    new_lineno: 1
                },
                DiffLine::Del {
                    text: "line2".into(),
                    old_lineno: 2
                },
                DiffLine::Add {
                    text: "CHANGED".into(),
                    new_lineno: 2
                },
                DiffLine::Context {
                    text: "line3".into(),
                    old_lineno: 3,
                    new_lineno: 3
                },
            ]
        );
    }

    #[test]
    fn produces_two_hunks_for_two_far_apart_changes() {
        let old_lines: Vec<String> = (1..=30).map(|n| format!("line{n}")).collect();
        let mut new_lines = old_lines.clone();
        new_lines[1] = "CHANGED_NEAR_TOP".to_string();
        new_lines[25] = "CHANGED_NEAR_BOTTOM".to_string();

        let old = old_lines.join("\n") + "\n";
        let new = new_lines.join("\n") + "\n";

        let hunks = hunks_from_texts(&old, &new, &DiffArgs::default());
        assert_eq!(hunks.len(), 2);
    }

    #[test]
    fn handles_pure_addition_with_no_prior_content() {
        let hunks = hunks_from_texts("", "line1\nline2\n", &DiffArgs::default());

        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].lines,
            vec![
                DiffLine::Add {
                    text: "line1".into(),
                    new_lineno: 1
                },
                DiffLine::Add {
                    text: "line2".into(),
                    new_lineno: 2
                },
            ]
        );
    }

    fn args(whitespace: Whitespace) -> DiffArgs {
        DiffArgs {
            whitespace,
            ..DiffArgs::default()
        }
    }

    /// `-w` folds whitespace away entirely, so a re-indent is not a
    /// change at all. Checked against `git diff -w` on the same pair,
    /// which reports no hunk.
    #[test]
    fn ignoring_all_whitespace_hides_a_pure_reindent() {
        let old = "one\n    indented\nthree\n";
        let new = "one\n\t\tindented\nthree\n";

        assert_eq!(
            hunks_from_texts(old, new, &args(Whitespace::Significant)).len(),
            1
        );
        assert!(hunks_from_texts(old, new, &args(Whitespace::IgnoreAll)).is_empty());
        assert!(hunks_from_texts(old, new, &args(Whitespace::IgnoreChange)).is_empty());
    }

    /// **Git prints the *after* side of a line that differs only in
    /// whitespace**, and so does wagit - checked against `git diff -w -U1`,
    /// which shows the new tabs on the context line rather than the old
    /// spaces. That is why the after side is interned first: the interner
    /// keeps whichever line it saw first as the token's text.
    #[test]
    fn a_whitespace_only_context_line_is_shown_as_it_is_now() {
        let old = "one\n    indented\nthree\nfour\n";
        let new = "one\n\t\tindented\nCHANGED\nfour\n";

        let hunks = hunks_from_texts(
            old,
            new,
            &DiffArgs {
                context: 1,
                whitespace: Whitespace::IgnoreAll,
            },
        );
        let texts: Vec<&str> = hunks[0]
            .lines
            .iter()
            .map(|line| match line {
                DiffLine::Context { text, .. } => text.as_str(),
                DiffLine::Add { text, .. } => text.as_str(),
                DiffLine::Del { text, .. } => text.as_str(),
                DiffLine::Conflict { text, .. } => text.as_str(),
                DiffLine::NoNewline => DiffLine::NO_NEWLINE_TEXT,
            })
            .collect();
        assert_eq!(texts, vec!["\t\tindented", "three", "CHANGED", "four"]);
    }

    /// The two modes are not the same rule. `-b` treats one run of
    /// whitespace as equivalent to another, so it still sees the
    /// difference between a run and none at all; `-w` does not.
    #[test]
    fn ignore_change_keeps_a_difference_between_some_whitespace_and_none() {
        let old = "ab\n";
        let new = "a b\n";

        assert_eq!(
            hunks_from_texts(old, new, &args(Whitespace::IgnoreChange)).len(),
            1,
            "`-b` collapses runs, it does not delete them"
        );
        assert!(hunks_from_texts(old, new, &args(Whitespace::IgnoreAll)).is_empty());

        // And a run against a different run is equal under both.
        assert!(hunks_from_texts("a  b\n", "a\tb\n", &args(Whitespace::IgnoreChange)).is_empty());
    }

    /// Both modes ignore whitespace at line end, which is `-b`'s own
    /// wording in git's manual.
    #[test]
    fn trailing_whitespace_is_ignored_by_both_modes() {
        let old = "one\ntwo\n";
        let new = "one   \ntwo\t\n";

        assert_eq!(
            hunks_from_texts(old, new, &args(Whitespace::Significant)).len(),
            1
        );
        assert!(hunks_from_texts(old, new, &args(Whitespace::IgnoreChange)).is_empty());
        assert!(hunks_from_texts(old, new, &args(Whitespace::IgnoreAll)).is_empty());
    }

    /// A file whose first change sits within `2 * context` lines of the
    /// top: the hunk must still be numbered from the line it actually
    /// starts on.
    ///
    /// This is imara-diff 0.2.0's own bug, and it predates the whitespace
    /// work - `UnifiedDiff`'s `Display` starts `pos` at 0 but seeds
    /// `before_context_start` at `first_hunk.start - context_len`, and the
    /// two disagree whenever the first hunk begins in
    /// `(context_len, 2 * context_len]`. The header then claims a line
    /// number the content does not start at. Which is why wagit builds its
    /// hunks from `Diff::hunks()` rather than parsing the rendered text.
    #[test]
    fn a_change_near_the_top_is_numbered_from_where_it_starts() {
        let old = "1\n2\n3\n4\nfive\n6\n7\n8\n9\n";
        let new = "1\n2\n3\n4\nFIVE\n6\n7\n8\n9\n";

        let hunks = hunks_from_texts(old, new, &DiffArgs::default());
        assert_eq!(hunks.len(), 1);
        assert_eq!(
            (hunks[0].old_start, hunks[0].new_start),
            (2, 2),
            "three lines of context above line 5 starts the hunk at line 2"
        );
        match &hunks[0].lines[0] {
            DiffLine::Context {
                text, old_lineno, ..
            } => assert_eq!((text.as_str(), *old_lineno), ("2", 2)),
            other => panic!("first row should be line 2's context: {other:?}"),
        }
    }

    /// A change that is *not* only whitespace still shows, and shows in
    /// full - folding whitespace decides what counts as changed, never
    /// what gets printed.
    #[test]
    fn a_real_change_beside_a_reindent_is_still_reported() {
        let hunks = hunks_from_texts(
            "  keep\n  drop\n",
            "\tkeep\n\tADDED\n",
            &args(Whitespace::IgnoreAll),
        );
        assert_eq!(hunks.len(), 1);
        let changed: Vec<&str> = hunks[0]
            .lines
            .iter()
            .filter_map(|line| match line {
                DiffLine::Add { text, .. } | DiffLine::Del { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(changed, vec!["  drop", "\tADDED"]);
    }

    /// Both sides lack a final newline and the last line changed, so git
    /// marks *both* - once after the removal and once after the addition.
    /// Checked against a real `git diff`, not recalled.
    #[test]
    fn a_changed_last_line_without_a_newline_is_marked_on_both_sides() {
        let hunks = hunks_from_texts("a\nb\nc", "a\nb\nCHANGED", &DiffArgs::default());

        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].lines[2..],
            [
                DiffLine::Del {
                    text: "c".into(),
                    old_lineno: 3
                },
                DiffLine::NoNewline,
                DiffLine::Add {
                    text: "CHANGED".into(),
                    new_lineno: 3
                },
                DiffLine::NoNewline,
            ]
        );
    }

    /// Adding the missing newline is a real change, and only the old side
    /// is marked - which is what makes this per-side rather than one flag
    /// on the hunk.
    #[test]
    fn only_the_side_that_lacks_the_newline_is_marked() {
        let hunks = hunks_from_texts("a\nb\nc", "a\nb\nc\n", &DiffArgs::default());

        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].lines[2..],
            [
                DiffLine::Del {
                    text: "c".into(),
                    old_lineno: 3
                },
                DiffLine::NoNewline,
                DiffLine::Add {
                    text: "c".into(),
                    new_lineno: 3
                },
            ]
        );
    }

    /// When the hunk ends in context, that one line is the last line of
    /// *both* sides - so it takes one marker, not two.
    #[test]
    fn a_shared_final_context_line_takes_a_single_marker() {
        let hunks = hunks_from_texts("a\nb\nc", "X\nb\nc", &DiffArgs::default());

        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].lines[3..],
            [
                DiffLine::Context {
                    text: "c".into(),
                    old_lineno: 3,
                    new_lineno: 3
                },
                DiffLine::NoNewline,
            ]
        );
    }

    /// The marker speaks about the file's end, so a hunk that stops short
    /// of it says nothing - the same file, changed near the top, carries
    /// none.
    #[test]
    fn a_hunk_that_does_not_reach_the_end_carries_no_marker() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9";
        let new = "1\nTWO\n3\n4\n5\n6\n7\n8\n9";

        let hunks = hunks_from_texts(old, new, &DiffArgs::default());

        assert_eq!(hunks.len(), 1);
        assert!(
            !hunks[0].lines.contains(&DiffLine::NoNewline),
            "the hunk stops at line 5, six lines short of the end: {:?}",
            hunks[0].lines
        );
    }

    /// A symlink's blob content *is* its target path, which never ends in
    /// a newline - so every added symlink takes this path.
    #[test]
    fn a_newly_added_file_without_a_final_newline_is_marked() {
        let hunks = hunks_from_texts("", "committed.txt", &DiffArgs::default());

        assert_eq!(hunks.len(), 1);
        assert_eq!(
            hunks[0].lines,
            [
                DiffLine::Add {
                    text: "committed.txt".into(),
                    new_lineno: 1
                },
                DiffLine::NoNewline,
            ]
        );
    }

    /// The one case where a trailing *context* row's two sides disagree:
    /// `-w`/`-b` fold `"c"` and `"c\n"` into one token, so a file that
    /// gained its final newline still shows `c` as context. A real
    /// `git diff -w` prints **no** marker there - the shared row speaks
    /// for the new side, which ends in a newline.
    ///
    /// Getting this wrong is not cosmetic: the resulting patch is one
    /// `git apply` accepts without complaint, and it drops the trailing
    /// newline the new side really has.
    #[test]
    fn a_context_row_whose_sides_disagree_follows_the_new_side() {
        for mode in [Whitespace::IgnoreAll, Whitespace::IgnoreChange] {
            let hunks = hunks_from_texts("a\nb\nc", "X\nb\nc\n", &args(mode));

            assert_eq!(hunks.len(), 1, "{mode:?}");
            assert!(
                !hunks[0].lines.contains(&DiffLine::NoNewline),
                "{mode:?}: the new side ends in a newline, so git marks nothing: {:?}",
                hunks[0].lines
            );
        }
    }

    /// The same shape with the states swapped, where git *does* print a
    /// marker after the shared context row - so the rule above is "follow
    /// the new side", not "never mark a context row".
    #[test]
    fn a_context_row_is_still_marked_when_the_new_side_ends_mid_line() {
        for mode in [Whitespace::IgnoreAll, Whitespace::IgnoreChange] {
            let hunks = hunks_from_texts("a\nb\nc\n", "X\nb\nc", &args(mode));

            assert_eq!(
                hunks[0].lines.last(),
                Some(&DiffLine::NoNewline),
                "{mode:?}: {:?}",
                hunks[0].lines
            );
        }
    }

    /// An emptied file has no last line to mark, and git marks none.
    /// `"".ends_with('\n')` is false, so `Unterminated` does call that
    /// side unterminated - this pins that the marker still lands nowhere,
    /// because the side contributes no line to the hunk to land on.
    #[test]
    fn an_emptied_side_is_not_marked() {
        let hunks = hunks_from_texts("only\n", "", &DiffArgs::default());

        assert_eq!(hunks.len(), 1);
        assert!(
            !hunks[0].lines.contains(&DiffLine::NoNewline),
            "nothing to mark: {:?}",
            hunks[0].lines
        );
    }
}
