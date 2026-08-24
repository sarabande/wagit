//! Parsing `git diff`'s combined output for an unmerged path.
//!
//! This is the one read that shells out rather than going through gix:
//! gix has no combined diff, and reconstructing one from the three index
//! stages would be reimplementing `git diff --cc` rather than reading it.
//!
//! A combined diff carries one prefix column per parent - two, for an
//! ordinary merge - where `+` in column *i* means "not present in parent
//! *i*". Magit classifies a line as added if any column holds `+` and
//! removed if any holds `-` (`magit-diff-hunk-line` counts with exactly
//! that rule), and paints the conflict regions by tracking which side the
//! last marker opened. Both are reproduced here.

use wagit_domain::types::{ConflictPart, DiffLine, Hunk};

/// `(parent count, the first parent's range, the result's range)` - named
/// because three anonymous numeric pairs in a row say nothing about which
/// side each belongs to.
type CombinedHeader = (usize, (u32, u32), (u32, u32));

/// Splits `@@@ -1,3 -1,3 +1,9 @@@` into the parent count, the first
/// parent's range, and the result range.
///
/// Only the *first* parent's range is kept. wagit's gutter has one old
/// column where a combined diff has one per parent, and `Hunk::header`
/// renders the single-parent form - so the header states a range that is
/// true of one parent rather than one that is true of none.
fn parse_header(line: &str) -> Option<CombinedHeader> {
    fn range(text: &str) -> Option<(u32, u32)> {
        let mut parts = text.split(',');
        let start = parts.next()?.parse().ok()?;
        Some((start, parts.next().map_or(1, |c| c.parse().unwrap_or(1))))
    }

    let body = line.trim_start_matches('@');
    let body = body.split('@').next()?.trim();
    let mut parents = 0;
    let mut first_old = None;
    let mut new_range = None;
    for part in body.split_whitespace() {
        if let Some(rest) = part.strip_prefix('-') {
            parents += 1;
            first_old = first_old.or_else(|| range(rest));
        } else if let Some(rest) = part.strip_prefix('+') {
            new_range = range(rest);
        }
    }
    Some((parents.max(1), first_old?, new_range?))
}

/// Which conflict part a marker line opens, if it is one. Magit matches
/// `^\+\+?([<=|>]){7}`, so the marker may sit behind one or two `+`s.
fn heading_part(text: &str) -> Option<ConflictPart> {
    let marker = text.chars().next()?;
    if !text.starts_with(&marker.to_string().repeat(7)) {
        return None;
    }
    match marker {
        '<' => Some(ConflictPart::OurHeading),
        '|' => Some(ConflictPart::BaseHeading),
        '=' | '>' => Some(ConflictPart::TheirHeading),
        _ => None,
    }
}

/// The part that *follows* a heading, or `None` once the conflict closes.
fn body_part(heading: ConflictPart, text: &str) -> Option<ConflictPart> {
    match heading {
        ConflictPart::OurHeading => Some(ConflictPart::Our),
        ConflictPart::BaseHeading => Some(ConflictPart::Base),
        // `=======` opens their side; `>>>>>>>` closes the conflict.
        ConflictPart::TheirHeading if text.starts_with('=') => Some(ConflictPart::Their),
        _ => None,
    }
}

/// Turns `git diff`'s combined output into wagit's hunks.
pub fn parse(text: &str) -> Vec<Hunk> {
    let mut hunks: Vec<Hunk> = Vec::new();
    let mut parents = 2;
    let mut new_lineno = 0;
    // The first parent's numbering, tracked alongside the result's. A
    // combined diff has no single "old" side, so the gutter shows the one
    // parent the hunk header also states - echoing the result number there
    // would read as an old line number that never existed.
    let mut old_lineno = 0;
    let mut inside: Option<ConflictPart> = None;

    for line in text.lines() {
        if line.starts_with("@@") {
            if let Some((n, (old_start, old_count), (new_start, new_count))) = parse_header(line) {
                parents = n;
                new_lineno = new_start;
                old_lineno = old_start;
                inside = None;
                hunks.push(Hunk {
                    old_start,
                    old_count,
                    new_start,
                    new_count,
                    lines: Vec::new(),
                });
            }
            continue;
        }
        let Some(hunk) = hunks.last_mut() else {
            continue;
        };
        if line.len() < parents {
            continue;
        }
        let (marker, body) = line.split_at(parents);
        if !marker.chars().all(|c| matches!(c, '+' | '-' | ' ')) {
            continue; // "diff --cc", "index ...", "--- a/f", "+++ b/f"
        }

        // A line missing from every parent is not in the result either.
        let removed = marker.contains('-');
        if removed {
            hunk.lines.push(DiffLine::Del {
                text: body.to_string(),
                old_lineno,
            });
            old_lineno += 1;
            continue;
        }

        let part = match heading_part(body) {
            Some(heading) => {
                inside = body_part(heading, body);
                Some(heading)
            }
            None => inside,
        };

        hunk.lines.push(match part {
            Some(part) => DiffLine::Conflict {
                text: body.to_string(),
                marker: marker.to_string(),
                part,
                new_lineno,
            },
            None if marker.contains('+') => DiffLine::Add {
                text: body.to_string(),
                new_lineno,
            },
            None => DiffLine::Context {
                text: body.to_string(),
                old_lineno,
                new_lineno,
            },
        });
        new_lineno += 1;
        // Present in the first parent unless its own column says otherwise.
        if !marker.starts_with('+') {
            old_lineno += 1;
        }
    }
    hunks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real `git diff` output for a both-modified conflict, verbatim.
    const CONFLICTED: &str = "\
diff --cc f.txt
index 22228a707d53,8545681321b3..000000000000
--- a/f.txt
+++ b/f.txt
@@@ -1,3 -1,3 +1,9 @@@
  line1
++<<<<<<< HEAD
 +OURS
++||||||| 8114296d4eca
++line2
++=======
+ THEIRS
++>>>>>>> other
  line3
";

    fn parts(hunk: &Hunk) -> Vec<String> {
        hunk.lines
            .iter()
            .map(|line| match line {
                DiffLine::Context { text, .. } => format!("context {text}"),
                DiffLine::Add { text, .. } => format!("add {text}"),
                DiffLine::Del { text, .. } => format!("del {text}"),
                DiffLine::Conflict { text, part, .. } => format!("{part:?} {text}"),
                DiffLine::NoNewline => "no newline".to_string(),
            })
            .collect()
    }

    /// The point of the whole exercise: the three candidate versions are
    /// told apart, rather than every marker line reading as an addition.
    #[test]
    fn each_side_of_a_conflict_is_labelled_with_the_side_it_belongs_to() {
        let hunks = parse(CONFLICTED);
        assert_eq!(hunks.len(), 1);

        assert_eq!(
            parts(&hunks[0]),
            vec![
                "context line1",
                "OurHeading <<<<<<< HEAD",
                "Our OURS",
                "BaseHeading ||||||| 8114296d4eca",
                "Base line2",
                "TheirHeading =======",
                "Their THEIRS",
                "TheirHeading >>>>>>> other",
                "context line3",
            ]
        );
    }

    /// Magit's own rule: a line's prefix has one column per parent, and the
    /// marker text is kept because there is no single sign to reduce it to.
    #[test]
    fn the_prefix_columns_are_kept_verbatim() {
        let hunks = parse(CONFLICTED);
        let markers: Vec<&str> = hunks[0]
            .lines
            .iter()
            .filter_map(|l| match l {
                DiffLine::Conflict { marker, .. } => Some(marker.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(markers, vec!["++", " +", "++", "++", "++", "+ ", "++"]);
    }

    /// The gutter's old column follows the *first parent*, the same side
    /// the hunk header states. A conflict's marker lines are in no parent,
    /// so they do not advance it.
    #[test]
    fn context_lines_carry_the_first_parents_numbering() {
        let hunks = parse(CONFLICTED);
        let context: Vec<(u32, u32)> = hunks[0]
            .lines
            .iter()
            .filter_map(|l| match l {
                DiffLine::Context {
                    old_lineno,
                    new_lineno,
                    ..
                } => Some((*old_lineno, *new_lineno)),
                _ => None,
            })
            .collect();
        assert_eq!(
            context,
            vec![(1, 1), (3, 9)],
            "line1 and line3 are lines 1 and 3 of our side"
        );
    }

    #[test]
    fn result_line_numbers_run_over_the_whole_hunk() {
        let hunks = parse(CONFLICTED);
        let numbers: Vec<u32> = hunks[0]
            .lines
            .iter()
            .map(|l| match l {
                DiffLine::Context { new_lineno, .. }
                | DiffLine::Add { new_lineno, .. }
                | DiffLine::Conflict { new_lineno, .. } => *new_lineno,
                DiffLine::Del { old_lineno, .. } => *old_lineno,
                // Unreachable, and checked rather than assumed: a real
                // `git diff --cc` over a conflicted file that genuinely
                // ends mid-line emits no `\ No newline` line at all, so
                // this parser has none to read.
                DiffLine::NoNewline => panic!("a combined diff carries no no-newline marker"),
            })
            .collect();
        assert_eq!(numbers, vec![1, 2, 3, 4, 5, 6, 7, 8, 9]);
    }

    #[test]
    fn a_header_with_no_hunks_yields_nothing() {
        assert!(parse("diff --cc f.txt\nindex 1,2..3\n--- a/f.txt\n+++ b/f.txt\n").is_empty());
    }

    /// The parent count is how many `-` ranges the header carries, and the
    /// range kept is the first parent's - a header claiming `-1,0` would be
    /// true of no parent at all.
    #[test]
    fn the_header_yields_the_parent_count_and_the_first_parents_range() {
        assert_eq!(
            parse_header("@@@ -1,3 -1,3 +1,9 @@@"),
            Some((2, (1, 3), (1, 9)))
        );
        assert_eq!(parse_header("@@ -1,3 +4,9 @@"), Some((1, (1, 3), (4, 9))));
        assert_eq!(
            parse_header("@@@@ -1 -1 -1 +2,9 @@@@"),
            Some((3, (1, 1), (2, 9)))
        );
    }

    #[test]
    fn the_hunk_header_states_a_range_true_of_the_first_parent() {
        let hunks = parse(CONFLICTED);
        assert_eq!((hunks[0].old_start, hunks[0].old_count), (1, 3));
        assert_eq!((hunks[0].new_start, hunks[0].new_count), (1, 9));
    }
}
