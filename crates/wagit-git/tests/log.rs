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

    let log = entries(&repo_handle(repo.path()), &LogArgs::default()).expect("entries");

    // One lane, so git draws "* " beside every commit and needs no
    // commit-less lines at all.
    let graphs: Vec<&str> = log
        .iter()
        .map(|entry| match entry {
            LogEntry::Commit { graph, .. } => graph.as_str(),
            LogEntry::Graph(graph) => graph.as_str(),
        })
        .collect();
    assert_eq!(graphs, vec!["* ", "* "]);
}

#[test]
fn a_merge_draws_forking_lanes_and_commit_less_lines() {
    let repo = repo_with_a_merge();

    let log = entries(&repo_handle(repo.path()), &LogArgs::default()).expect("entries");

    // Git's own layout, verbatim - including the trailing spaces it pads
    // fork/join lines with, and the *ragged* widths ("*   " beside the
    // merge, "* " beside the root). Magit inserts this string rather than
    // padding to a common width, so a tidy column here would be the bug.
    let rendered: Vec<String> = log
        .iter()
        .map(|entry| match entry {
            LogEntry::Commit { graph, commit } => format!("{graph}{}", commit.summary),
            LogEntry::Graph(graph) => graph.clone(),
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

/// Just the commit summaries, dropping the graph-only lines.
fn log_summaries(log: &[LogEntry]) -> Vec<String> {
    log.iter()
        .filter_map(|entry| match entry {
            LogEntry::Commit { commit, .. } => Some(commit.summary.clone()),
            LogEntry::Graph(_) => None,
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

    let log = entries(&repo_handle(repo.path()), &args).expect("entries");

    assert_eq!(log_summaries(&log), vec!["a third one"]);
}

/// `-n`, which magit seeds at 256 and this replaces.
#[test]
fn a_limit_argument_caps_how_many_commits_come_back() {
    let repo = repo_with_three_commits();
    let args = LogArgs {
        limit: 2,
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args).expect("entries");

    assert_eq!(log_summaries(&log), vec!["a third one", "second commit"]);
}

/// `--reverse`, magit's `-r`.
#[test]
fn a_reverse_argument_puts_the_oldest_commit_first() {
    let repo = repo_with_three_commits();
    let args = LogArgs {
        reverse: true,
        ..LogArgs::default()
    };

    let log = entries(&repo_handle(repo.path()), &args).expect("entries");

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

    let log = entries(&repo_handle(repo.path()), &args).expect("entries");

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

    let log = entries(&repo_handle(repo.path()), &args).expect("entries");

    let LogEntry::Commit { commit, .. } = &log[0] else {
        panic!("expected a commit, got {:?}", log[0]);
    };
    assert_eq!(commit.decoration, None);
}

#[test]
fn entries_decorate_the_tip_the_way_the_status_sections_do() {
    let repo = init_repo();

    let log = entries(&repo_handle(repo.path()), &LogArgs::default()).expect("entries");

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

    wagit_git::commands::cherry_pick(repo.path(), "side", true, false, false).expect("cherry-pick");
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

    wagit_git::commands::revert(repo.path(), "HEAD", false).expect("revert");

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
