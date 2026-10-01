//! The log buffer (magit's `magit-log-mode`): a second view over the same
//! outline the status buffer uses.
//!
//! These replace an older suite that drove a `Modal::Log` popup - a flat
//! text view with its own selection index, its own paging and its own
//! reduced keymap. The point of the rewrite is that none of that exists
//! any more: the log answers to the same section keys as the status
//! buffer, because it is the same `Outline`.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::driver::{Ran, Settled};
use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::Header;
use wagit_view::node::Node;

fn showing_log(app: &App) -> bool {
    matches!(app.view().header, Header::Log { .. })
}

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

fn kinds(app: &App) -> Vec<&'static str> {
    app.nodes()
        .iter()
        .map(|n| match n {
            Node::Commit { .. } => "commit",
            Node::GraphLine { .. } => "graphline",
            Node::HeaderLine { .. } => "headerline",
            Node::File { .. } => "file",
            Node::Hunk { .. } => "hunk",
            Node::DiffLine { .. } => "diffline",
            Node::SectionHeader { .. } => "header",
            Node::Stash { .. } => "stash",
            Node::Process { .. } => "process",
            Node::Output { .. } => "output",
            Node::RevisionField { .. } => "field",
            Node::MessageLine { .. } => "message",
            Node::DiffStatFile { .. } => "diffstat",
            Node::Ref { .. } => "ref",
            Node::Cherry { .. } => "cherry",
            Node::Reflog { .. } => "reflog",
            Node::Empty => "empty",
            Node::Submodule { .. } => "submodule",
            Node::Spacer => "spacer",
            Node::LogLimitReached => "log_limit_reached",
        })
        .collect()
}

fn focused(app: &App) -> &'static str {
    match app.focused_node() {
        Some(Node::Commit { .. }) => "commit",
        Some(Node::File { .. }) => "file",
        Some(Node::Hunk { .. }) => "hunk",
        Some(Node::DiffLine { .. }) => "diffline",
        _ => "other",
    }
}

/// A history that forks and rejoins, so `--graph` has lanes to draw.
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

/// Every drawn line of the log, graph column included.
fn drawn(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::Commit { graph, summary, .. } => Some(format!("{graph}{summary}")),
            Node::GraphLine { graph } => Some(graph.text.clone()),
            _ => None,
        })
        .collect()
}

/// `L` is `magit-log-refresh`: where `l`'s switches only decide what the
/// *next* log looks like, `L` edits the arguments of the buffer already on
/// screen, and its `[Refresh] g` re-reads with them.
#[test]
fn l_edits_the_showing_logs_arguments_and_g_re_reads() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    assert!(drawn(&app).iter().any(|line| line.starts_with('*')));

    driver.press(&mut app, Key::char('L'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('g'));
    driver.press(&mut app, Key::char('g'));

    assert!(showing_log(&app), "still the log buffer");
    let lines = drawn(&app);
    assert!(
        lines
            .iter()
            .all(|line| !line.starts_with('*') && !line.starts_with('|')),
        "{lines:?}"
    );
}

/// `L` opens seeded from the buffer's own arguments, not from magit's
/// defaults - that is the whole difference between it and `l`.
#[test]
fn l_opens_holding_the_arguments_the_buffer_was_read_with() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // A log deliberately opened without lanes.
    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('g'));
    driver.press(&mut app, Key::char('l'));

    driver.press(&mut app, Key::char('L'));

    let wagit_view::ModalView::Transient { switches, .. } =
        app.view().modal.expect("L opened a transient")
    else {
        panic!("not a transient")
    };
    let graph = switches
        .iter()
        .find(|s| s.chord == "-g")
        .expect("a graph switch");
    assert!(!graph.on, "seeded from the buffer, where -g is off");
}

/// **Superseded by #166.** `L` in the status buffer opens
/// `magit-log-refresh` too - see `log_refresh_other_buffers.rs` for its
/// own `[Margin]` group, which is real there. What stays true, and what
/// this test now pins instead: the reduced `[Arguments]` group magit
/// draws over the status buffer's log sections is still unbuilt (#168),
/// so the popup's own switches are empty rather than showing rows that
/// cannot act.
#[test]
fn l_opens_the_margin_group_alone_in_the_status_buffer() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('L'));

    let Some(wagit_view::ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("L opens a transient in the status buffer");
    };
    assert!(
        switches.is_empty(),
        "no [Arguments] group here yet (#168): {} switches",
        switches.len()
    );
}

/// `L L` is `magit-toggle-margin`: the margin is a thing you hide, not a
/// thing you reconfigure. Magit keeps this buffer-locally, so hiding it in
/// the log leaves the status buffer's own margin alone.
#[test]
fn the_margin_can_be_hidden_and_shown_again_from_the_refresh_popup() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    assert!(app.view().margin.is_some(), "the log buffer has a margin");

    driver.press(&mut app, Key::char('L'));
    driver.press(&mut app, Key::char('L'));

    assert!(app.view().margin.is_none(), "hidden");

    // The row is `:transient t` in magit - the popup stays open, so the
    // next press toggles again rather than reopening it.
    assert!(app.view().modal.is_some(), "the popup is still open");
    driver.press(&mut app, Key::char('L'));

    assert!(app.view().margin.is_some(), "and back");
}

/// Hiding the log's margin does not hide the status buffer's - magit's
/// margin config is buffer-local, and wagit binds `L` in the log only.
#[test]
fn hiding_the_logs_margin_leaves_the_status_buffers_alone() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    driver.press(&mut app, Key::char('L'));
    driver.press(&mut app, Key::char('L'));
    assert!(app.view().margin.is_none());

    // The margin rows leave the popup open, so it has to be dismissed
    // before `q` (magit-mode-bury-buffer) reaches the buffer.
    driver.press(&mut app, Key::new(KeyCode::Esc));
    driver.press(&mut app, Key::char('q'));

    assert!(app.view().margin.is_some(), "status keeps its own margin");
}

/// `L d` is `magit-toggle-margin-details`, which drops the author column -
/// magit's AUTHOR field of `magit-log-margin`, the fourth of five.
#[test]
fn toggling_details_drops_the_author_from_the_margin() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    assert!(app.view().margin.expect("a margin").details);

    driver.press(&mut app, Key::char('L'));
    driver.press(&mut app, Key::char('d'));

    assert!(!app.view().margin.expect("a margin").details);
}

/// Toggling `-g` off in the `l` popup and opening the log gives a buffer
/// with no lanes: magit's switches are the buffer's *arguments*, not
/// decoration on a fixed read.
#[test]
fn turning_the_graph_switch_off_opens_a_log_without_lanes() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('g'));
    driver.press(&mut app, Key::char('l'));

    assert!(showing_log(&app));
    let lanes: Vec<String> = drawn(&app);
    assert!(
        lanes
            .iter()
            .all(|line| !line.starts_with('*') && !line.starts_with('|')),
        "{lanes:?}"
    );
}

/// The popup opens with magit's own `("--graph" "-n256" "--decorate")`, so
/// a log opened without touching a switch still has lanes.
#[test]
fn the_log_popup_opens_with_magits_own_default_arguments() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('l'));

    assert_eq!(
        drawn(&app),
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

/// `--graph` is in `magit-log-mode`'s own default arguments, so the log
/// buffer draws lanes where the status buffer draws none.
#[test]
fn the_log_buffer_draws_the_lanes_a_merge_makes() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log().expect("open_log");

    assert_eq!(
        drawn(&app),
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

/// The row the cursor is on, drawn the way `drawn` draws them.
fn focused_line(app: &App) -> String {
    match app.focused_node() {
        Some(Node::Commit { graph, summary, .. }) => format!("{graph}{summary}"),
        Some(Node::GraphLine { graph }) => graph.text.clone(),
        other => format!("{other:?}"),
    }
}

/// `magit-log-wash-rev` emits fork/join lines inside the preceding
/// commit's section and calls no `magit-insert-heading` before them, so
/// they are that section's own text rather than sections of their own -
/// and `n` steps commit to commit straight over them.
#[test]
fn n_steps_over_a_fork_line_rather_than_onto_it() {
    let repo = repo_with_a_merge();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    assert_eq!(focused_line(&app), "*   Merge side");

    // The very next row is `|\  `; `n` must not stop there.
    driver.press(&mut app, Key::char('n'));

    assert_eq!(focused_line(&app), "| * on the side branch");
}

/// Magit passes `--graph` to `magit-log-mode` and to none of the four
/// status commit sections, so a commit row in the status buffer carries no
/// lanes at all.
#[test]
fn the_status_buffer_draws_no_lanes() {
    let repo = repo_with_a_merge();
    let app = new_app(repo.path());

    let graphs: Vec<&str> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::Commit { graph, .. } => Some(graph.text.as_str()),
            _ => None,
        })
        .collect();

    assert!(!graphs.is_empty(), "the status buffer lists commits");
    assert!(graphs.iter().all(|g| g.is_empty()), "{graphs:?}");
}

/// The status buffer's Recent-commits section switches to unpushed-only
/// once you're ahead of the upstream; the log buffer never does.
#[test]
fn the_log_buffer_lists_commits_regardless_of_push_state() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().unwrap();
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "unpushed commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    assert!(showing_log(&app));
    let summaries = summaries(&app);
    assert!(
        summaries.iter().any(|s| s == "unpushed commit"),
        "{summaries:?}"
    );
    assert!(
        summaries.iter().any(|s| s == "initial commit"),
        "{summaries:?}"
    );
}

/// Magit's `q` is `magit-mode-bury-buffer` everywhere: in the log it
/// returns to status, in status it leaves. Same key, different depth.
#[test]
fn q_returns_to_the_status_buffer_from_the_log_and_quits_from_status() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log().expect("open_log");
    assert!(showing_log(&app));

    assert!(
        matches!(driver.press(&mut app, Key::char('q')), Settled::Continue),
        "q in the log does not quit"
    );
    assert!(!showing_log(&app), "back in the status buffer");

    assert!(
        matches!(driver.press(&mut app, Key::char('q')), Settled::Quit),
        "q in status still quits"
    );
}

/// A commit is a leaf, so section motion goes commit to commit rather than
/// down into a diff. Magit's log lists commits and nothing else.
#[test]
fn n_walks_from_commit_to_commit() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    assert_eq!(focused(&app), "commit");
    assert_eq!(
        kinds(&app),
        vec!["commit", "commit"],
        "the log lists commits and nothing else: {:?}",
        kinds(&app)
    );

    driver.press(&mut app, Key::char('n'));
    assert_eq!(focused(&app), "commit", "n moved on to the next commit");
    assert_eq!(app.selected(), Some(1));
}

/// Magit's `TAB` on a commit does nothing: a commit section is a leaf
/// (`children: 0`), so `magit-section-toggle` on one changes nothing.
/// Checked against a real Doom Magit rather than recalled. `RET`
/// (`magit-show-commit`) is the only route to a commit's diff, here as
/// there - see `tests/revision.rs`.
#[test]
fn tab_on_a_commit_does_nothing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    assert_eq!(kinds(&app), vec!["commit"]);
    driver.press(&mut app, Key::new(KeyCode::Tab));
    assert_eq!(
        kinds(&app),
        vec!["commit"],
        "TAB on a commit is inert: {:?}",
        kinds(&app)
    );
}

/// "Full command set" in practice: the popups open from the log buffer, and
/// the commit popup targets the commit at point - which is what makes
/// fixup/squash reachable from a log, as in magit.
#[test]
fn the_commit_popup_opens_from_the_log_buffer_targeting_the_row_at_point() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    driver.press(&mut app, Key::char('c'));
    assert!(
        app.view().modal.is_some(),
        "the commit popup opened from the log buffer"
    );
}

/// Working-tree actions are *offered* everywhere, and decline where they
/// have no target - a log row's path is in no working-tree section, so
/// `section_of` returns `None` and staging is a no-op. Magit errors with
/// "cannot stage this section"; wagit simply does nothing.
#[test]
fn staging_a_log_row_is_a_no_op_rather_than_an_error() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter)); // revision buffer, so a File row exists
    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { .. }))
        .expect("a file row");
    app.select(file);

    driver.press(&mut app, Key::char('s'));

    assert!(
        app.view().modal.is_none(),
        "no error popup: staging simply had nothing to act on"
    );
    let staged_after = std::process::Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(
        staged_after.stdout.is_empty(),
        "and nothing was actually staged"
    );
}

/// The log menu's `l` used to swap one modal for another. It opens a
/// buffer now, so the popup has to close.
#[test]
fn the_log_menu_closes_when_it_opens_the_log_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    assert!(app.view().modal.is_some(), "the log menu is a popup");

    driver.press(&mut app, Key::char('l'));
    assert!(
        app.view().modal.is_none(),
        "and it closed rather than becoming another popup"
    );
    assert!(showing_log(&app));
}

/// A popup row is handed out rather than run, so the loop can dispatch it
/// to a worker and keep painting. The session says what it is doing while
/// the job is out, and reports the outcome when it comes back.
#[test]
fn a_popup_row_is_handed_out_and_its_result_reported_when_it_returns() {
    use wagit_view::StatusLine;

    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();

    driver.press(&mut app, Key::char('z')); // stash popup
    driver.press(&mut app, Key::char('z')); // "both", which prompts for a message
    // `drive` rather than `press`, because the claim is about the state
    // *between* the two: the row is handed out, and the session goes on
    // saying what is in flight until the result comes back.
    assert_eq!(
        driver.drive(&mut app, Key::new(KeyCode::Enter)),
        Settled::Running,
        "the row came back as work to do"
    );

    assert!(app.view().modal.is_none(), "the popup closed");
    match app.view().status {
        StatusLine::Message(text) => {
            assert_eq!(text, "Running stash...", "and says what is in flight")
        }
        _ => panic!("expected a running message"),
    }
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "to a worker, not the terminal"
    );

    assert_eq!(
        driver.settle(&mut app),
        Settled::Continue,
        "and nothing left pending"
    );
    match app.view().status {
        StatusLine::Message(text) => assert!(
            text.contains("Stash") && text.contains("finished"),
            "{text:?}"
        ),
        _ => panic!("expected the finished message"),
    }

    // The stash really happened, and the buffer was refreshed to show it.
    let stashes = std::process::Command::new("git")
        .args(["stash", "list"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(!stashes.stdout.is_empty(), "the work was actually done");
}

/// A job that fails reports git's complaint, and the buffer is refreshed
/// either way - a command can change the worktree and still fail.
#[test]
fn a_failed_job_reports_the_failure_rather_than_a_finished_message() {
    use wagit_view::StatusLine;

    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    run(
        repo.path(),
        &["remote", "add", "origin", "/nonexistent/x.git"],
    );
    // Pinned per-repo so the push reaches the remote whatever the ambient
    // config says. Without an upstream, `push.default = simple` refuses
    // before contacting it ("no upstream branch") and the assertion below
    // sees a different complaint entirely - which is why this passed on a
    // machine with `push.default = current` and failed in CI.
    run(repo.path(), &["config", "branch.main.remote", "origin"]);
    run(
        repo.path(),
        &["config", "branch.main.merge", "refs/heads/main"],
    );

    driver.press(&mut app, Key::char('P')); // push popup
    driver.press(&mut app, Key::char('p')); // ...to the configured remote

    // The driver already ran it; what is left to claim is the slot.
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "work to do",
    );

    match app.view().status {
        StatusLine::Error(text) => assert!(
            text.contains("does not appear to be a git repository"),
            "{text:?}"
        ),
        _ => panic!("expected git's complaint"),
    }
}
