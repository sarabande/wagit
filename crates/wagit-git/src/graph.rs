//! Parsing `git log --graph`'s output into log-buffer lines.
//!
//! This is the second read that shells out rather than going through gix
//! (`combined` is the first), and for the same shape of reason: gix has no
//! commit-graph layout, and assigning lanes here would be reimplementing
//! git's `graph.c` rather than reading it. Git's layout has collapse,
//! expansion and lane reuse, and getting it *approximately* right is worse
//! than not drawing it - a graph that is subtly wrong on merges reads as
//! correct.
//!
//! The line format is magit's own, from `magit-log.el`'s `--format`
//! constant: fields separated by form feeds, with `--graph`'s columns
//! prepended by git. Magit splits them with `magit-log-heading-re`, whose
//! graph group is the character class `[-_/|\*o<>. ]*` - reused verbatim
//! below, because it is disjoint from hex and so needs no lookahead to
//! tell a graph from a hash.

use wagit_domain::types::{Commit, LogEntry};

/// `magit-log-heading-re`'s graph group: every character git's `--graph`
/// can draw.
fn is_graph_char(c: char) -> bool {
    matches!(
        c,
        '-' | '_' | '/' | '|' | '\\' | '*' | 'o' | '<' | '>' | '.' | ' '
    )
}

/// Splits a line into the graph columns git drew and whatever follows.
/// Safe without a lookahead because no hex digit is a graph character.
fn split_graph(line: &str) -> (&str, &str) {
    line.split_at(line.find(|c| !is_graph_char(c)).unwrap_or(line.len()))
}

fn parse_line(line: &str, decorate: &impl Fn(&str) -> Option<String>) -> Option<LogEntry> {
    let (graph, rest) = split_graph(line);
    // Nothing but graph characters: a fork or join line, which carries no
    // commit and which magit keeps verbatim.
    if rest.is_empty() {
        return Some(LogEntry::Graph(graph.to_string()));
    }
    let mut fields = rest.splitn(5, '\x0c');
    let full = fields.next()?;
    let sha = fields.next()?;
    let author = fields.next()?;
    let date = fields.next()?;
    let summary = fields.next()?;
    Some(LogEntry::Commit {
        graph: graph.to_string(),
        commit: Commit {
            sha: sha.to_string(),
            summary: summary.to_string(),
            decoration: decorate(full),
            author: author.to_string(),
            date: date.parse().unwrap_or_default(),
        },
    })
}

/// `decorate` maps a *full* sha to its ref labels. Passed in rather than
/// read from `%D` because `refs::decorations` already applies magit's own
/// filtering - dropping a remote's symbolic `HEAD`, stripping `HEAD -> `,
/// ordering locals before remotes before tags - and parsing `%D` here
/// would be a second, worse copy of it.
pub fn parse(text: &str, decorate: impl Fn(&str) -> Option<String>) -> Vec<LogEntry> {
    text.lines()
        .filter_map(|line| parse_line(line, &decorate))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real `git log --graph --format=...` output, form feeds spelled out.
    fn line(graph: &str, sha: &str, short: &str, author: &str, at: &str, msg: &str) -> String {
        format!("{graph}{sha}\x0c{short}\x0c{author}\x0c{at}\x0c{msg}")
    }

    #[test]
    fn a_commit_line_yields_its_graph_and_its_commit() {
        let text = line(
            "* ",
            "7436c7bb25cfe9f7be06bd0c1e655f930927fbec",
            "7436c7bb25cf",
            "developer",
            "1786796463",
            "Tag transient actions with their display group",
        );

        let entries = parse(&text, |_| None);

        assert_eq!(
            entries,
            vec![LogEntry::Commit {
                graph: "* ".into(),
                commit: Commit {
                    sha: "7436c7bb25cf".into(),
                    summary: "Tag transient actions with their display group".into(),
                    decoration: None,
                    author: "developer".into(),
                    date: 1786796463,
                },
            }]
        );
    }

    /// Git emits a commit-less line wherever lanes fork or join. Magit
    /// keeps it, trailing spaces and all - `|\  ` is what git wrote.
    #[test]
    fn a_graph_only_line_is_its_own_entry() {
        let text = [
            line(
                "*   ",
                "a4f06f2e51be87daf25be529712b807ec1ec8e07",
                "a4f06f2e51be",
                "developer",
                "1786761987",
                "Merge branch 'action-framework'",
            ),
            "|\\  ".to_string(),
            line(
                "| * ",
                "1640f7f7ed3b6c25052c2b10c2d8fbe99824b49f",
                "1640f7f7ed3b",
                "developer",
                "1786761647",
                "Update modal tests for the removed Process Log feature",
            ),
        ]
        .join("\n");

        let entries = parse(&text, |_| None);

        assert_eq!(entries.len(), 3);
        assert!(matches!(&entries[0], LogEntry::Commit { graph, .. } if graph == "*   "));
        assert_eq!(entries[1], LogEntry::Graph("|\\  ".into()));
        assert!(matches!(&entries[2], LogEntry::Commit { graph, .. } if graph == "| * "));
    }
}
