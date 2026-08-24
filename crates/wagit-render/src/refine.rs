//! Word-level refinement inside a hunk - which characters of a changed
//! line actually differ from its counterpart, so the renderer can mark
//! just those rather than the whole line.
//!
//! This is magit's `magit-diff-refine-hunk` (which Doom turns on:
//! `tools/magit/config.el` sets it to `t`, "show granular diffs in
//! selected hunk"), and it works the way `smerge-refine` does: a run of
//! removed lines is refined against the run of added lines that
//! immediately follows it, both sides joined first. Refining line-by-line
//! instead would only work for a 1:1 replacement and would give up on the
//! common case where one line becomes two.
//!
//! Lives here rather than in `wagit-git` because nothing above the
//! renderer ever consults it: no use case, resolver or fold decision is a
//! function of which *characters* changed. It is computed lazily for the
//! one hunk point is in, so a status buffer with a large diff never pays
//! for the hunks nobody is looking at.

use imara_diff::{Algorithm, Diff, InternedInput};

use wagit_view::node::LineKind;

/// Byte ranges within one line's text that differ from its counterpart,
/// ordered and non-overlapping. Empty for a line with nothing to refine
/// against (context, an unpaired addition or deletion).
pub type Ranges = Vec<(usize, usize)>;

/// Splits text into diff-able words: runs of word characters, runs of
/// horizontal whitespace, a newline on its own, and every other character
/// individually. Yields `(byte offset, text)`.
///
/// Punctuation is deliberately one token per character - lumping `);` into
/// a single token would smear the highlight across a change that only
/// touched one of them.
fn tokens(text: &str) -> Vec<(usize, &str)> {
    fn class(c: char) -> u8 {
        match c {
            '\n' => 0,
            c if c.is_alphanumeric() || c == '_' => 1,
            c if c.is_whitespace() => 2,
            _ => 3,
        }
    }
    let mut out = Vec::new();
    let mut start = 0;
    let mut chars = text.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        let k = class(c);
        let end = i + c.len_utf8();
        // Classes 0 (newline) and 3 (punctuation) never merge with a
        // neighbour; 1 and 2 absorb a following character of the same class.
        let mut end = end;
        if k == 1 || k == 2 {
            while let Some(&(j, next)) = chars.peek() {
                if class(next) != k {
                    break;
                }
                end = j + next.len_utf8();
                chars.next();
            }
        }
        out.push((start, &text[start..end]));
        start = end;
    }
    out
}

/// Turns a flat offset into the joined text back into `(line index, offset
/// within that line)`. `line_starts` holds each line's offset in the join.
fn locate(line_starts: &[usize], offset: usize) -> (usize, usize) {
    let line = line_starts.partition_point(|&s| s <= offset) - 1;
    (line, offset - line_starts[line])
}

/// Appends `(start, end)` to `line`'s ranges, merging with the previous
/// range when they touch - two adjacent changed tokens read as one changed
/// word, not two.
fn push_range(ranges: &mut Ranges, start: usize, end: usize) {
    match ranges.last_mut() {
        Some(last) if last.1 >= start => last.1 = last.1.max(end),
        _ => ranges.push((start, end)),
    }
}

/// Refines one side of a del/add pair: marks every token the diff flagged
/// as changed, mapped back onto the individual lines it came from.
fn side_ranges(texts: &[&str], changed: impl Fn(u32) -> bool) -> Vec<Ranges> {
    let joined = texts.join("\n");
    let mut line_starts = Vec::with_capacity(texts.len());
    let mut at = 0;
    for text in texts {
        line_starts.push(at);
        at += text.len() + 1; // + the '\n' the join inserted
    }

    let mut out = vec![Ranges::new(); texts.len()];
    for (index, (offset, token)) in tokens(&joined).iter().enumerate() {
        if token == &"\n" || !changed(index as u32) {
            continue;
        }
        let (line, start) = locate(&line_starts, *offset);
        push_range(&mut out[line], start, start + token.len());
    }
    out
}

/// How much of a del/add pair may be marked as changed before refinement
/// is dropped for that pair entirely.
///
/// Refinement earns its solid background by marking a *minority* of the
/// text: the eye reads the unmarked remainder as "this part survived". Past
/// roughly half, that reading inverts - nine removed lines replaced by one
/// added line refine to almost every character, and the result is a block
/// of colour that says nothing the line's own add/remove face wasn't
/// already saying. Emacs tolerates this because `smerge-refine` runs on a
/// region you are reading closely; a status buffer is scrolled past.
const MAX_REFINED_FRACTION: f32 = 0.5;

fn total_len(texts: &[&str]) -> usize {
    texts.iter().map(|t| t.len()).sum()
}

fn refined_len(ranges: &[Ranges]) -> usize {
    ranges
        .iter()
        .flatten()
        .map(|(start, end)| end - start)
        .sum()
}

/// Refined ranges for every line of a hunk, in the same order and of the
/// same length as `lines`.
///
/// A maximal run of `Del` lines is paired with the `Add` run immediately
/// following it; anything else - context, a deletion with no replacement,
/// an addition with nothing replaced - refines to nothing, since there is
/// no counterpart to diff against.
///
/// `NoNewline` is looked straight through, so a removal and its
/// replacement still pair up when `\ No newline at end of file` lands
/// between them - which it does whenever the changed line is the file's
/// last. Emacs does find the same pair: `diff--refine-hunk`
/// (`diff-mode.el` ~2313) advances over `\` lines to locate where the
/// `+` run starts, with the comment "Allow for \ No newline at end of
/// file".
///
/// It is *not* the same algorithm, and the difference is worth stating
/// rather than glossing. Emacs refines whole buffer *regions*, so the
/// marker's own text stays inside the region it skipped past - harmless
/// when both sides are marked (identical text on both sides refines to
/// nothing, as here), but when only the old side is marked Emacs paints
/// that row `diff-refine-removed`. wagit paints it nothing. That is an
/// artifact of region arithmetic rather than information about the
/// change, and presentation is where this repo matches behaviour's shape
/// rather than porting Emacs' algorithm.
pub fn refine_hunk(lines: &[(LineKind, &str)]) -> Vec<Ranges> {
    let mut out = vec![Ranges::new(); lines.len()];
    let content: Vec<usize> = (0..lines.len())
        .filter(|&index| lines[index].0 != LineKind::NoNewline)
        .collect();
    let kind = |at: usize| lines[content[at]].0;

    let mut i = 0;
    while i < content.len() {
        if kind(i) != LineKind::Del {
            i += 1;
            continue;
        }
        let del_start = i;
        while i < content.len() && kind(i) == LineKind::Del {
            i += 1;
        }
        let add_start = i;
        while i < content.len() && kind(i) == LineKind::Add {
            i += 1;
        }
        if add_start == i {
            continue; // deletions with no replacement: nothing to refine against
        }

        let text = |at: &usize| lines[*at].1;
        let old: Vec<&str> = content[del_start..add_start].iter().map(text).collect();
        let new: Vec<&str> = content[add_start..i].iter().map(text).collect();
        let old_joined = old.join("\n");
        let new_joined = new.join("\n");

        let mut input = InternedInput::default();
        input.update_before(tokens(&old_joined).into_iter().map(|(_, t)| t));
        input.update_after(tokens(&new_joined).into_iter().map(|(_, t)| t));
        let diff = Diff::compute(Algorithm::Histogram, &input);

        let old_ranges = side_ranges(&old, |t| diff.is_removed(t));
        let new_ranges = side_ranges(&new, |t| diff.is_added(t));

        let text_len = total_len(&old) + total_len(&new);
        let marked = refined_len(&old_ranges) + refined_len(&new_ranges);
        if text_len == 0 || marked as f32 / text_len as f32 > MAX_REFINED_FRACTION {
            continue; // a rewrite, not an edit - leave it to the line colours
        }

        for (offset, ranges) in old_ranges.into_iter().enumerate() {
            out[content[del_start + offset]] = ranges;
        }
        for (offset, ranges) in new_ranges.into_iter().enumerate() {
            out[content[add_start + offset]] = ranges;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads a line's refined ranges back out as the text they cover, which
    /// is what the assertions actually care about.
    fn covered<'a>(text: &'a str, ranges: &Ranges) -> Vec<&'a str> {
        ranges.iter().map(|&(s, e)| &text[s..e]).collect()
    }

    #[test]
    fn a_one_word_substitution_refines_only_that_word() {
        let lines = [(LineKind::Del, "let x = 1;"), (LineKind::Add, "let y = 1;")];
        let refined = refine_hunk(&lines);

        assert_eq!(covered(lines[0].1, &refined[0]), vec!["x"]);
        assert_eq!(covered(lines[1].1, &refined[1]), vec!["y"]);
    }

    #[test]
    fn context_lines_are_never_refined() {
        let lines = [
            (LineKind::Context, "fn main() {"),
            (LineKind::Del, "let x = 1;"),
            (LineKind::Add, "let y = 1;"),
            (LineKind::Context, "}"),
        ];
        let refined = refine_hunk(&lines);

        assert!(refined[0].is_empty());
        assert!(refined[3].is_empty());
    }

    /// Editing the last line of a file that ends mid-line puts
    /// `\ No newline at end of file` between the removal and its
    /// replacement. It is not content - Emacs' diff-mode skips `\` lines
    /// wherever it walks a hunk - so the pair still refines, and the
    /// marker row itself refines to nothing.
    #[test]
    fn a_no_newline_marker_between_a_pair_does_not_stop_it_refining() {
        let lines = [
            (LineKind::Del, "let x = 1;"),
            (LineKind::NoNewline, " No newline at end of file"),
            (LineKind::Add, "let y = 1;"),
            (LineKind::NoNewline, " No newline at end of file"),
        ];
        let refined = refine_hunk(&lines);

        assert_eq!(covered(lines[0].1, &refined[0]), vec!["x"]);
        assert_eq!(covered(lines[2].1, &refined[2]), vec!["y"]);
        assert!(refined[1].is_empty() && refined[3].is_empty());
    }

    #[test]
    fn deletions_with_no_replacement_refine_to_nothing() {
        let lines = [(LineKind::Del, "let x = 1;"), (LineKind::Context, "}")];
        assert!(refine_hunk(&lines).iter().all(Ranges::is_empty));
    }

    #[test]
    fn additions_replacing_nothing_refine_to_nothing() {
        let lines = [
            (LineKind::Context, "fn main() {"),
            (LineKind::Add, "let x = 1;"),
        ];
        assert!(refine_hunk(&lines).iter().all(Ranges::is_empty));
    }

    /// The reason both sides are joined before diffing rather than paired
    /// off line by line: wrapping one long line onto two is an ordinary
    /// edit, and a 1:1-only implementation would refine none of it.
    #[test]
    fn one_line_wrapped_onto_two_still_refines_only_what_moved() {
        let lines = [
            (
                LineKind::Del,
                "    let total = alpha + beta + gamma + delta;",
            ),
            (LineKind::Add, "    let total = alpha + beta"),
            (LineKind::Add, "        + gamma + delta;"),
        ];
        let refined = refine_hunk(&lines);

        assert!(
            refined.iter().any(|r| !r.is_empty()),
            "the runs are unequal in length but still have plenty in common"
        );
        // Only the whitespace that moved is marked; the expression itself
        // is untouched on both sides.
        for ((_, text), ranges) in lines.iter().zip(&refined) {
            for &(start, end) in ranges {
                assert!(
                    text[start..end].trim().is_empty(),
                    "unexpectedly refined {:?}",
                    &text[start..end]
                );
            }
        }
    }

    #[test]
    fn two_del_add_pairs_in_one_hunk_are_refined_independently() {
        let lines = [
            (LineKind::Del, "let x = 1;"),
            (LineKind::Add, "let y = 1;"),
            (LineKind::Context, ""),
            (LineKind::Del, "call(alpha);"),
            (LineKind::Add, "call(beta);"),
        ];
        let refined = refine_hunk(&lines);

        assert_eq!(covered(lines[0].1, &refined[0]), vec!["x"]);
        assert_eq!(covered(lines[4].1, &refined[4]), vec!["beta"]);
    }

    #[test]
    fn ranges_stay_inside_their_line_and_are_ordered_and_disjoint() {
        let lines = [
            (LineKind::Del, "fn alpha(one: u8, two: u8) -> u8 { one }"),
            (LineKind::Add, "fn beta(one: u16, three: u8) -> u16 { one }"),
        ];
        for ((_, text), ranges) in lines.iter().zip(refine_hunk(&lines)) {
            let mut previous_end = 0;
            for (start, end) in ranges {
                assert!(start < end, "empty range in {text:?}");
                assert!(start >= previous_end, "ranges out of order in {text:?}");
                assert!(end <= text.len(), "range past the end of {text:?}");
                assert!(text.is_char_boundary(start) && text.is_char_boundary(end));
                previous_end = end;
            }
        }
    }

    /// A refined range never covers a whole multi-word line unless the line
    /// really did change entirely - the point of refinement is that the
    /// unchanged parts stay unmarked.
    #[test]
    fn a_shared_prefix_and_suffix_are_left_unmarked() {
        let lines = [
            (LineKind::Del, "    style = style.bg(old);"),
            (LineKind::Add, "    style = style.bg(new);"),
        ];
        let refined = refine_hunk(&lines);

        assert_eq!(covered(lines[0].1, &refined[0]), vec!["old"]);
        assert_eq!(covered(lines[1].1, &refined[1]), vec!["new"]);
    }

    /// The case that motivated the threshold: a block of removed lines
    /// replaced by one added line refines to nearly every character, and
    /// painting that would put back the wall of colour the design set out
    /// to avoid.
    #[test]
    fn a_wholesale_rewrite_is_left_to_the_line_colours() {
        let lines = [
            (LineKind::Del, "[[package]]"),
            (LineKind::Del, "name = \"bit-set\""),
            (LineKind::Del, "version = \"0.8.0\""),
            (LineKind::Del, "dependencies = ["),
            (LineKind::Add, " \"bit-vec\","),
        ];
        assert!(refine_hunk(&lines).iter().all(Ranges::is_empty));
    }

    /// ...but a pair sharing most of its text still refines, which is the
    /// whole point - the threshold must not swallow the ordinary case.
    #[test]
    fn an_ordinary_edit_still_refines_under_the_threshold() {
        let lines = [
            (LineKind::Del, "    let total = compute(a, b, c);"),
            (LineKind::Add, "    let total = compute(a, b, d);"),
        ];
        let refined = refine_hunk(&lines);
        assert_eq!(covered(lines[0].1, &refined[0]), vec!["c"]);
        assert_eq!(covered(lines[1].1, &refined[1]), vec!["d"]);
    }

    /// Two lines with nothing at all in common are a replacement, not an
    /// edit: marking every character adds nothing the `-`/`+` and the line
    /// colours weren't already saying.
    #[test]
    fn a_line_replaced_outright_refines_to_nothing() {
        let lines = [(LineKind::Del, "alpha"), (LineKind::Add, "bravo")];
        assert!(refine_hunk(&lines).iter().all(Ranges::is_empty));
    }

    #[test]
    fn a_multibyte_line_refines_on_character_boundaries() {
        let lines = [
            (LineKind::Del, "let msg = \"héllo wörld\";"),
            (LineKind::Add, "let msg = \"héllo there\";"),
        ];
        let refined = refine_hunk(&lines);

        assert_eq!(covered(lines[0].1, &refined[0]), vec!["wörld"]);
        assert_eq!(covered(lines[1].1, &refined[1]), vec!["there"]);
    }
}
