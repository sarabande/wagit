//! Appending a rule to an ignore file, as `magit--gitignore` does.
//!
//! The text half is pure and lives here; only the read/write is in
//! [`crate::service`] - the same split `conflict` uses, and for the same
//! reason: what the file should end up containing is testable without a
//! repository on disk.
//!
//! Three details of magit's own function are load-bearing, and none is
//! obvious from the outside:
//!
//! - it opens a line first when the existing file does not end in a
//!   newline (`(unless (bolp) (insert "\n"))`), so a rule never lands
//!   glued to the last one;
//! - it **doubles runs of backslashes** in the rule
//!   (`replace-regexp-in-string "\\(\\\\*\\)" "\\1\\1"`), because a
//!   gitignore pattern treats `\` as an escape and a path containing one
//!   has to survive being read back;
//! - it always terminates the rule with a newline of its own.

/// `magit--gitignore`'s escaping: every run of backslashes is repeated, so
/// `a\b` is written `a\\b` and reads back as the literal path.
fn escape(rule: &str) -> String {
    rule.replace('\\', "\\\\")
}

/// What `file` should contain once `rule` has been added to it. `existing`
/// is empty for a file that does not exist yet, which is the same case as
/// an empty one.
pub fn append_rule(existing: &str, rule: &str) -> String {
    let mut out = String::with_capacity(existing.len() + rule.len() + 2);
    out.push_str(existing);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    out.push_str(&escape(rule));
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_is_appended_on_a_line_of_its_own() {
        assert_eq!(append_rule("target\n", "/build"), "target\n/build\n");
    }

    /// Magit opens a line first when the file does not end in one, rather
    /// than gluing the new rule onto the last.
    #[test]
    fn a_file_not_ending_in_a_newline_gets_one_first() {
        assert_eq!(append_rule("target", "/build"), "target\n/build\n");
    }

    /// A file that does not exist yet reads as empty, and must not gain a
    /// leading blank line.
    #[test]
    fn an_absent_file_starts_with_the_rule_itself() {
        assert_eq!(append_rule("", "/build"), "/build\n");
    }

    /// `magit--gitignore` doubles runs of backslashes: a gitignore pattern
    /// reads `\` as an escape, so a path containing one has to be written
    /// twice to survive.
    #[test]
    fn backslashes_are_doubled_the_way_magit_escapes_them() {
        assert_eq!(append_rule("", "a\\b"), "a\\\\b\n");
        assert_eq!(append_rule("", "a\\\\b"), "a\\\\\\\\b\n");
    }
}
