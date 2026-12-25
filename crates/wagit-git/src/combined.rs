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

use wagit_domain::types::{ChangeKind, ConflictPart, DiffLine, EntryMode, FileEntry, Hunk};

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

/// One whole commit's worth of patch text, split into per-file entries -
/// `-X --diff-merges=`'s reader (#73), where [`parse`] above reads the
/// single-path output the status buffer's conflict rows use.
///
/// **Three header spellings, because `--diff-merges=` produces all
/// three** and which one appears is the value asked for, not a detail:
/// `first-parent` prints an ordinary `diff --git a/p b/p`, `combined`
/// prints `diff --combined p`, and `dense-combined` prints `diff --cc p`.
/// Checked against real `git show` under each value rather than assumed.
/// A single parser handles them because everything below the header line
/// is the same shape either way - [`parse`] already reads a `@@` header
/// as one parent and `@@@` as two.
///
/// The path is taken from the header rather than from the `+++ b/...`
/// line, which a deletion does not have.
pub fn parse_files(text: &str) -> Vec<FileEntry> {
    let mut entries: Vec<(String, String)> = Vec::new();
    for line in text.lines() {
        if let Some(path) = header_path(line) {
            entries.push((path, String::new()));
            continue;
        }
        if let Some((_, body)) = entries.last_mut() {
            body.push_str(line);
            body.push('\n');
        }
    }
    entries
        .into_iter()
        .map(|(path, body)| {
            let path = rename_or_copy_to_path(&body).unwrap_or(path);
            FileEntry {
                path,
                old_path: None,
                kind: change_kind(&body),
                mode: entry_mode(&body),
                hunks: parse(&body),
            }
        })
        .collect()
}

/// A rename or copy's destination, read off the `rename to`/`copy to` line
/// git prints right below the header - unlike the header itself, which
/// [`git_header_path`]'s fallback cannot always split unambiguously (#90:
/// a new path that itself contains `" b/"` defeats its last-`" b/"` rule).
/// git never quotes this line either, but it needs no splitting at all -
/// the whole rest of the line *is* the path - so it is preferred over the
/// header-parsed guess whenever a body carries one.
fn rename_or_copy_to_path(body: &str) -> Option<String> {
    body.lines().find_map(|line| {
        line.strip_prefix("rename to ")
            .or_else(|| line.strip_prefix("copy to "))
            .map(str::to_string)
    })
}

/// What the merge did to this path, read off git's own header block.
///
/// **Not hardcoded to `Modified`, though every fixture that reached this
/// first was one.** A `first-parent` merge diff carries `new file mode` /
/// `deleted file mode` lines like any other two-way diff - confirmed
/// against real `git show --diff-merges=first-parent` on a merge that
/// removed a file. This repo has a recorded history of a hardcoded
/// `kind`/`mode` here turning into silent corruption downstream, and it is
/// reachable rather than theoretical: a revision buffer offers `a`/`v`
/// (`magit-diff-type` resolves `'committed` for the whole buffer), so
/// these values reach `patch_preamble`, whose `/dev/null` side needs the
/// mode line to be right or `git apply` fails - and, for an executable,
/// used to succeed while dropping the `+x`.
fn change_kind(body: &str) -> ChangeKind {
    for line in body.lines() {
        if line.starts_with("new file mode ") {
            return ChangeKind::Added;
        }
        if line.starts_with("deleted file mode ") {
            return ChangeKind::Deleted;
        }
    }
    ChangeKind::Modified
}

/// The file's mode, from whichever header line states it: `new file
/// mode`/`deleted file mode` for the two one-sided cases, `new mode` for a
/// mode change, and otherwise the trailing field of the `index` line.
///
/// A combined (`--cc`/`--combined`) header's `index` line names one blob
/// per parent and carries no trailing mode, so those fall through to
/// `Regular` - which is what they are unless one of the explicit lines
/// above said otherwise.
fn entry_mode(body: &str) -> EntryMode {
    let mut from_index = None;
    for line in body.lines() {
        for prefix in ["new file mode ", "deleted file mode ", "new mode "] {
            if let Some(mode) = line.strip_prefix(prefix) {
                return mode_from(mode.trim());
            }
        }
        if let Some(rest) = line.strip_prefix("index ") {
            from_index = rest.split_whitespace().nth(1).map(mode_from);
        }
    }
    from_index.unwrap_or(EntryMode::Regular)
}

/// git's octal file modes, as `FileEntry` spells them.
fn mode_from(mode: &str) -> EntryMode {
    match mode {
        "100755" => EntryMode::Executable,
        "120000" => EntryMode::Symlink,
        "160000" => EntryMode::Gitlink,
        _ => EntryMode::Regular,
    }
}

/// The path a `diff` header names, if the line is one.
///
/// `diff --combined <p>` and `diff --cc <p>` state it once and bare.
/// `diff --git a/<p> b/<p>` states it twice, and **the path may contain
/// both spaces and the literal `" b/"`** - checked against real git, which
/// emits `diff --git a/my b/file.txt b/my b/file.txt` for a file called
/// `my b/file.txt` and quotes nothing. So neither splitting on whitespace
/// nor on the first `" b/"` is right; both were written first and both
/// mangle that path.
///
/// See [`git_header_path`] for what replaced them.
fn header_path(line: &str) -> Option<String> {
    if let Some(rest) = line.strip_prefix("diff --git ") {
        return Some(git_header_path(rest).unwrap_or_else(|| rest.to_string()));
    }
    for prefix in ["diff --combined ", "diff --cc "] {
        if let Some(path) = line.strip_prefix(prefix) {
            return Some(path.to_string());
        }
    }
    None
}

/// The `a/<old> b/<new>` half of [`header_path`], split out so every shape
/// real git emits can be tested without building a diff for each.
///
/// **The two halves are not always the same path**, which the first cut
/// assumed ("a merge diff renames nothing") and a real
/// `git show --diff-merges=first-parent` disproved: with `diff.renames` on
/// - git's default since 2.9 - a merge whose first-parent diff includes a
///   rename emits `diff --git a/old.txt b/new.txt`. The *new* name is the
///   one wanted, since that is the path the commit produced.
///
/// So the equal-halves case is solved by arithmetic (`"a/" + p + " b/" + p`
/// is `2 + n + 3 + n` bytes, so `n = (len - 5) / 2`), which is what handles
/// a path containing `" b/"`; and the unequal case falls back to the last
/// `" b/"` rather than the first, since the *new* path is what follows the
/// final separator. That fallback is reached only by a rename or a copy,
/// where the equal-halves arithmetic cannot apply at all - and on its own
/// it genuinely truncates rather than merely risks it, whenever the *new*
/// path itself contains `" b/"` (#90: `rfind` lands on the separator
/// inside the new path, not the one git meant). `parse_files` is what
/// saves it: a rename/copy header is always followed by an unambiguous
/// `rename to`/`copy to` line, which it prefers over this guess. This
/// function's return value is therefore only ever the *final* answer for
/// the equal-halves case; for a rename/copy it is a fallback of a
/// fallback, kept because a body line missing entirely is not something
/// real git produces but is not a guarantee this function can make on its
/// own.
fn git_header_path(rest: &str) -> Option<String> {
    let n = rest.len().checked_sub(5)?.checked_div(2)?;
    if let (Some(a), Some(b)) = (rest.get(..2 + n), rest.get(2 + n..))
        && let Some(path) = a.strip_prefix("a/")
        && b == format!(" b/{path}")
    {
        return Some(path.to_string());
    }
    rest.rfind(" b/").map(|at| rest[at + 3..].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every header shape `--diff-merges=` can produce (#73), including
    /// **a path that contains both a space and the literal `" b/"`** -
    /// git emits that unquoted, so splitting on either mangles it. Both
    /// wrong splits were written first and are what this pins against:
    /// splitting on whitespace, and splitting on the first `" b/"`.
    #[test]
    fn a_diff_header_names_its_path_however_the_path_is_spelled() {
        let cases = [
            ("diff --git a/f.txt b/f.txt", "f.txt"),
            ("diff --git a/src/x.rs b/src/x.rs", "src/x.rs"),
            (
                "diff --git a/two words.txt b/two words.txt",
                "two words.txt",
            ),
            (
                "diff --git a/my b/file.txt b/my b/file.txt",
                "my b/file.txt",
            ),
            ("diff --combined f.txt", "f.txt"),
            ("diff --cc my b/file.txt", "my b/file.txt"),
            // A rename, which the equal-halves arithmetic cannot describe
            // - reachable through `--diff-merges=first-parent` whenever
            // the merge's first-parent diff renames anything, since
            // `diff.renames` is on by default. The *new* name is wanted.
            ("diff --git a/old.txt b/new.txt", "new.txt"),
            (
                "diff --git a/a.txt b/deeply/nested/b.txt",
                "deeply/nested/b.txt",
            ),
        ];
        for (line, want) in cases {
            assert_eq!(header_path(line).as_deref(), Some(want), "{line}");
        }
        assert_eq!(header_path("index abc..def 100644"), None);
        assert_eq!(header_path("@@@ -1,2 -1,2 +1,3 @@@"), None);
    }

    /// #90: a rename whose *new* path itself contains `" b/"` defeats the
    /// header's own last-`" b/"` fallback - `rfind` lands on the separator
    /// inside the new path rather than the one git actually meant, and
    /// truncates `foo b/bar.txt` down to `bar.txt`. Unlike the header,
    /// git's `rename to` line beneath it is never ambiguous, so
    /// `parse_files` has to prefer it over the header-parsed guess.
    #[test]
    fn a_renamed_new_path_containing_b_slash_is_not_truncated() {
        let text = "\
diff --git a/old.txt b/foo b/bar.txt
similarity index 100%
rename from old.txt
rename to foo b/bar.txt
";
        let entries = parse_files(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "foo b/bar.txt");
    }

    /// The same hazard for a copy, git's other rename-shaped header.
    #[test]
    fn a_copied_new_path_containing_b_slash_is_not_truncated() {
        let text = "\
diff --git a/old.txt b/foo b/bar.txt
similarity index 100%
copy from old.txt
copy to foo b/bar.txt
";
        let entries = parse_files(text);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].path, "foo b/bar.txt");
    }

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
