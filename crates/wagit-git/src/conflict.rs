//! Rewriting a conflict region in a worktree file - magit's
//! `smerge-keep-upper`/`-base`/`-lower`, reached through `k`.
//!
//! Emacs does this by visiting the file and letting `smerge-mode` operate
//! on the buffer. wagit has no buffer, so the region is located and
//! replaced here. Pure text in, pure text out: the file read and write live
//! in `service.rs`, which keeps this unit-testable without a repository.

use wagit_domain::merge::{Keep, Side};

/// The lines of one conflict region: where it starts and ends, and the
/// slices belonging to each side.
struct Region {
    start: usize,
    end: usize,
    ours: (usize, usize),
    base: Option<(usize, usize)>,
    theirs: (usize, usize),
}

fn marker(line: &str, ch: char) -> bool {
    line.starts_with(&ch.to_string().repeat(7))
}

/// The first conflict region containing or following `from` (a 0-based line
/// index). `None` if there is none, or if the markers are malformed - a
/// half-written conflict is not something to guess at.
fn find_region(lines: &[&str], from: usize) -> Option<Region> {
    let start = (0..lines.len()).find(|&i| {
        marker(lines[i], '<') && (i >= from || region_end(lines, i).is_some_and(|e| e >= from))
    })?;
    let end = region_end(lines, start)?;

    let base_at = (start + 1..end).find(|&i| marker(lines[i], '|'));
    let sep = (start + 1..end).find(|&i| marker(lines[i], '='))?;

    Some(Region {
        start,
        end,
        ours: (start + 1, base_at.unwrap_or(sep)),
        base: base_at.map(|b| (b + 1, sep)),
        theirs: (sep + 1, end),
    })
}

fn region_end(lines: &[&str], start: usize) -> Option<usize> {
    (start + 1..lines.len()).find(|&i| marker(lines[i], '>'))
}

/// Replaces the conflict region at or after `line` (1-based, as the diff
/// gutter shows it) with the chosen side, and returns the whole file.
///
/// `None` when there is no conflict there - the caller reports that rather
/// than writing the file back unchanged.
pub fn keep_side(text: &str, line: u32, side: Side) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let from = (line as usize).saturating_sub(1);
    let region = find_region(&lines, from)?;

    let kept: &[&str] = match side {
        Side::Ours => &lines[region.ours.0..region.ours.1],
        Side::Theirs => &lines[region.theirs.0..region.theirs.1],
        // No `|||||||` means the merge recorded no base for this region -
        // keeping it is keeping nothing, which is what smerge does too.
        Side::Conflict => return None,
    };

    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    out.extend_from_slice(&lines[..region.start]);
    out.extend_from_slice(kept);
    out.extend_from_slice(&lines[region.end + 1..]);

    let mut joined = out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    Some(joined)
}

/// Replaces the region at or after `line` with one of the three versions.
pub fn keep_hunk_side(text: &str, line: u32, side: Keep) -> Option<String> {
    if side != Keep::Base {
        return keep_side(
            text,
            line,
            if side == Keep::Ours {
                Side::Ours
            } else {
                Side::Theirs
            },
        );
    }
    let lines: Vec<&str> = text.lines().collect();
    let region = find_region(&lines, (line as usize).saturating_sub(1))?;
    let (from, to) = region.base?;

    let mut out: Vec<&str> = Vec::with_capacity(lines.len());
    out.extend_from_slice(&lines[..region.start]);
    out.extend_from_slice(&lines[from..to]);
    out.extend_from_slice(&lines[region.end + 1..]);

    let mut joined = out.join("\n");
    if text.ends_with('\n') {
        joined.push('\n');
    }
    Some(joined)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFLICTED: &str = "\
line1
<<<<<<< HEAD
OURS
||||||| 8114296
line2
=======
THEIRS
>>>>>>> other
line3
";

    #[test]
    fn keeping_ours_leaves_our_side_and_removes_every_marker() {
        assert_eq!(
            keep_side(CONFLICTED, 3, Side::Ours).unwrap(),
            "line1\nOURS\nline3\n"
        );
    }

    #[test]
    fn keeping_theirs_leaves_their_side() {
        assert_eq!(
            keep_side(CONFLICTED, 7, Side::Theirs).unwrap(),
            "line1\nTHEIRS\nline3\n"
        );
    }

    #[test]
    fn keeping_the_base_leaves_the_common_ancestors_version() {
        assert_eq!(
            keep_hunk_side(CONFLICTED, 5, Keep::Base).unwrap(),
            "line1\nline2\nline3\n"
        );
    }

    /// The line you are standing on picks the region, not the side: `k` on
    /// any line of a conflict resolves *that* conflict.
    #[test]
    fn any_line_inside_the_region_selects_it() {
        for line in 2..=8 {
            assert_eq!(
                keep_side(CONFLICTED, line, Side::Ours).unwrap(),
                "line1\nOURS\nline3\n",
                "line {line}"
            );
        }
    }

    /// Magit searches forward when point is not inside a conflict, which is
    /// what `k` on a hunk heading does.
    #[test]
    fn a_line_before_the_conflict_finds_the_next_one() {
        assert_eq!(
            keep_side(CONFLICTED, 1, Side::Theirs).unwrap(),
            "line1\nTHEIRS\nline3\n"
        );
    }

    #[test]
    fn only_the_region_at_point_is_resolved_when_there_are_several() {
        let two = "a\n<<<<<<< HEAD\nX\n=======\nY\n>>>>>>> o\nb\n<<<<<<< HEAD\nP\n=======\nQ\n>>>>>>> o\nc\n";
        let after = keep_side(two, 3, Side::Ours).unwrap();
        assert_eq!(
            after, "a\nX\nb\n<<<<<<< HEAD\nP\n=======\nQ\n>>>>>>> o\nc\n",
            "the second conflict is untouched"
        );
    }

    #[test]
    fn a_conflict_with_no_recorded_base_still_resolves_either_side() {
        let no_base = "a\n<<<<<<< HEAD\nX\n=======\nY\n>>>>>>> o\nb\n";
        assert_eq!(keep_side(no_base, 3, Side::Ours).unwrap(), "a\nX\nb\n");
        assert_eq!(keep_side(no_base, 3, Side::Theirs).unwrap(), "a\nY\nb\n");
        assert_eq!(
            keep_hunk_side(no_base, 3, Keep::Base),
            None,
            "there is no base to keep"
        );
    }

    #[test]
    fn a_file_with_no_conflict_yields_nothing_rather_than_rewriting_it() {
        assert_eq!(keep_side("a\nb\nc\n", 2, Side::Ours), None);
    }

    /// A half-written conflict is not something to guess at.
    #[test]
    fn an_unterminated_conflict_is_left_alone() {
        assert_eq!(
            keep_side("a\n<<<<<<< HEAD\nX\n=======\nY\n", 3, Side::Ours),
            None
        );
    }

    #[test]
    fn a_file_without_a_trailing_newline_keeps_not_having_one() {
        let text = "a\n<<<<<<< HEAD\nX\n=======\nY\n>>>>>>> o\nb";
        assert_eq!(keep_side(text, 3, Side::Ours).unwrap(), "a\nX\nb");
    }
}
