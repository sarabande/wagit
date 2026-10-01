//! What a reflog row says, which is not what `git reflog` prints.
//!
//! Magit reads `%gs` - git's own subject, e.g. `commit (amend): second
//! commit, amended` - and splits it in two: an *action* column of fixed
//! width and the message after it. Both halves are magit's own rules
//! (`magit-log-reflog-re`'s `refsub` group, then
//! `magit-reflog-format-subject`), and the result was dumped from a real
//! `magit-reflog-mode` buffer rather than inferred:
//!
//! ```text
//! 0baf57d 0  checkout         moving from topic to main
//! 4c78fa6 1  rebase finish    returning to refs/heads/topic
//! 0baf57d 5  amend            second commit, amended
//! 5f94c0a 7  merge            topic: Merge made by the 'ort' strategy.
//! ```
//!
//! Note the last two: `commit (amend)` shows as `amend` alone, and
//! `merge topic:` keeps `topic:` in the *message* because `merge ` is one
//! of four literal prefixes magit matches ahead of the general
//! `<word>: ` form.
//!
//! Written out rather than run as a regex, the same choice
//! [`crate::range::parse`] makes and for the same reason: the rules are
//! short, and spelling them out is what lets each one carry why it is
//! there.

/// A reflog subject, split into the column magit prints and the rest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Subject {
    /// The action column - `magit-reflog-format-subject`'s text, which it
    /// pads to 16 columns. Empty when the subject has no action prefix at
    /// all, which is what magit's optional `refsub` group answers.
    pub action: String,
    /// Everything after the prefix.
    pub summary: String,
}

/// The four prefixes `magit-log-reflog-re` matches *before* its general
/// `[^:\n]+: ` form, which is why `merge topic: ...` is a `merge` whose
/// message still names the branch.
const LITERAL_PREFIXES: [&str; 4] = ["merge ", "autosave ", "restart ", "rewritten "];

pub fn split(subject: &str) -> Subject {
    let Some((refsub, summary)) = split_refsub(subject) else {
        return Subject {
            action: String::new(),
            summary: subject.to_string(),
        };
    };
    Subject {
        action: action_text(refsub),
        summary: summary.to_string(),
    }
}

/// `magit-log-reflog-re`'s `refsub` group and the `msg` that follows it.
/// The literal prefixes are tried first, exactly as the alternation
/// orders them.
fn split_refsub(subject: &str) -> Option<(&str, &str)> {
    if let Some(prefix) = LITERAL_PREFIXES
        .iter()
        .find(|prefix| subject.starts_with(**prefix))
    {
        return Some(subject.split_at(prefix.len()));
    }
    // `[^:\n]+: `: a non-empty run holding neither a colon nor a newline,
    // then a colon and a space.
    let end = subject.find(": ")?;
    let command = &subject[..end];
    (!command.is_empty() && !command.contains('\n'))
        .then(|| (&subject[..end + 2], &subject[end + 2..]))
}

/// `magit-reflog-format-subject`, minus the padding a renderer applies.
///
/// The prefix arrives with its separator still on - `"commit (amend): "` -
/// and magit drops two characters when it holds a colon and one when it
/// does not, which is the `": "` and the trailing space of the literal
/// forms.
fn action_text(refsub: &str) -> String {
    let trimmed = &refsub[..refsub
        .len()
        .saturating_sub(if refsub.contains(':') { 2 } else { 1 })];
    let (command, rest) = match trimmed.split_once(' ') {
        Some((command, rest)) => (command, rest),
        None => (trimmed, ""),
    };
    let option = option_run(rest);
    let type_ = rest
        .strip_prefix(option.unwrap_or(""))
        .unwrap_or(rest)
        .trim_start()
        .strip_prefix('(')
        .and_then(|rest| rest.split_once(')'))
        .map(|(inside, _)| inside);
    // `commit` is the one command whose *type* replaces it: a plain
    // `commit:` shows as `commit`, but `commit (amend):` shows as `amend`
    // rather than as both.
    if command == "commit" {
        return type_.unwrap_or(command).to_string();
    }
    [Some(command), option, type_]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

/// `\(?: ?-[^ ]+\)+` - one or more space-separated words each beginning
/// with a dash, as `pull --rebase` produces. Returned as the slice of
/// `rest` it covers, so the caller can look past it for a `(type)`.
fn option_run(rest: &str) -> Option<&str> {
    let mut end = 0;
    for word in rest.split(' ') {
        if !word.starts_with('-') {
            break;
        }
        end += if end == 0 { 0 } else { 1 } + word.len();
    }
    (end > 0).then(|| &rest[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split_of(subject: &str) -> (String, String) {
        let subject = split(subject);
        (subject.action, subject.summary)
    }

    /// Every one of these was read off a real `magit-reflog-mode` buffer.
    #[test]
    fn the_action_column_matches_what_magit_prints() {
        assert_eq!(
            split_of("checkout: moving from topic to main"),
            ("checkout".into(), "moving from topic to main".into())
        );
        assert_eq!(
            split_of("rebase (finish): returning to refs/heads/topic"),
            (
                "rebase finish".into(),
                "returning to refs/heads/topic".into()
            )
        );
        assert_eq!(
            split_of("reset: moving to HEAD~1"),
            ("reset".into(), "moving to HEAD~1".into())
        );
    }

    /// `commit` is the arm where the type *replaces* the command rather
    /// than joining it, which is why an amend reads `amend` and not
    /// `commit amend`.
    #[test]
    fn a_commits_type_stands_in_for_the_command() {
        assert_eq!(
            split_of("commit (amend): second commit, amended"),
            ("amend".into(), "second commit, amended".into())
        );
        assert_eq!(
            split_of("commit (initial): first commit"),
            ("initial".into(), "first commit".into())
        );
        assert_eq!(
            split_of("commit: second commit"),
            ("commit".into(), "second commit".into())
        );
    }

    /// `merge ` is matched as a literal prefix ahead of the general
    /// `<word>: ` form, so the branch name stays in the message - dumped
    /// from magit, which prints `merge` beside `topic: Merge made ...`.
    #[test]
    fn a_literal_prefix_wins_over_the_colon_form() {
        assert_eq!(
            split_of("merge topic: Merge made by the 'ort' strategy."),
            (
                "merge".into(),
                "topic: Merge made by the 'ort' strategy.".into()
            )
        );
    }

    /// An option joins the command rather than replacing it - the one
    /// shape here taken from `magit-reflog-subject-re` rather than from a
    /// dump, no `pull --rebase` entry having been produced to read.
    #[test]
    fn an_option_joins_the_command() {
        assert_eq!(
            split_of("pull --rebase: Fast-forward"),
            ("pull --rebase".into(), "Fast-forward".into())
        );
    }

    /// `refsub` is optional in magit's own regex, and a subject that
    /// matches none of its forms is all message.
    #[test]
    fn a_subject_with_no_action_prefix_is_all_message() {
        assert_eq!(
            split_of("something git did not label"),
            (String::new(), "something git did not label".into())
        );
    }
}
