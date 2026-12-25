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

use wagit_domain::types::{Commit, GraphArt, GraphColor, LogEntry, SignatureStatus};

/// `magit-log-heading-re`'s graph group: every character git's `--graph`
/// can draw.
fn is_graph_char(c: char) -> bool {
    matches!(
        c,
        '-' | '_' | '/' | '|' | '\\' | '*' | 'o' | '<' | '>' | '.' | ' '
    )
}

/// Strips git's SGR escapes off the front of a `--color` graph, returning
/// the plain art, one colour per character, and whatever follows.
///
/// **git wraps each lane character in its own pair**
/// (`ESC[31m|ESC[m`), and leaves the `*` commit marker and the spaces
/// between lanes uncoloured - checked against real output, not assumed.
/// So this walks the escapes rather than stripping them wholesale: the
/// colour in force when a graph character is emitted is that character's,
/// and `ESC[m` clears it.
///
/// Only the graph columns are scanned. The moment a non-graph character
/// arrives outside an escape the rest is handed back untouched, which
/// keeps the form-feed-separated fields behind it exactly as they were.
fn split_coloured_graph(line: &str) -> (GraphArt, &str) {
    let mut colors: Vec<Option<GraphColor>> = Vec::new();
    let mut text = String::new();
    let mut current: Option<GraphColor> = None;
    let mut rest = line;
    loop {
        if let Some(after) = rest.strip_prefix('\u{1b}') {
            let Some(after) = after.strip_prefix('[') else {
                break;
            };
            let Some(end) = after.find('m') else { break };
            current = sgr_colour(&after[..end]);
            rest = &after[end + 1..];
            continue;
        }
        let Some(ch) = rest.chars().next() else { break };
        if !is_graph_char(ch) {
            break;
        }
        text.push(ch);
        // **No special case for the gaps between lanes**, though it is
        // tempting: git closes its SGR pair *before* the space every time
        // (`ESC[31m|ESC[m ESC[32m\\ESC[m`), so a space is already
        // uncoloured when it arrives here. A `ch == ' '` guard was written
        // and removed - it is a check no mutation can distinguish from its
        // absence, the same reason `stash::index_of` carries no
        // emptiness check.
        colors.push(current);
        rest = &rest[ch.len_utf8()..];
    }
    let art = if colors.iter().all(Option::is_none) {
        GraphArt::plain(text)
    } else {
        GraphArt::coloured(text, colors)
    };
    (art, rest)
}

/// One SGR parameter list as a lane colour. git emits `31`-`36` and their
/// `1;3N` bold forms, and `ESC[m` (empty) to clear.
fn sgr_colour(params: &str) -> Option<GraphColor> {
    let mut bold = false;
    let mut ansi = None;
    for part in params.split(';') {
        match part.parse::<u8>() {
            Ok(1) => bold = true,
            Ok(code @ 31..=36) => ansi = Some(code),
            _ => {}
        }
    }
    ansi.map(|ansi| GraphColor { ansi, bold })
}

fn parse_line(
    line: &str,
    signed: bool,
    lanes: usize,
    decorate: &impl Fn(&str) -> Option<String>,
) -> Option<LogEntry> {
    let (graph, rest) = split_coloured_graph(line);
    // Nothing but graph characters: a fork or join line, which carries no
    // commit and which magit keeps verbatim.
    if rest.is_empty() {
        return Some(LogEntry::Graph(graph));
    }
    // **The field count is conditional**, because the format is: magit
    // adds `%G?` only when `=S` is on, and gpg per commit is the cost its
    // 256-commit limit exists for. `signed` is the caller saying which
    // format it asked git for.
    let mut fields = rest.splitn(if signed { 6 } else { 5 }, '\x0c');
    let full = fields.next()?;
    // **Text where a heading's fields should be: `++header`'s block.**
    // Classified by shape rather than by a flag, because the shape is
    // unambiguous - a heading always carries four form feeds, and git
    // prefixes every continuation line with the graph columns, which is
    // why these arrive one per line rather than as one block.
    let Some(sha) = fields.next() else {
        return Some(body_line(line, lanes));
    };
    // `%G?` sits between `%D` and `%aN` in `magit-log-heading-format`,
    // which is where wagit puts it too.
    // **An unrecognised verdict is not a parse failure.** The first cut
    // made it one, and a surviving mutant said why that is wrong: `?` on a
    // letter git might add would drop the whole commit row, losing a
    // commit from the log. magit's own pcase sends `?N` *and* `_` to
    // `magit-hash`, so an unknown letter shows a plain hash and the row
    // survives - which is the behaviour worth having whichever letter git
    // invents next.
    let signature = match signed {
        true => Some(
            fields
                .next()?
                .chars()
                .next()
                .and_then(SignatureStatus::from_char)
                .unwrap_or(SignatureStatus::None),
        ),
        false => None,
    };
    let author = fields.next()?;
    let date = fields.next()?;
    let summary = fields.next()?;
    Some(LogEntry::Commit {
        graph,
        commit: Commit {
            sha: sha.to_string(),
            summary: summary.to_string(),
            signature,
            decoration: decorate(full),
            author: author.to_string(),
            date: date.parse().unwrap_or_default(),
            // Populated by `shortstat_entries` afterwards, only when the
            // log buffer's shortstat margin is on - this parser stays
            // per-line and has no repository to ask.
            shortstat: None,
        },
        // Populated by `log_diff::structure` afterwards, only when the
        // caller asked for `--graph` off and `-p`/`-s` on - this parser
        // stays per-line and knows nothing about that.
        diff: Vec::new(),
        diffstat: Vec::new(),
    })
}

/// `decorate` maps a *full* sha to its ref labels. Passed in rather than
/// read from `%D` because `refs::decorations` already applies magit's own
/// filtering - dropping a remote's symbolic `HEAD`, stripping `HEAD -> `,
/// ordering locals before remotes before tags - and parsing `%D` here
/// would be a second, worse copy of it.
pub fn parse(text: &str, signed: bool, decorate: impl Fn(&str) -> Option<String>) -> Vec<LogEntry> {
    // **The width of the last heading's graph**, which is how a body line
    // is split - see `body_line`.
    let mut lanes = 0;
    text.lines()
        .filter_map(|line| {
            let entry = parse_line(line, signed, lanes, &decorate)?;
            if let LogEntry::Commit { graph, .. } = &entry {
                lanes = graph.text.chars().count();
            }
            Some(entry)
        })
        .collect()
}

/// A line under a commit heading - `++header`'s block, or the patch and
/// diffstat `-p`/`-s` append.
///
/// **Split at the heading's graph width rather than by character class,
/// which is the whole point of this function.** The class contains `-`,
/// `.`, `o`, `<`, `>` and space, and every line of a patch begins with
/// `-`, `+` or a space - so splitting a removed line by class eats its
/// `-` into the graph columns, and a context line loses its leading space.
///
/// magit never hits this because it never re-parses the graph on a body
/// line: it consumed the graph reading the *heading* and then walks
/// forward. `lanes` carries that same knowledge here.
///
/// Colour is dropped rather than carried, and not only for the graph
/// lanes. Under `-c`/`--color`, `--patch`/`--stat` output is coloured
/// too - bold `diff --git`/`index` lines, red/green `-`/`+` - so dropping
/// only the *lane* escapes could plausibly have left diff-content colour
/// on the table. **Dumped rather than reasoned**: a real magit log buffer
/// with `--graph --color --patch` on, its diff body lines checked with
/// `get-text-property` for both `face` and `font-lock-face`, carries
/// *neither* on any of `diff --git`/`index`/`---`/`+++`/`@@`/`-old`/`+new`
/// - even though a bare `git log --graph --color --patch` piped to a file
///   shows every one of those lines wrapped in real SGR escapes (git's bare
///   `--color` forces `always`, tty or not). So magit's own rendering
///   strips them here too, for whatever reason it takes the raw-insert
///   branch at all: nothing above `body_line` is meant to see graph-lane
///   colour *or* diff-content colour on one of its lines, and slicing at a
///   character count through an escape would cut one in half regardless.
fn body_line(line: &str, lanes: usize) -> LogEntry {
    let plain = strip_escapes(line);
    let split = plain
        .char_indices()
        .nth(lanes)
        .map_or(plain.len(), |(at, _)| at);
    LogEntry::Header {
        graph: GraphArt::plain(&plain[..split]),
        text: plain[split..].to_string(),
    }
}

/// The line with any SGR escapes removed - see [`body_line`].
fn strip_escapes(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find('\u{1b}') {
        out.push_str(&rest[..at]);
        match rest[at..].find('m') {
            Some(end) => rest = &rest[at + end + 1..],
            None => return out,
        }
    }
    out.push_str(rest);
    out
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

        let entries = parse(&text, false, |_| None);

        assert_eq!(
            entries,
            vec![LogEntry::Commit {
                graph: "* ".into(),
                commit: Commit {
                    signature: None,
                    sha: "7436c7bb25cf".into(),
                    summary: "Tag transient actions with their display group".into(),
                    decoration: None,
                    author: "developer".into(),
                    date: 1786796463,
                    shortstat: None,
                },
                diff: Vec::new(),
                diffstat: Vec::new(),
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

        let entries = parse(&text, false, |_| None);

        assert_eq!(entries.len(), 3);
        assert!(matches!(&entries[0], LogEntry::Commit { graph, .. } if graph == "*   "));
        assert_eq!(entries[1], LogEntry::Graph("|\\  ".into()));
        assert!(matches!(&entries[2], LogEntry::Commit { graph, .. } if graph == "| * "));
    }
}

#[cfg(test)]
mod colour_tests {
    use super::*;

    /// Real `git log --graph --color` output, escapes spelled out. git
    /// wraps **each lane character** in its own SGR pair and leaves the
    /// `*` marker and the gaps between lanes bare.
    #[test]
    fn a_coloured_fork_line_carries_one_colour_per_lane() {
        let text = "\x1b[31m|\x1b[m\x1b[32m\\\x1b[m  ";

        let entries = parse(text, false, |_| None);

        let LogEntry::Graph(art) = &entries[0] else {
            panic!("expected a graph-only line, got {:?}", entries[0])
        };
        assert_eq!(art.text, "|\\  ", "the art is the plain columns");
        assert_eq!(
            art.runs(),
            vec![
                (
                    "|".to_string(),
                    Some(GraphColor {
                        ansi: 31,
                        bold: false
                    })
                ),
                (
                    "\\".to_string(),
                    Some(GraphColor {
                        ansi: 32,
                        bold: false
                    })
                ),
                ("  ".to_string(), None),
            ],
            "two coloured lanes and the uncoloured gap after them"
        );
    }

    /// **The colour follows the lane, not the column.** A three-wide graph
    /// can be green/blue/green, because a merge that frees a lane skips a
    /// palette entry - which is why this parses git's escapes instead of
    /// colouring by position.
    #[test]
    fn lane_colours_are_not_a_function_of_column() {
        let text = "\x1b[32m|\x1b[m\x1b[34m\\\x1b[m \x1b[32m\\\x1b[m  ";

        let entries = parse(text, false, |_| None);

        let LogEntry::Graph(art) = &entries[0] else {
            panic!("expected a graph-only line")
        };
        let colours: Vec<Option<u8>> = art
            .runs()
            .into_iter()
            .map(|(_, colour)| colour.map(|c| c.ansi))
            .collect();
        assert_eq!(
            colours,
            vec![Some(32), Some(34), None, Some(32), None],
            "green, blue, gap, green again"
        );
    }

    /// The commit marker is bare, and the fields behind the graph are
    /// handed back untouched - the escapes must not reach the form-feed
    /// split.
    #[test]
    fn a_coloured_commit_line_still_parses_its_fields() {
        let line = format!(
            "\x1b[31m|\x1b[m * {}",
            "7436c7bb25cfe9f7be06bd0c1e655f930927fbec\x0c7436c7bb25cf\x0cdev\x0c1786796463\x0cSubject"
        );

        let entries = parse(&line, false, |_| None);

        let LogEntry::Commit { graph, commit, .. } = &entries[0] else {
            panic!("expected a commit, got {:?}", entries[0])
        };
        assert_eq!(graph.text, "| * ");
        assert_eq!(commit.summary, "Subject");
        assert_eq!(commit.sha, "7436c7bb25cf");
        assert_eq!(
            graph.runs().first().map(|(_, colour)| *colour),
            Some(Some(GraphColor {
                ansi: 31,
                bold: false
            }))
        );
    }

    /// git's palette runs to bold once the six plain colours are used, and
    /// `ESC[1;36m` is one parameter list, not two escapes.
    #[test]
    fn a_bold_lane_keeps_both_halves_of_its_escape() {
        let entries = parse("\x1b[1;36m|\x1b[m ", false, |_| None);

        let LogEntry::Graph(art) = &entries[0] else {
            panic!("expected a graph-only line")
        };
        assert_eq!(
            art.runs().first().map(|(_, colour)| *colour),
            Some(Some(GraphColor {
                ansi: 36,
                bold: true
            }))
        );
    }

    /// Without `--color` nothing changes: the art is one uncoloured run,
    /// which is what every reader saw before `-c` went live.
    #[test]
    fn an_uncoloured_graph_is_a_single_run() {
        let entries = parse("|\\  ", false, |_| None);

        let LogEntry::Graph(art) = &entries[0] else {
            panic!("expected a graph-only line")
        };
        assert_eq!(art.runs(), vec![("|\\  ".to_string(), None)]);
    }

    /// **`-c` and `-p`/`-s` combined, the case a review flagged as
    /// unverified: does a body line's diff content stay coloured?**
    ///
    /// Dumped rather than reasoned - see `body_line`'s own doc comment.
    /// `git log --graph --color --patch` piped to a file wraps a removed
    /// diff line in a real SGR escape, on top of the lane escape; a real
    /// magit log buffer built with the identical arguments carries no
    /// `face` or `font-lock-face` on that line at all. So a body line
    /// following a coloured heading must come out with a plain graph and
    /// escape-free text regardless of what colour its input carried -
    /// exactly what every other body-line test (`log_patch.rs`) already
    /// pins for the *uncoloured* case, now pinned for the coloured one.
    #[test]
    fn a_diff_line_under_a_coloured_graph_carries_no_colour_at_all() {
        let heading = "* 7436c7bb25cfe9f7be06bd0c1e655f930927fbec\x0c7436c7bb25cf\x0cdev\x0c1786796463\x0cSubject";
        // git's own shape: the lane escape closes before the gap, and the
        // diff content carries its own separate escape - `-old` red.
        let body = "\x1b[31m|\x1b[m \x1b[31m-old\x1b[m";
        let text = format!("{heading}\n{body}");

        let entries = parse(&text, false, |_| None);

        let LogEntry::Header { graph, text } = &entries[1] else {
            panic!("expected a body line, got {:?}", entries[1])
        };
        assert_eq!(
            graph.runs(),
            vec![("| ".to_string(), None)],
            "graph-lane colour is dropped"
        );
        assert_eq!(
            text, "-old",
            "the sign survives and diff-content colour is dropped, no escape bytes leak through"
        );
    }
}

#[cfg(test)]
mod signature_tests {
    use super::*;

    fn signed_line(verdict: &str) -> String {
        format!(
            "* {}\x0c{}\x0c{verdict}\x0cdev\x0c1786796463\x0cSubject",
            "7436c7bb25cfe9f7be06bd0c1e655f930927fbec", "7436c7bb25cf"
        )
    }

    /// `%G?` sits **between the hash and the author**, which is where
    /// `magit-log-heading-format` puts it (after `%D`, before `%aN`).
    /// wagit's format carries no `%D`, so "after the refs" is "after the
    /// hash" - and getting the position wrong shifts every field behind
    /// it, which is why this asserts the author and date too.
    #[test]
    fn the_verdict_is_read_between_the_hash_and_the_author() {
        let entries = parse(&signed_line("G"), true, |_| None);

        let LogEntry::Commit { commit, .. } = &entries[0] else {
            panic!("expected a commit, got {:?}", entries[0])
        };
        assert_eq!(commit.signature, Some(SignatureStatus::Good));
        assert_eq!(commit.author, "dev", "the author did not shift");
        assert_eq!(commit.date, 1786796463, "nor the date");
        assert_eq!(commit.summary, "Subject");
    }

    /// Every letter git documents, mapped. `N` is git saying there is no
    /// signature - a different fact from the field not being asked for,
    /// which is why the type keeps them apart even though magit's pcase
    /// paints both with `magit-hash`.
    #[test]
    fn every_verdict_git_documents_is_understood() {
        for (letter, expected) in [
            ("G", SignatureStatus::Good),
            ("B", SignatureStatus::Bad),
            ("U", SignatureStatus::Untrusted),
            ("X", SignatureStatus::Expired),
            ("Y", SignatureStatus::ExpiredKey),
            ("R", SignatureStatus::Revoked),
            ("E", SignatureStatus::Error),
            ("N", SignatureStatus::None),
        ] {
            let entries = parse(&signed_line(letter), true, |_| None);
            let LogEntry::Commit { commit, .. } = &entries[0] else {
                panic!("expected a commit for {letter}")
            };
            assert_eq!(commit.signature, Some(expected), "for %G? = {letter}");
        }
    }

    /// Without the switch the field is not in the format, so it is not
    /// looked for - and the five remaining fields land where they always
    /// did.
    #[test]
    fn an_unsigned_read_looks_for_no_verdict() {
        let line = format!(
            "* {}\x0c{}\x0cdev\x0c1786796463\x0cSubject",
            "7436c7bb25cfe9f7be06bd0c1e655f930927fbec", "7436c7bb25cf"
        );

        let entries = parse(&line, false, |_| None);

        let LogEntry::Commit { commit, .. } = &entries[0] else {
            panic!("expected a commit")
        };
        assert_eq!(commit.signature, None, "not asked for, not guessed");
        assert_eq!(commit.author, "dev");
        assert_eq!(commit.summary, "Subject");
    }
}

#[cfg(test)]
mod unknown_verdict_tests {
    use super::*;

    /// A letter git does not document today keeps the row and shows a
    /// plain hash, rather than dropping the commit. magit's pcase sends
    /// `_` to `magit-hash` alongside `?N`, and a log missing a commit is a
    /// worse answer than one showing it uncoloured.
    #[test]
    fn an_unknown_verdict_keeps_the_row() {
        let line = format!(
            "* {}\x0c{}\x0cZ\x0cdev\x0c1786796463\x0cSubject",
            "7436c7bb25cfe9f7be06bd0c1e655f930927fbec", "7436c7bb25cf"
        );

        let entries = parse(&line, true, |_| None);

        let LogEntry::Commit { commit, .. } = &entries[0] else {
            panic!("the row was dropped: {entries:?}")
        };
        assert_eq!(commit.signature, Some(SignatureStatus::None));
        assert_eq!(commit.summary, "Subject", "and the fields behind it");
    }
}
