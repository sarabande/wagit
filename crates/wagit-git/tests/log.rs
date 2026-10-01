use wagit_domain::types::DiffArgs;
mod support;

use support::{init_repo, run};
use wagit_domain::types::{ChangeKind, DiffLine};
use wagit_domain::types::{LogArgs, LogEntry};
use wagit_git::log::{
    commit_diff, entries, recent_commits, unpulled_commits, unpulled_from_push_remote,
    unpushed_commits, unpushed_to_push_remote,
};

/// A repository whose history forks and rejoins, so `--graph` has lanes to
/// draw: `main` and `side` each gain a commit, then `side` is merged back.
fn repo_with_a_merge() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("side.txt"), "side\n").unwrap();
    run(repo.path(), &["add", "side.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "on the side branch"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("main.txt"), "main\n").unwrap();
    run(repo.path(), &["add", "main.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "on main"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "-m", "Merge side", "side"],
    );
    repo
}

#[test]
fn entries_give_every_commit_in_a_linear_history_the_same_single_lane() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let log = entries(&repo_handle(repo.path()), &LogArgs::default(), false).expect("entries");

    // One lane, so git draws "* " beside every commit and needs no
    // commit-less lines at all.
    let graphs: Vec<&str> = log
        .iter()
        .map(|entry| match entry {
            LogEntry::Commit { graph, .. } => graph.text.as_str(),
            LogEntry::Graph(graph) => graph.text.as_str(),
            LogEntry::Header { graph, .. } => graph.text.as_str(),
        })
        .collect();
    assert_eq!(graphs, vec!["* ", "* "]);
}

#[test]
fn a_merge_draws_forking_lanes_and_commit_less_lines() {
    let repo = repo_with_a_merge();

    let log = entries(&repo_handle(repo.path()), &LogArgs::default(), false).expect("entries");

    // Git's own layout, verbatim - including the trailing spaces it pads
    // fork/join lines with, and the *ragged* widths ("*   " beside the
    // merge, "* " beside the root). Magit inserts this string rather than
    // padding to a common width, so a tidy column here would be the bug.
    let rendered: Vec<String> = log
        .iter()
        .map(|entry| match entry {
            LogEntry::Commit { graph, commit, .. } => format!("{graph}{}", commit.summary),
            LogEntry::Graph(graph) => graph.text.clone(),
            LogEntry::Header { graph, text } => format!("{graph}{text}"),
        })
        .collect();

    assert_eq!(
        rendered,
        vec![
            "*   Merge side",
            "|\\  ",
            "| * on the side branch",
            "* | on main",
            "|/  ",
            "* initial commit",
        ]
    );
}

/// `-U`: how many unchanged lines a hunk keeps either side of a change.
/// Git's default is three, and magit's `-U` is what changes it.
#[test]
fn the_context_argument_changes_how_many_unchanged_lines_a_hunk_keeps() {
    let repo = init_repo();
    let lines: String = (1..=20).map(|n| format!("line{n}\n")).collect();
    std::fs::write(repo.path().join("wide.txt"), &lines).unwrap();
    run(repo.path(), &["add", "wide.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "twenty lines"]);
    std::fs::write(
        repo.path().join("wide.txt"),
        lines.replace("line10\n", "CHANGED\n"),
    )
    .unwrap();
    run(repo.path(), &["commit", "-q", "-am", "change the middle"]);
    let handle = repo_handle(repo.path());
    let sha = head_sha(repo.path());

    let context_lines = |args: &DiffArgs| {
        commit_diff(&handle, &sha, args)
            .expect("commit_diff")
            .iter()
            .flat_map(|f| f.hunks.iter())
            .flat_map(|h| h.lines.iter())
            .filter(|line| matches!(line, DiffLine::Context { .. }))
            .count()
    };

    assert_eq!(
        context_lines(&DiffArgs {
            context: 3,
            ..DiffArgs::default()
        }),
        6,
        "three either side"
    );
    assert_eq!(
        context_lines(&DiffArgs {
            context: 1,
            ..DiffArgs::default()
        }),
        2
    );
    assert_eq!(
        context_lines(&DiffArgs {
            context: 0,
            ..DiffArgs::default()
        }),
        0
    );
}

/// One commit that adds a two-line file - #89's own fixture, since its
/// diffstat needs a real, known (added, removed) split to assert against.
fn one_addition() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("f"), "a\nb\n").unwrap();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-qm", "add f"]);
    repo
}

/// `-s` alone, `--graph` off: a commit's diffstat is real data, not flat
/// text - #89's own acceptance criterion, checked through the whole read
/// (`commands::log_graph`'s `--numstat` addition, `log_diff::structure`'s
/// wiring, all of it) rather than only the text parser in isolation.
#[test]
fn stat_alone_with_graph_off_populates_the_commits_diffstat() {
    let repo = one_addition();
    let args = LogArgs {
        graph: false,
        stat: true,
        limit: Some(1),
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    let LogEntry::Commit { diff, diffstat, .. } = &log[0] else {
        panic!("expected a commit, got {:?}", log[0]);
    };
    assert!(diff.is_empty(), "-p was never asked for: {diff:?}");
    assert_eq!(diffstat, &vec![("f".to_string(), 2, 0)]);
}

/// `-p` and `-s` together, `--graph` off: both the diffstat and the `-p`
/// file/hunk data populate from the one read.
#[test]
fn patch_and_stat_together_with_graph_off_populate_both() {
    let repo = one_addition();
    let args = LogArgs {
        graph: false,
        patch: true,
        stat: true,
        limit: Some(1),
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    let LogEntry::Commit { diff, diffstat, .. } = &log[0] else {
        panic!("expected a commit, got {:?}", log[0]);
    };
    assert_eq!(diff.len(), 1, "the -p file section: {diff:?}");
    assert_eq!(diff[0].path, "f");
    assert_eq!(diffstat, &vec![("f".to_string(), 2, 0)]);
}

/// `--graph` on is unchanged from #87/#88: `-s` stays flat text, and the
/// commit carries no structured diffstat at all - the acceptance
/// criterion this ticket names explicitly. `graph: true` is `LogArgs`'
/// own default, so this only has to say `stat: true`.
#[test]
fn stat_alone_with_graph_on_leaves_the_commit_a_leaf() {
    let repo = one_addition();
    let args = LogArgs {
        stat: true,
        limit: Some(1),
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    let LogEntry::Commit { diff, diffstat, .. } = &log[0] else {
        panic!("expected a commit, got {:?}", log[0]);
    };
    assert!(diff.is_empty());
    assert!(
        diffstat.is_empty(),
        "flat body text under --graph, not structured: {diffstat:?}"
    );
    assert!(
        log.iter().any(
            |entry| matches!(entry, LogEntry::Header { text, .. } if text.contains("insertion"))
        ),
        "the diffstat summary still shows up as flat text: {log:?}"
    );
}

/// Just the commit summaries, dropping the graph-only lines.
fn log_summaries(log: &[LogEntry]) -> Vec<String> {
    log.iter()
        .filter_map(|entry| match entry {
            LogEntry::Commit { commit, .. } => Some(commit.summary.clone()),
            LogEntry::Graph(_) | LogEntry::Header { .. } => None,
        })
        .collect()
}

/// A repository with three commits whose summaries differ, for the
/// selection arguments to select between.
fn repo_with_three_commits() -> tempfile::TempDir {
    let repo = init_repo();
    for summary in ["second commit", "a third one"] {
        std::fs::write(repo.path().join("committed.txt"), format!("{summary}\n")).unwrap();
        run(repo.path(), &["commit", "-q", "-am", summary]);
    }
    repo
}

/// `--grep=`, magit's `-F`. The whole point of buffer arguments: the same
/// read, narrowed.
#[test]
fn a_grep_argument_filters_the_log_to_matching_messages() {
    let repo = repo_with_three_commits();
    let args = LogArgs {
        grep: Some("third".into()),
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    assert_eq!(log_summaries(&log), vec!["a third one"]);
}

/// `-n`, which magit seeds at 256 and this replaces.
#[test]
fn a_limit_argument_caps_how_many_commits_come_back() {
    let repo = repo_with_three_commits();
    let args = LogArgs {
        limit: Some(2),
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    assert_eq!(log_summaries(&log), vec!["a third one", "second commit"]);
}

/// Magit's REVS, which the log popup's `o`/`L`/`b`/`a` rows vary and
/// everything else leaves empty. They are not all revisions: `--branches`
/// and `--all` are selectors git takes in the same position, which is how
/// this reaches a commit no branch points at.
#[test]
fn revs_choose_what_the_walk_starts_from() {
    let repo = repo_with_three_commits();
    // A commit reachable from a tag and nothing else - invisible to a walk
    // from HEAD, and included by `--all`.
    run(repo.path(), &["checkout", "-q", "-b", "scratch"]);
    std::fs::write(repo.path().join("tagged.txt"), "x\n").unwrap();
    run(repo.path(), &["add", "tagged.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "tagged only"]);
    run(repo.path(), &["tag", "v1"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["branch", "-qD", "scratch"]);

    let from_head =
        entries(&repo_handle(repo.path()), &LogArgs::default(), false).expect("entries");
    assert!(
        !log_summaries(&from_head).contains(&"tagged only".to_string()),
        "no ref HEAD can reach: {:?}",
        log_summaries(&from_head)
    );

    let args = LogArgs {
        revs: vec!["--all".into()],
        ..LogArgs::default()
    };
    let everything = entries(&repo_handle(repo.path()), &args, false).expect("entries");
    assert!(
        log_summaries(&everything).contains(&"tagged only".to_string()),
        "{:?}",
        log_summaries(&everything)
    );
}

/// `--reverse`, magit's `-r`.
#[test]
fn a_reverse_argument_puts_the_oldest_commit_first() {
    let repo = repo_with_three_commits();
    let args = LogArgs {
        reverse: true,
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    assert_eq!(
        log_summaries(&log),
        vec!["initial commit", "second commit", "a third one"]
    );
}

/// Git refuses `--graph` alongside `--reverse` outright ("options
/// '--graph' and '--reverse' cannot be used together"), and magit drops the
/// graph rather than letting that happen - `magit-log.el:1297`, which is a
/// *different* place from the `magit-log-remove-graph-args` list at :1158
/// that does the same for `--follow`/`-G`/`-S`/`-L`.
#[test]
fn the_graph_is_dropped_for_an_argument_git_refuses_it_beside() {
    let repo = repo_with_a_merge();
    let args = LogArgs {
        reverse: true,
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    assert!(
        log.iter().all(|entry| matches!(
            entry,
            LogEntry::Commit { graph, .. } if graph.is_empty()
        )),
        "no lanes drawn and no fork/join lines at all: {log:?}"
    );
}

/// `--decorate` off is not a dropped flag but a skipped lookup, since wagit
/// reads ref labels from gix rather than from `%D`. Same visible result.
#[test]
fn decoration_is_absent_when_the_decorate_argument_is_off() {
    let repo = init_repo();
    let args = LogArgs {
        decorate: false,
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args, false).expect("entries");

    let LogEntry::Commit { commit, .. } = &log[0] else {
        panic!("expected a commit, got {:?}", log[0]);
    };
    assert_eq!(commit.decoration, None);
}

#[test]
fn entries_decorate_the_tip_the_way_the_status_sections_do() {
    let repo = init_repo();

    let log = entries(&repo_handle(repo.path()), &LogArgs::default(), false).expect("entries");

    // Decoration comes from `refs::decorations`, not from `%D`, so it
    // carries magit's filtering already - no "HEAD -> " prefix, same as
    // `recent_commits_decorates_the_tip_with_the_current_branch_name`.
    let LogEntry::Commit { commit, .. } = &log[0] else {
        panic!("expected a commit, got {:?}", log[0]);
    };
    assert_eq!(commit.decoration.as_deref(), Some("main"));
}

#[test]
fn recent_commits_lists_newest_first() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let commits = recent_commits(&repo_handle(repo.path()), 10).expect("recent_commits");
    let summaries: Vec<&str> = commits.iter().map(|c| c.summary.as_str()).collect();

    assert_eq!(summaries, vec!["second commit", "initial commit"]);
}

#[test]
fn recent_commits_decorates_the_tip_with_the_current_branch_name() {
    let repo = init_repo();
    let commits = recent_commits(&repo_handle(repo.path()), 10).expect("recent_commits");

    // No "HEAD -> " text prefix - Magit's magit-format-ref-labels strips
    // that back out and marks the checked-out branch with a distinct face
    // instead (see `decorations`'s doc comment).
    assert_eq!(commits[0].decoration.as_deref(), Some("main"));
}

#[test]
fn recent_commits_decorates_a_tagged_commit() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    run(repo.path(), &["tag", "v1.0"]);

    let commits = recent_commits(&repo_handle(repo.path()), 10).expect("recent_commits");

    assert_eq!(commits[0].decoration.as_deref(), Some("main, v1.0"));
    assert_eq!(commits[1].decoration, None);
}

#[test]
fn recent_commits_decorates_a_detached_head_with_a_bare_at_sign() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "--detach", "HEAD"]);

    let commits = recent_commits(&repo_handle(repo.path()), 10).expect("recent_commits");

    // Magit's stand-in for a detached HEAD is a bare "@" (its `magit-head`
    // face), not the word "HEAD" - main itself hasn't moved, so it's still
    // decorated too.
    assert_eq!(commits[0].decoration.as_deref(), Some("@, main"));
}

#[test]
fn recent_commits_respects_the_limit() {
    let repo = init_repo();
    for n in 0..5 {
        std::fs::write(repo.path().join("committed.txt"), format!("rev {n}\n")).unwrap();
        run(
            repo.path(),
            &["commit", "-q", "-am", &format!("commit {n}")],
        );
    }

    let commits = recent_commits(&repo_handle(repo.path()), 2).expect("recent_commits");
    assert_eq!(commits.len(), 2);
}

#[test]
fn unpushed_commits_is_empty_with_no_upstream_configured() {
    let repo = init_repo();
    let commits = unpushed_commits(&repo_handle(repo.path())).expect("unpushed_commits");
    assert_eq!(commits, Vec::new());
}

#[test]
fn unpushed_commits_lists_only_commits_ahead_of_upstream() {
    let remote = init_repo();
    let repo_dir = tempfile::TempDir::new().unwrap();
    run(
        repo_dir.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    run(
        repo_dir.path(),
        &["config", "user.email", "test@example.com"],
    );
    run(repo_dir.path(), &["config", "user.name", "Test"]);
    run(
        repo_dir.path(),
        &["branch", "--set-upstream-to=origin/main", "main"],
    );

    std::fs::write(
        repo_dir.path().join("committed.txt"),
        "line1\nCHANGED\nline3\n",
    )
    .unwrap();
    run(
        repo_dir.path(),
        &["commit", "-q", "-am", "ahead of upstream"],
    );

    let commits = unpushed_commits(&repo_handle(repo_dir.path())).expect("unpushed_commits");
    let summaries: Vec<&str> = commits.iter().map(|c| c.summary.as_str()).collect();

    assert_eq!(summaries, vec!["ahead of upstream"]);
}

fn head_sha(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn commit_diff_for_the_root_commit_diffs_against_the_empty_tree() {
    let repo = init_repo();
    let sha = head_sha(repo.path());

    let entries =
        commit_diff(&repo_handle(repo.path()), &sha, &DiffArgs::default()).expect("commit_diff");

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, "committed.txt");
    assert_eq!(entries[0].kind, ChangeKind::Added);
    assert_eq!(
        entries[0].hunks[0].lines,
        vec![
            DiffLine::Add {
                text: "line1".into(),
                new_lineno: 1
            },
            DiffLine::Add {
                text: "line2".into(),
                new_lineno: 2
            },
            DiffLine::Add {
                text: "line3".into(),
                new_lineno: 3
            },
        ]
    );
}

#[test]
fn commit_diff_for_a_normal_commit_diffs_against_its_parent() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);
    let sha = head_sha(repo.path());

    let entries =
        commit_diff(&repo_handle(repo.path()), &sha, &DiffArgs::default()).expect("commit_diff");

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, "committed.txt");
    assert_eq!(entries[0].kind, ChangeKind::Modified);
    assert_eq!(
        entries[0].hunks[0].lines,
        vec![
            DiffLine::Context {
                text: "line1".into(),
                old_lineno: 1,
                new_lineno: 1
            },
            DiffLine::Del {
                text: "line2".into(),
                old_lineno: 2
            },
            DiffLine::Add {
                text: "CHANGED".into(),
                new_lineno: 2
            },
            DiffLine::Context {
                text: "line3".into(),
                old_lineno: 3,
                new_lineno: 3
            },
        ]
    );
}

#[test]
fn commit_diff_accepts_an_abbreviated_sha() {
    let repo = init_repo();
    let short_sha = recent_commits(&repo_handle(repo.path()), 1).unwrap()[0]
        .sha
        .clone();

    let entries = commit_diff(&repo_handle(repo.path()), &short_sha, &DiffArgs::default())
        .expect("commit_diff");
    assert_eq!(entries.len(), 1);
}

fn repo_handle(path: &std::path::Path) -> wagit_git::Repository {
    wagit_git::Repository::open(path).expect("open repository")
}

/// A clone that is behind its upstream, with the upstream's extra commit
/// listed by `..@{upstream}` - magit's `Unpulled from <upstream>`.
fn clone_behind_upstream() -> (tempfile::TempDir, tempfile::TempDir) {
    let remote = init_repo();
    let repo_dir = tempfile::TempDir::new().unwrap();
    run(
        repo_dir.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    run(
        repo_dir.path(),
        &["config", "user.email", "test@example.com"],
    );
    run(repo_dir.path(), &["config", "user.name", "Test"]);

    std::fs::write(remote.path().join("upstream.txt"), "landed\n").unwrap();
    run(remote.path(), &["add", "upstream.txt"]);
    run(remote.path(), &["commit", "-q", "-m", "landed upstream"]);
    run(repo_dir.path(), &["fetch", "-q", "origin"]);
    (remote, repo_dir)
}

#[test]
fn unpulled_commits_lists_what_the_upstream_has_that_head_does_not() {
    let (_remote, repo_dir) = clone_behind_upstream();

    let commits = unpulled_commits(&repo_handle(repo_dir.path())).expect("unpulled_commits");
    let summaries: Vec<&str> = commits.iter().map(|c| c.summary.as_str()).collect();

    assert_eq!(summaries, vec!["landed upstream"]);
}

#[test]
fn unpulled_commits_is_empty_when_up_to_date_and_when_only_ahead() {
    let repo = init_repo();
    assert!(
        unpulled_commits(&repo_handle(repo.path()))
            .expect("unpulled_commits")
            .is_empty(),
        "no upstream at all"
    );

    let (_remote, repo_dir) = clone_behind_upstream();
    run(repo_dir.path(), &["merge", "-q", "origin/main"]);
    assert!(
        unpulled_commits(&repo_handle(repo_dir.path()))
            .expect("unpulled_commits")
            .is_empty(),
        "caught up"
    );
}

/// A triangular setup: `origin` is the upstream, `pub` the push remote, and
/// the two answer differently - which is the whole reason magit keeps four
/// sections rather than two.
#[test]
fn the_push_remote_ranges_are_measured_against_the_push_branch_not_the_upstream() {
    let (_remote, repo_dir) = clone_behind_upstream();
    let pushed = tempfile::TempDir::new().unwrap();
    run(pushed.path(), &["init", "-q", "--bare"]);
    run(
        repo_dir.path(),
        &["remote", "add", "pub", pushed.path().to_str().unwrap()],
    );
    // pub/main is left at the commit before HEAD, so HEAD is one ahead of
    // the push remote while still one behind the upstream.
    std::fs::write(repo_dir.path().join("local.txt"), "local\n").unwrap();
    run(repo_dir.path(), &["add", "local.txt"]);
    run(repo_dir.path(), &["commit", "-q", "-m", "local work"]);
    run(
        repo_dir.path(),
        &["push", "-q", "pub", "HEAD~1:refs/heads/main"],
    );
    run(repo_dir.path(), &["fetch", "-q", "pub"]);
    run(
        repo_dir.path(),
        &["config", "branch.main.pushRemote", "pub"],
    );

    let handle = repo_handle(repo_dir.path());
    let unpushed: Vec<String> = unpushed_to_push_remote(&handle)
        .expect("unpushed_to_push_remote")
        .into_iter()
        .map(|c| c.summary)
        .collect();
    assert_eq!(unpushed, vec!["local work"], "@{{push}}..");

    assert!(
        unpulled_from_push_remote(&handle)
            .expect("unpulled_from_push_remote")
            .is_empty(),
        "..@{{push}}: pub/main is an ancestor of HEAD"
    );
    // The upstream side is unchanged by any of that.
    let unpulled: Vec<String> = unpulled_commits(&handle)
        .expect("unpulled_commits")
        .into_iter()
        .map(|c| c.summary)
        .collect();
    assert_eq!(unpulled, vec!["landed upstream"]);
}

/// `git log --decorate` lists a remote's symbolic HEAD; magit filters it
/// out (`magit-format-ref-labels` drops every remote ref whose branch part
/// is `HEAD`), so a clone doesn't print `origin/HEAD` beside `origin/main`
/// on every commit the two share.
#[test]
fn a_remotes_symbolic_head_is_not_a_decoration() {
    // A fresh clone, where `main`, `origin/main` and `origin/HEAD` all
    // point at the same commit - which is exactly when the difference shows.
    let remote = init_repo();
    let repo_dir = tempfile::TempDir::new().unwrap();
    run(
        repo_dir.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );

    let commits = recent_commits(&repo_handle(repo_dir.path()), 10).expect("recent_commits");
    let decorations: Vec<String> = commits
        .iter()
        .filter_map(|c| c.decoration.clone())
        .collect();

    assert!(
        decorations.iter().any(|d| d.contains("origin/main")),
        "the remote branch itself is still decorated: {decorations:?}"
    );
    assert!(
        !decorations.iter().any(|d| d.contains("origin/HEAD")),
        "but not its symbolic HEAD: {decorations:?}"
    );
}

/// `git cherry-pick` applies another branch's commit on top of HEAD, and
/// `--no-commit` leaves it staged instead of committing.
#[test]
fn cherry_pick_applies_a_commit_and_no_commit_leaves_it_staged() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("side.txt"), "side\n").unwrap();
    run(repo.path(), &["add", "side.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "side work"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    wagit_git::commands::cherry_pick(
        repo.path(),
        &wagit_domain::service::CherryPickOptions {
            edit: false,
            commits: &["side"],
            ff: true,
            reference: false,
            no_commit: false,
            mainline: None,
            strategy: None,
        },
    )
    .expect("cherry-pick");
    assert!(repo.path().join("side.txt").exists());
    let summaries = std::process::Command::new("git")
        .args(["log", "--pretty=format:%s", "-1"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&summaries.stdout).trim(),
        "side work"
    );
}

/// `git revert --no-edit` undoes a commit without opening an editor - the
/// only form wagit can run, since it owns the terminal.
#[test]
fn revert_undoes_a_commit_without_an_editor() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);

    wagit_git::commands::revert(
        repo.path(),
        &wagit_domain::service::RevertOptions {
            edit: false,
            commits: &["HEAD"],
            no_commit: false,
            mainline: None,
            strategy: None,
        },
    )
    .expect("revert");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n"
    );
}

/// The `!` popup's argument splitting: quotes hold a value together, and
/// nothing else is interpreted - no globbing, no expansion, no escapes.
#[test]
fn split_args_respects_quotes_and_nothing_else() {
    use wagit_git::commands::split_args;

    assert_eq!(split_args("status"), vec!["status"]);
    assert_eq!(
        split_args("commit -m \"two words\""),
        vec!["commit", "-m", "two words"]
    );
    assert_eq!(
        split_args("log --grep 'a phrase' -n2"),
        vec!["log", "--grep", "a phrase", "-n2"]
    );
    assert_eq!(
        split_args("  spaced   out  "),
        vec!["spaced", "out"],
        "runs of whitespace collapse"
    );
    assert_eq!(
        split_args("commit -m \"\""),
        vec!["commit", "-m", ""],
        "an empty quoted argument survives as an argument"
    );
    assert!(split_args("   ").is_empty());
    assert_eq!(
        split_args("log --format=%h*"),
        vec!["log", "--format=%h*"],
        "a glob is passed through, not expanded"
    );
}

/// `L x`'s read - `magit-log-format-shortstat-margin`'s own
/// `(magit-git-string "show" "--format=" "--shortstat" rev)`.
///
/// These live here rather than in `wagit-app` because every one is a
/// claim about **what git does**, which is the line this workspace draws:
/// `wagit-domain`'s fake cannot produce a shortstat, and asserting git's
/// own output through `App` would be testing git in the wrong crate.
mod shortstat {
    use super::*;
    use wagit_domain::types::ShortStat;

    /// The shortstat of the commit whose summary is `summary`.
    fn stat_of(log: &[LogEntry], summary: &str) -> Option<Option<ShortStat>> {
        log.iter()
            .find_map(|entry| match entry {
                LogEntry::Commit { commit, .. } if commit.summary == summary => {
                    Some(commit.shortstat)
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("no commit named {summary:?}"))
    }

    fn read(repo: &std::path::Path, shortstat: bool) -> Vec<LogEntry> {
        entries(&repo_handle(repo), &LogArgs::default(), shortstat).expect("entries")
    }

    /// The load-bearing one. `git show` prints a stat for a merge commit
    /// and `git log` prints none, so a batched
    /// `git log --format= --shortstat` over the whole range - one
    /// subprocess instead of up to 256 - would silently blank every merge
    /// row's margin. Measured against git 2.55, and the reason
    /// `shortstat_entries` asks per commit.
    #[test]
    fn a_merge_commit_has_a_shortstat_where_git_log_would_report_none() {
        let repo = init_repo();
        run(repo.path(), &["checkout", "-q", "-b", "topic"]);
        std::fs::write(repo.path().join("t"), "t\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-qm", "on topic"]);
        run(repo.path(), &["checkout", "-q", "main"]);
        run(
            repo.path(),
            &["merge", "-q", "--no-ff", "topic", "-m", "the merge"],
        );

        let log = read(repo.path(), true);

        assert_eq!(
            stat_of(&log, "the merge"),
            Some(Some(ShortStat {
                files: 1,
                insertions: Some(1),
                deletions: None,
            }))
        );
    }

    /// A mode-only change is the commit that separates "absent" from
    /// "zero": git prints both clauses as literal zeroes, where an
    /// addition-only commit omits the deletions clause outright. Magit
    /// renders the first `0+`/`0-` and the second blank, so collapsing
    /// the two would be visible.
    #[test]
    fn a_mode_only_change_reports_zeroes_where_an_addition_omits_the_clause() {
        let repo = init_repo();
        std::fs::write(repo.path().join("f"), "a\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-qm", "an addition"]);
        run(repo.path(), &["update-index", "--chmod=+x", "f"]);
        run(repo.path(), &["commit", "-qm", "a mode change"]);

        let log = read(repo.path(), true);

        assert_eq!(
            stat_of(&log, "a mode change"),
            Some(Some(ShortStat {
                files: 1,
                insertions: Some(0),
                deletions: Some(0),
            })),
            "git prints the zeroes rather than omitting the clauses"
        );
        assert_eq!(
            stat_of(&log, "an addition"),
            Some(Some(ShortStat {
                files: 1,
                insertions: Some(1),
                deletions: None,
            })),
            "and omits the deletions clause when there are none"
        );
    }

    /// An empty commit gets no shortstat line at all, which is magit's
    /// `if-let` failing and leaving the margin blank. `Some(None)` says
    /// the read happened and found nothing - distinct from the `None`
    /// that says it was never asked for.
    #[test]
    fn an_empty_commit_reads_as_no_shortstat() {
        let repo = init_repo();
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", "empty"],
        );

        assert_eq!(stat_of(&read(repo.path(), true), "empty"), Some(None));
    }

    /// Off, nothing is read - the `None` that means "not asked for". The
    /// cost is up to 256 subprocesses, so a buffer that will not draw
    /// them must not pay it.
    #[test]
    fn the_read_is_skipped_entirely_when_the_style_is_off() {
        let repo = init_repo();

        assert_eq!(stat_of(&read(repo.path(), false), "initial commit"), None);
    }
}

/// **An unlimited log really is unlimited**: `-n` is left out of the argv
/// rather than defaulted to something, which no fixture under 256 commits
/// can see - and "something" is exactly what a later reader is tempted to
/// supply when a `None` reaches a `format!`.
///
/// The `-n256` half is the control. Without it a read that ignored the
/// limit altogether would pass the first assertion, which is the whole
/// claim being made.
#[test]
fn an_unset_limit_omits_n_rather_than_defaulting_to_256() {
    let repo = init_repo();
    // 300 in total, counting `init_repo`'s own - far enough past 256 that
    // the two answers cannot be confused. Empty commits, so this costs a
    // couple of seconds rather than a couple of minutes.
    for n in 2..=300 {
        run(
            repo.path(),
            &["commit", "-q", "--allow-empty", "-m", &format!("c{n}")],
        );
    }
    let handle = repo_handle(repo.path());

    let read_with = |limit| {
        let args = LogArgs {
            limit,
            ..LogArgs::default()
        };
        entries(&handle, &args, false)
            .expect("entries")
            .iter()
            .filter(|entry| matches!(entry, LogEntry::Commit { .. }))
            .count()
    };

    assert_eq!(read_with(None), 300, "every commit, no `-n` at all");
    assert_eq!(read_with(Some(256)), 256, "and the limit still bites");
}
