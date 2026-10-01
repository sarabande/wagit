//! `git show --format= --shortstat <rev>`'s one line, parsed into the three
//! numbers magit's shortstat margin prints.
//!
//! This is the read half of `magit-log-format-shortstat-margin`
//! (magit-log.el:1716), which is one `magit-git-string` followed by one
//! regexp:
//!
//! ```elisp
//! "\\([0-9]+\\) files? changed, \
//!  \\(?:\\([0-9]+\\) insertions?(\\+)\\)?\
//!  \\(?:\\(?:, \\)?\\([0-9]+\\) deletions?(-)\\)?\\'"
//! ```
//!
//! Pure text, so it lives here rather than in `service.rs` - the
//! `conflict.rs` split, for the same reason: only the command that
//! produces the line needs a repository.
//!
//! **Both count groups are optional and neither is the same as zero**,
//! which is the one thing about this that cannot be guessed. Measured
//! against git 2.55 rather than assumed: a commit that only changes a
//! file's mode prints `1 file changed, 0 insertions(+), 0 deletions(-)`,
//! where a pure addition prints `1 file changed, 1 insertion(+)` and omits
//! the deletions clause outright. Magit's `magit-bind-match-strings` binds
//! an unmatched group to nil and renders it as the empty string, so those
//! two commits produce visibly different margins - which is why the counts
//! are `Option<u32>` rather than defaulted to 0.

use wagit_domain::types::ShortStat;

/// Parses git's shortstat line, or `None` when it is not one.
///
/// `None` covers every case magit's own `if-let`/`string-match` pair
/// declines: a commit whose diff is empty (git prints nothing at all, so
/// `magit-git-string` hands back nil), and any line the regexp does not
/// match to its end.
pub fn parse(line: &str) -> Option<ShortStat> {
    // `\\([0-9]+\\) files? changed, ` - the only fixed clause. Split on
    // the literal that follows the unit so the singular/plural `s?` costs
    // nothing, then read the count back off the head.
    let (head, rest) = line.rsplit_once(" changed, ")?;
    let head = head
        .strip_suffix(" files")
        .or_else(|| head.strip_suffix(" file"))?;
    let files = trailing_count(head)?;

    // `\\(?:\\([0-9]+\\) insertions?(\\+)\\)?` then
    // `\\(?:\\(?:, \\)?\\([0-9]+\\) deletions?(-)\\)?` then `\\'`.
    // Each clause is optional, and the separator belongs to the *second*
    // one - which is what lets a deletions-only line stand on its own.
    let (insertions, rest) = match take_count(rest, "insertion", "(+)") {
        Some((count, rest)) => (Some(count), rest),
        None => (None, rest),
    };
    let rest = rest.strip_prefix(", ").unwrap_or(rest);
    let (deletions, rest) = match take_count(rest, "deletion", "(-)") {
        Some((count, rest)) => (Some(count), rest),
        None => (None, rest),
    };

    // `\\'`: the regexp is anchored at the end of the string, so anything
    // left over means this line was never a shortstat and the margin stays
    // blank rather than reporting a partial reading of it.
    rest.is_empty().then_some(ShortStat {
        files,
        insertions,
        deletions,
    })
}

/// `\\([0-9]+\\) <unit>s? <suffix>` at the front of `rest`, and what
/// follows it.
fn take_count<'a>(rest: &'a str, unit: &str, suffix: &str) -> Option<(u32, &'a str)> {
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    let after = &rest[digits.len()..];
    // Plural first: `"insertions"` also starts with `"insertion"`, so
    // trying the singular first would leave a stray `s` for the suffix
    // check to reject.
    let after = after
        .strip_prefix(&format!(" {unit}s"))
        .or_else(|| after.strip_prefix(&format!(" {unit}")))?;
    let after = after.strip_prefix(suffix)?;
    Some((digits.parse().ok()?, after))
}

/// The run of digits ending `head`, which is where the file count sits
/// once its unit has been stripped. git prefixes the line with a space,
/// so there is always something before the number.
fn trailing_count(head: &str) -> Option<u32> {
    let digits: String = head
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The ordinary shape, and the one where both optional clauses are
    /// present.
    #[test]
    fn a_line_with_both_counts_reads_all_three_numbers() {
        assert_eq!(
            parse(" 3 files changed, 12 insertions(+), 4 deletions(-)"),
            Some(ShortStat {
                files: 3,
                insertions: Some(12),
                deletions: Some(4),
            })
        );
    }

    /// `insertions?`/`files?` - git writes the singular for one, and a
    /// parser expecting the plural finds nothing.
    #[test]
    fn the_singular_unit_names_are_accepted() {
        assert_eq!(
            parse(" 1 file changed, 2 insertions(+), 1 deletion(-)"),
            Some(ShortStat {
                files: 1,
                insertions: Some(2),
                deletions: Some(1),
            })
        );
    }

    /// A pure addition omits the deletions clause entirely rather than
    /// printing a zero - the distinction the `Option`s exist for.
    #[test]
    fn an_addition_only_commit_has_no_deletions_clause() {
        assert_eq!(
            parse(" 1 file changed, 1 insertion(+)"),
            Some(ShortStat {
                files: 1,
                insertions: Some(1),
                deletions: None,
            })
        );
    }

    /// A deletion-only commit omits the *first* clause, so the `", "`
    /// separator is absent too - which is why the separator belongs to the
    /// deletions clause rather than sitting between the two.
    #[test]
    fn a_deletion_only_commit_has_no_separator_before_its_count() {
        assert_eq!(
            parse(" 1 file changed, 4 deletions(-)"),
            Some(ShortStat {
                files: 1,
                insertions: None,
                deletions: Some(4),
            })
        );
    }

    /// Measured against git 2.55: a commit that only flips a file's
    /// executable bit prints both clauses *as zeroes*. Absent and zero
    /// must not collapse into one another - magit renders the first as
    /// blank and the second as `0+`.
    #[test]
    fn a_mode_only_change_reports_zero_rather_than_omitting_the_clause() {
        assert_eq!(
            parse(" 1 file changed, 0 insertions(+), 0 deletions(-)"),
            Some(ShortStat {
                files: 1,
                insertions: Some(0),
                deletions: Some(0),
            })
        );
    }

    /// git prints nothing for a commit with an empty diff, which is the
    /// case magit's `if-let` declines before its regexp ever runs.
    #[test]
    fn an_empty_line_is_not_a_shortstat() {
        assert_eq!(parse(""), None);
    }

    /// `\\'` anchors the regexp at the end of the string. Without it a
    /// line that merely *starts* like a shortstat would be read as one,
    /// reporting numbers that describe something else.
    #[test]
    fn a_line_with_anything_after_the_counts_is_refused() {
        assert_eq!(parse(" 1 file changed, 1 insertion(+) and more"), None);
        assert_eq!(parse(" 1 file changed, 1 insertion(+),"), None);
    }

    /// The unit names are part of the grammar, not decoration.
    #[test]
    fn a_line_whose_units_do_not_match_is_refused() {
        assert_eq!(parse(" 1 file changed, 1 addition(+)"), None);
        assert_eq!(parse(" 1 thing changed, 1 insertion(+)"), None);
    }
}
