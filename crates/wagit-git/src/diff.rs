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

use wagit_domain::GitError;
use wagit_domain::types::{
    ChangeKind, DiffAlgorithm, DiffArgs, DiffLine, FileEntry, Hunk, Whitespace,
};

/// Reads `diff.algorithm` for the repository a diff is about to come from.
///
/// **The whole point of #66.** Magit renders whatever `git diff` produces,
/// and `git diff` consults this before falling back to its built-in
/// `myers` - so a port that picks a constant instead agrees with magit only
/// on machines whose configuration happens to name that constant. wagit
/// used to hardcode `Histogram`, which is what the machine this is measured
/// against sets; delete that one config line and the two silently parted.
///
/// Read from the config snapshot rather than through `git config`, unlike
/// `ConfigOps`: that one shells out because wagit *writes* the variables it
/// reads and a snapshot taken at open would not see them. Nothing in wagit
/// writes `diff.algorithm`, so the snapshot cannot be stale - and this is
/// asked once per read rather than once per file, since [`resolved`] puts
/// the answer in the arguments the producers already carry.
pub(crate) fn configured_algorithm(repo: &crate::Repository) -> Result<DiffAlgorithm, GitError> {
    resolve_algorithm(repo, None)
}

/// The algorithm a read uses, from the row's `-A` if it set one and from
/// `diff.algorithm` otherwise (#109).
///
/// **The order is git's precedence**, not a preference: a command-line
/// `--diff-algorithm=` overrides the configuration. Both spellings go
/// through the one `algorithm_from` below, so `patience` is refused by
/// name whichever named it and neither source can quietly acquire a
/// different reading of git's value names than the other.
fn resolve_algorithm(
    repo: &crate::Repository,
    requested: Option<String>,
) -> Result<DiffAlgorithm, GitError> {
    let configured = || {
        repo.gix()
            .config_snapshot()
            .string("diff.algorithm")
            .map(|v| v.to_string())
    };
    algorithm_from(requested.or_else(configured))
}

/// `diff.algorithm`'s value, parsed the way git parses it
/// (`git_xmerge_config`, `diff.c`): case-insensitively, with `default` an
/// alias for `myers`, unset meaning the same, and an unrecognised value a
/// *hard error* rather than a fallback - `git diff` with
/// `diff.algorithm=bogus` refuses to run at all, so a diff buffer that
/// rendered anything would be inventing output git declines to produce.
///
/// `patience` is recognised and refused for wagit's own reason:
/// `imara_diff` has no patience implementation, and serving Histogram under
/// its name is exactly the half-parity the `-A` row stays dim to avoid.
/// Refusing is loud where a fallback would be silent.
///
/// Split from [`configured_algorithm`] so the mapping is testable without a
/// repository: the *unset* case is the one a test cannot otherwise reach on
/// a machine whose global config sets the variable - which is every machine
/// this is developed on.
fn algorithm_from(value: Option<String>) -> Result<DiffAlgorithm, GitError> {
    let Some(value) = value else {
        return Ok(DiffAlgorithm::default());
    };
    match value.to_ascii_lowercase().as_str() {
        "default" | "myers" => Ok(DiffAlgorithm::Myers),
        "minimal" => Ok(DiffAlgorithm::Minimal),
        "histogram" => Ok(DiffAlgorithm::Histogram),
        "patience" => Err(GitError::Unsupported(format!(
            "diff.algorithm is set to {value}, which wagit cannot produce - \
             set it to histogram, myers or minimal"
        ))),
        _ => Err(GitError::Unsupported(format!(
            "unknown value for config 'diff.algorithm': {value}"
        ))),
    }
}

/// A caller's arguments with [`configured_algorithm`] filled in, which is
/// what every producer must be handed.
///
/// Applied at the port adapters beside `DiffArgs::limit`, for the reason
/// stated there: one boundary they all cross, so a producer added later
/// cannot quietly go back to diffing under a default the repository never
/// asked for.
pub(crate) fn resolved(repo: &crate::Repository, args: &DiffArgs) -> Result<DiffArgs, GitError> {
    let algorithm = resolve_algorithm(repo, args.requested_algorithm.clone())?;
    Ok(args.clone().with_algorithm(algorithm))
}

/// The domain's choice, as `imara_diff` spells it.
fn imara(algorithm: DiffAlgorithm) -> Algorithm {
    match algorithm {
        DiffAlgorithm::Myers => Algorithm::Myers,
        DiffAlgorithm::Minimal => Algorithm::MyersMinimal,
        DiffAlgorithm::Histogram => Algorithm::Histogram,
    }
}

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

/// The two "Tune arguments" switches as gix's rewrite configuration - the
/// value used **only when a switch is actually set** (#152). An unset
/// switch is a different case entirely: `tree_changes` does not call this
/// function at all then, leaving `Tree::changes()`'s own reading of
/// `diff.renames` to stand rather than replacing it with the baseline
/// below.
///
/// **`Rewrites::default()` as the baseline is still correct here**, for the
/// case this function is actually reached: magit passes no `-M`/`-C` unless
/// the switch is set, and git falls back to `diff.renames` - on by default
/// since 2.9 - so `-M`/`-C` move a threshold that starts at git's own
/// default, 50%, and `-C` turns copy detection on; neither of them turns
/// rename detection *off*.
///
/// **This function does *not* read `diff.renames`, and until #126 measured
/// it a comment here claimed it did while `tree_changes` overrode it
/// unconditionally - #152 is what closed that gap, at the call site rather
/// than here.** `Tree::changes()` builds its options with `gix::diff::
/// Options::from_configuration`, which is `if is_configured { rewrites }
/// else { Some(Default::default()) }` - so gix already reads the variable
/// before this function is ever called, and the fix is for `tree_changes`
/// to leave that reading alone when there is nothing to override it with.
/// `tests/diff_renames.rs` pins the corrected behaviour against real `git
/// diff` across all four spellings.
pub(crate) fn rewrites(args: &DiffArgs) -> gix::diff::Rewrites {
    let mut rewrites = gix::diff::Rewrites::default();
    if let Some(similarity) = args.renames {
        rewrites.percentage = Some(similarity.fraction());
    }
    if let Some(similarity) = args.copies {
        // `-C` "detects copies as well as renames", so it adds a source
        // set rather than replacing the rename tracking.
        rewrites.copies = Some(gix::diff::rewrites::Copies {
            source: gix::diff::rewrites::CopySource::FromSetOfModifiedFiles,
            percentage: Some(similarity.fraction()),
        });
    }
    rewrites
}

/// Put back the modification of a file that copy detection swallowed.
///
/// gix's rewrite tracker marks a rewrite's *source* as emitted along with
/// its destination (`gix-diff`'s `tracker.rs`), which is right for a
/// rename - the source is a deletion the rename subsumes - and wrong for a
/// copy, where the source is still there and may have changed on its own.
/// git reports both (`C old new` *and* `M old`); gix reports only the copy,
/// so the file would silently vanish from a diff opened with `-C`.
///
/// The fix is the same read without copy detection, which is where that
/// modification still is. Only run when `-C` actually found something, so
/// the ordinary path pays nothing - and copy detection is the expensive
/// switch to begin with.
pub(crate) fn restore_copy_sources(
    entries: Vec<FileEntry>,
    without_copies: impl FnOnce() -> Result<Vec<FileEntry>, GitError>,
) -> Result<Vec<FileEntry>, GitError> {
    let swallowed: Vec<String> = entries
        .iter()
        .filter(|entry| entry.kind == ChangeKind::Copied)
        .filter_map(|entry| entry.old_path.clone())
        .filter(|source| !entries.iter().any(|entry| &entry.path == source))
        .collect();
    if swallowed.is_empty() {
        return Ok(entries);
    }
    let mut entries = entries;
    entries.extend(
        without_copies()?
            .into_iter()
            .filter(|entry| swallowed.contains(&entry.path)),
    );
    Ok(entries)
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

    // Whatever the repository said, resolved by `configured_algorithm`
    // before the read reached here - never a constant chosen in this file.
    // A `DiffArgs` built by hand carries git's built-in `myers`, which is
    // what a repository setting nothing gets.
    let mut diff = Diff::compute(imara(args.algorithm), &input);
    diff.postprocess_lines(&input);

    let unterminated = Unterminated::of(old, new);
    let mut groups = grouped(&diff, args.context);
    if args.function_context {
        // Same split as `input.before`: `sources::lines(old)` produces the
        // identical `&str` slices in the identical order, so an index into
        // one is an index into the other.
        let old_lines: Vec<&str> = imara_diff::sources::lines(old).collect();
        groups = function_context::extend(groups, &old_lines, input.after.len(), args.context);
    }
    groups
        .into_iter()
        .map(|(span, changes)| build_hunk(&input, span, &changes, unterminated))
        .collect()
}

/// `-W --function-context` (#72): `xdiff/xemit.c`'s `XDL_EMIT_FUNCCONTEXT`
/// handling in `xdl_emit_diff`, read from git 2.55's own source rather
/// than recalled - reproduced here rather than in `xdiff` upstream since
/// wagit never shells out for a plain diff's hunks.
///
/// **Only git's own fallback is ported, not the per-language `userdiff.c`
/// table** (`cpp`, `python`, ...). Checked live, not assumed: those
/// drivers are reachable *only* through an explicit
/// `.gitattributes diff=<name>` entry - `git check-attr diff -- f.py`
/// reports `unspecified` on an ordinary `.py` file with no such entry,
/// and its hunk headers are byte-identical to an unrecognised extension's.
/// So the fallback below (`is_func_line`, `xdiff/xemit.c`'s `def_ff`) is
/// what nearly every real repository's diffs actually use for this
/// feature - reading `.gitattributes` to reach the per-language table is
/// a separate, larger feature `wagit-git` has no other reason to build,
/// and is left as a documented gap rather than approximated.
mod function_context {
    use super::Span;

    /// `def_ff`: a line is a function boundary iff its first byte is
    /// ASCII-alphabetic, `_`, or `$` - checked against the line exactly as
    /// written, never trimmed. An indented line's first byte is
    /// whitespace and so never matches, which is what makes this default
    /// behave like "unindented lines only" without ever inspecting
    /// indentation directly - confirmed against a real `git diff` on an
    /// unrecognised extension, where an indented method definition is
    /// passed over in favour of its enclosing (unindented) class line.
    fn is_func_line(line: &str) -> bool {
        matches!(
            line.as_bytes().first(),
            Some(b) if b.is_ascii_alphabetic() || *b == b'_' || *b == b'$'
        )
    }

    /// `is_empty_rec`: every byte of the line is ASCII whitespace (an
    /// empty line trivially qualifies too).
    fn is_empty_line(line: &str) -> bool {
        line.bytes().all(|b| b.is_ascii_whitespace())
    }

    /// `get_func_line`: the nearest index at or after `start` (`start`
    /// itself included first), walking by `step`, whose line
    /// [`is_func_line`] accepts.
    fn find(lines: &[&str], start: i64, step: i64) -> Option<usize> {
        let mut l = start;
        while l >= 0 && (l as usize) < lines.len() {
            if is_func_line(lines[l as usize]) {
                return Some(l as usize);
            }
            l += step;
        }
        None
    }

    /// The backward half of `xdl_emit_diff`'s extension: from `start` (a
    /// group's first changed row), find the enclosing function's own
    /// line, then absorb whatever sits directly above it - a comment, a
    /// decorator - stopping at a blank line or another function boundary:
    /// `while (fs1 > 0 && !is_empty_rec(...) && !is_func_rec(...)) fs1--;`.
    /// Finding nothing at all extends to the start of the file, matching
    /// git's own `if (fs1 < 0) fs1 = 0;`.
    fn extend_backward(lines: &[&str], start: usize) -> usize {
        let Some(mut fs1) = find(lines, start as i64, -1) else {
            return 0;
        };
        while fs1 > 0 && !is_empty_line(lines[fs1 - 1]) && !is_func_line(lines[fs1 - 1]) {
            fs1 -= 1;
        }
        fs1
    }

    /// The forward half: from `start` (one past a group's last changed
    /// row), find the *next* function's own line, then back up over any
    /// blank separator lines immediately above it so they stay out of
    /// this hunk rather than leading it into the next function. Finding
    /// nothing extends to the end of the file.
    fn extend_forward(lines: &[&str], start: usize) -> usize {
        let Some(mut fe1) = find(lines, start as i64, 1) else {
            return lines.len();
        };
        while fe1 > 0 && is_empty_line(lines[fe1 - 1]) {
            fe1 -= 1;
        }
        fe1
    }

    /// Whether any line in `(down_to, from]` is a function boundary -
    /// `get_func_line(xe, xecfg, NULL, l, e1)`, whose backward scan stops
    /// *at* the limit rather than including it.
    fn a_function_starts_between(lines: &[&str], from: usize, down_to: usize) -> bool {
        let mut l = from as i64;
        while l != down_to as i64 && l >= 0 && (l as usize) < lines.len() {
            if is_func_line(lines[l as usize]) {
                return true;
            }
            l -= 1;
        }
        false
    }

    /// `xdl_emit_diff`'s `XDL_EMIT_FUNCCONTEXT` half, as its own loop.
    ///
    /// **Whether two neighbouring hunks merge is git's own question, not
    /// "do their extended spans touch"** - which is what the first cut
    /// asked, and it over-merges. git decides *before* extending the next
    /// hunk backwards, on the raw next change:
    ///
    /// ```c
    /// if (xche->next) {
    ///     long l = XDL_MIN(xche->next->i1, nrec - 1);
    ///     if (l - xecfg->ctxlen <= e1 ||
    ///         get_func_line(xe, xecfg, NULL, l, e1) < 0) {
    ///         xche = xche->next;
    ///         goto post_context_calculation;
    ///     }
    /// }
    /// ```
    ///
    /// So the next change joins only when its *own context* already
    /// reaches this hunk's end, or when no function starts between them.
    /// The touching test is a different question and a weaker one: a
    /// change's backward walk absorbs the comment block above its
    /// function, which can reach back to the previous hunk's end without
    /// either condition holding - and real git then prints two hunks
    /// where the first cut printed one. Found by fuzzing wagit's headers
    /// against `git diff --function-context`'s over ~1600 generated
    /// pairs; 24 of them took this shape.
    ///
    /// Operates on the *old* side only, as git does (`xe->xdf1`
    /// throughout), mapping the rows gained onto the new side by the same
    /// count and clamping - `e2 = XDL_MIN(e2 + (fe1 - e1), nrec2)`.
    ///
    /// **git's backward re-trigger is deliberately not reproduced.** Its
    /// `while (xchp != xch ...)` walk exists for changes `xdl_get_hunk`
    /// *skipped*, which only happens under `XDF_IGNORE_BLANK_LINES`;
    /// wagit passes no such flag (`-w`/`-b` are handled by interning
    /// before the diff runs, not by the emitter), so `xchp == xch` always
    /// and the branch is dead.
    pub(super) fn extend(
        groups: Vec<(Span, Vec<imara_diff::Hunk>)>,
        old_lines: &[&str],
        after_len: usize,
        context: u32,
    ) -> Vec<(Span, Vec<imara_diff::Hunk>)> {
        let nrec = old_lines.len();
        let ctx = context as usize;
        let mut out: Vec<(Span, Vec<imara_diff::Hunk>)> = Vec::new();
        let mut i = 0;
        while i < groups.len() {
            let first = groups[i].1.first().expect("a group is never empty");
            let mut before_start = groups[i].0.before.start;
            let mut after_start = groups[i].0.after.start;
            let fs1 = extend_backward(old_lines, first.before.start as usize);
            if fs1 < before_start {
                after_start = after_start.saturating_sub(before_start - fs1);
                before_start = fs1;
            }

            // Absorb following groups for as long as git would, recomputing
            // this hunk's end each time - its own `goto
            // post_context_calculation`.
            let mut j = i;
            let (mut before_end, mut after_end);
            loop {
                let group = &groups[j];
                before_end = group.0.before.end.min(nrec);
                after_end = group.0.after.end.min(after_len);
                let last = group.1.last().expect("a group is never empty");
                let fe1 = extend_forward(old_lines, last.before.end as usize);
                if fe1 > before_end {
                    after_end = (after_end + (fe1 - before_end)).min(after_len);
                    before_end = fe1;
                }
                let Some(next) = groups.get(j + 1) else { break };
                let l = (next.1.first().expect("a group is never empty").before.start as usize)
                    .min(nrec.saturating_sub(1));
                if l.saturating_sub(ctx) <= before_end
                    || !a_function_starts_between(old_lines, l, before_end)
                {
                    j += 1;
                    continue;
                }
                break;
            }

            let changes: Vec<imara_diff::Hunk> = groups[i..=j]
                .iter()
                .flat_map(|(_, changes)| changes.iter().cloned())
                .collect();
            out.push((
                Span {
                    before: before_start..before_end,
                    after: after_start..after_end,
                },
                changes,
            ));
            i = j + 1;
        }
        out
    }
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

/// `d p`, `magit-diff-paths` - `git diff --no-index -- <a> <b>` over two
/// files that need not be in any repository.
///
/// **Not a tree diff, which is why it needs no gix at all**: both sides
/// are read straight off the filesystem and handed to
/// [`hunks_from_texts`], the same function every other diff's hunks come
/// from. The row was dim for "no equivalent in a gix tree diff", which was
/// true of the tree walk and never true of this.
///
/// [`DiffArgs::default`] rather than the popup's arguments, because magit
/// passes `nil` for `args` here - git's own defaults, three lines of
/// context and whitespace significant. See `DiffOps::diff_no_index`.
///
/// `algorithm` is passed in anyway, and is not an exception to that: it is
/// configuration rather than an argument, and `git diff --no-index` reads
/// `diff.algorithm` like every other diff. Nil args means no
/// `--diff-algorithm` overriding it, not no algorithm.
///
/// One entry or none: two files are one comparison, and git prints nothing
/// when they agree.
pub fn no_index(
    a: &std::path::Path,
    b: &std::path::Path,
    algorithm: DiffAlgorithm,
) -> Result<Vec<FileEntry>, GitError> {
    let read = |path: &std::path::Path| {
        std::fs::read_to_string(path)
            .map_err(|err| GitError::Command(format!("cannot read {}: {err}", path.display())))
    };
    let old = read(a)?;
    let new = read(b)?;
    let hunks = hunks_from_texts(&old, &new, &DiffArgs::default().with_algorithm(algorithm));
    if hunks.is_empty() {
        return Ok(Vec::new());
    }
    let path = b.display().to_string();
    Ok(vec![FileEntry {
        // git's `--no-index` header names both sides, and by construction
        // they are two different files - the same shape a rename takes.
        old_path: Some(a.display().to_string()),
        mode: crate::status::worktree_mode(std::path::Path::new(""), &path),
        path,
        kind: ChangeKind::Modified,
        hunks,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use wagit_domain::types::{DiffArgs, DiffLine, Whitespace};

    fn parsed(value: &str) -> Result<DiffAlgorithm, GitError> {
        algorithm_from(Some(value.to_string()))
    }

    /// The three wagit can produce, plus `default`'s aliasing and git's
    /// case-insensitivity - one assertion per distinct outcome, since a
    /// mapping is exactly the shape a wrong arm hides in.
    #[test]
    fn diff_algorithm_is_parsed_as_git_parses_it() {
        assert_eq!(parsed("myers").unwrap(), DiffAlgorithm::Myers);
        assert_eq!(parsed("default").unwrap(), DiffAlgorithm::Myers);
        assert_eq!(parsed("minimal").unwrap(), DiffAlgorithm::Minimal);
        assert_eq!(parsed("histogram").unwrap(), DiffAlgorithm::Histogram);
        assert_eq!(parsed("HISTOGRAM").unwrap(), DiffAlgorithm::Histogram);
        assert_eq!(parsed("Minimal").unwrap(), DiffAlgorithm::Minimal);
    }

    /// Unset is git's built-in `myers`, **not** the `histogram` wagit used
    /// to hardcode. Unreachable through a real repository here: this
    /// machine's global config sets the variable, so only the mapping can
    /// be asked.
    #[test]
    fn an_unset_diff_algorithm_is_gits_built_in_myers() {
        assert_eq!(algorithm_from(None).unwrap(), DiffAlgorithm::Myers);
    }

    /// Refused rather than served as Histogram, which is what `-A` stays
    /// dim for.
    #[test]
    fn patience_is_refused_by_name_rather_than_approximated() {
        let err = parsed("patience").expect_err("patience has no implementation");
        assert!(
            matches!(&err, GitError::Unsupported(text) if text.contains("patience")),
            "{err:?} should name the value it cannot produce"
        );
    }

    /// git itself fails the whole command on an unparseable value, so a
    /// rendered diff would be output git declines to produce.
    #[test]
    fn an_unknown_diff_algorithm_fails_the_read() {
        let err = parsed("bogus").expect_err("git rejects this value too");
        assert!(
            matches!(&err, GitError::Unsupported(text) if text.contains("bogus")),
            "{err:?} should name the value it did not recognise"
        );
    }

    /// The field is not decoration: the same two texts group differently
    /// under `Myers` than under `Histogram`, so a read that resolved the
    /// configuration and then diffed under a constant anyway would show
    /// here.
    ///
    /// The input is deliberately one imara's two algorithms answer
    /// differently - short, repetitive lines, where the choice of anchor
    /// is genuinely open. If a future imara makes them agree on it, this
    /// wants a new input rather than deleting: the property is that the
    /// field decides.
    #[test]
    fn the_algorithm_field_decides_how_lines_are_grouped() {
        let old = "f3();\nf0();\n\nf1();\nf1();\nf5();\n";
        let new = "f3();\n\nf0();\nf5();\n\nf1();\nf5();\n";
        let under =
            |algorithm| hunks_from_texts(old, new, &DiffArgs::default().with_algorithm(algorithm));
        assert_eq!(
            under(DiffAlgorithm::Myers),
            under(DiffAlgorithm::Myers),
            "the same algorithm twice is the same answer"
        );
        assert_ne!(under(DiffAlgorithm::Myers), under(DiffAlgorithm::Histogram));
    }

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
                ..DiffArgs::default()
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
