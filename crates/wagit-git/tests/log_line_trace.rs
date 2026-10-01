//! `l -L` (#78): a log whose entries are "commits touching this line
//! range", each carrying that range's own diff.
//!
//! **The odd one out of the log popup's switches**, and the reason is
//! worth keeping: every other one changes how a log is drawn, where this
//! changes what git is asked. Three consequences fall out of that and each
//! has a test here - the entry *set* narrows to commits that touched the
//! range, `--graph` is dropped (git refuses the combination), and the
//! per-commit diff blocks wash into real file sections rather than the
//! flat body text a graphed log leaves them as.

mod support;

use support::{init_repo, run};

use wagit_domain::service::prelude::*;
use wagit_domain::types::{LogArgs, LogEntry};

/// Four commits over one file: the first adds it, then three each touch a
/// different line. Only two of the four are inside `2,3`.
fn traced_file() -> tempfile::TempDir {
    let repo = init_repo();
    let path = repo.path().join("f.txt");
    std::fs::write(&path, "aaa\nbbb\nccc\nddd\neee\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "c1 add the file"]);

    for (from, to, message) in [
        ("ccc\n", "ccc-v2\n", "c2 touches line 3"),
        ("eee\n", "eee-v2\n", "c3 touches line 5, outside the range"),
        ("bbb\n", "bbb-v2\n", "c4 touches line 2"),
    ] {
        let text = std::fs::read_to_string(&path).expect("read");
        std::fs::write(&path, text.replace(from, to)).expect("write");
        run(repo.path(), &["commit", "-q", "-am", message]);
    }
    repo
}

fn args(trace: Option<&str>) -> LogArgs {
    LogArgs {
        // On, as the popup's own default has it - which is the point: `-L`
        // has to drop it, and a fixture that turned it off by hand would
        // not show that.
        graph: true,
        line_trace: trace.map(str::to_string),
        ..LogArgs::default()
    }
}

fn entries(repo: &std::path::Path, trace: Option<&str>) -> Vec<LogEntry> {
    wagit_git::Repository::open(repo)
        .expect("open repository")
        .log_entries(&args(trace), false)
        .expect("log entries")
}

fn summaries(entries: &[LogEntry]) -> Vec<String> {
    entries
        .iter()
        .filter_map(|entry| match entry {
            LogEntry::Commit { commit, .. } => Some(commit.summary.clone()),
            _ => None,
        })
        .collect()
}

/// The entry *set* is what `-L` changes first: a commit that touched the
/// file outside the range is not in it, though a plain log lists it.
#[test]
fn only_commits_touching_the_range_are_listed() {
    let repo = traced_file();

    let plain = summaries(&entries(repo.path(), None));
    assert_eq!(
        plain.len(),
        5,
        "a plain log lists every commit, the fixture's own initial one \
         included: {plain:?}"
    );

    let traced = summaries(&entries(repo.path(), Some("2,3:f.txt")));
    assert_eq!(
        traced,
        vec![
            "c4 touches line 2".to_string(),
            "c2 touches line 3".to_string(),
            "c1 add the file".to_string(),
        ],
        "the commit touching line 5 is not in the range's history"
    );
}

/// **`-L` drops `--graph`, and git refuses the combination outright** -
/// `magit-log-remove-graph-args` lists `-L` beside `--follow`/`-G`/`-S`
/// for exactly that reason. Asserted through the log actually being read
/// rather than through the argv: a wrongly-passed `--graph` makes git
/// fail, so the read returning entries at all is the proof.
#[test]
fn the_graph_is_dropped_rather_than_handed_to_git() {
    let repo = traced_file();
    let traced = entries(repo.path(), Some("2,3:f.txt"));

    assert!(!traced.is_empty(), "the read succeeded with -g still on");
    assert!(
        !traced.iter().any(|entry| matches!(
            entry,
            LogEntry::Commit { graph, .. } if !graph.text.trim().is_empty()
        )),
        "no entry carries graph art: {traced:?}"
    );
}

/// Each listed commit carries the *range's* diff, washed into real file
/// sections - the same washing `-p` drives (#88), reached here because
/// `-L` drops the graph and `log::entries` asks
/// `commands::graph_survives` rather than `args.graph`.
///
/// **This is the assertion that catches the `args.graph` version**, which
/// is otherwise invisible: with the field consulted directly the rows
/// still render, just as flat `Header` body text instead of sections.
#[test]
fn each_commit_carries_the_ranges_diff_as_file_sections() {
    let repo = traced_file();
    let traced = entries(repo.path(), Some("2,3:f.txt"));

    let with_a_diff: Vec<&str> = traced
        .iter()
        .filter_map(|entry| match entry {
            LogEntry::Commit { commit, diff, .. } if !diff.is_empty() => {
                Some(commit.summary.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        with_a_diff.len(),
        3,
        "every listed commit carries its own washed diff: {traced:?}"
    );

    // Unwashed, the same blocks arrive as `Header` body text instead -
    // which is exactly what the `args.graph` version produced, and what
    // nothing else here would have noticed.
    assert!(
        !traced
            .iter()
            .any(|entry| matches!(entry, LogEntry::Header { .. })),
        "nothing was left as flat body text: {traced:?}"
    );

    // And it is *the range's* diff, not the whole file's: `c4` changed
    // line 2 only, so its hunk carries that line and not line 5's.
    let c4 = traced
        .iter()
        .find_map(|entry| match entry {
            LogEntry::Commit { commit, diff, .. } if commit.summary.starts_with("c4") => Some(diff),
            _ => None,
        })
        .expect("c4 is listed");
    let text: String = c4
        .iter()
        .flat_map(|file| file.hunks.iter())
        .flat_map(|hunk| hunk.lines.iter())
        .map(|line| format!("{line:?}"))
        .collect();
    assert!(text.contains("bbb-v2"), "{text}");
    assert!(
        !text.contains("eee"),
        "line 5 is outside the traced range: {text}"
    );
}
