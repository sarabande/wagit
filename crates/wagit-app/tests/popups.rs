//! Popup behaviour: which rows each transient offers, what its switches
//! do, and what running a row does to the repository.
//!
//! These drive `App` and assert on `view().modal`, with no `wagit-render`
//! code involved - which is why they live here rather than in
//! `wagit-render/tests/modal.rs`, where they grew up alongside the few
//! tests that really do need the renderer.

mod support;

use support::{TestDriver, init_repo, new_driver, run};
use wagit_app::App;
use wagit_app::driver::{Ran, Settled};
use wagit_app::{Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn key_code(code: KeyCode) -> Key {
    Key::new(code)
}

fn log_summaries(repo: &std::path::Path) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["log", "--pretty=format:%s"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn stash_count(repo: &std::path::Path) -> usize {
    let output = std::process::Command::new("git")
        .args(["stash", "list"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter(|l| !l.is_empty())
        .count()
}

fn type_message(driver: &mut TestDriver, app: &mut App, message: &str) {
    for c in message.chars() {
        driver.press(app, key(c));
    }
}

/// The popup as the renderer receives it - through `App::view()`, the only
/// window presentation has into the session.
fn modal_of(app: &App) -> ModalView<'_> {
    app.view().modal.expect("a modal is open")
}

/// Which transient is open, identified by its heading - the renderer's own
/// way of telling them apart, now that `Modal`'s variants are internal.
fn transient_title(app: &App) -> Option<&'static str> {
    match app.view().modal? {
        ModalView::Transient { title, .. } => Some(title),
        _ => None,
    }
}

/// A transient's action rows, flattened across columns to
/// `(key, help, enabled)`.
fn action_rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let ModalView::Transient { groups, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

/// A transient's group headers, in render order.
fn group_titles(app: &App) -> Vec<String> {
    let ModalView::Transient { groups, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    groups.into_iter().map(|(title, _)| title).collect()
}

/// A transient's switch rows as `(chord, label, supported, on)`.
fn switch_rows(app: &App) -> Vec<(&'static str, String, bool, bool)> {
    let ModalView::Transient { switches, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    switches
        .iter()
        .map(|s| (s.chord, s.label.to_string(), s.supported, s.on))
        .collect()
}

/// A value-carrying option's chord and the value it currently holds.
fn switch_values(app: &App) -> Vec<(&'static str, Option<String>)> {
    let ModalView::Transient { switches, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    switches
        .iter()
        .map(|s| (s.chord, s.value.clone()))
        .collect()
}

/// A transient's switch rows as `(chord, currently_toggled_on)`.
fn switch_states(app: &App) -> Vec<(&'static str, bool)> {
    let ModalView::Transient { switches, .. } = modal_of(app) else {
        panic!("not a transient")
    };
    switches.iter().map(|s| (s.chord, s.on)).collect()
}

fn add_bare_remote(repo: &std::path::Path) -> tempfile::TempDir {
    let remote = tempfile::TempDir::new().expect("create temp dir");
    run(remote.path(), &["init", "-q", "--bare"]);
    run(
        repo,
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    remote
}

fn remote_log_summaries(remote: &std::path::Path, refname: &str) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["log", "--pretty=format:%s", refname])
        .current_dir(remote)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn current_branch(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn commit_transient_opens_with_no_target_when_cursor_is_not_on_a_commit() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_commit_transient();
    assert!(
        !action_rows(&app)
            .iter()
            .any(|(_, help, _)| help.contains("Fixup"))
    );
}

#[test]
fn plain_commit_action_creates_a_commit_and_closes_the_modal() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key('c')); // -> CommitInput
    type_message(&mut driver, &mut app, "second commit");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(
        log_summaries(repo.path()),
        vec!["second commit", "initial commit"]
    );
}

#[test]
fn extend_action_runs_immediately_without_an_input_step() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key('e'));

    assert!(app.view().modal.is_none());
    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
}

#[test]
fn escape_cancels_the_commit_transient_without_running_anything() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key_code(KeyCode::Esc));

    assert!(app.view().modal.is_none());
}

#[test]
fn commit_transient_on_a_commit_row_exposes_edit_columns_and_alter_works() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let target = String::from_utf8(
        std::process::Command::new("git")
            .args(["rev-parse", "HEAD"])
            .current_dir(repo.path())
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .trim()
    .to_string();

    // Recent commits is expanded by default, so the commit row is already
    // visible - no toggle needed.
    let commit_row = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::Commit { .. }))
        .unwrap();
    app.select(commit_row);

    app.open_commit_transient();
    assert!(
        action_rows(&app)
            .iter()
            .any(|(_, help, _)| help.contains("Fixup"))
    );

    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    driver.press(&mut app, key('A'));
    type_message(&mut driver, &mut app, "altered message");
    driver.press(&mut app, key_code(KeyCode::Enter));

    // `alter` (unlike instant_fixup/instant_squash) doesn't rebase on its
    // own - fold the fixup commit in directly via a fresh service handle,
    // same as the original test did via wagit_git::commands.
    Repository::open(repo.path())
        .expect("open repo")
        .rebase_autosquash(&target)
        .expect("rebase_autosquash");
    assert_eq!(log_summaries(repo.path()), vec!["altered message"]);
}

#[test]
fn stash_transient_apply_restores_a_stash_without_dropping_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "my stash"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    // Stashes is the one section Magit collapses by default - unfold it to
    // reach the stash row.
    let stashes_header = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::SectionHeader { .. }))
        .unwrap();
    app.select(stashes_header);
    app.toggle().expect("toggle");
    let stash_row = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::Stash { .. }))
        .unwrap();
    app.select(stash_row);

    app.open_stash_transient();
    driver.press(&mut app, key('a'));

    assert!(app.view().modal.is_none());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n"
    );
    assert_eq!(stash_count(repo.path()), 1);
}

#[test]
fn stash_transient_with_no_target_ignores_action_keys_but_escape_still_closes() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_stash_transient();
    driver.press(&mut app, key('a'));
    assert!(
        app.view().modal.is_some(),
        "an unbound key shouldn't dismiss the popup"
    );

    driver.press(&mut app, key_code(KeyCode::Esc));
    assert!(app.view().modal.is_none());
}

/// `magit-bisect` is two mutually exclusive groups over one predicate
/// (`$GIT_DIR/BISECT_LOG`): the opening half is `:if-not
/// magit-bisect-in-progress-p` and the moves are `:if
/// magit-bisect-in-progress-p`, so a session in progress *replaces* the
/// popup rather than adding to it.
#[test]
fn the_bisect_popup_swaps_its_whole_action_set_once_a_session_starts() {
    let repo = init_repo();
    for n in 1..=3 {
        std::fs::write(repo.path().join("committed.txt"), format!("rev {n}\n")).unwrap();
        run(
            repo.path(),
            &["commit", "-q", "-am", &format!("commit {n}")],
        );
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_bisect_transient();
    let idle: Vec<&'static str> = action_rows(&app).into_iter().map(|(k, ..)| k).collect();
    assert_eq!(idle, vec!["B", "s"], "Start and Start script only");
    assert_eq!(
        switch_rows(&app)
            .into_iter()
            .map(|(k, ..)| k)
            .collect::<Vec<_>>(),
        vec!["-n", "-p"],
        "--term-old/--term-new are level 6, so absent"
    );

    // Start a session against the real repository.
    run(repo.path(), &["bisect", "start", "HEAD", "HEAD~2"]);
    app.open_bisect_transient();

    let bisecting: Vec<&'static str> = action_rows(&app).into_iter().map(|(k, ..)| k).collect();
    assert_eq!(
        bisecting,
        vec!["B", "g", "k", "r", "s"],
        "Bad/Good/Skip/Reset/Run"
    );
    assert!(
        switch_rows(&app).is_empty(),
        "the Arguments group belongs to the opening half"
    );
}

/// **`B s` starts a session and bisects it in one press** - magit's own
/// docstring: "Unlike \"git bisect run\" this can be used before bisecting
/// has begun. In that case it behaves like \"git bisect start; git bisect
/// run\"."
///
/// The script exits 0 for the two good revisions and non-zero for the
/// rest, which is `git bisect run`'s contract, so the first bad commit is
/// `commit 3`. Asserted on what git *found* rather than on the rows
/// closing: a row that started a session and never ran the script would
/// leave the popup looking exactly the same.
///
/// The line is `grep`, not a shell builtin, so it means the same thing in
/// sh, bash and fish - `bisect_run` passes `$SHELL` to `git bisect run`,
/// the same hazard `the_shell_row_runs_its_line_through_a_shell` records.
#[test]
fn the_bisect_script_row_starts_a_session_and_finds_the_first_bad_commit() {
    let repo = init_repo();
    for n in 1..=5 {
        std::fs::write(repo.path().join("committed.txt"), format!("rev {n}\n")).unwrap();
        run(
            repo.path(),
            &["commit", "-q", "-am", &format!("commit {n}")],
        );
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_bisect_transient();
    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "HEAD");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "HEAD~4");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "grep -q 'rev [12]$' committed.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));
    let found = service
        .process_log()
        .into_iter()
        .find(|entry| entry.command.contains("bisect run"))
        .expect("the script ran");
    assert!(
        found.output.contains("commit 3"),
        "git named the first bad commit: {}",
        found.output
    );
}

/// The mid-session row is the same command with nothing to start, so it
/// reads only the script - two fewer questions than `B s` asks.
#[test]
fn the_mid_session_script_row_asks_only_for_the_command() {
    let repo = init_repo();
    for n in 1..=5 {
        std::fs::write(repo.path().join("committed.txt"), format!("rev {n}\n")).unwrap();
        run(
            repo.path(),
            &["commit", "-q", "-am", &format!("commit {n}")],
        );
    }
    run(repo.path(), &["bisect", "start", "HEAD", "HEAD~4"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_bisect_transient();
    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "grep -q 'rev [12]$' committed.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));
    let found = service
        .process_log()
        .into_iter()
        .find(|entry| entry.command.contains("bisect run"))
        .expect("the script ran on the first answer, with no revisions asked");
    assert!(
        found.output.contains("commit 3"),
        "and it found the same commit: {}",
        found.output
    );
}

/// `r` Reset ends the session - `git bisect reset`, which removes
/// BISECT_LOG and puts HEAD back.
#[test]
fn the_bisect_popups_reset_row_ends_the_session() {
    let repo = init_repo();
    for n in 1..=3 {
        std::fs::write(repo.path().join("committed.txt"), format!("rev {n}\n")).unwrap();
        run(
            repo.path(),
            &["commit", "-q", "-am", &format!("commit {n}")],
        );
    }
    run(repo.path(), &["bisect", "start", "HEAD", "HEAD~2"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('B'));
    driver.press(&mut app, key('r'));

    assert!(
        !repo.path().join(".git/BISECT_LOG").exists(),
        "session ended"
    );
}

/// `i t` appends to the tracked `.gitignore`/// `i t` appends to the tracked `.gitignore` and stages it; `i p` appends
/// to `.git/info/exclude` and does not, because there is nothing to stage.
/// Both are `magit--gitignore`.
#[test]
fn the_gitignore_popup_writes_the_pattern_to_the_file_each_row_names() {
    let repo = init_repo();
    std::fs::write(repo.path().join("junk.log"), "noise\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // `t`: shared at toplevel.
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('t'));
    for c in "/junk.log".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        std::fs::read_to_string(repo.path().join(".gitignore")).unwrap(),
        "/junk.log\n"
    );
    // Magit *stages* the shared file - `magit--gitignore`'s `stage`
    // argument is part of the row, not a convenience on top of it.
    let staged = String::from_utf8_lossy(
        &std::process::Command::new("git")
            .args(["diff", "--cached", "--name-only"])
            .current_dir(repo.path())
            .output()
            .expect("git diff --cached")
            .stdout,
    )
    .to_string();
    assert!(staged.contains(".gitignore"), "{staged:?}");

    // `p`: privately, in the git directory.
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('p'));
    for c in "*.tmp".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, key_code(KeyCode::Enter));

    // Git ships this file with a comment template, so the rule is
    // *appended* - which is the path `append_rule` exists to get right.
    let exclude = std::fs::read_to_string(repo.path().join(".git/info/exclude")).unwrap();
    assert!(exclude.ends_with("*.tmp\n"), "{exclude:?}");
    assert!(
        exclude.contains("# Lines that start with '#' are comments."),
        "the template it shipped with is still there"
    );
}

/// Magit prefills the prompt with the file at point
/// (`magit-gitignore-read-pattern` defaults to `/<path>`), which is what
/// makes `i` a two-keystroke operation on an untracked file.
#[test]
fn the_gitignore_prompt_is_prefilled_with_the_file_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("junk.log"), "noise\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Onto the untracked row, which is what you usually want to ignore.
    for _ in 0..10 {
        if matches!(
            app.focused_node(),
            Some(wagit_view::node::Node::File { path, .. }) if path == "junk.log"
        ) {
            break;
        }
        driver.press(&mut app, key('n'));
    }

    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('t'));

    let wagit_view::ModalView::Input { typed, .. } = modal_of(&app) else {
        panic!("expected an input step")
    };
    assert_eq!(typed, "/junk.log");
}

/// `-U` is a `transient-option` too, but unlike the log's `-n` it opens
/// **unset**: magit's diff defaults are `("--stat" "--no-ext-diff")` for
/// both `magit-diff-mode` and `magit-revision-mode`, with no `-U` among
/// them. Git's implicit three lines still apply to the read - an unset
/// argument and `-U3` produce the same diff - but the row must not claim
/// to be holding a value magit never put there.
#[test]
fn the_diff_popups_context_option_opens_unset() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_diff_transient();

    let values = switch_values(&app);
    assert_eq!(
        values.iter().find(|(chord, _)| *chord == "-U"),
        Some(&("-U", None)),
        "{values:?}"
    );
}

/// `-n` is a `transient-option`, not a switch: it carries a value, and the
/// popup opens holding magit's own `-n256`.
#[test]
fn the_log_popups_limit_option_shows_the_value_it_holds() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log_menu();

    let values = switch_values(&app);
    assert_eq!(
        values.iter().find(|(chord, _)| *chord == "-n"),
        Some(&("-n", Some("256".to_string()))),
        "{values:?}"
    );
    // A plain toggle has no value to show, set or not.
    assert_eq!(
        values.iter().find(|(chord, _)| *chord == "-g"),
        Some(&("-g", None)),
        "{values:?}"
    );
}

/// A value option already holding something unsets on the first press with
/// no editor, matching `transient-infix-read`'s own "such commands have to
/// be invoked twice" rule - the second press reads against nothing and
/// opens an editor to type a fresh value into.
#[test]
fn typing_the_limit_options_chord_edits_its_value() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log_menu();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('n'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('n'));
    driver.press(&mut app, key('5'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    let values = switch_values(&app);
    assert_eq!(
        values.iter().find(|(chord, _)| *chord == "-n"),
        Some(&("-n", Some("5".to_string()))),
        "{values:?}"
    );
}

#[test]
fn open_log_menu_shows_a_transient_that_dispatches_to_the_log_buffer_on_l() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log_menu();
    assert!(transient_title(&app) == Some("Log"));
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "l" && help.contains("current") && *enabled)
    );
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "o" && help.contains("other") && *enabled),
        "`o` (magit-log-other) landed with the log-over-other-refs rows"
    );
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "u" && help.contains("related") && *enabled),
        "`u` (magit-log-related) derives its revs rather than reading them"
    );
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "s" && help.contains("shortlog") && *enabled),
        "`s` opens the shortlog popup, stacked over this one"
    );

    driver.press(&mut app, key('l'));
    // The log is a buffer now, not another popup: `l` closes the menu and
    // swaps which outline is on screen.
    assert!(
        app.view().modal.is_none(),
        "the menu closed rather than becoming another modal"
    );
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { .. }),
        "the log buffer is showing"
    );
}

#[test]
fn push_transient_p_pushes_to_the_configured_push_remote() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_push_transient();
    driver.press(&mut app, key('p'));

    assert!(app.view().modal.is_none());
    assert_eq!(
        remote_log_summaries(remote.path(), "main"),
        vec!["initial commit"]
    );
}

#[test]
fn push_transient_u_sets_upstream_and_pushes() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_push_transient();
    driver.press(&mut app, key('u'));

    assert!(app.view().modal.is_none());
    assert_eq!(
        remote_log_summaries(remote.path(), "main"),
        vec!["initial commit"]
    );
}

#[test]
fn push_transient_e_prompts_for_a_remote_and_pushes_there() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_push_transient();
    driver.press(&mut app, key('e'));
    type_message(&mut driver, &mut app, "origin HEAD:refs/heads/feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(
        remote_log_summaries(remote.path(), "feature"),
        vec!["initial commit"]
    );
}

#[test]
fn push_transient_toggles_switches_and_escape_cancels_without_running_anything() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_push_transient();

    assert!(switch_states(&app).contains(&("-f", false)));

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    assert!(switch_states(&app).contains(&("-f", true)));

    driver.press(&mut app, key_code(KeyCode::Esc));
    assert!(app.view().modal.is_none());
}

#[test]
fn branch_transient_b_prompts_for_a_target_and_checks_it_out() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('b'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), "feature");
}

#[test]
fn branch_transient_c_prompts_for_a_name_and_creates_and_checks_it_out() {
    let repo = init_repo();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('c'));
    // `c` reads the starting point first now, as magit does. Accepting the
    // prefilled default (`magit--default-starting-point`'s fallback, the
    // checked-out branch) keeps this the case it always covered - which
    // coincides with HEAD here only because `init_repo` leaves `main`
    // checked out at HEAD.
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "new-feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), "new-feature");
}

#[test]
fn pressing_branch_in_the_dispatch_popup_opens_the_branch_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    driver.press(&mut app, key('b'));

    assert!(transient_title(&app) == Some("Branch"));
}

#[test]
fn pressing_diff_in_the_dispatch_popup_opens_the_diff_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    driver.press(&mut app, key('d'));

    assert!(transient_title(&app) == Some("Diff"));
}

#[test]
fn help_modal_is_a_real_magit_dispatch_popup_with_unimplemented_rows_marked() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();
    // `?` is a real magit-dispatch popup now: rows wagit implements (like
    // Commit) render plainly, rows it doesn't (like Ediff) are still
    // listed - matching real Magit's screen - but marked as not runnable.
    //
    // `E` rather than `B` on purpose: this test used to name Bisect as the
    // dim example, which quietly encoded the very bug #9 fixed - `B` is a
    // shipped feature (`bisect_popup` in the keymap) that the dispatch
    // table simply never routed. Ediff needs Emacs and is permanently out,
    // so it cannot rot into a false negative the same way.
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "c" && help.contains("Commit") && *enabled)
    );
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "E" && help.contains("Ediff") && !*enabled)
    );
}

#[test]
fn pressing_commit_in_the_dispatch_popup_opens_the_commit_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    driver.press(&mut app, key('c'));

    assert!(transient_title(&app) == Some("Commit"));
}

#[test]
fn pressing_an_unimplemented_dispatch_row_does_nothing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    // `E` (Ediff) - permanently out, needs Emacs. Was `B` (Bisect), which
    // is a shipped feature the table failed to route; see #9.
    driver.press(&mut app, key('E'));

    assert!(transient_title(&app) == Some("Transient and dwim commands"));

    driver.press(&mut app, key_code(KeyCode::Esc));
    assert!(app.view().modal.is_none());
}

#[test]
fn commit_transient_grouped_view_has_the_four_named_columns() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    let titles = group_titles(&app);
    assert_eq!(titles, vec!["Create", "Edit HEAD"]); // "Edit"/"Edit and rebase" need a commit target
}

#[test]
fn push_transient_names_the_current_branch_in_its_group_header() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature-x"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_push_transient();

    let titles = group_titles(&app);
    assert!(
        titles.contains(&"Push feature-x to".to_string()),
        "expected the real branch name in the header: {titles:?}"
    );
    assert!(
        !titles.iter().any(|t| t.contains("main")),
        "no hardcoded branch name should survive: {titles:?}"
    );
}

/// The `-u` switch is reachable by chord from the popup, and reaches the
/// command - it was rendered but inert until now.
#[test]
fn stash_transient_untracked_switch_is_live() {
    let repo = init_repo();
    std::fs::write(repo.path().join("untracked.txt"), "new\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_stash_transient();
    assert!(switch_states(&app).contains(&("-u", false)));

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('u'));
    assert!(
        switch_states(&app).contains(&("-u", true)),
        "the switch now toggles"
    );

    driver.press(&mut app, key('z'));
    type_message(&mut driver, &mut app, "with untracked");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(stash_count(repo.path()), 1);
    assert!(
        !repo.path().join("untracked.txt").exists(),
        "-u swept the untracked file into the stash"
    );
}

#[test]
fn declining_a_stash_drop_keeps_the_stash() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["stash", "push", "-m", "my stash"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    let stashes_header = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::SectionHeader { .. }))
        .unwrap();
    app.select(stashes_header);
    app.toggle().expect("toggle");
    let stash_row = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::Stash { .. }))
        .unwrap();
    app.select(stash_row);

    app.open_stash_transient();
    driver.press(&mut app, key('k'));
    driver.press(&mut app, key('n'));

    assert!(app.view().modal.is_none());
    assert_eq!(stash_count(repo.path()), 1);
}

/// The stash rows of whatever buffer is showing, with the Stashes section
/// unfolded first - it opens folded, as magit's does.
fn stash_rows(app: &mut App) -> Vec<usize> {
    let header = (0..app.nodes().len())
        .find(|&i| {
            matches!(app.nodes()[i], Node::SectionHeader { kind, .. }
                if kind == wagit_view::node::SectionKind::Stashes)
        })
        .expect("a Stashes section");
    app.select(header);
    app.toggle().expect("unfold Stashes");
    (0..app.nodes().len())
        .filter(|&i| matches!(app.nodes()[i], Node::Stash { .. }))
        .collect()
}

fn stash_messages(repo: &std::path::Path) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["stash", "list", "--format=%gs"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// **`z k` over a region drops every stash it covers, newest first.**
///
/// `magit-stash-drop` (magit-stash.el:374) reads
/// `(if-let ((values (magit-region-values 'stash))) (magit-confirm
/// 'drop-stashes nil "Drop %d stashes" nil values) (magit-read-stash ...))`
/// and then loops over `(nreverse ...)`.
///
/// **That `nreverse` is the behaviour, not a detail.** A stash is named by
/// its position, so dropping `stash@{0}` renumbers every stash above it -
/// oldest-first would drop the wrong ones from the second call on. Three
/// stashes and a region over the top two is the smallest fixture that can
/// tell the two orders apart: reversed leaves the oldest, in order it
/// leaves the middle one.
#[test]
fn dropping_a_region_of_stashes_asks_once_and_drops_them_newest_first() {
    let repo = init_repo();
    for name in ["oldest", "middle", "newest"] {
        std::fs::write(repo.path().join("committed.txt"), format!("{name}\n")).unwrap();
        run(repo.path(), &["stash", "push", "-q", "-m", name]);
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let stashes = stash_rows(&mut app);
    assert_eq!(stashes.len(), 3, "three stash rows");
    app.select(stashes[0]);
    mark(&mut driver, &mut app);
    app.select(stashes[1]);

    app.open_stash_transient();
    driver.press(&mut app, key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(prompt.contains("Drop 2 stashes"), "{prompt:?}");
            assert!(prompt.contains("stash@{0}"), "it names them: {prompt:?}");
            assert!(prompt.contains("stash@{1}"), "it names them: {prompt:?}");
        }
        _ => panic!("expected one confirmation"),
    }
    driver.press(&mut app, key('y'));

    assert_eq!(
        stash_messages(repo.path())
            .iter()
            .filter(|m| m.contains("oldest"))
            .count(),
        1,
        "the one the region left out survived: {:?}",
        stash_messages(repo.path())
    );
    assert_eq!(stash_count(repo.path()), 1);
}

/// **Criterion 5.** A one-row region is not a region - so `z k` asks about
/// the stash at point, exactly as it does with no mark.
#[test]
fn dropping_over_a_one_row_region_still_asks_about_the_stash_at_point() {
    let repo = init_repo();
    for name in ["older", "newer"] {
        std::fs::write(repo.path().join("committed.txt"), format!("{name}\n")).unwrap();
        run(repo.path(), &["stash", "push", "-q", "-m", name]);
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let stashes = stash_rows(&mut app);
    app.select(stashes[0]);
    mark(&mut driver, &mut app);

    app.open_stash_transient();
    driver.press(&mut app, key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(prompt.contains("Drop stash@{0}?"), "{prompt:?}")
        }
        _ => panic!("expected the single-stash confirmation"),
    }
    driver.press(&mut app, key('y'));
    assert_eq!(stash_count(repo.path()), 1);
}

/// A git command that fails must not end the session. Every GitError used to
/// propagate out of `handle_key`, through the event loop, to `main` - so a
/// rejected push, a failing pre-commit hook, or a commit git refused dropped
/// you back to the shell.
///
/// Committing with nothing staged is the trigger here because it is a plain
/// git rejection with no wagit bug behind it.
#[test]
fn a_failing_git_command_is_reported_instead_of_killing_the_app() {
    let repo = init_repo();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key('c')); // Commit
    driver.press(&mut app, key_code(KeyCode::Enter)); // ... with nothing staged: git refuses

    // The failure lands in the status row, not a modal - magit tints the
    // mode line and lets you carry on rather than blocking.
    match app.view().status {
        wagit_view::StatusLine::Error(message) => {
            assert!(!message.is_empty(), "git's complaint is shown")
        }
        _ => panic!("expected the error in the status row"),
    }
    assert!(app.view().modal.is_none(), "and nothing is blocking");

    // The next keypress clears it, the way Emacs' echo area behaves.
    driver.press(&mut app, key_code(KeyCode::Down));
    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Hints),
        "a later keypress clears the message"
    );

    app.open_commit_transient();
    assert!(app.view().modal.is_some(), "the app still works afterwards");
}

/// The fetch popup's shape, checked against `magit-fetch`'s own
/// `transient--layout` as dumped from a real Doom Emacs - keys, wording and
/// column order, not just "a popup opened". `--unshallow` is level 7 and
/// Doom leaves `transient-default-level` at 4, so it is absent here exactly
/// as it is absent from Magit's own display.
#[test]
fn the_fetch_popup_matches_magits_own_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_fetch_transient();

    assert_eq!(transient_title(&app), Some("Fetch"));

    let switches = switch_rows(&app);
    assert_eq!(
        switches
            .iter()
            .map(|(chord, ..)| *chord)
            .collect::<Vec<_>>(),
        vec!["-p", "-t", "-F"],
        "no -u: --unshallow is above the default transient level"
    );
    assert!(
        switches.iter().all(|(_, _, supported, _)| *supported),
        "all three switches are real"
    );

    let rows = action_rows(&app);
    let live: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| *enabled)
        .map(|(key, ..)| *key)
        .collect();
    assert_eq!(
        live,
        vec!["p", "u", "e", "a", "o", "r", "m", "C"],
        "every Fetch-from row works, `o`/`r` fetch one branch and one \
         explicit refspec, `m` submodules - which is \
         `magit-fetch-modules` invoked without a prefix argument, the same \
         command the submodule popup's own `f` runs - and `C`, which opens \
         magit-branch-configure directly on the checked-out branch"
    );

    let dimmed: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| !*enabled)
        .map(|(key, ..)| *key)
        .collect();
    assert!(
        dimmed.is_empty(),
        "no dimmed rows are left in this popup: {dimmed:?}"
    );
}

#[test]
fn the_pull_popup_matches_magits_own_layout_and_names_the_branch() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_pull_transient();

    assert_eq!(transient_title(&app), Some("Pull"));

    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, ..)| *chord)
            .collect::<Vec<_>>(),
        vec!["-f", "-r", "-F"],
        "no -A: --autostash is above the default transient level"
    );

    let rows = action_rows(&app);
    let live: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| *enabled)
        .map(|(key, ..)| *key)
        .collect();
    assert_eq!(
        live,
        vec!["p", "u", "e", "r", "C"],
        "the pull rows and the two Configure rows - `r` cycles \
         branch.<name>.rebase on the checked-out branch, `C` opens \
         magit-branch-configure directly on it"
    );

    let dimmed: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| !*enabled)
        .map(|(key, ..)| *key)
        .collect();
    assert!(
        dimmed.is_empty(),
        "no dimmed rows are left in this popup: {dimmed:?}"
    );
    // Magit's whole ["Fetch from"]/["Fetch"] pair carries `:if-non-nil
    // magit-pull-or-fetch`, which is nil by default and unset in this
    // machine's Doom - so Magit shows none of f/F/o/s/m here, and neither
    // does wagit. Fetching from every remote is reached where Magit puts
    // it unconditionally: the fetch popup's own `a`.
    for absent in ["f", "F", "o", "s", "m"] {
        assert!(
            !rows.iter().any(|(key, ..)| *key == absent),
            "`{absent}` is behind magit-pull-or-fetch and must not be listed"
        );
    }

    // Magit heads the target column with the branch being pulled into.
    let groups = group_titles(&app);
    assert!(
        groups.iter().any(|g| g == "Pull into main from"),
        "{groups:?}"
    );
}

/// `?` lists Fetch and Pull; both used to be dead rows.
#[test]
fn the_dispatch_popup_reaches_fetch_and_pull() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_help();
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "f" && *help == "Fetch" && *enabled)
    );
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "F" && *help == "Pull" && *enabled)
    );

    driver.press(&mut app, key('f'));
    assert_eq!(transient_title(&app), Some("Fetch"));
}

/// `{}` is substituted into group titles from the popup's subject, but not
/// into row help - so no action row may carry one, or the placeholder shows
/// up on screen unfilled.
#[test]
fn no_action_row_leaks_an_unsubstituted_subject_placeholder() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    for open in [
        (|a: &mut App| a.open_fetch_transient()) as fn(&mut App),
        |a: &mut App| a.open_pull_transient(),
        |a: &mut App| a.open_push_transient(),
        |a: &mut App| a.open_branch_transient(),
        |a: &mut App| a.open_commit_transient(),
        |a: &mut App| a.open_stash_transient(),
    ] {
        open(&mut app);
        let title = transient_title(&app).unwrap_or("?");
        for (key, help, _) in action_rows(&app) {
            assert!(
                !help.contains("{}"),
                "{title} popup's `{key}` row shows a raw placeholder: {help:?}"
            );
        }
    }
}

/// Magit's merge popup at rest, from `magit-merge`'s dumped layout: two
/// switches, three rows wagit can run and four it lists dimmed.
#[test]
fn the_merge_popup_at_rest_matches_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_merge_transient();

    assert_eq!(transient_title(&app), Some("Merge"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, ..)| *chord)
            .collect::<Vec<_>>(),
        vec!["-f", "-n", "-s"],
        "`magit-merge:--strategy` carries no level, so it shows at Doom's \
         default 4 - third, after `-n`"
    );

    let rows = action_rows(&app);
    let live: Vec<&str> = rows
        .iter()
        .filter(|(_, _, on)| *on)
        .map(|(k, ..)| *k)
        .collect();
    assert_eq!(
        live,
        vec!["m", "e", "n", "a", "p", "s", "d"],
        "merge, edit-message, merge-without-committing, absorb, preview, \
         squash, dissolve"
    );

    let dimmed: Vec<&str> = rows
        .iter()
        .filter(|(_, _, on)| !*on)
        .map(|(k, ..)| *k)
        .collect();
    assert!(
        dimmed.is_empty(),
        "nothing left: `e` was the editor wall, and wagit hands the \
         terminal over now rather than declining - {dimmed:?}"
    );

    assert!(
        !rows.iter().any(|(_, help, _)| help.contains("Abort")),
        "nothing to abort yet"
    );
}

/// The same key, mid-merge, is a different popup: magit gates its Arguments
/// and all seven merge rows on `magit-merge-in-progress-p` being false, and
/// shows only Commit merge and Abort merge instead.
#[test]
fn the_merge_popup_mid_merge_offers_only_committing_and_aborting() {
    let repo = init_repo();
    // Diverge, then conflict.
    run(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "theirs"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nOURS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "ours"]);
    std::process::Command::new("git")
        .args(["merge", "other"])
        .current_dir(repo.path())
        .output()
        .expect("conflicting merge");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_merge_transient();

    let rows = action_rows(&app);
    assert_eq!(
        rows.iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![("m", "Commit merge", true), ("a", "Abort merge", true)],
        "the whole popup is these two rows"
    );
    assert!(
        switch_rows(&app).is_empty(),
        "and no arguments: there is nothing left to pass them to"
    );
}

/// Aborting from the popup really does undo the merge, not just close.
#[test]
fn aborting_from_the_popup_restores_the_pre_merge_worktree() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "theirs"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nOURS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "ours"]);
    std::process::Command::new("git")
        .args(["merge", "other"])
        .current_dir(repo.path())
        .output()
        .unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nOURS\nline3\n",
        "our side is back"
    );
}

/// `?` lists Merge; it used to be a dead row.
#[test]
fn the_dispatch_popup_reaches_merge() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_help();
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "m" && help == "Merge" && *on)
    );

    driver.press(&mut app, key('m'));
    assert_eq!(transient_title(&app), Some("Merge"));
}

/// `k` and `m` were dimmed placeholders; both are live now, and `m`'s field
/// opens on the existing name the way Magit's rename prompt does.
#[test]
fn the_branch_popup_can_delete_and_rename() {
    let repo = init_repo();
    run(repo.path(), &["branch", "doomed"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "k" && help == "delete" && *on)
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "m" && help == "rename" && *on)
    );

    // Rename prefills with the checked-out branch.
    driver.press(&mut app, key('m'));
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => assert_eq!(typed, "main"),
        _ => panic!("expected a prefilled input step"),
    }
    type_message(&mut driver, &mut app, "-renamed");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(current_branch(repo.path()), "main-renamed");

    // Delete picks from the branch list.
    app.open_branch_transient();
    driver.press(&mut app, key('k'));
    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input {
                candidates: Some(_),
                ..
            })
        ),
        "a picker"
    );
    type_message(&mut driver, &mut app, "doomed");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let out = std::process::Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(
        !String::from_utf8_lossy(&out.stdout).contains("doomed"),
        "the branch is gone"
    );
}

/// A git refusal from this row has somewhere to be seen: the status row,
/// not a modal.
///
/// **The example changed with #131, and so did the reason.** This used to
/// delete an *unmerged* branch and read git's "not fully merged" back -
/// but magit asks about that before running anything, and `b k` does now
/// too, so that press no longer reaches git at all. The checked-out branch
/// is the case that still does: magit's single-branch arm offers to detach
/// `HEAD` or check out another branch first, wagit ports neither, so git's
/// own refusal is the answer - and it is `magit-branch-delete`'s own
/// `magit-run-git`, whose failure magit likewise shows rather than
/// swallows.
#[test]
fn refusing_to_delete_the_checked_out_branch_reports_in_the_status_row() {
    let repo = init_repo();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('k'));
    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().status {
        wagit_view::StatusLine::Error(text) => {
            assert!(text.contains("cannot delete branch 'main'"), "{text:?}")
        }
        _ => panic!("expected git's refusal in the status row"),
    }
    assert!(app.view().modal.is_none(), "and nothing blocking");
}

/// Regression: a command can change the worktree and still fail. A merge
/// that conflicts exits non-zero having left conflict markers behind, and
/// the buffer used to keep showing the pre-merge state until the next
/// manual `g` - so the conflict was invisible at the moment it happened.
#[test]
fn a_conflicting_merge_shows_its_conflicts_without_a_manual_refresh() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "theirs"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nOURS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "ours"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    assert!(
        !app.nodes().iter().any(|n| matches!(n, Node::File { .. })),
        "clean to start with"
    );

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('m'));
    type_message(&mut driver, &mut app, "other");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        app.nodes().iter().any(|n| matches!(n, Node::File { .. })),
        "the conflicted file is on screen already: {:?}",
        app.nodes().len()
    );
    match app.view().status {
        wagit_view::StatusLine::Error(text) => assert!(text.contains("CONFLICT"), "{text:?}"),
        _ => panic!("expected git's account of the conflict"),
    }
}

/// Magit puts `Merging <heads> (N)` directly under the header - the only
/// thing in the buffer that says a merge is underway. wagit had nothing,
/// so you could be mid-merge and not know it.
#[test]
fn the_status_buffer_says_when_a_merge_is_underway() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "theirs"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nOURS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "ours"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    assert!(
        !headings(&app).iter().any(|h| h.starts_with("Merging")),
        "not merging yet"
    );

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('m'));
    type_message(&mut driver, &mut app, "other");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let shown = headings(&app);
    assert!(shown.iter().any(|h| h == "Merging other (1)"), "{shown:?}");
    assert_eq!(
        shown.first().map(String::as_str),
        Some("Merging other (1)"),
        "and it comes first"
    );

    // Abort, and it stops being reported.
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    assert!(
        !headings(&app).iter().any(|h| h.starts_with("Merging")),
        "{:?}",
        headings(&app)
    );
}

fn headings(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|n| match n {
            Node::SectionHeader { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect()
}

/// Magit routes `k` on a conflicted file to `magit-checkout-stage`, not to
/// a discard: throwing away a conflict means choosing a side, so the
/// prompt asks which. Wording is magit's own.
#[test]
fn discard_on_a_conflicted_file_offers_magits_three_way_choice() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .expect("the conflicted file");
    app.select(file);
    driver.press(&mut app, key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(
                prompt.contains("[o]ur stage") && prompt.contains("[t]heir stage"),
                "{prompt:?}"
            );
            assert!(prompt.contains("[c]onflict"), "{prompt:?}");
        }
        _ => panic!("expected magit's checkout-stage prompt"),
    }

    driver.press(&mut app, key('t'));
    assert!(app.view().modal.is_none(), "answered");
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nTHEIRS\nline3\n"
    );
}

/// A key that isn't one of the offered answers does nothing, rather than
/// counting as a refusal - Emacs' `y-or-n-p` behaviour, now over three
/// answers instead of one.
#[test]
fn an_unoffered_key_neither_answers_nor_cancels_the_choice() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .expect("the conflicted file");
    app.select(file);
    driver.press(&mut app, key('k'));

    driver.press(&mut app, key('z'));
    assert!(app.view().modal.is_some(), "still asking");

    driver.press(&mut app, key_code(KeyCode::Esc));
    assert!(app.view().modal.is_none(), "and escape cancels");
    assert!(
        std::fs::read_to_string(repo.path().join("committed.txt"))
            .unwrap()
            .contains("<<<<<<<"),
        "with the conflict untouched"
    );
}

/// A repo mid-conflict on `committed.txt`.
fn conflicted() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "theirs"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nOURS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "ours"]);
    std::process::Command::new("git")
        .args(["merge", "other"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    repo
}

/// Magit's `magit-discard-hunk` on a `UU` file resolves the conflict at
/// point instead of applying a reverse patch - `smerge-keep-current`, which
/// keeps whichever version point is inside. wagit's rows already carry that,
/// because the combined-diff parser tagged them.
#[test]
fn discard_on_a_line_inside_a_conflict_keeps_that_side() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // The line holding our version of the conflict.
    let ours = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::DiffLine {
                    kind: wagit_view::node::LineKind::Our,
                    ..
                }
            )
        })
        .expect("a row on our side of the conflict");
    app.select(ours);
    driver.press(&mut app, key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => assert!(prompt.contains("Keep ours"), "{prompt:?}"),
        _ => panic!("expected a confirmation naming the side"),
    }
    driver.press(&mut app, key('y'));

    let text = std::fs::read_to_string(repo.path().join("committed.txt")).unwrap();
    assert_eq!(text, "line1\nOURS\nline3\n", "our version, markers gone");
}

/// On a marker line there is no current side, so magit asks - in these
/// words, and offering the base as well.
#[test]
fn discard_on_a_conflict_marker_asks_which_side_including_the_base() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    let marker = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::DiffLine {
                    kind: wagit_view::node::LineKind::OurHeading,
                    ..
                }
            )
        })
        .expect("the <<<<<<< row");
    app.select(marker);
    driver.press(&mut app, key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(
                prompt.contains("[o]urs/upper")
                    && prompt.contains("[b]ase")
                    && prompt.contains("[t]heirs/lower")
            );
        }
        _ => panic!("expected magit's keep-side prompt"),
    }

    driver.press(&mut app, key('t'));
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nTHEIRS\nline3\n"
    );
}

/// Resolving one region is not resolving the file: the path stays
/// conflicted until it is staged, exactly as smerge leaves it.
#[test]
fn keeping_a_side_does_not_stage_the_file() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let ours = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::DiffLine {
                    kind: wagit_view::node::LineKind::Our,
                    ..
                }
            )
        })
        .expect("our side");
    app.select(ours);
    driver.press(&mut app, key('k'));
    driver.press(&mut app, key('y'));

    let unmerged = std::process::Command::new("git")
        .args(["ls-files", "-u", "--", "committed.txt"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(
        !unmerged.stdout.is_empty(),
        "still unmerged in the index until staged"
    );
}

/// Magit's `$`. The status row shows one command's outcome and the next
/// keypress clears it; this is where it goes afterwards.
#[test]
fn the_process_buffer_lists_what_ran_and_q_returns_to_status() {
    let repo = init_repo();
    run(
        repo.path(),
        &["remote", "add", "origin", "/nonexistent/x.git"],
    );
    // Pinned per-repo so the push reaches the remote whatever the ambient
    // config says: without an upstream, `push.default = simple` refuses
    // before contacting it and git's complaint is a different one.
    run(repo.path(), &["config", "branch.main.remote", "origin"]);
    run(
        repo.path(),
        &["config", "branch.main.merge", "refs/heads/main"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('P')); // push popup
    driver.press(&mut app, key('p')); // ...to the configured remote, which fails
    assert!(matches!(
        app.view().status,
        wagit_view::StatusLine::Error(_)
    ));

    // A later keypress clears the status row - the failure is gone from there.
    driver.press(&mut app, key_code(KeyCode::Down));
    assert!(matches!(app.view().status, wagit_view::StatusLine::Hints));

    driver.press(&mut app, key('$'));
    let rows: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::Process { code, command, .. } => Some(format!("{code} {command}")),
            _ => None,
        })
        .collect();
    assert!(
        rows.iter()
            .any(|r| r.contains("git push") && !r.starts_with("0 ")),
        "{rows:?}"
    );

    let output: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|n| match n {
            Node::Output { text } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(
        output
            .iter()
            .any(|l| l.contains("does not appear to be a git repository")),
        "{output:?}"
    );

    assert!(
        matches!(driver.press(&mut app, key('q')), Settled::Continue),
        "q buries rather than quitting"
    );
    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "back in the status buffer"
    );
}

#[test]
fn tab_folds_one_process_entrys_output_away() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('z')); // stash popup
    driver.press(&mut app, key('z')); // both
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('$'));
    let first = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Process { .. }))
        .expect("an entry");
    app.select(first);
    let before = app
        .nodes()
        .iter()
        .filter(|n| matches!(n, Node::Output { .. }))
        .count();
    assert!(before > 0, "it printed something");

    driver.press(&mut app, key_code(KeyCode::Tab));
    assert_eq!(
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::Output { .. }))
            .count(),
        0,
        "folded away"
    );

    driver.press(&mut app, key_code(KeyCode::Tab));
    assert_eq!(
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::Output { .. }))
            .count(),
        before,
        "and back"
    );
}

/// `-T`/`-t`, `t` and `T` were all dimmed placeholders once.
#[test]
fn the_push_popup_can_push_tags() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_push_transient();

    let switches = switch_rows(&app);
    for chord in ["-T", "-t"] {
        let (_, label, supported, _) = switches.iter().find(|(c, ..)| *c == chord).expect(chord);
        assert!(*supported, "{chord} {label} is live now");
    }

    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "t" && help == "all tags" && *on)
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "T" && help == "a tag" && *on),
        "two prompts, one row"
    );
}

/// `b`/`B` were dimmed. Both need a stash under point, like Apply and Pop.
#[test]
fn the_stash_popup_can_turn_a_stash_into_a_branch() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nSTASHED\nline3\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // With no stash under point, neither is offered at all.
    app.open_stash_transient();
    let rows = action_rows(&app);
    assert!(
        !rows.iter().any(|(k, ..)| *k == "b" || *k == "B"),
        "nothing to transform: {rows:?}"
    );

    // Make one, then stand on it.
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('z'));
    type_message(&mut driver, &mut app, "wip");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let stash = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Stash { .. }));
    let stash = match stash {
        Some(i) => i,
        None => {
            // The Stashes section starts folded; open it.
            let header = app
                .nodes()
                .iter()
                .position(|n| matches!(n, Node::SectionHeader { title, .. } if title.starts_with("Stashes")))
                .expect("a Stashes section");
            app.select(header);
            driver.press(&mut app, key_code(KeyCode::Tab));
            app.nodes()
                .iter()
                .position(|n| matches!(n, Node::Stash { .. }))
                .expect("a stash row")
        }
    };
    app.select(stash);
    app.open_stash_transient();
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "b" && help == "Branch" && *on),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "B" && help == "Branch here" && *on),
        "{rows:?}"
    );

    driver.press(&mut app, key('b'));
    type_message(&mut driver, &mut app, "from-stash");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let head = std::process::Command::new("git")
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&head.stdout).trim(), "from-stash");
}

/// `f`, like `b`/`B`, needs a stash under point - `magit-stash-format-patch`
/// writes `git stash show -p <stash>`'s own text to a *computed* filename
/// (git's own format-patch numbering plus `%f`, the sanitized subject),
/// not `git format-patch` at all despite the shared row name with `W c`.
///
/// Two stashes exist here, and the row is pressed on the *older* one
/// (`stash@{1}`) - an arch-review catch on the sibling test this one was
/// modeled on (`the_stash_popup_can_turn_a_stash_into_a_branch`), which
/// only ever creates one stash and so can't tell a correctly-resolved
/// target from a hardcoded `stash@{0}`.
#[test]
fn the_stash_popups_format_patch_row_writes_the_stashs_own_diff() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    std::fs::write(repo.path().join("committed.txt"), "line1\nFIRST\nline3\n").unwrap();
    app.open_stash_transient();
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('z'));
    type_message(&mut driver, &mut app, "first");
    driver.press(&mut app, key_code(KeyCode::Enter));

    std::fs::write(repo.path().join("committed.txt"), "line1\nSECOND\nline3\n").unwrap();
    app.open_stash_transient();
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('z'));
    type_message(&mut driver, &mut app, "second");
    driver.press(&mut app, key_code(KeyCode::Enter));

    if app
        .nodes()
        .iter()
        .find(|n| matches!(n, Node::Stash { index: 1, .. }))
        .is_none()
    {
        let header = app
            .nodes()
            .iter()
            .position(
                |n| matches!(n, Node::SectionHeader { title, .. } if title.starts_with("Stashes")),
            )
            .expect("a Stashes section");
        app.select(header);
        driver.press(&mut app, key_code(KeyCode::Tab));
    }
    // `stash@{1}`, the older ("first") stash - not the newest, which a
    // hardcoded index would land on by coincidence.
    let older = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Stash { index: 1, .. }))
        .expect("stash@{1}");
    app.select(older);
    app.open_stash_transient();
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "f" && help == "Format patch" && *on),
        "{rows:?}"
    );

    driver.press(&mut app, key('f'));

    let patches: Vec<String> = std::fs::read_dir(repo.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("0001-") && name.ends_with(".patch"))
        .collect();
    assert_eq!(patches.len(), 1, "{patches:?}");
    let content = std::fs::read_to_string(repo.path().join(&patches[0])).unwrap();
    assert!(
        content.contains("FIRST") && !content.contains("SECOND"),
        "stash@{{1}}'s own diff (the older stash), not the newest one: {content}"
    );
}

/// `X`. Magit's reset popup - every row of it runs now, `w` included:
/// `magit-reset-worktree` is a temporary index rather than a reset, which
/// is what kept it dimmed until the temp-index plumbing landed.
#[test]
fn the_reset_popup_matches_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_reset_transient();

    assert_eq!(transient_title(&app), Some("Reset"));
    assert!(
        switch_rows(&app).is_empty(),
        "magit's reset popup has no arguments"
    );

    let rows = action_rows(&app);
    let live: Vec<&str> = rows
        .iter()
        .filter(|(_, _, on)| *on)
        .map(|(k, ..)| *k)
        .collect();
    assert_eq!(
        live,
        vec!["b", "f", "m", "s", "h", "k", "i", "w"],
        "the five plain resets, moving a branch, checking out a file, and \
         the worktree-only row that is not a reset at all"
    );

    assert!(
        rows.iter().all(|(_, _, on)| *on),
        "nothing dimmed left in this popup"
    );

    // Magit's own wording for the row descriptions.
    assert!(
        rows.iter()
            .any(|(k, help, _)| *k == "m" && help.starts_with("mixed")),
        "{rows:?}"
    );
    assert!(
        rows.iter()
            .any(|(k, help, _)| *k == "h" && help.contains("HEAD, index and worktree")),
        "{rows:?}"
    );
}

/// Running a reset through the popup really moves HEAD - and, since it is a
/// popup row, it comes back as work for the loop to dispatch.
#[test]
fn resetting_from_the_popup_moves_head() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('X'));
    driver.press(&mut app, key('h')); // hard
    type_message(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let subject = std::process::Command::new("git")
        .args(["log", "-1", "--pretty=%s"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&subject.stdout).trim(),
        "initial commit"
    );
}

/// `X w` through the popup: the worktree takes the target's content while
/// `HEAD` stays put. Reached by the same reader as its neighbours, but it
/// is `magit-with-temp-index` rather than a `git reset` - see
/// `wagit_domain::reset::worktree`.
#[test]
fn resetting_the_worktree_from_the_popup_leaves_head_alone() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('X'));
    driver.press(&mut app, key('w'));
    type_message(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "the worktree moved"
    );
    let subject = std::process::Command::new("git")
        .args(["log", "-1", "--pretty=%s"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&subject.stdout).trim(),
        "second",
        "and HEAD did not"
    );
}

/// `?` lists Reset; it used to be a dead row.
#[test]
fn the_dispatch_popup_reaches_reset() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "X" && help == "Reset" && *on)
    );

    driver.press(&mut app, key('X'));
    assert_eq!(transient_title(&app), Some("Reset"));
}

/// What a picker step is offering, as the renderer receives it.
fn candidate_list(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Input {
            candidates: Some(list),
            ..
        }) => list.matches.iter().map(|m| m.to_string()).collect(),
        other => panic!("expected a picker step, got {:?}", other.is_some()),
    }
}

fn input_prompt(app: &App) -> String {
    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) => prompt.to_string(),
        _ => panic!("expected an input step"),
    }
}

/// `T`: magit's `magit-push-tag` reads a tag and *then* a remote. The first
/// row wagit runs through two prompts rather than one.
#[test]
fn pushing_a_tag_asks_for_the_tag_then_the_remote() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["tag", "v1.0"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_push_transient();

    driver.press(&mut app, key('T'));
    assert!(input_prompt(&app).contains("tag"), "{}", input_prompt(&app));
    assert_eq!(
        candidate_list(&app),
        vec!["v1.0".to_string()],
        "the repo's own tags"
    );

    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        input_prompt(&app).contains("remote"),
        "the second step asks where to send it"
    );
    assert_eq!(candidate_list(&app), vec!["origin".to_string()]);

    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        app.view().modal.is_none(),
        "the popup closes once the row has run"
    );

    let listed = std::process::Command::new("git")
        .args(["ls-remote", "--tags", "origin"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert!(String::from_utf8_lossy(&listed.stdout).contains("refs/tags/v1.0"));
}

/// `X b` / `b x`: magit's `magit-branch-reset` reads the branch to move and
/// then the ref to move it to. Both popups offer the same command, so both
/// get the same two steps.
#[test]
fn resetting_a_branch_asks_for_the_branch_then_the_ref() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    std::fs::write(repo.path().join("second.txt"), "more\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('X'));
    driver.press(&mut app, key('b'));
    assert!(
        input_prompt(&app).contains("branch"),
        "{}",
        input_prompt(&app)
    );
    assert!(candidate_list(&app).contains(&"feature".to_string()));

    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        input_prompt(&app).starts_with("Reset it to"),
        "{}",
        input_prompt(&app)
    );

    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let feature = std::process::Command::new("git")
        .args(["rev-parse", "feature", "main"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    let revs: Vec<String> = String::from_utf8_lossy(&feature.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(revs[0], revs[1], "feature was moved onto main");
    assert!(
        repo.path().join("second.txt").exists(),
        "and the worktree was left alone"
    );
}

/// `X f`: `magit-file-checkout` reads a revision and then a file that
/// exists *at* that revision - the second step's candidates narrow on the
/// first step's own answer, not on what's in the worktree now.
#[test]
fn checking_out_a_file_asks_for_the_revision_then_a_file_that_existed_there() {
    let repo = init_repo();
    std::fs::write(repo.path().join("other.txt"), "other\n").unwrap();
    run(repo.path(), &["add", "other.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    std::fs::write(repo.path().join("committed.txt"), "third\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "third"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('X'));
    driver.press(&mut app, key('f'));
    assert!(
        input_prompt(&app).contains("revision"),
        "{}",
        input_prompt(&app)
    );

    type_message(&mut driver, &mut app, "HEAD~2");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        input_prompt(&app).contains("file"),
        "{}",
        input_prompt(&app)
    );
    let candidates = candidate_list(&app);
    assert!(
        candidates.contains(&"committed.txt".to_string())
            && !candidates.contains(&"other.txt".to_string()),
        "other.txt did not exist at HEAD~2: {candidates:?}"
    );

    type_message(&mut driver, &mut app, "committed.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "restored from HEAD~2, not the worktree's or HEAD's own version"
    );
    let head = std::process::Command::new("git")
        .args(["log", "-1", "--pretty=%s"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&head.stdout).trim(),
        "third",
        "HEAD never moved - this is a checkout, not a reset"
    );
}

/// The branch popup's `x` is the same magit command, so it is live too.
#[test]
fn the_branch_popup_offers_reset_as_well() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('b'));
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "x" && help == "reset" && *on)
    );

    driver.press(&mut app, key('x'));
    assert!(
        input_prompt(&app).contains("branch"),
        "{}",
        input_prompt(&app)
    );
}

/// `Z` is magit's worktree transient, and this is its dumped layout at
/// `transient-default-level 4` - two groups, five rows, in this order.
/// Magit has no switches on it at all.
#[test]
fn the_worktree_popup_matches_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('Z'));
    assert_eq!(transient_title(&app), Some("Worktree"));
    assert_eq!(group_titles(&app), vec!["Create new", "Commands"]);
    assert_eq!(
        action_rows(&app),
        vec![
            ("b", "worktree".to_string(), true),
            ("c", "branch and worktree".to_string(), true),
            ("m", "Move worktree".to_string(), true),
            ("k", "Delete worktree".to_string(), true),
            ("g", "Visit worktree".to_string(), true),
        ]
    );
}

/// `Z b` creates a worktree and then *visits* it - magit's
/// `magit-worktree-checkout` ends in `magit-diff-visit-directory`. The
/// session hands the path back for the composition root to re-open at,
/// which is what `take_reopen` is for.
#[test]
fn creating_a_worktree_hands_back_its_path_to_visit() {
    let repo = init_repo();
    // A branch that is *not* checked out here: git refuses to add a
    // worktree for a branch already checked out somewhere else, so `main`
    // is the one ref this row can never take.
    run(repo.path(), &["branch", "topic"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let dir = repo.path().join("wt-new");

    driver.press(&mut app, key('Z'));
    driver.press(&mut app, key('b'));
    type_message(&mut driver, &mut app, "topic");
    driver.press(&mut app, key_code(KeyCode::Enter));
    // The directory step opens prefilled with magit's sibling default, so
    // clear it before typing a path inside the temp dir - a test must not
    // create a worktree next to the tempdir and leave it there.
    for _ in 0..400 {
        driver.press(&mut app, key_code(KeyCode::Backspace));
    }
    type_message(&mut driver, &mut app, dir.to_str().expect("utf-8"));
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(dir.join("committed.txt").exists(), "the worktree exists");
    assert_eq!(
        driver.last_reopen(),
        Some(dir.as_path()),
        "and the session was handed it to visit"
    );
}

/// `Z g` only visits - no repository change at all.
#[test]
fn visiting_a_worktree_hands_back_its_path_without_changing_anything() {
    let repo = init_repo();
    let linked = repo.path().join("wt-a");
    run(
        repo.path(),
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf-8"),
            "-b",
            "wt-a",
        ],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('Z'));
    driver.press(&mut app, key('g'));
    // The picker offers only the *other* worktree: visiting the one you
    // are standing in is a no-op, so magit deletes it from the candidates.
    driver.press(&mut app, key_code(KeyCode::Enter));

    let handed = driver.last_reopen().expect("a worktree to visit");
    assert!(
        handed.ends_with("wt-a"),
        "the linked worktree, not the current one: {handed:?}"
    );
}

/// `Z k` confirms before removing, and the wording escalates when the
/// target has uncommitted work - magit reads the other worktree before
/// prompting rather than asking the same sentence either way.
#[test]
fn deleting_a_worktree_confirms_and_says_when_it_is_dirty() {
    let repo = init_repo();
    let linked = repo.path().join("wt-a");
    run(
        repo.path(),
        &[
            "worktree",
            "add",
            "-q",
            linked.to_str().expect("utf-8"),
            "-b",
            "wt-a",
        ],
    );

    // Clean first.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('Z'));
    driver.press(&mut app, key('k'));
    driver.press(&mut app, key_code(KeyCode::Enter));
    match modal_of(&app) {
        ModalView::Confirm { prompt } => {
            assert!(prompt.contains("wt-a"), "{prompt}");
            assert!(
                !prompt.contains("uncommitted"),
                "a clean worktree gets the plain wording: {prompt}"
            );
        }
        _ => panic!("expected a confirmation"),
    }

    // Now dirty it and ask again.
    std::fs::write(linked.join("untracked.txt"), "new\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('Z'));
    driver.press(&mut app, key('k'));
    driver.press(&mut app, key_code(KeyCode::Enter));
    match modal_of(&app) {
        ModalView::Confirm { prompt } => assert!(
            prompt.contains("despite uncommitted changes"),
            "magit's own wording: {prompt}"
        ),
        _ => panic!("expected a confirmation"),
    }

    // Answering y removes it.
    driver.press(&mut app, key('y'));
    assert!(!linked.exists(), "the worktree is gone");
}

/// The directory step opens prefilled, from
/// `magit-read-worktree-directory-sibling`: a sibling of the current
/// worktree named `<prefix>_<branch>`, where the prefix stops at the first
/// underscore so repeated branching does not stack suffixes, and slashes
/// in the branch become dashes.
#[test]
fn the_create_rows_prefill_a_sibling_directory_named_for_the_branch() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feat/x"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('Z'));
    driver.press(&mut app, key('b'));
    type_message(&mut driver, &mut app, "feat/x");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let ModalView::Input { typed, .. } = modal_of(&app) else {
        panic!("the directory step should be open")
    };
    let expected = repo.path().parent().expect("a parent").join(format!(
        "{}_feat-x",
        repo.path()
            .file_name()
            .and_then(|n| n.to_str())
            .expect("utf-8")
    ));
    assert_eq!(
        typed,
        expected.to_string_lossy(),
        "a sibling named for the branch, slashes dashed"
    );
}

/// `Z` reaches the worktree popup from the dispatch popup too, as magit's
/// `magit-dispatch` lists it.
#[test]
fn pressing_worktree_in_the_dispatch_popup_opens_the_worktree_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    driver.press(&mut app, key('Z'));
    assert_eq!(transient_title(&app), Some("Worktree"));
}

/// `j` is `magit-status-jump`. Its rows and their order are Magit's own,
/// dumped at `transient-default-level 4` - minus the four
/// (`t` tracked, `i` ignored, `a` assume-unchanged, `w` skip-worktree)
/// whose inserters are not in the default `magit-status-sections-hook`,
/// which is Magit hiding them rather than wagit dropping them.
#[test]
fn the_jump_popup_lists_magits_rows_in_order() {
    let repo = init_repo();
    std::fs::write(repo.path().join("untracked.txt"), "u\n").unwrap();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\n").unwrap();
    run(repo.path(), &["stash", "-q", "-u"]);
    std::fs::write(repo.path().join("staged.txt"), "s\n").unwrap();
    run(repo.path(), &["add", "staged.txt"]);
    std::fs::write(repo.path().join("dirty.txt"), "d\n").unwrap();
    run(repo.path(), &["add", "dirty.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    std::fs::write(repo.path().join("dirty.txt"), "d2\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('j'));

    assert_eq!(transient_title(&app), Some("Jump to section"));
    assert_eq!(group_titles(&app), vec!["Jump to", "", "Jump using"]);
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("z", "Stashes", true),
            ("n", "Untracked files", false),
            ("u", "Unstaged changes", true),
            ("s", "Staged changes", false),
            ("fu", "Unpulled from @{upstream}", false),
            ("fp", "Unpulled from <push-remote>", false),
            ("pu", "Recent commits", true),
            ("pp", "Unpushed to <push-remote>", false),
            ("j", "Imenu", false),
        ],
        "magit's own rows, with the ones whose section is absent inapt"
    );
}

/// A jump puts point on the section's *heading*, and does not expand it -
/// Magit's jumpers are `goto-char` plus nothing, unless given a prefix
/// argument.
#[test]
fn jumping_to_a_section_moves_point_to_its_header_without_expanding_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\n").unwrap();
    std::fs::write(repo.path().join("untracked.txt"), "u\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('u'));

    assert!(app.view().modal.is_none(), "the popup closes");
    assert!(
        matches!(
            app.focused_node(),
            Some(Node::SectionHeader { title, .. }) if title.starts_with("Unstaged changes")
        ),
        "point is on the Unstaged heading, got {:?}",
        app.focused_node()
    );
}

/// `pu` takes two keystrokes, and the first one on its own does nothing.
#[test]
fn a_two_keystroke_jump_row_needs_both_of_its_keys() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('j'));

    driver.press(&mut app, key('p'));
    assert!(
        app.view().modal.is_some(),
        "`p` alone completes no row, so the popup is still up"
    );

    driver.press(&mut app, key('u'));
    assert!(app.view().modal.is_none());
    assert!(
        matches!(app.focused_node(), Some(Node::SectionHeader { title, .. }) if title == "Recent commits")
    );
}

/// A section that isn't in the buffer leaves its row listed and inapt -
/// Magit's `:inapt-if-not (magit-get-section ...)` - and pressing it does
/// nothing rather than closing the popup.
#[test]
fn a_row_whose_section_is_absent_is_listed_but_does_not_fire() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('j'));

    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "z" && help == "Stashes" && !*on),
        "no stashes, so the row is listed and dim"
    );
    driver.press(&mut app, key('z'));
    assert!(app.view().modal.is_some(), "an inapt row is inert");
}

/// While the branch is ahead of its upstream, the commits row reads what
/// Magit's computed `:description` reads - the same condition that renames
/// the section itself.
#[test]
fn the_commits_row_follows_the_sections_own_heading() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "unpushed"]);
    drop(remote);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('j'));

    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "pu" && help == "Unmerged into upstream" && *on)
    );
    assert!(
        !rows.iter().any(|(_, help, _)| help == "Recent commits"),
        "one row on `pu`, not both"
    );
}

/// `magit-status-jump` is bound in `magit-status-mode-map` alone, so `j`
/// elsewhere is never *this* popup.
///
/// **It is no longer "nothing", though.** This test asserted that `j` in
/// the log buffer opened nothing at all, on the reasoning that its command
/// was "a different command wagit doesn't have" - true until #161 gave the
/// log family `magit-log-move-to-revision`. What survives is the narrower
/// claim the test was really for: the *jump-to-section* popup is the
/// status buffer's alone. Where `j` opens a revision prompt instead, that
/// is `log_jump.rs`'s subject.
///
/// The diff buffer is the buffer to ask in now: magit binds `j` there to
/// `magit-jump-to-diffstat-or-diff`, which is #162 and still unported, so
/// `j` genuinely opens nothing.
#[test]
fn the_jump_to_section_popup_is_the_status_buffers_alone() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // The log buffer: `j` asks for a revision, which is not this popup.
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('j'));
    assert!(
        matches!(app.view().modal, Some(wagit_view::ModalView::Input { .. })),
        "a revision prompt, not the jump-to-section popup"
    );
    driver.press(&mut app, key_code(KeyCode::Esc));
    driver.press(&mut app, key('q'));

    // The diff buffer, whose own `j` is a command wagit has not got.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('j'));
    assert!(app.view().modal.is_none(), "nothing at all there");
}

/// The dispatch popup's `j` is mode-gated in Magit: `magit-status-jump` in
/// the status buffer, `magit-status-quick` anywhere else. And `H`, which
/// wagit omitted entirely, is listed dimmed in its own position.
#[test]
fn the_dispatch_popup_gates_its_j_row_on_the_buffer_and_lists_section_info() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_help();
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "j" && help == "Jump to section" && *on)
    );
    assert!(
        !rows.iter().any(|(_, help, _)| help == "Display status"),
        "the not-status-mode row stays hidden here"
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "H" && help == "Section info" && !*on),
        "magit-describe-section is listed in place, dimmed"
    );

    driver.press(&mut app, key('j'));
    assert_eq!(transient_title(&app), Some("Jump to section"));
}

/// In the log buffer the same key shows Magit's other row instead, and now
/// runs it: `magit-status-quick`'s reachable half (no numeric-prefix-
/// argument input) is just "switch to the status buffer", which needed no
/// new capability once `App` already tracked which buffer is active.
#[test]
fn the_dispatch_popups_j_row_reads_display_status_outside_the_status_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));

    app.open_help();
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "j" && help == "Display status" && *on)
    );
    assert!(!rows.iter().any(|(_, help, _)| help == "Jump to section"));

    driver.press(&mut app, key('j'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "`j` switched to the status buffer"
    );
    assert!(app.view().modal.is_none(), "the popup closed");
}

/// `J`, `magit-display-repository-buffer`: the candidate list is exactly
/// the buffers this session currently holds - not every buffer kind wagit
/// knows how to open. A fresh session has only the status buffer; opening
/// the log buffer adds exactly one more name, not the whole set.
#[test]
fn capital_j_offers_only_the_buffers_currently_open() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_help();
    driver.press(&mut app, key('J'));
    assert_eq!(
        candidate_list(&app),
        vec!["Status".to_string()],
        "a fresh session has only the status buffer"
    );
    // Esc backs out of the picker and the popup underneath it, the way
    // every other step in this engine unwinds.
    driver.press(&mut app, key_code(KeyCode::Esc));
    driver.press(&mut app, key_code(KeyCode::Esc));

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    assert!(matches!(app.view().header, wagit_view::Header::Log { .. }));

    app.open_help();
    driver.press(&mut app, key('J'));
    assert_eq!(
        candidate_list(&app),
        vec!["Status".to_string(), "Log".to_string()],
        "the log buffer joined the list; nothing else did"
    );
}

/// Re-pointing the session must leave **no** buffer of the repository you
/// left behind - `App::reopen`'s own contract, and the one place wagit can
/// enforce it: magit scopes buffers by `default-directory`
/// (`magit-mode-get-buffers`), so a buffer belonging to the old repository
/// is invisible there by construction, where wagit holds one set of fields
/// for the whole session.
///
/// An arch-review found `stashes`, `submodules` and `shortlog` missing
/// from `reopen`, and the stash case is not cosmetic: `J` back to a parked
/// Stashes buffer listed the *old* repository's stashes, where `a`/`p`/`k`
/// would run `git stash apply stash@{N}` with an index resolved against
/// one repository and applied in another.
///
/// Asserted through `J`'s own candidate list rather than by reaching into
/// `App`'s fields, which is the session's whole contract - and it is the
/// same list a user would see, so a leak that is invisible here is one
/// that cannot be reached by keypress either.
#[test]
fn reopening_leaves_no_buffer_of_the_old_repository_behind() {
    let repo = init_repo();
    // A stash to park a Stashes buffer on, and a shortlog to park a
    // Shortlog buffer on - the two leaked buffers `J` can actually name.
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");
    run(repo.path(), &["stash", "-q"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('q'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('q'));

    app.open_help();
    driver.press(&mut app, key('J'));
    let before = candidate_list(&app);
    assert!(
        before.contains(&"Stashes".to_string()) && before.contains(&"Log".to_string()),
        "the fixture has to park buffers for this test to prove anything: {before:?}"
    );
    driver.press(&mut app, key_code(KeyCode::Esc));
    driver.press(&mut app, key_code(KeyCode::Esc));

    let elsewhere = init_repo();
    let service: Box<dyn GitService> =
        Box::new(Repository::open(elsewhere.path()).expect("open the other repo"));
    app.reopen(service).expect("reopen");

    app.open_help();
    driver.press(&mut app, key('J'));
    assert_eq!(
        candidate_list(&app),
        vec!["Status".to_string()],
        "every buffer of the repository we left is gone"
    );
}

/// Choosing a buffer displays it - no re-read, the same read-free path
/// `bury` already gives every buffer it parks rather than drops.
#[test]
fn capital_j_switches_to_the_chosen_buffer_without_a_re_read() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    assert!(matches!(app.view().header, wagit_view::Header::Log { .. }));

    app.open_help();
    driver.press(&mut app, key('J'));
    type_message(&mut driver, &mut app, "Status");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "`J` then \"Status\" switched to the status buffer"
    );
    assert!(app.view().modal.is_none(), "the popup closed");
}

/// A candidate list built once at popup-open time still needs a picker
/// that refuses free text - `magit--read-repository-buffer`'s own
/// `read-buffer` passes REQUIRE-MATCH `t`.
#[test]
fn capital_j_refuses_a_buffer_name_that_is_not_open() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_help();
    driver.press(&mut app, key('J'));
    type_message(&mut driver, &mut app, "Diff");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        app.view().modal.is_some(),
        "no match for \"Diff\" (never opened) - the picker stays open"
    );
    assert!(matches!(app.view().header, wagit_view::Header::Status(_)));
}

/// `magit--read-repository-buffer`'s own DEFAULT is the status buffer -
/// ported for free by `PickerState`'s existing "RET with nothing typed
/// takes whatever is highlighted" behaviour plus `open_buffer_names`
/// always listing `"Status"` first, not by any dedicated default field
/// (see `DISPLAY_BUFFER_STEPS`'s own comment).
#[test]
fn capital_j_with_nothing_typed_defaults_to_the_status_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    assert!(matches!(app.view().header, wagit_view::Header::Log { .. }));

    app.open_help();
    driver.press(&mut app, key('J'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "RET alone took the first candidate, which is always \"Status\""
    );
    assert!(app.view().modal.is_none(), "the popup closed");
}

/// A triangular repository: `origin` is the upstream, `pub` the push
/// remote. Returns the clone; the two remotes are kept alive by the
/// returned TempDirs.
fn triangular_repo() -> (tempfile::TempDir, tempfile::TempDir, tempfile::TempDir) {
    let remote = init_repo();
    let clone = tempfile::TempDir::new().unwrap();
    run(
        clone.path(),
        &["clone", "-q", remote.path().to_str().unwrap(), "."],
    );
    run(clone.path(), &["config", "user.email", "test@example.com"]);
    run(clone.path(), &["config", "user.name", "Test"]);

    // origin moves ahead -> something to pull.
    std::fs::write(remote.path().join("upstream.txt"), "landed\n").unwrap();
    run(remote.path(), &["add", "upstream.txt"]);
    run(remote.path(), &["commit", "-q", "-m", "landed upstream"]);
    run(clone.path(), &["fetch", "-q", "origin"]);

    // A local commit, and a push remote left one behind it.
    std::fs::write(clone.path().join("local.txt"), "local\n").unwrap();
    run(clone.path(), &["add", "local.txt"]);
    run(clone.path(), &["commit", "-q", "-m", "local work"]);
    let pushed = tempfile::TempDir::new().unwrap();
    run(pushed.path(), &["init", "-q", "--bare"]);
    run(
        clone.path(),
        &["remote", "add", "pub", pushed.path().to_str().unwrap()],
    );
    run(
        clone.path(),
        &["push", "-q", "pub", "HEAD~1:refs/heads/main"],
    );
    run(clone.path(), &["fetch", "-q", "pub"]);
    run(clone.path(), &["config", "branch.main.pushRemote", "pub"]);
    (remote, pushed, clone)
}

fn section_titles(app: &App) -> Vec<String> {
    app.view()
        .rows
        .iter()
        .filter_map(|n| match n {
            Node::SectionHeader { title, .. } => Some(title.clone()),
            _ => None,
        })
        .collect()
}

/// All four of magit's unpushed/unpulled sections, in the order the default
/// `magit-status-sections-hook` inserts them: push-remote unpushed, then
/// upstream unpushed, then push-remote unpulled, then upstream unpulled.
/// Dumped from a real Magit against this same shape of repository.
#[test]
fn the_status_buffer_shows_the_unpushed_and_unpulled_sections_in_magits_order() {
    let (_remote, _pushed, clone) = triangular_repo();
    let app = new_app(clone.path());

    assert_eq!(
        section_titles(&app),
        vec![
            "Unpushed to pub/main (1)",
            "Unmerged into origin/main (1)",
            "Unpulled from origin/main (1)",
        ],
        "Unpulled from pub/main is omitted: it is empty, and magit omits an empty section"
    );
}

/// The push-remote sections are suppressed when the push branch *is* the
/// upstream - magit's `magit--insert-pushremote-log-p`, which refuses to
/// list the same commits twice under two names.
#[test]
fn no_push_remote_sections_when_the_push_branch_is_the_upstream() {
    let (_remote, _pushed, clone) = triangular_repo();
    run(
        clone.path(),
        &["config", "branch.main.pushRemote", "origin"],
    );
    let app = new_app(clone.path());

    assert_eq!(
        section_titles(&app),
        vec![
            "Unmerged into origin/main (1)",
            "Unpulled from origin/main (1)"
        ],
        "only the upstream pair"
    );
}

/// The three jump rows that had no section to point at now have one, and
/// the two-keystroke keys reach them.
#[test]
fn the_jump_popup_reaches_the_unpushed_and_unpulled_sections() {
    let (_remote, _pushed, clone) = triangular_repo();
    let mut app = new_app(clone.path());
    let mut driver = new_driver(clone.path());

    driver.press(&mut app, key('j'));
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "fu" && help == "Unpulled from @{upstream}" && *on),
        "fu is live now that the section exists"
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "pp" && help == "Unpushed to <push-remote>" && *on)
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "fp" && help == "Unpulled from <push-remote>" && !*on),
        "fp stays inapt: that section is empty here, so it isn't in the buffer"
    );

    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('u'));
    assert!(
        matches!(
            app.focused_node(),
            Some(Node::SectionHeader { title, .. }) if title == "Unpulled from origin/main (1)"
        ),
        "got {:?}",
        app.focused_node()
    );
}

/// The commit-row margin is resolved per buffer, as magit resolves it per
/// major mode: `magit-status-margin` in the status buffer,
/// `magit-log-margin` in the log. The reference configuration abbreviates
/// the first
/// and leaves the second alone, so they are not the same margin.
#[test]
fn each_buffer_gets_the_margin_magit_gives_that_mode() {
    use wagit_view::MarginStyle;

    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    assert_eq!(
        app.view().margin.map(|m| (m.style, m.author_width)),
        Some((MarginStyle::Abbreviated, 18)),
        "magit-status-margin, as the reference configuration sets it"
    );

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    assert_eq!(
        app.view().margin.map(|m| (m.style, m.author_width)),
        Some((MarginStyle::Age, 18)),
        "magit-log-margin's own default, which that config does not touch"
    );

    // The process buffer lists commands, not commits.
    driver.press(&mut app, key('$'));
    assert_eq!(app.view().margin, None);
}

/// `L`'s `l`, `magit-cycle-margin-style`: age, then age-abbreviated, then
/// the date format, then back to age - `magit-margin.el`'s own `pcase`,
/// not a two-thirds cycle. Stays open (`:transient t`), the same shape
/// `L`/`d` already have.
#[test]
fn pressing_l_in_the_log_refresh_popup_cycles_the_margin_through_all_three_styles() {
    use wagit_view::MarginStyle;

    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log_menu();
    driver.press(&mut app, key('l'));
    assert_eq!(
        app.view().margin.map(|m| m.style),
        Some(MarginStyle::Age),
        "precondition: magit-log-margin's own default"
    );

    app.open_log_refresh();
    driver.press(&mut app, key('l'));
    assert_eq!(
        app.view().margin.map(|m| m.style),
        Some(MarginStyle::Abbreviated)
    );
    assert!(app.view().modal.is_some(), "the popup stays open");

    driver.press(&mut app, key('l'));
    assert_eq!(app.view().margin.map(|m| m.style), Some(MarginStyle::Date));

    driver.press(&mut app, key('l'));
    assert_eq!(
        app.view().margin.map(|m| m.style),
        Some(MarginStyle::Age),
        "the third press wraps back to age, not a fourth style"
    );
}

/// The margin's two fields reach the row model - a commit row cannot draw
/// an age it was never given.
#[test]
fn a_commit_row_carries_its_author_and_date() {
    let repo = init_repo();
    let app = new_app(repo.path());

    let commit = app
        .view()
        .rows
        .iter()
        .find_map(|n| match n {
            Node::Commit { author, date, .. } => Some((author.clone(), *date)),
            _ => None,
        })
        .expect("a commit row");

    assert_eq!(commit.0, "Test", "init_repo's user.name");
    assert!(commit.1 > 0, "an author date was read, got {}", commit.1);
}

fn tag_list(repo: &std::path::Path) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["tag", "--list"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// `magit-tag`'s rows and switches, dumped at `transient-default-level 4`.
/// Nothing here is dimmed any more. Four of the five switches were, for
/// one reason: `--annotate`/`--edit` open an editor and
/// `--sign`/`--local-user=` want a gpg passphrase, and both want the
/// terminal. `magit-tag-create` runs through `magit-run-git-with-editor`,
/// which is the same arrangement wagit makes now.
#[test]
fn the_tag_popup_is_magits_rows_and_all_of_its_arguments() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    assert_eq!(transient_title(&app), Some("Tag"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, label, supported, _)| (*chord, label.as_str(), *supported))
            .collect::<Vec<_>>(),
        vec![
            ("-f", "Force", true),
            ("-e", "Edit message", true),
            ("-a", "Annotate", true),
            ("-s", "Sign", true),
            ("-u", "Sign as", true),
        ]
    );
    assert_eq!(group_titles(&app), vec!["Create", "Do"]);
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("t", "tag", true),
            ("r", "release", true),
            ("k", "delete", true),
            ("p", "prune", true),
        ]
    );
}

/// `t t` reads a name and then a revision, in that order - magit's
/// "Create tag" followed by "Place tag on".
#[test]
fn creating_a_tag_asks_for_a_name_then_a_revision() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('t'));
    type_message(&mut driver, &mut app, "v1.0");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(tag_list(repo.path()), vec!["v1.0"]);
}

/// Without `-f`, git itself refuses to move an existing tag - and the
/// refusal reaches the status row rather than a modal.
#[test]
fn force_is_what_lets_a_tag_be_moved() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('t'));
    type_message(&mut driver, &mut app, "v1.0");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "HEAD");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let at_tag = std::process::Command::new("git")
        .args(["rev-parse", "v1.0"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    let at_head = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(at_tag.stdout, at_head.stdout, "--force moved the tag");
}

/// `t k` deletes without a confirmation, as magit does for a single tag:
/// `magit-tag-delete`'s `magit-confirm` is on its *region* branch alone,
/// and the single branch is a bare `magit-read-tag`.
#[test]
fn deleting_a_tag_goes_straight_through() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["tag", "v2.0"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('k'));
    type_message(&mut driver, &mut app, "v1.0");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(tag_list(repo.path()), vec!["v2.0"]);
}

/// The rows of the refs buffer's Tags section, as `(index, name)` pairs.
fn tag_rows(app: &App) -> Vec<(usize, String)> {
    app.nodes()
        .iter()
        .enumerate()
        .filter_map(|(i, node)| match node {
            Node::Ref {
                kind: wagit_view::node::RefKind::Tag,
                name,
                ..
            } => Some((i, name.clone())),
            _ => None,
        })
        .collect()
}

/// **`t k` over a region deletes every tag it covers, after one
/// confirmation.**
///
/// `magit-tag-delete`'s reader (magit-tag.el:84) is
/// `(if-let ((tags (magit-region-values 'tag))) (magit-confirm t nil
/// "Delete %d tags" nil tags) (magit-read-tag "Delete tag"))`, and its body
/// is one `git tag -d TAGS` for the whole set - the branch whose absence
/// was the *stated* reason `t k` asks nothing today.
#[test]
fn deleting_a_region_of_tags_asks_once_and_deletes_them_all() {
    let repo = init_repo();
    for name in ["v1.0", "v2.0", "v3.0"] {
        run(repo.path(), &["tag", name]);
    }
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    let tags = tag_rows(&app);
    assert!(tags.len() >= 3, "three tag rows: {tags:?}");
    app.select(tags[0].0);
    mark(&mut driver, &mut app);
    app.select(tags[1].0);
    let (first, second) = (tags[0].1.clone(), tags[1].1.clone());
    let survivor = tags[2].1.clone();

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(prompt.contains(&first), "it names them: {prompt:?}");
            assert!(prompt.contains(&second), "it names them: {prompt:?}");
            assert!(prompt.contains("Delete 2 tags"), "{prompt:?}");
        }
        _ => panic!("expected one confirmation, got no modal or another one"),
    }
    driver.press(&mut app, key('y'));

    assert_eq!(tag_list(repo.path()), vec![survivor]);
}

/// With point on a tag row but no mark, `t k` opens its read as it always
/// has - the `if-let`'s second arm.
///
/// The control for the region test above, and not a redundant one: the set
/// resolvers #127 left behind fold the row at point in as a fallback, so a
/// reader built on one makes every press look like a one-tag region and
/// asks "Delete 1 tags?" instead of opening the read. That is the wrinkle
/// #129 recorded, and `z k`'s own version of this test caught it here too.
#[test]
fn deleting_with_point_on_a_tag_row_and_no_region_still_opens_the_read() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["tag", "v2.0"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    let tags = tag_rows(&app);
    app.select(tags[0].0);

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('k'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "the read, not a confirmation over a region of one"
    );
}

/// A region of *branch* rows leaves `t k`'s read to open: magit's
/// condition here is `'tag`, which a branch section does not match, so
/// `magit-region-values` answers nil and the `if-let` takes its other arm.
///
/// The refs buffer draws branches and tags as one row kind, so nothing but
/// this distinction keeps `t k` from offering to delete a branch as though
/// it were a tag - and `git tag -d main` would then fail on a name the
/// user never typed.
#[test]
fn deleting_over_a_region_of_branch_rows_still_opens_the_read() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["branch", "alpha"]);
    run(repo.path(), &["branch", "zulu"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    let (top, bottom) = adjacent_local_branch_rows(&mut app);
    app.select(top.0);
    mark(&mut driver, &mut app);
    app.select(bottom.0);

    driver.press(&mut app, key('t'));
    driver.press(&mut app, key('k'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "`'tag` does not match a branch row"
    );
    assert_eq!(
        tag_list(repo.path()),
        vec!["v1.0"],
        "and nothing was deleted"
    );
}

/// `t` reaches the tag popup from the dispatch popup too, as
/// `magit-dispatch` lists it.
#[test]
fn pressing_tag_in_the_dispatch_popup_opens_the_tag_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    driver.press(&mut app, key('t'));
    assert_eq!(transient_title(&app), Some("Tag"));
}

fn remote_list(repo: &std::path::Path) -> Vec<String> {
    let output = std::process::Command::new("git")
        .args(["remote"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

/// `magit-remote`'s rows. The six Variables are `magit--git-variable`
/// infixes labelled by the variable name with the remote filled in, and
/// they write: each opens an editor holding the variable's current value.
#[test]
fn the_remote_popup_names_the_current_remote_in_its_variable_rows() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));

    assert_eq!(transient_title(&app), Some("Remote"));
    assert_eq!(group_titles(&app), vec!["Variables", "Actions"]);
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("u", "remote.origin.url", true),
            ("U", "remote.origin.fetch", true),
            ("s", "remote.origin.pushurl", true),
            ("S", "remote.origin.push", true),
            ("O", "remote.origin.tagOpt", true),
            ("h", "remote.origin.followRemoteHEAD", true),
            ("a", "Add", true),
            ("r", "Rename", true),
            ("k", "Remove", true),
            ("C", "Configure...", true),
            ("p", "Prune stale branches", true),
            ("P", "Prune stale refspecs", true),
            ("d u", "Update default branch", true),
        ]
    );
}

/// The Variables group's `:if` is `(and magit-remote-direct-configure
/// (transient-scope))`, and the scope is `magit-get-current-remote` - so
/// with no remote at all the whole group is absent, not merely dimmed.
#[test]
fn the_variables_group_is_absent_with_no_remote_configured() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('M'));
    assert_eq!(group_titles(&app), vec!["Actions"]);
    assert!(
        !action_rows(&app)
            .iter()
            .any(|(_, help, _)| help.starts_with("remote."))
    );
}

#[test]
fn adding_a_remote_asks_for_a_name_then_a_url() {
    let repo = init_repo();
    let elsewhere = tempfile::TempDir::new().unwrap();
    run(elsewhere.path(), &["init", "-q", "--bare"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('a'));
    type_message(&mut driver, &mut app, "upstream");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, elsewhere.path().to_str().unwrap());
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(remote_list(repo.path()), vec!["upstream"]);
}

#[test]
fn renaming_and_removing_a_remote_both_work() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('r'));
    type_message(&mut driver, &mut app, "origin");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "upstream");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(remote_list(repo.path()), vec!["upstream"]);

    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('k'));
    type_message(&mut driver, &mut app, "upstream");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(remote_list(repo.path()).is_empty());
}

/// `d u` is written in Emacs' `kbd` notation, where the space *separates*
/// keys rather than being one - so it is reached by `d` then `u`, and the
/// space survives only in the label.
///
/// The row is live now, so "the popup is still open" no longer
/// distinguishes a held prefix from a completed sequence. What does: `d`
/// alone leaves the popup showing, and `d` then `u` reaches the command,
/// which in a repository with no remote refuses with magit's own
/// `Cannot determine primary remote`.
#[test]
fn a_spaced_key_is_typed_without_the_space() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));

    driver.press(&mut app, key('d'));
    assert!(app.view().modal.is_some(), "`d` alone completes nothing");
    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Hints),
        "and runs nothing"
    );

    driver.press(&mut app, key('u'));
    let wagit_view::StatusLine::Error(message) = app.view().status else {
        panic!("expected `d u` to reach the row")
    };
    assert_eq!(
        message, "Cannot determine primary remote",
        "the two keystrokes resolved to one row"
    );
}

/// `git remote` bare is a probe; `git remote add` writes and belongs in the
/// `$` buffer. The subcommand name alone can't tell them apart, which is
/// why `READ_ONLY_BARE` exists.
#[test]
fn adding_a_remote_is_recorded_in_the_process_buffer_but_listing_is_not() {
    let repo = init_repo();
    let elsewhere = tempfile::TempDir::new().unwrap();
    run(elsewhere.path(), &["init", "-q", "--bare"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('a'));
    type_message(&mut driver, &mut app, "upstream");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, elsewhere.path().to_str().unwrap());
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('$'));
    let commands: Vec<String> = app
        .view()
        .rows
        .iter()
        .filter_map(|n| match n {
            Node::Process { command, .. } => Some(command.clone()),
            _ => None,
        })
        .collect();

    assert!(
        commands.iter().any(|c| c.contains("remote add")),
        "the write is logged: {commands:?}"
    );
    assert!(
        !commands
            .iter()
            .any(|c| c.trim_end().ends_with("git remote")),
        "the bare listing is a probe and stays out: {commands:?}"
    );
}

/// `magit-cherry-pick`'s rows. `--ff` starts on (the prefix's
/// `:value '("--ff")`), and `--signoff`/`--gpg-sign` are absent rather than
/// dimmed: they are level 6 and 5 against Doom's default 4.
#[test]
fn the_cherry_pick_popup_starts_with_fast_forward_on() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('A'));

    assert_eq!(transient_title(&app), Some("Cherry-pick"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, label, supported, on)| (*chord, label.as_str(), *supported, *on))
            .collect::<Vec<_>>(),
        vec![
            ("-m", "Replay merge relative to parent", true, false),
            ("=s", "Strategy (--strategy)", true, false),
            ("-F", "Attempt fast-forward", true, true),
            ("-x", "Reference cherry in commit message", true, false),
            ("-e", "Edit commit messages", true, false),
        ]
    );
    assert!(
        !switch_rows(&app)
            .iter()
            .any(|(_, label, _, _)| label.contains("Signed-off") || label.contains("gpg")),
        "magit hides both above transient-default-level 4"
    );
}

/// `:incompatible '(("--ff" "-x"))` - turning one on turns the other off,
/// and turning one *off* frees the other rather than forcing a choice.
#[test]
fn fast_forward_and_reference_cherry_are_mutually_exclusive() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('A'));

    let on = |app: &App, chord: &str| {
        switch_states(app)
            .into_iter()
            .find(|(c, _)| *c == chord)
            .map(|(_, on)| on)
            .unwrap()
    };
    assert!(on(&app, "-F") && !on(&app, "-x"));

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('x'));
    assert!(on(&app, "-x") && !on(&app, "-F"), "-x cleared -F");

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('x'));
    assert!(
        !on(&app, "-x") && !on(&app, "-F"),
        "turning -x off frees -F rather than re-forcing it"
    );
}

/// `magit-merge`'s own `:incompatible '(("--ff-only" "--no-ff"))`. The two
/// contradict each other and magit makes both-on unreachable, so a wagit
/// user cannot provoke the complaint git would make either.
///
/// `wagit-domain` still passes both through if it is somehow handed both -
/// that half is magit's behaviour too, and `merge_decisions.rs` pins it.
/// This is the layer above, where magit stops it happening.
#[test]
fn fast_forward_only_and_no_fast_forward_are_mutually_exclusive() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_merge_transient();

    let on = |app: &App, chord: &str| {
        switch_states(app)
            .into_iter()
            .find(|(c, _)| *c == chord)
            .map(|(_, on)| on)
            .unwrap()
    };

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('n'));
    assert!(on(&app, "-n") && !on(&app, "-f"), "-n cleared -f");

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    assert!(on(&app, "-f") && !on(&app, "-n"), "and back the other way");

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    assert!(
        !on(&app, "-f") && !on(&app, "-n"),
        "turning one off frees the other rather than forcing a choice"
    );
}

/// `magit-pull`'s `:incompatible '(("--ff-only" "--rebase"))` - the same
/// mechanism, the other pair. `-F` Force is in neither group and must stay
/// untouched while the two fight.
#[test]
fn pulls_fast_forward_only_and_rebase_are_mutually_exclusive() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_pull_transient();

    let on = |app: &App, chord: &str| {
        switch_states(app)
            .into_iter()
            .find(|(c, _)| *c == chord)
            .map(|(_, on)| on)
            .unwrap()
    };

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('F'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('r'));

    assert!(on(&app, "-r") && !on(&app, "-f"), "-r cleared -f");
    assert!(
        on(&app, "-F"),
        "and left Force alone - it is in neither group"
    );
}

/// A pick needs no commit at point: `magit-cherry-pick-read-args` falls
/// through to `magit-read-other-branch-or-commit`, so both Apply-here rows
/// stay live and ask. This asserted the opposite until #51 - the rows
/// carried `has_target` and dimmed, which refused work magit does and made
/// a dimmed row mean "point is in the wrong place" here, where everywhere
/// else it means "wagit cannot run this".
#[test]
fn the_apply_rows_stay_live_without_a_commit_at_point() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.select(0); // the first section header, not a commit

    driver.press(&mut app, key('A'));
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "A" && help == "Pick" && *on)
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "a" && help == "Apply" && *on)
    );
}

/// `V V` reverts the commit at point, creating a commit - and starts on
/// `--edit`, which is magit's own `:value`. wagit started `-E`
/// (`--no-edit`) on instead for as long as it had nowhere to put an
/// editor; with the terminal handed over, the default is magit's again.
#[test]
fn the_revert_popup_starts_on_edit_and_reverts_the_commit_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('V'));
    assert_eq!(transient_title(&app), Some("Revert"));
    assert_eq!(
        switch_states(&app),
        vec![("-m", false), ("-e", true), ("-E", false), ("=s", false)],
        "magit's own `:value '(\"--edit\")`. wagit started `-E` on instead \
         for as long as it could not run an editor - inverting the default \
         rather than merely omitting a switch."
    );
    driver.press(&mut app, key_code(KeyCode::Esc));

    // Point starts on the newest commit row.
    let commit_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);
    driver.press(&mut app, key('V'));
    driver.press(&mut app, key('V'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    let head = std::fs::read_to_string(repo.path().join("committed.txt")).unwrap();
    assert_eq!(head, "line1\nline2\nline3\n", "the change was undone");
    assert!(
        log_summaries(repo.path())
            .first()
            .is_some_and(|s| s.starts_with("Revert")),
        "and a revert commit was made: {:?}",
        log_summaries(repo.path())
    );
}

/// While a sequence is in progress both popups are three rows and no
/// switches at all - every other group is `:if-not
/// magit-sequencer-in-progress-p`.
#[test]
fn a_sequence_in_progress_reduces_both_popups_to_continue_skip_abort() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("committed.txt"), "side\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "side change"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "main\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "main change"]);
    // A conflicting cherry-pick leaves CHERRY_PICK_HEAD behind.
    let _ = std::process::Command::new("git")
        .args(["cherry-pick", "side"])
        .current_dir(repo.path())
        .output()
        .unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('A'));
    assert!(switch_rows(&app).is_empty(), "no arguments mid-sequence");
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, _)| (*k, help.as_str()))
            .collect::<Vec<_>>(),
        vec![("A", "Continue"), ("s", "Skip"), ("a", "Abort")]
    );
    driver.press(&mut app, key_code(KeyCode::Esc));

    driver.press(&mut app, key('V'));
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, _)| (*k, help.as_str()))
            .collect::<Vec<_>>(),
        vec![("V", "Continue"), ("s", "Skip"), ("a", "Abort")],
        "the same three rows, with revert's own Continue key"
    );

    // Abort puts the worktree back.
    driver.press(&mut app, key('a'));
    assert!(!repo.path().join(".git/CHERRY_PICK_HEAD").exists());
}

/// `A` and `V` reach their popups from the dispatch popup too.
#[test]
fn apply_and_revert_open_from_the_dispatch_popup() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_help();
    driver.press(&mut app, key('A'));
    assert_eq!(transient_title(&app), Some("Cherry-pick"));
    driver.press(&mut app, key_code(KeyCode::Esc));

    app.open_help();
    driver.press(&mut app, key('V'));
    assert_eq!(transient_title(&app), Some("Revert"));
}

/// `magit-rebase`'s rows. `--autostash` starts on (the prefix's
/// `:value '("--autostash")`), and three rows the layout carries are absent
/// because magit drops them: `-p` is `:if (magit-git-version< "2.33.0")`,
/// and `--gpg-sign`/`--signoff` are above Doom's default level.
#[test]
fn the_rebase_popup_starts_with_autostash_on_and_omits_what_magit_hides() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));

    assert_eq!(transient_title(&app), Some("Rebase"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, label, supported, on)| (*chord, label.as_str(), *supported, *on))
            .collect::<Vec<_>>(),
        vec![
            ("-k", "Keep empty commits", true, false),
            ("-r", "Rebase merges", true, false),
            ("-u", "Update branches", true, false),
            ("-d", "Use author date as committer date", true, false),
            ("-t", "Use current time as author date", true, false),
            ("-a", "Autosquash", true, false),
            ("-A", "Autostash", true, true),
            ("-i", "Interactive", true, false),
            ("-h", "Disable hooks", true, false),
        ]
    );
    assert!(
        !switch_rows(&app)
            .iter()
            .any(|(_, label, _, _)| label.contains("Preserve merges")),
        "`-p` needs git < 2.33, which any current git is well past"
    );
}

/// The whole `[Rebase]` group, every row of it live. `i`/`m`/`w`/`k` were
/// dim while wagit had nowhere to put the todo editor; they run now, each
/// through `wagit_domain::rebase` - see `tests/rebase_todo.rs` for what
/// separates them from each other.
#[test]
fn every_rebase_row_runs() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));

    assert_eq!(
        group_titles(&app),
        vec!["Rebase main onto", "Rebase"],
        "the first column names the branch, as magit's computed heading does"
    );
    let rows = action_rows(&app);
    for (key, help) in [
        ("i", "interactively"),
        ("m", "to modify a commit"),
        ("w", "to reword a commit"),
        ("k", "to remove a commit"),
    ] {
        assert!(
            rows.iter().any(|(k, h, on)| *k == key && h == help && *on),
            "{key} should be listed and live"
        );
    }
    assert!(
        rows.iter()
            .any(|(k, h, on)| *k == "f" && h == "to autosquash" && *on)
    );
    assert!(
        rows.iter()
            .any(|(k, h, on)| *k == "s" && h == "a subset" && *on)
    );
}

/// `-r`'s own value option (#79): `magit-rebase-merges-select-mode`'s
/// forced two-way choice, reproduced as a REQUIRE-MATCH picker with no
/// bare/empty answer reachable at all - unlike `d`'s `-M`/`-C`, whose
/// `:allow-empty t` this row does *not* carry (see
/// `wagit_domain::service::RebaseMerges`'s own doc for why the ticket's
/// premise there was wrong).
#[test]
fn the_rebase_merges_option_offers_gits_two_names_and_takes_no_other() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('r'));
    assert_eq!(
        candidate_list(&app),
        vec![
            "no-rebase-cousins".to_string(),
            "rebase-cousins".to_string()
        ],
        "magit's own two, in magit's own n-then-r order"
    );

    type_message(&mut driver, &mut app, "sideways");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "a value git has no reading for is refused - REQUIRE-MATCH is `t` here"
    );

    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "rebase-cousins");
    // The filter is substring, not exact - "no-rebase-cousins" contains
    // "rebase-cousins" too, so both still match and the first (`no-`) is
    // highlighted. One `Down` moves onto the exact one. Real magit has no
    // such step: its reader is one keystroke (`n` or `r`), unambiguous by
    // construction - this is the completing-picker's own presentation
    // mechanics, the same divergence `-i`'s doc already calls out, not a
    // new one this row introduces.
    assert_eq!(
        candidate_list(&app),
        vec![
            "no-rebase-cousins".to_string(),
            "rebase-cousins".to_string()
        ],
        "both still match the substring filter"
    );
    driver.press(&mut app, key_code(KeyCode::Down));
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(
        switch_values(&app)
            .into_iter()
            .find(|(chord, _)| *chord == "-r")
            .and_then(|(_, value)| value),
        Some("rebase-cousins".to_string())
    );

    // Pressing the chord again unsets it without reopening the picker -
    // `transient-infix-read`'s ordinary rule for a `transient-option`
    // that already holds a value and carries no `:always-read`.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('r'));
    assert!(
        app.view().modal.is_some(),
        "the popup itself is still open, not the picker"
    );
    assert_eq!(
        switch_values(&app)
            .into_iter()
            .find(|(chord, _)| *chord == "-r")
            .and_then(|(_, value)| value),
        None,
        "a second press unset it rather than reopening the picker"
    );
}

/// The chosen value reaches git's own argv, on a row from the shared
/// `[Arguments]` group rather than one of the rewriting rows - proving
/// `rebase_args` carries it for every rebase invocation, not just one.
#[test]
fn the_rebase_merges_value_reaches_the_argv() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('r'));
    type_message(&mut driver, &mut app, "rebase-cousins");
    // See the sibling test: both candidates still match this substring,
    // so `Down` is needed to move onto the exact one.
    driver.press(&mut app, key_code(KeyCode::Down));
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('e'));
    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let rebased = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git rebase"))
        .expect("a rebase ran");
    assert!(
        rebased.contains("--rebase-merges=rebase-cousins"),
        "{rebased}"
    );
}

/// `r e` rebases onto whatever is picked.
#[test]
fn rebasing_elsewhere_replays_the_branch_onto_the_chosen_ref() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "base"]);
    std::fs::write(repo.path().join("base.txt"), "base\n").unwrap();
    run(repo.path(), &["add", "base.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "base work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("mine.txt"), "mine\n").unwrap();
    run(repo.path(), &["add", "mine.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "my work"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('e'));
    type_message(&mut driver, &mut app, "base");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(
        log_summaries(repo.path()),
        vec!["my work", "base work", "initial commit"],
        "my work was replayed on top of base"
    );
}

/// Mid-rebase the popup is Continue/Skip/Edit/Abort and no switches at all -
/// every other group is `:if-not magit-rebase-in-progress-p`. `e` Edit stays
/// dim: `magit-rebase-edit` reopens the todo list.
#[test]
fn a_rebase_in_progress_reduces_the_popup_to_its_actions() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("committed.txt"), "side\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "side change"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "main\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "main change"]);
    // A conflicting rebase stops and leaves rebase-merge/ behind.
    let _ = std::process::Command::new("git")
        .args(["rebase", "side"])
        .current_dir(repo.path())
        .output()
        .unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('r'));

    assert!(switch_rows(&app).is_empty(), "no arguments mid-rebase");
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("r", "Continue", true),
            ("s", "Skip", true),
            ("e", "Edit", true),
            ("a", "Abort", true),
        ]
    );

    driver.press(&mut app, key('a'));
    assert!(!repo.path().join(".git/rebase-merge").exists());
}

#[test]
fn pressing_rebase_in_the_dispatch_popup_opens_the_rebase_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    driver.press(&mut app, key('r'));
    assert_eq!(transient_title(&app), Some("Rebase"));
}

/// `magit-run`'s rows. **All of them run**, and none is dimmed: the four
/// command rows, and all five `[Launch]` ones - magit starts those from a
/// terminal Emacs too, with `(magit-process-file <program> nil 0 <args>)`,
/// so a detached child is no wall.
///
/// `m` is the exception in shape rather than in availability. It is not a
/// launcher: `magit-git-mergetool` reads an unmerged file and hands the
/// terminal to `git mergetool --gui`, and its seven-row `["Settings"]`
/// group is prefix-argument-only, which wagit has no input for. Here it is
/// *absent* rather than dim, because this repository has no conflict - see
/// `tests/mergetool.rs`.
///
/// `p`/`S` run in `default-directory` where `!`/`s` run in
/// `magit-toplevel` - the same directory in every magit buffer, checked
/// against a real status buffer opened from a subdirectory rather than
/// assumed. See `run_actions`' module comment.
#[test]
fn the_run_popup_has_no_dimmed_rows_and_hides_mergetool_without_a_conflict() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('!'));

    assert_eq!(transient_title(&app), Some("Run"));
    assert_eq!(
        group_titles(&app),
        vec!["Run git subcommand", "Run shell command", "Launch"]
    );
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("!", "in repository root", true),
            ("p", "in working directory", true),
            ("s", "in repository root", true),
            ("S", "in working directory", true),
            ("k", "gitk", true),
            ("a", "gitk --all", true),
            ("b", "gitk --branches", true),
            ("g", "git gui", true),
        ]
    );
}

/// `! !` runs the subcommand and its output lands in `$`, like any other
/// write. Magit prompts with "git " already typed, so what you enter is the
/// subcommand - not the word `git` again.
#[test]
fn the_run_row_executes_a_subcommand_and_records_it() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('!'));
    driver.press(&mut app, key('!'));
    type_message(&mut driver, &mut app, "tag v9.9");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(tag_list(repo.path()), vec!["v9.9"], "the command ran");

    driver.press(&mut app, key('$'));
    assert!(
        app.view().rows.iter().any(|n| matches!(
            n,
            Node::Process { command, .. } if command.contains("tag v9.9")
        )),
        "and it is in the process buffer"
    );
}

/// `! s` hands the line to a shell, which is what separates it from `!`:
/// the row is not "git something", so a pipeline is a legitimate answer
/// and would be nonsense as a git subcommand.
///
/// Asserted on the file the shell wrote, not on wagit's view of the run -
/// a row that quietly did nothing would leave the same empty process
/// buffer as one that ran a command producing no output.
///
/// **The line is deliberately valid in every common shell.** `magit`
/// resolves its shell from `shell-file-name`, i.e. `$SHELL`, and so does
/// `run_shell_command` - so this test would otherwise pass or fail by the
/// developer's login shell, which is the hazard `DEVELOPING.md` records
/// for git config. Checked under `bash`, `/bin/sh` and with `$SHELL`
/// unset.
#[test]
fn the_shell_row_runs_its_line_through_a_shell() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('!'));
    driver.press(&mut app, key('s'));
    type_message(
        &mut driver,
        &mut app,
        "printf 'one\\ntwo\\n' | tr a-z A-Z > shouted.txt",
    );
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(
        std::fs::read_to_string(repo.path().join("shouted.txt")).expect("the shell wrote it"),
        "ONE\nTWO\n",
        "the pipe and the redirect were the shell's, not argv's"
    );

    driver.press(&mut app, key('$'));
    assert!(
        app.view().rows.iter().any(|n| matches!(
            n,
            Node::Process { command, .. } if command.contains("tr a-z A-Z")
        )),
        "and it lands in the process buffer, as magit-process-buffer shows it"
    );
}

/// `! S` is the same command in the same directory - `default-directory`
/// and `magit-toplevel` agree in every magit buffer - so it is pinned as
/// running rather than as a second behaviour.
#[test]
fn the_working_directory_rows_run_where_the_root_rows_do() {
    let repo = init_repo();

    for (row, marker) in [('S', "from-shell"), ('p', "from-git")] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        driver.press(&mut app, key('!'));
        driver.press(&mut app, key(row));
        let line = match row {
            'S' => format!("pwd > {marker}.txt"),
            _ => format!("tag {marker}"),
        };
        type_message(&mut driver, &mut app, &line);
        driver.press(&mut app, key_code(KeyCode::Enter));
        assert!(app.view().modal.is_none(), "`{row}` closed its prompt");
    }

    assert_eq!(
        std::fs::read_to_string(repo.path().join("from-shell.txt"))
            .expect("`S` ran")
            .trim(),
        repo.path()
            .canonicalize()
            .expect("canonical")
            .to_string_lossy(),
        "`S` ran in the repository root, which is where magit's runs too"
    );
    assert!(
        tag_list(repo.path()).contains(&"from-git".to_string()),
        "and `p` is `!`'s own command under its other key"
    );
}

/// A failed subcommand reports on the status row rather than a modal, as
/// every other git failure does.
#[test]
fn a_failed_run_reports_without_blocking() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('!'));
    driver.press(&mut app, key('!'));
    type_message(&mut driver, &mut app, "checkout does-not-exist");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none(), "no blocking popup");
    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Error(_)),
        "the failure reaches the status row"
    );
}

/// `!` reaches the run popup from the dispatch popup too.
#[test]
fn pressing_run_in_the_dispatch_popup_opens_the_run_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_help();

    driver.press(&mut app, key('!'));
    assert_eq!(transient_title(&app), Some("Run"));
}

/// A remote Variables row writes the variable it names, with the current
/// remote filled in - and the editor opens holding what it already says,
/// so editing one is not a blind overwrite.
#[test]
fn a_remote_variable_row_edits_the_variable_it_names() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('s'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { typed: "", .. })),
        "remote.origin.pushurl is unset - `git remote add` only sets .url and .fetch"
    );
    for c in "https://example.com/repo.git".chars() {
        driver.press(&mut app, key(c));
    }
    driver.press(&mut app, key_code(KeyCode::Enter));

    let out = std::process::Command::new("git")
        .args(["config", "--get", "remote.origin.pushurl"])
        .current_dir(repo.path())
        .output()
        .expect("git config");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "https://example.com/repo.git",
        "the variable the row names, with the remote filled in"
    );

    // A `magit--git-variable` is a transient *infix* - transient.el keeps
    // every infix's popup open regardless of what `:transient` its class
    // declares, so writing one does not close `M`. Pressed again, in the
    // same still-open popup, it now offers what it just wrote.
    assert_eq!(
        transient_title(&app),
        Some("Remote"),
        "the popup stayed open"
    );
    driver.press(&mut app, key('s'));
    assert!(matches!(
        app.view().modal,
        Some(ModalView::Input {
            typed: "https://example.com/repo.git",
            ..
        })
    ));
}

/// `O`/`h` are `magit--git-variable:choices`, not free text: one keypress
/// both answers and runs it, cycling through a fixed list and wrapping to
/// unset past the end - checked against `magit-transient.el`'s
/// `transient-infix-read` on the class, not assumed from the free-text
/// rows next to it.
#[test]
fn a_remote_cycle_row_advances_through_its_fixed_choices_and_wraps_to_unset() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    let get = || {
        std::process::Command::new("git")
            .args(["config", "--get", "remote.origin.tagOpt"])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    };

    driver.press(&mut app, key('M'));
    assert_eq!(get(), "", "unset to start");

    driver.press(&mut app, key('O'));
    assert_eq!(get(), "--no-tags", "unset -> the first choice");
    assert!(
        matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "no editor opens - the keypress is the whole answer"
    );
    assert_eq!(transient_title(&app), Some("Remote"), "stays open");

    driver.press(&mut app, key('O'));
    assert_eq!(get(), "--tags", "first choice -> second");

    driver.press(&mut app, key('O'));
    assert_eq!(get(), "", "past the last choice wraps to unset");
}

/// `C` is `magit-remote-configure` - always re-prompted for a remote
/// (defaulting to the current one), even when opened from inside `M`.
#[test]
fn the_configure_row_reprompts_for_a_remote_defaulting_to_the_current_one() {
    let repo = init_repo();
    let _origin = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('C'));

    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input {
                typed: "origin",
                ..
            })
        ),
        "prefilled with the branch's current remote, as magit-read-remote defaults"
    );
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(transient_title(&app), Some("Configure remote"));
    assert_eq!(group_titles(&app), vec!["Configure origin"]);
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("u", "remote.origin.url", true),
            ("U", "remote.origin.fetch", true),
            ("s", "remote.origin.pushurl", true),
            ("S", "remote.origin.push", true),
            ("O", "remote.origin.tagOpt", true),
            ("h", "remote.origin.followRemoteHEAD", true),
        ]
    );
}

/// `C`'s whole point is configuring a remote that *isn't* necessarily the
/// current one - so both the prefill and the write have to follow the
/// remote picked at `C`, not `magit-get-current-remote`. This is the case
/// `current_value`/`variable_for` reading `service.current_remote()`
/// instead of the popup's own scope would get wrong.
#[test]
fn configuring_a_non_current_remote_reads_and_writes_that_remote() {
    let repo = init_repo();
    let _origin = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    let elsewhere = tempfile::TempDir::new().unwrap();
    run(elsewhere.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "upstream",
            elsewhere.path().to_str().unwrap(),
        ],
    );
    run(
        repo.path(),
        &["config", "remote.upstream.tagOpt", "--no-tags"],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('C'));
    for _ in 0.."origin".len() {
        driver.press(&mut app, key_code(KeyCode::Backspace));
    }
    type_message(&mut driver, &mut app, "upstream");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(group_titles(&app), vec!["Configure upstream"]);
    let get = |remote: &str| {
        std::process::Command::new("git")
            .args(["config", "--get", &format!("remote.{remote}.tagOpt")])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    };
    assert_eq!(
        get("upstream"),
        "--no-tags",
        "upstream's own tagOpt to start"
    );

    // A cycle row's keypress is its whole answer - advancing upstream's,
    // not origin's (unset) or the current remote's.
    driver.press(&mut app, key('O'));
    assert_eq!(get("upstream"), "--tags", "advanced the remote configured");
    assert_eq!(get("origin"), "", "not the branch's current remote");
}

/// The branch popup's own Configure columns, ported from `magit-branch`'s
/// layout. **Every row runs now**, `d` "description" last of them: it is
/// `magit-branch.<branch>.description`, whose body is
/// `(magit-run-git-with-editor "branch" "--edit-description" branch)` -
/// the editor wall it was dim for is the one `T T` retired.
#[test]
fn the_branch_popups_configure_rows_match_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_branch_transient();

    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("d", "description", true),
            ("u", "merge/remote", true),
            ("r", "branch.main.rebase", true),
            ("p", "branch.main.pushRemote", true),
            ("b", "branch/revision", true),
            ("l", "local branch", true),
            ("c", "new branch", true),
            ("s", "new spin-off", true),
            ("n", "new branch", true),
            ("S", "new spin-out", true),
            ("C", "configure...", true),
            ("m", "rename", true),
            ("x", "reset", true),
            ("k", "delete", true),
            ("R", "pull.rebase", true),
            ("P", "remote.pushDefault", true),
            ("B", "Update default branch", true),
        ]
    );
}

/// **`d` really reaches `git branch --edit-description`, editor and all.**
///
/// The fixture pins `core.editor=true`, which accepts whatever git put in
/// front of it - and here that is an *empty* buffer, which git refuses
/// ("Aborting due to empty branch description"). So this points
/// `core.editor` at a script that writes something, which is also what
/// makes the assertion possible at all: the description git stores is the
/// proof, and wagit never displays one.
///
/// Asserted on `git config`, not on wagit's view, for the same reason the
/// apply tests assert on the filesystem.
///
/// **This is one of the tests `DEVELOPING.md`'s `GIT_EDITOR` warning is
/// about**, and it fails rather than falsely passing: `GIT_EDITOR`
/// outranks `core.editor`, so a shell exporting it defeats the editor this
/// test installs. The guard below says so in as many words instead of
/// leaving an empty-string assertion to be puzzled over.
#[test]
fn the_branch_description_row_edits_through_gits_own_editor() {
    if let Ok(pinned) = std::env::var("GIT_EDITOR") {
        panic!(
            "GIT_EDITOR={pinned} is exported here and outranks core.editor, so git \
             would run it instead of this test's editor. This row exists to prove \
             wagit does *not* pin GIT_EDITOR, so the variable cannot be pinned \
             around it either - run `env -u GIT_EDITOR cargo test`, as DEVELOPING.md \
             says for editor rows."
        );
    }
    let repo = init_repo();
    let editor = repo.path().join("write-description.sh");
    std::fs::write(&editor, "#!/bin/sh\nprintf 'the trunk\\n' > \"$1\"\n").expect("write");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&editor, std::fs::Permissions::from_mode(0o755)).expect("chmod");
    }
    run(
        repo.path(),
        &["config", "core.editor", &editor.to_string_lossy()],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('d'));

    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "an editor row must never go to a worker"
    );
    // The driver already ran it; what is left to claim is the slot.
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "it took the terminal",
    );

    let out = std::process::Command::new("git")
        .args(["config", "branch.main.description"])
        .current_dir(repo.path())
        .output()
        .expect("git config");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "the trunk",
        "the editor's text is what git stored"
    );
}

/// `r` is `branch.<name>.rebase`, a `magit--git-variable:choices` - same
/// cycle-and-wrap shape the remote popup's `O`/`h` already pin, checked
/// here for the branch-scoped, dynamically-substituted variant.
#[test]
fn a_branch_cycle_row_advances_through_its_fixed_choices_and_wraps_to_unset() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let get = || {
        std::process::Command::new("git")
            .args(["config", "--get", "branch.main.rebase"])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    };

    app.open_branch_transient();
    assert_eq!(get(), "", "unset to start");

    driver.press(&mut app, key('r'));
    assert_eq!(get(), "true", "unset -> the first choice");
    assert_eq!(transient_title(&app), Some("Branch"), "stays open");

    driver.press(&mut app, key('r'));
    assert_eq!(get(), "false", "first choice -> second");

    driver.press(&mut app, key('r'));
    assert_eq!(get(), "", "past the last choice wraps to unset");
}

/// `p`/`P` are the two rows whose choices are a *fresh remotes list*
/// rather than a fixed one - `branch.pushRemote`/`remote.pushDefault`,
/// unlike every other cycling row this popup or the remote popup's has.
#[test]
fn the_push_remote_rows_cycle_through_the_current_remotes_list() {
    let repo = init_repo();
    let _origin = add_bare_remote(repo.path());
    let elsewhere = tempfile::TempDir::new().unwrap();
    run(elsewhere.path(), &["init", "-q", "--bare"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "upstream",
            elsewhere.path().to_str().unwrap(),
        ],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    let get = |var: &str| {
        std::process::Command::new("git")
            .args(["config", "--get", var])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    };

    app.open_branch_transient();
    driver.press(&mut app, key('p'));
    assert_eq!(get("branch.main.pushRemote"), "origin");
    driver.press(&mut app, key('P'));
    assert_eq!(get("remote.pushDefault"), "origin");

    driver.press(&mut app, key('p'));
    assert_eq!(get("branch.main.pushRemote"), "upstream");
    driver.press(&mut app, key('P'));
    assert_eq!(get("remote.pushDefault"), "upstream");
}

/// `C`'s re-prompt is `magit--read-branch-scope`, whose candidates are
/// `magit-list-local-branch-names` - local branches only. `branch.<name>.*`
/// config can't apply to a remote-tracking branch, so one shouldn't be
/// offered here even though the checkout/rename/delete pickers elsewhere
/// in this popup deliberately do offer them.
#[test]
fn the_configure_reprompt_offers_only_local_branches() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    run(repo.path(), &["fetch", "-q"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('C'));

    let candidates = candidate_list(&app);
    assert!(candidates.contains(&"main".to_string()));
    assert!(
        !candidates.iter().any(|c| c.starts_with("origin/")),
        "no remote-tracking branch: {candidates:?}"
    );
}

/// `C` is `magit-branch-configure` - always re-prompted for a branch, even
/// from inside `b` - and its own layout carries a third group ("Configure
/// branch creation") neither `b`'s own top level nor the remote popup's
/// `C` has an equivalent of.
#[test]
fn the_branch_configure_row_reprompts_and_carries_a_creation_group() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('C'));
    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input { typed: "main", .. })
        ),
        "prefilled with the checked-out branch"
    );
    for _ in 0.."main".len() {
        driver.press(&mut app, key_code(KeyCode::Backspace));
    }
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(transient_title(&app), Some("Configure branch"));
    assert_eq!(
        group_titles(&app),
        vec![
            "Configure feature",
            "Configure repository defaults",
            "Configure branch creation",
        ]
    );
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "a m" && help == "branch.autoSetupMerge" && *on)
    );
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "a r" && help == "branch.autoSetupRebase" && *on)
    );

    driver.press(&mut app, key('a'));
    driver.press(&mut app, key('m'));
    let out = std::process::Command::new("git")
        .args(["config", "--get", "branch.autoSetupMerge"])
        .current_dir(repo.path())
        .output()
        .expect("git config");
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        "always",
        "repository-wide - not scoped to `feature` at all"
    );
}

/// `u` with no upstream configured yet opens a picker rather than running
/// straight away - `magit--git-branch:upstream`'s `transient-infix-read`
/// only prompts (`magit-read-upstream-branch`) when its cached value is
/// nil. Candidates are the same broad local+remote-tracking list the reset
/// popup's own picker offers, matching `magit-list-branch-names`.
#[test]
fn u_with_no_upstream_opens_a_branch_picker() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('u'));

    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input { prompt, .. }) if prompt.starts_with("Set upstream to")
        ),
        "expected the upstream picker, got a modal: {}",
        app.view().modal.is_some()
    );
    let candidates = candidate_list(&app);
    assert!(
        candidates.contains(&"feature".to_string()),
        "{candidates:?}"
    );
}

/// Answering the picker sets the upstream and returns to the *same* popup
/// `u` was pressed in - `b`'s own top level here, `C`'s sub-popup in
/// `picking_an_upstream_from_the_configure_popup_returns_there`. Every
/// `magit--git-variable` row (this one's own subclass included) stays open
/// after writing.
#[test]
fn picking_an_upstream_sets_it_and_returns_to_the_branch_popup() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('u'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        std::process::Command::new("git")
            .args(["config", "--get", "branch.main.remote"])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default(),
        ".",
        "a local target uses git's own dot-remote convention"
    );
    assert_eq!(
        transient_title(&app),
        Some("Branch"),
        "back in the branch popup, not the buffer"
    );
}

/// The same round trip, but starting from `C`'s `magit-branch-configure`
/// sub-popup - proves `PromptCtx::Upstream`'s own popup-kind flag, not just
/// the branch name, since the reopened popup has to be the *other* kind.
#[test]
fn picking_an_upstream_from_the_configure_popup_returns_there() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('C'));
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(transient_title(&app), Some("Configure branch"));

    driver.press(&mut app, key('u'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        transient_title(&app),
        Some("Configure branch"),
        "back in the configure sub-popup, not the top-level branch one"
    );
}

/// With an upstream already set, `u` unsets it immediately - no picker, no
/// confirmation, matching `transient-infix-read`'s unconditional
/// `(oset obj value nil)` branch.
#[test]
fn u_with_an_upstream_already_set_unsets_it_immediately() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to", "feature", "main"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('u'));

    assert_eq!(
        std::process::Command::new("git")
            .args(["config", "--get", "branch.main.remote"])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default(),
        "",
        "unset"
    );
    assert!(
        matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "no picker opened - straight back to the popup: modal open = {}",
        app.view().modal.is_some()
    );
}

/// A rejected write must not drop the popup back to the status buffer -
/// every other row here leaves it open on failure, matching real Magit's
/// own `magit-call-git` writes never closing the transient. An arch-review
/// catch: `UPSTREAM_STEPS`'s candidate list is deliberately unfiltered (see
/// its own doc comment), so picking a name `git branch --set-upstream-to`
/// rejects is a real, reachable case, not hypothetical - the first cut
/// closed the popup unconditionally *before* attempting the write, so a
/// failure left it gone.
#[test]
fn u_reopens_the_branch_popup_even_when_the_write_fails() {
    let repo = init_repo();
    run(repo.path(), &["branch", "doomed"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('u'));
    // A *stale* candidate: the picker read its list when the step opened,
    // and the branch is gone by the time the answer is given. That is the
    // reachable failing write now - the picker no longer offers the branch
    // being configured (`magit-read-upstream-branch` deletes it), and
    // every other candidate is one `--set-upstream-to` accepts.
    run(repo.path(), &["branch", "-qD", "doomed"]);
    type_message(&mut driver, &mut app, "doomed");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        std::process::Command::new("git")
            .args(["config", "--get", "branch.main.remote"])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default(),
        "",
        "the rejected write never landed"
    );
    assert_eq!(
        transient_title(&app),
        Some("Branch"),
        "still in the branch popup, not dropped back to the status buffer"
    );
}

/// `f`'s `C` opens `magit-branch-configure` directly on the checked-out
/// branch, unlike the branch popup's own `C` (`the_branch_configure_row_
/// reprompts_and_carries_a_creation_group`) - no picker, no prefill to
/// check, just straight to the popup.
#[test]
fn the_fetch_popups_configure_row_opens_branch_configure_without_reprompting() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_fetch_transient();
    driver.press(&mut app, key('C'));

    assert_eq!(transient_title(&app), Some("Configure branch"));
    assert_eq!(
        group_titles(&app),
        vec![
            "Configure main",
            "Configure repository defaults",
            "Configure branch creation",
        ]
    );
}

/// The pull popup's `C` is the third of the family, and the only one that
/// had no test: `magit-branch-configure` reached from `magit-pull` finds
/// `transient-current-command` is not `magit-branch`, so it reuses the
/// ambient branch instead of re-prompting - exactly as `f C` and `P C` do.
#[test]
fn the_pull_popups_configure_row_opens_branch_configure_without_reprompting() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_pull_transient();
    driver.press(&mut app, key('C'));

    assert_eq!(transient_title(&app), Some("Configure branch"));
    assert_eq!(
        group_titles(&app),
        vec![
            "Configure main",
            "Configure repository defaults",
            "Configure branch creation",
        ],
        "the checked-out branch, with no picker in front of it"
    );
}

/// The pull popup's own `r` cycles `branch.<name>.rebase` on the
/// checked-out branch directly - the identical row (and identical
/// mutation-tested algorithm) the branch popup's `r` runs, just reached
/// without a `Ctx` to carry the branch in.
#[test]
fn the_pull_popups_own_rebase_row_cycles_the_checked_out_branch() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let get = || {
        std::process::Command::new("git")
            .args(["config", "--get", "branch.main.rebase"])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    };

    app.open_pull_transient();
    assert_eq!(get(), "", "unset to start");
    driver.press(&mut app, key('r'));
    assert_eq!(get(), "true");
    assert_eq!(transient_title(&app), Some("Pull"), "stays open");
}

// --- #9: the `?` dispatch table dimmed seven rows for shipped features ---

/// The four rows whose tag opens another popup. Each was drawn dim before
/// #9 despite the feature shipping and the key being bound in `keymap.rs`.
///
/// `L`/`D` are absent here on purpose: both self-gate on the buffer they
/// belong to (the log, a diff), so from the status buffer they correctly
/// do nothing - `dispatching_log_refresh_from_the_dispatch_popup_opens_it_in_the_log_buffer`
/// covers the case where they actually open.
#[test]
fn the_dispatch_popup_opens_the_popups_it_lists_rather_than_dimming_them() {
    for (k, title) in [('B', "Bisect"), ('i', "Gitignore")] {
        let repo = init_repo();
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        app.open_help();

        // The row must be live on screen, not merely routable underneath.
        let rows = action_rows(&app);
        assert!(
            rows.iter()
                .any(|(key, _, enabled)| key.starts_with(k) && *enabled),
            "`{k}` still renders dimmed in the dispatch popup"
        );

        driver.press(&mut app, key(k));
        assert_eq!(
            transient_title(&app),
            Some(title),
            "`{k}` did not open the {title} popup"
        );
    }
}

/// `L` (`magit-log-refresh`) is listed unconditionally but only acts in the
/// log buffer, exactly as pressing `L` directly does. This drives it through
/// the dispatch popup *from the log buffer*, which is the only place the
/// dispatch can be distinguished from a no-op.
#[test]
fn dispatching_log_refresh_from_the_dispatch_popup_opens_it_in_the_log_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log_menu();
    driver.press(&mut app, key('l'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { .. }),
        "precondition: the log buffer is showing"
    );

    app.open_help();
    driver.press(&mut app, key('L'));

    assert_eq!(
        transient_title(&app),
        Some("Log refresh"),
        "`L` from the dispatch popup did not open the log-refresh transient"
    );
}

/// `q` is `magit-mode-bury-buffer`, and it is the one dispatch row that can
/// end the session. From the *log* buffer it buries back to status; from
/// status it quits. Both halves are asserted because they travel different
/// paths - the second is the whole reason `App::pending_quit` exists, since
/// `dispatch_key`'s modal arm used to hardcode `Settled::Continue`.
#[test]
fn q_in_the_dispatch_popup_buries_and_can_end_the_session() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_log_menu();
    driver.press(&mut app, key('l'));
    assert!(matches!(app.view().header, wagit_view::Header::Log { .. }));

    // `handle_key` raw rather than the `press` helper: this is the one
    // test that needs the `Flow` back, which `press` discards. Safe here
    // only because `bury` produces no job for `press` to drain - copy this
    // shape to a job-producing action and it would silently skip the job.
    app.open_help();
    assert!(matches!(
        driver.press(&mut app, key('q')),
        Settled::Continue
    ));
    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "`q` from the log buried back to the status buffer"
    );

    app.open_help();
    assert!(
        matches!(driver.press(&mut app, key('q')), Settled::Quit),
        "`q` from the status buffer ends the session"
    );
}

/// Closes the whole class rather than the seven instances: a row that names
/// a key the keymap binds must not be drawn dim, because that tells the user
/// a shipped feature is missing. This is the check that would have caught
/// the `OPEN_DIFF` drift below, and the six rows beside it, on the commit
/// that introduced them.
///
/// Run over **both** buffer contexts. An arch-review found the first cut
/// checked only the status buffer, which made its `j` exception dead code:
/// the "Display status" row carries `available: outside_status`, and
/// `grouped_actions` filters unavailable rows out entirely, so the row the
/// exception describes never reached the assertion at all. The log buffer
/// is where it does.
///
/// Two limits worth stating rather than leaving implicit: the check is
/// keyed on *wagit's* keymap, so a Magit command wagit ships under a
/// different key (`Q` `magit-git-command`, covered by `!`) still needs
/// human judgement; and it says nothing about whether an enabled row's tag
/// is routed - `every_enabled_dispatch_row_is_actually_routed` covers that
/// half.
#[test]
fn no_dispatch_row_is_dimmed_for_a_key_the_keymap_actually_binds() {
    let bound: std::collections::HashSet<String> = wagit_app::keymap::default_keymap()
        .actions
        .values()
        .cloned()
        .collect();

    // No exceptions currently: `j` outside the status buffer
    // (`magit-status-quick`) used to be the one legitimate case, reasoned
    // as "displays *another repository's* status - meaningless when a
    // session is scoped to one repository and one buffer." That reasoning
    // was wrong (issue #97) - the command's reachable half (no numeric-
    // prefix-argument input) is just "switch to the status buffer without
    // refreshing", which needed no new capability once `App` already
    // tracked which buffer is active. The row is live now.
    const EXPECTED_DIM_DESPITE_A_BOUND_KEY: &[(&str, &str)] = &[];

    let repo = init_repo();
    for buffer in ["status", "log"] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        if buffer == "log" {
            app.open_log().expect("open_log");
            assert!(matches!(app.view().header, wagit_view::Header::Log { .. }));
        }
        app.open_help();

        let offenders: Vec<String> = action_rows(&app)
            .into_iter()
            .filter(|(key, help, enabled)| {
                !enabled
                    && bound.contains(*key)
                    && !EXPECTED_DIM_DESPITE_A_BOUND_KEY
                        .iter()
                        .any(|(k, h)| k == key && help.contains(h))
            })
            .map(|(key, help, _)| format!("{key} ({help})"))
            .collect();

        assert!(
            offenders.is_empty(),
            "in the {buffer} buffer these dispatch rows are dimmed although \
             the keymap binds their key, so `?` under-advertises shipped \
             features: {offenders:?}"
        );
    }
}

/// `D` (`magit-diff-refresh`), the counterpart to the `L` test above. It
/// self-gates on the diff buffer, so the status buffer cannot tell a
/// correct dispatch from a no-op - an arch-review mutation-proved the gap
/// by re-pointing the `OPEN_DIFF_REFRESH` arm at `open_log_refresh` and
/// watching the whole suite stay green.
#[test]
fn dispatching_diff_refresh_from_the_dispatch_popup_opens_it_in_a_diff_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // `d` then `w` - the diff popup's "Diff worktree" row opens a buffer.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    assert!(
        app.view().modal.is_none(),
        "precondition: the diff popup closed into a buffer"
    );

    app.open_help();
    driver.press(&mut app, key('D'));

    assert_eq!(
        transient_title(&app),
        Some("Diff refresh"),
        "`D` from the dispatch popup did not open the diff-refresh transient"
    );
}

/// The routing half of the class `no_dispatch_row_is_dimmed_…` closes for
/// rendering: every row the popup draws as *live* must actually be routed.
///
/// `super::unhandled`'s `debug_assert!` only fires when a row is pressed,
/// so an enabled-but-unrouted row is invisible until someone presses it -
/// exactly how the `OPEN_DIFF` regression reached a debug build, and how
/// `D` here shipped with no coverage at all. Pressing
/// every live row over a fresh `App` turns that into a compile-time-ish
/// guarantee.
///
/// Each row gets its own `App`: several of them open prompts or swap the
/// buffer, and the point is to prove the tag *routes*, not to drive a
/// coherent session.
#[test]
fn every_enabled_dispatch_row_is_actually_routed() {
    let repo = init_repo();

    let live: Vec<(&'static str, String)> = {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        app.open_help();
        action_rows(&app)
            .into_iter()
            .filter(|(_, _, enabled)| *enabled)
            .map(|(k, help, _)| (k, help))
            .collect()
    };
    assert!(
        live.len() > 20,
        "sanity: the dispatch popup should list many live rows, saw {}",
        live.len()
    );

    for (k, help) in live {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        app.open_help();
        // A multi-keystroke row is typed one key at a time, as the engine
        // holds a prefix; none of `?`'s own rows use one today, but typing
        // the whole string keeps this honest if one ever does.
        for ch in k.chars().filter(|c| !c.is_whitespace()) {
            driver.press(&mut app, key(ch));
        }
        // Reaching here without a debug_assert panic from `unhandled` is
        // the assertion. The row may have opened a popup, swapped the
        // buffer or done nothing (a self-gating row like `L`/`D` outside
        // its buffer) - all fine, all routed.
        let _ = (&app, &help);
    }
}

// ---------------------------------------------------------------------
// `>`, magit's `magit-sparse-checkout`.
// ---------------------------------------------------------------------

/// Three committed directories, so a sparse checkout has something to
/// exclude.
fn with_directories(repo: &std::path::Path) {
    for dir in ["alpha", "beta"] {
        std::fs::create_dir(repo.join(dir)).expect("mkdir");
        std::fs::write(repo.join(dir).join("f.txt"), "content\n").expect("write");
    }
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "directories"]);
}

fn action_keys(app: &App) -> Vec<&'static str> {
    action_rows(app).into_iter().map(|(k, _, _)| k).collect()
}

#[test]
fn the_sparse_popup_offers_only_the_enabling_half_when_it_is_off() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('>'));

    assert_eq!(transient_title(&app), Some("Sparse checkout"));
    assert_eq!(
        action_keys(&app),
        vec!["e", "s", "a"],
        "`d`/`r` carry `:if magit-sparse-checkout-enabled-p`"
    );
}

/// The `[Arguments for enabling]` group is *nested inside* magit's
/// `:if-not` subgroup, so enabling a sparse checkout takes the switch
/// away with the row it belongs to - not merely the rows beside it.
#[test]
fn the_sparse_popup_swaps_both_its_rows_and_its_switches_when_it_is_on() {
    let repo = init_repo();
    with_directories(repo.path());
    run(repo.path(), &["sparse-checkout", "init", "--cone"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('>'));

    assert_eq!(
        action_keys(&app),
        vec!["d", "r", "s", "a"],
        "`e` is gone and the managing rows arrive"
    );
    assert!(
        switch_rows(&app).is_empty(),
        "and the whole switch group goes with `e`: {:?}",
        switch_rows(&app)
    );
}

/// `-i` is listed in magit's position and dim: `--sparse-index` writes an
/// index gix cannot diff, so wagit would refuse to reopen the repository
/// it had just converted.
#[test]
fn the_sparse_index_switch_is_listed_and_dim() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('>'));

    let switches = switch_rows(&app);
    assert_eq!(switches.len(), 1, "one switch: {switches:?}");
    let (chord, label, supported, on) = &switches[0];
    assert_eq!(*chord, "-i");
    assert!(label.contains("--sparse-index"), "{label}");
    assert!(!supported, "dim");
    assert!(!on, "and off");
}

/// Pressing a dim switch's chord must not turn it on - otherwise the row
/// is decorative rather than disabled, and this is the one switch in the
/// workspace where that would leave the repository unopenable.
#[test]
fn the_dim_sparse_index_switch_cannot_be_toggled_on() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('>'));

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));

    assert_eq!(
        switch_states(&app),
        vec![("-i", false)],
        "still off after being pressed"
    );
}

/// `>` is bound in `magit-mode-map` (`magit-mode.el:421`), not
/// `magit-status-mode-map` - so unlike `M-1`-`M-4` it opens wherever point
/// is. The log buffer is the cheapest other buffer to stand in.
#[test]
fn the_sparse_popup_opens_outside_the_status_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    assert!(app.view().modal.is_none(), "the log buffer is showing");

    driver.press(&mut app, key('>'));

    assert_eq!(transient_title(&app), Some("Sparse checkout"));
}

/// `s` end to end: one typed line, split on commas the way
/// `completing-read-multiple` splits its own input, reaching a real
/// `git sparse-checkout set` with two operands.
#[test]
fn setting_directories_from_the_popup_restricts_the_worktree() {
    let repo = init_repo();
    with_directories(repo.path());
    std::fs::create_dir(repo.path().join("gamma")).expect("mkdir");
    std::fs::write(repo.path().join("gamma").join("f.txt"), "c\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "gamma"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('>'));
    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "alpha, beta");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(repo.path().join("alpha").exists(), "first operand");
    assert!(
        repo.path().join("beta").exists(),
        "second operand - the comma was a separator, not part of a name"
    );
    assert!(
        !repo.path().join("gamma").exists(),
        "and the unnamed directory left the worktree"
    );
}

/// `s` is offered from *both* halves of the popup - it sits in a
/// subgroup with no predicate at all - and running it from the
/// not-yet-enabled half leaves a sparse checkout behind, so the next open
/// shows the other half.
///
/// Deliberately not named for the auto-enable procedure: `git
/// sparse-checkout set` enables cone mode by itself, so nothing observable
/// *here* separates wagit running `init --cone` first from git doing it on
/// the way past. That distinction is pinned by command order in
/// `wagit-git/tests/sparse_usecases.rs`, where the process log is in
/// reach.
#[test]
fn the_set_row_runs_from_the_not_yet_enabled_half() {
    let repo = init_repo();
    with_directories(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('>'));
    assert_eq!(action_keys(&app), vec!["e", "s", "a"], "not sparse yet");

    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "alpha");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let mut reopened = new_app(repo.path());
    driver.press(&mut reopened, key('>'));
    assert_eq!(
        action_keys(&reopened),
        vec!["d", "r", "s", "a"],
        "the popup now reports a sparse checkout"
    );
}

/// The cone-mode refusal surfaces in the status row, as every failed
/// command does - not as a modal, and not silently.
#[test]
fn the_cone_mode_refusal_reaches_the_status_row() {
    let repo = init_repo();
    with_directories(repo.path());
    run(repo.path(), &["sparse-checkout", "set", "--no-cone", "/*"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('>'));
    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "alpha");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let wagit_view::StatusLine::Error(message) = app.view().status else {
        panic!("expected an error in the status row")
    };
    assert_eq!(
        message,
        wagit_domain::sparse::CONE_REQUIRED,
        "magit's own user-error, unprefixed"
    );
    assert!(repo.path().join("beta").exists(), "and nothing was written");
}

/// Magit's commit popup, whole. Two of its rows carry `:level 0` -
/// `d` "Reshelve" (`magit-commit.el:141`) and `R` "Reword past" (`:153`) -
/// and `transient--use-level-p` requires `(>= level 1)`, so no verbosity
/// setting reaches them. They are absent here for the same reason the
/// `:level 6` rows `x`/`X` are.
///
/// Nothing enumerated this popup's rows before, which is how five rows
/// Magit never shows survived in wagit unremarked; the list is the
/// assertion.
#[test]
fn the_commit_popup_lists_every_row_magit_shows_and_no_others() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // The Edit/Edit-and-rebase columns are gated on a commit at point, and
    // `R` "Reword past" is one of them - so its absence is only provable
    // with the cursor actually on a commit.
    let commit_row = (0..app.nodes().len())
        .find(|&i| matches!(app.nodes()[i], Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);
    app.open_commit_transient();

    let rows = action_rows(&app);
    assert_eq!(
        rows.iter().map(|(key, ..)| *key).collect::<Vec<_>>(),
        vec!["c", "e", "a", "w", "f", "s", "A", "n", "W", "F", "S"],
        "no `d` Reshelve and no `R` Reword past - both :level 0"
    );
    assert!(
        rows.iter().all(|(_, _, enabled)| *enabled),
        "and every row that is listed runs: {:?}",
        rows.iter()
            .filter(|(_, _, on)| !*on)
            .map(|(k, ..)| *k)
            .collect::<Vec<_>>()
    );
}

/// Magit's log popup, whole. `h` "HEAD" is `:level 0`
/// (`magit-log.el:531`), and `i`/`w` sit in a group headed `:if-non-nil
/// magit-wip-mode` - a global minor mode that is off by default, unset in
/// the reference machine's Doom, and whose mechanism is an Emacs `after-save-hook`
/// wagit could never turn on. All three are absent.
#[test]
fn the_log_popup_lists_every_row_magit_shows_and_no_others() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log_menu();

    let rows = action_rows(&app);
    assert_eq!(
        rows.iter().map(|(key, ..)| *key).collect::<Vec<_>>(),
        vec!["l", "o", "u", "L", "b", "a", "r", "O", "H", "s"],
        "no `h` (:level 0) and no Wiplog `i`/`w` (:if-non-nil magit-wip-mode)"
    );
    assert!(
        !group_titles(&app).iter().any(|g| g == "Wiplog"),
        "the whole Wiplog group goes with its rows: {:?}",
        group_titles(&app)
    );
}

// ---------------------------------------------------------------------
// #14: two rows wired against machinery that already ships.
// ---------------------------------------------------------------------

/// `z v` is `magit-stash-show`, and it must open the same buffer `RET` on
/// a stash row opens - not apply the stash, which is what the row was
/// wired to while it sat dimmed (`Command::Immediate(run_apply)`).
///
/// Asserting the buffer opened is not enough on its own: applying a stash
/// also leaves a repository you can look at. The test therefore checks
/// the worktree is *unchanged*, which is the only thing that separates
/// "showed it" from "applied it".
#[test]
fn the_stash_popups_show_row_opens_the_stash_without_applying_it() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "stashed\n").expect("write");
    run(repo.path(), &["stash", "push", "-q", "-m", "wip"]);
    let before = std::fs::read_to_string(repo.path().join("committed.txt")).expect("read");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    // The Stashes section opens folded - magit's
    // `magit-section-initial-visibility-alist` lists `(stashes . hide)`
    // and wagit's `FoldState::seeded_for` matches it - so there is no
    // stash row to stand on until it is expanded.
    let stashes = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: wagit_view::node::SectionKind::Stashes,
                    ..
                }
            )
        })
        .expect("a Stashes header");
    app.select(stashes);
    driver.press(&mut app, key_code(KeyCode::Tab));
    let stash_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Stash { .. }))
        .expect("a stash row");
    app.select(stash_row);
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('v'));

    assert!(app.view().modal.is_none(), "the popup closed");
    let wagit_view::Header::Log { subject } = app.view().header else {
        panic!("expected the stash buffer's own heading")
    };
    // magit's own heading: the ref `capitalize`d, then the stash's
    // subject (magit-stash.el:629). `z v` and `RET` build one query, so
    // this is the same heading either route produces.
    assert!(
        subject.starts_with("Stash@{0} "),
        "the stash buffer is showing: {subject}"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).expect("read"),
        before,
        "showing a stash must not apply it"
    );
    assert_eq!(stash_count(repo.path()), 1, "and must not consume it");
}

/// `P C` is `magit-branch-configure` reached from a non-`magit-branch`
/// prefix, so it goes straight to the checked-out branch with **no
/// picker** - the same asymmetry `f C` and `F C` already have, and the
/// opposite of `b`'s own `C`.
///
/// The no-picker half is the assertion that matters: a version that
/// opened a branch picker would still end up on `magit-branch-configure`
/// and pass any test that only checked the destination.
#[test]
fn the_push_popups_configure_row_opens_branch_configure_without_a_picker() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('P'));
    driver.press(&mut app, key('C'));

    assert_eq!(
        transient_title(&app),
        Some("Configure branch"),
        "straight into magit-branch-configure"
    );
    let groups = group_titles(&app);
    assert!(
        groups.iter().any(|g| g == "Configure main"),
        "scoped to the checked-out branch, not one that was asked for: {groups:?}"
    );
}

// ---------------------------------------------------------------------
// #23: `--` "Limit to files", and `D`'s `F` toggle on top of it.
// ---------------------------------------------------------------------

/// Two changed files, so a limit has something to keep and something to drop.
fn two_changed_files(repo: &std::path::Path) {
    std::fs::write(repo.join("second.txt"), "one\n").expect("write");
    run(repo, &["add", "second.txt"]);
    run(repo, &["commit", "-q", "-m", "second file"]);
    std::fs::write(repo.join("committed.txt"), "changed\n").expect("write");
    std::fs::write(repo.join("second.txt"), "two\n").expect("write");
}

fn file_rows(app: &App) -> Vec<String> {
    let mut files: Vec<String> = app
        .view()
        .rows
        .iter()
        .filter_map(|n| match n {
            Node::File { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    files.sort();
    files
}

/// `--` is `magit:--`, a `transient-files` **multi-value** argument read
/// through `magit-read-files` - so it takes one typed line split on
/// `crm-separator`, and narrows the diff buffer it opens.
///
/// Three files and a two-entry answer, deliberately: with a single path
/// typed, "split on commas" and "take the line whole" produce the same
/// buffer, and a mutation removing the split survived a first cut of this
/// test that named only one.
#[test]
fn the_diff_popups_limit_to_files_switch_takes_a_comma_separated_list() {
    let repo = init_repo();
    two_changed_files(repo.path());
    std::fs::write(repo.path().join("third.txt"), "three\n").expect("write");
    run(repo.path(), &["add", "third.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "third"]);
    std::fs::write(repo.path().join("third.txt"), "changed\n").expect("write");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    // The chord is the two characters `-` `-`, then the value.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    type_message(&mut driver, &mut app, "second.txt, third.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('w')); // d w: HEAD against the worktree

    assert_eq!(
        file_rows(&app),
        vec!["second.txt", "third.txt"],
        "both named files, and not the third changed one"
    );
}

/// `magit-diff-toggle-file-filter` **rotates** the active pathspec with a
/// suspended one, so turning the filter off remembers it and turning it
/// back on restores it rather than asking again. Only a buffer that has
/// never carried one reaches the prompt.
///
/// The restore half is what makes this a rotate rather than a clear, and
/// a version that simply emptied the pathspec would pass any test that
/// only pressed `F` once.
#[test]
fn the_file_filter_toggle_suspends_and_restores_the_pathspec() {
    let repo = init_repo();
    two_changed_files(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    type_message(&mut driver, &mut app, "second.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('w'));
    assert_eq!(
        file_rows(&app),
        vec!["second.txt"],
        "filtered to begin with"
    );

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('F'));
    assert_eq!(
        file_rows(&app),
        vec!["committed.txt", "second.txt"],
        "suspending the filter shows everything again"
    );

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('F'));
    assert_eq!(
        file_rows(&app),
        vec!["second.txt"],
        "and pressing it again restores the same pathspec, without re-asking"
    );
}

/// The reading half: a buffer that has never carried a pathspec opens the
/// prompt instead of rotating an empty pair with itself.
#[test]
fn the_file_filter_toggle_asks_when_there_is_nothing_to_restore() {
    let repo = init_repo();
    two_changed_files(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    assert_eq!(file_rows(&app).len(), 2, "unfiltered to begin with");

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('F'));

    let Some(ModalView::Input { prompt, .. }) = app.view().modal else {
        panic!("expected the file-filter prompt")
    };
    assert!(
        prompt.starts_with("Limit to file,s"),
        "magit's own wording: {prompt}"
    );

    type_message(&mut driver, &mut app, "second.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(file_rows(&app), vec!["second.txt"], "and it takes effect");
}

// ---------------------------------------------------------------------
// #15: `M d u` and `b B` are two rows over one command.
// ---------------------------------------------------------------------

/// Both rows run `magit-update-default-branch`. Driven here only far
/// enough to prove each *reaches* it - the command's own behaviour is
/// pinned precisely in `wagit-git/tests/default_branch_usecases.rs`, and
/// re-proving it through the UI would be a second, vaguer copy.
///
/// A repository with no remote is the cheapest observable landing point:
/// the command refuses with magit's own `Cannot determine primary
/// remote`, which nothing else in either popup produces.
#[test]
fn both_update_default_branch_rows_reach_the_same_command() {
    for keys in [vec!['M', 'd', 'u'], vec!['b', 'B']] {
        let repo = init_repo();
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        for k in &keys {
            driver.press(&mut app, key(*k));
        }
        let wagit_view::StatusLine::Error(message) = app.view().status else {
            panic!("{keys:?} did not reach the command")
        };
        assert_eq!(
            message, "Cannot determine primary remote",
            "{keys:?} reaches magit-update-default-branch"
        );
    }
}

/// The happy path through the UI: the remote has renamed its default
/// branch, so the row asks magit's own question before touching anything.
#[test]
fn a_changed_default_branch_is_confirmed_before_it_is_applied() {
    let repo = init_repo();
    run(repo.path(), &["branch", "-m", "master"]);
    let remote = tempfile::TempDir::new().expect("temp");
    run(remote.path(), &["init", "-q", "--bare", "-b", "master"]);
    run(
        repo.path(),
        &["remote", "add", "origin", remote.path().to_str().unwrap()],
    );
    run(repo.path(), &["push", "-q", "-u", "origin", "master"]);
    run(repo.path(), &["fetch", "-q"]);
    run(repo.path(), &["push", "-q", "origin", "master:main"]);
    run(remote.path(), &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('M'));
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('u'));

    let Some(ModalView::Confirm { prompt }) = app.view().modal else {
        panic!("expected magit's y-or-n before anything is written")
    };
    assert!(
        prompt.contains("changed from `master' to `main' on origin"),
        "magit's own wording: {prompt}"
    );
    assert_eq!(
        branch_list(repo.path()),
        vec!["master"],
        "and nothing has been renamed yet"
    );

    driver.press(&mut app, key('y'));

    assert_eq!(
        branch_list(repo.path()),
        vec!["main"],
        "answering yes does the rename"
    );
}

fn branch_list(repo: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["branch", "--format=%(refname:short)"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------
// #21: `D`'s `r` (switch range type) and `f` (flip revisions).
// ---------------------------------------------------------------------

/// A branch that diverged from main, so `..` and `...` genuinely differ:
/// `main..side` shows only side's own commit, while `main...side` diffs
/// from the merge base, which here is the same - so the fixture also
/// moves main, making the two forms disagree.
fn diverged(repo: &std::path::Path) {
    run(repo, &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.join("side.txt"), "side\n").expect("write");
    run(repo, &["add", "side.txt"]);
    run(repo, &["commit", "-q", "-m", "side work"]);
    run(repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("main.txt"), "main\n").expect("write");
    run(repo, &["add", "main.txt"]);
    run(repo, &["commit", "-q", "-m", "main work"]);
}

fn open_range(driver: &mut TestDriver, app: &mut App, spec: &str) {
    driver.press(app, key('d'));
    driver.press(app, key('r'));
    type_message(driver, app, spec);
    driver.press(app, key_code(KeyCode::Enter));
}

fn heading(app: &App) -> String {
    match app.view().header {
        wagit_view::Header::Log { subject } => subject.to_string(),
        _ => panic!("expected a diff buffer heading"),
    }
}

/// `a...b` used to be split on the first `..`, giving `a` against `.b` -
/// a revision that resolves to nothing. The parser reads both separators
/// now, and `...` means what git means by it: diff from the merge base.
#[test]
fn a_symmetric_range_diffs_from_the_merge_base() {
    let repo = init_repo();
    diverged(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_range(&mut driver, &mut app, "main...side");

    assert_eq!(heading(&app), "Changes in main...side");
    assert_eq!(
        file_rows(&app),
        vec!["side.txt"],
        "from the merge base, so main's own commit is not in the diff"
    );
}

/// The two forms disagree on a diverged history, which is the whole point
/// of `r` being a row: `main..side` also lists what main gained.
#[test]
fn switching_the_range_type_changes_what_the_buffer_shows() {
    let repo = init_repo();
    diverged(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_range(&mut driver, &mut app, "main..side");
    assert_eq!(
        file_rows(&app),
        vec!["main.txt", "side.txt"],
        "`..` compares the tips, so main's own file shows as removed"
    );

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('r'));

    assert_eq!(heading(&app), "Changes in main...side");
    assert_eq!(
        file_rows(&app),
        vec!["side.txt"],
        "`...` diffs from the merge base instead"
    );
}

/// `f` swaps the ends and re-reads.
#[test]
fn flipping_revisions_reverses_the_diff() {
    let repo = init_repo();
    diverged(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    open_range(&mut driver, &mut app, "main..side");

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('f'));

    assert_eq!(heading(&app), "Changes in side..main");
    assert_eq!(
        file_rows(&app),
        vec!["main.txt", "side.txt"],
        "the same files, now in the other direction"
    );
}

/// Both rows refuse on a buffer with no range, with magit's own two
/// wordings - which are different, and are the only thing that says which
/// row was pressed.
#[test]
fn both_do_rows_refuse_when_there_is_no_range() {
    for (k, expected) in [('r', "No range to change"), ('f', "No range to swap")] {
        let repo = init_repo();
        std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        driver.press(&mut app, key('d'));
        driver.press(&mut app, key('w')); // a worktree diff: no range
        driver.press(&mut app, key('D'));
        driver.press(&mut app, key(k));

        let wagit_view::StatusLine::Error(message) = app.view().status else {
            panic!("`{k}` should refuse")
        };
        assert_eq!(message, expected);
    }
}

/// A second commit that leaves `committed.txt` alone, and then dirties it.
///
/// So `committed.txt` is byte-identical in `HEAD~1` and `HEAD` and differs
/// only on disk: it is absent from the tree-to-tree `HEAD~1..HEAD` and
/// present in `git diff HEAD~1`. A fixture dirtying a file that the second
/// commit also touched cannot tell those two reads apart.
fn dirty_beside_an_untouched_commit(repo: &std::path::Path) {
    std::fs::write(repo.join("moved.txt"), "one\n").expect("write");
    run(repo, &["add", "moved.txt"]);
    run(repo, &["commit", "-q", "-m", "second"]);
    std::fs::write(repo.join("committed.txt"), "line1\nchanged\nline3\n").expect("write");
}

/// `d r` given a **bare revision** diffs the working tree against it, not
/// the tree at `HEAD`.
///
/// `magit-diff-range` hands a bare revision to `magit-diff-setup-buffer`
/// unchanged, which is the identical call `magit-diff-working-tree` makes
/// with `(or rev "HEAD")` (magit-diff.el:1456) - so the two rows are one
/// read, and `git diff <rev>` with no second revision compares against the
/// working tree. wagit resolved the missing side to `HEAD` and produced a
/// tree-to-tree diff, so uncommitted work was silently absent.
#[test]
fn a_bare_revision_diffs_the_working_tree_not_the_tree_at_head() {
    let repo = init_repo();
    dirty_beside_an_untouched_commit(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    open_range(&mut driver, &mut app, "HEAD~1");

    assert_eq!(heading(&app), "Changes from HEAD~1 to working tree");
    assert_eq!(
        file_rows(&app),
        vec!["committed.txt", "moved.txt"],
        "`committed.txt` is dirty only in the working tree, so a \
         tree-to-tree diff would list `moved.txt` alone"
    );
}

/// The diff buffer's heading is magit's sentence, not the bare range.
///
/// `magit-diff-refresh-buffer` (magit-diff.el:2362) sets the header line
/// to `"Changes in %s"` only for a range matching `\.\.\|\^-`; anything
/// else takes `"Changes from %s to %s"` with the second `%s` the literal
/// `working tree`. wagit printed the range or the word `Worktree`, which
/// were its own inventions - and a comment claimed the opposite until a
/// dump falsified it (#119).
///
/// `Unstaged changes`/`Staged changes` already matched, which is what
/// makes these three look like oversights rather than a model of wagit's
/// own.
#[test]
fn the_diff_heading_is_magits_sentence() {
    let repo = init_repo();
    dirty_beside_an_untouched_commit(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    assert_eq!(heading(&app), "Changes from HEAD to working tree");

    open_range(&mut driver, &mut app, "HEAD~1");
    assert_eq!(heading(&app), "Changes from HEAD~1 to working tree");

    open_range(&mut driver, &mut app, "HEAD~1..HEAD");
    assert_eq!(heading(&app), "Changes in HEAD~1..HEAD");
}

/// The `--` limit is named in the heading, which magit appends to *every*
/// one of them.
///
/// ```elisp
/// (pcase (length magit-buffer-diff-files)
///   (0)
///   (1 (concat " in file " (car magit-buffer-diff-files)))
///   (_ (concat " in files " (string-join magit-buffer-diff-files ", "))))
/// ```
///
/// The plural is the **names joined**, not a count - it reads `in files
/// a.txt, b.txt`. Missed when #119 ported the headings, and not among the
/// three arms that commit listed as deliberately unported.
#[test]
fn the_heading_names_the_files_the_diff_is_limited_to() {
    let repo = init_repo();
    dirty_beside_an_untouched_commit(repo.path());
    std::fs::write(repo.path().join("moved.txt"), "dirtied\n").expect("write");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    type_message(&mut driver, &mut app, "committed.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('w'));
    assert_eq!(
        heading(&app),
        "Changes from HEAD to working tree in file committed.txt"
    );

    // A fresh session for the plural: reopening `d` over a diff buffer
    // carries that buffer's own `--` value (magit's `'selected` cascade),
    // so the editor would open prefilled and this would be testing the
    // prefill rather than the heading.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    type_message(&mut driver, &mut app, "committed.txt,moved.txt");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('w'));
    assert_eq!(
        heading(&app),
        "Changes from HEAD to working tree in files committed.txt, moved.txt",
        "the names joined, not a count"
    );
}

/// A stash buffer's heading is magit's too: the ref **capitalized**, then
/// the stash's own subject.
///
/// ```elisp
/// (concat (capitalize magit-buffer-revision) " "
///         (magit-rev-format "%s" magit-buffer-revision))
/// ```
///
/// wagit showed the bare ref, under a comment claiming magit's stash
/// buffer "has no heading line of its own" - an un-dumped parity claim,
/// and the third such in this family (#119).
#[test]
fn a_stash_heading_is_the_capitalized_ref_and_its_subject() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "stashed\n").expect("write");
    run(repo.path(), &["stash", "push", "-m", "work in progress"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('t'));
    type_message(&mut driver, &mut app, "stash@{0}");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(heading(&app), "Stash@{0} On main: work in progress");
}

/// The `[Do]` rows refuse on a **bare-revision** buffer, as magit does:
/// `magit-diff-switch-range-type` tests `magit-range-re` against the
/// buffer's range and a bare revision does not match, so it raises "No
/// range to change".
///
/// `DiffQuery::Worktree`'s own doc makes that claim and nothing tested
/// it. The sibling refusal test drives `d w`, whose `rev` is `None`, so
/// the `Some` arm went unasserted across the very commit that changed
/// which query this row is handed.
#[test]
fn the_do_rows_refuse_on_a_bare_revision_buffer() {
    for (k, expected) in [('r', "No range to change"), ('f', "No range to swap")] {
        let repo = init_repo();
        dirty_beside_an_untouched_commit(repo.path());
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        open_range(&mut driver, &mut app, "HEAD~1");
        driver.press(&mut app, key('D'));
        driver.press(&mut app, key(k));

        let wagit_view::StatusLine::Error(message) = app.view().status else {
            panic!("`{k}` should refuse on a bare revision")
        };
        assert_eq!(message, expected);
    }
}

/// `[Do]` carries `:if-mode magit-diff-mode`, so neither row is *listed*
/// on a revision or a stash - there is no range to flip there.
#[test]
fn the_do_rows_are_absent_on_a_revision_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let commit = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit);
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('D'));

    let keys: Vec<&str> = action_rows(&app).into_iter().map(|(k, ..)| k).collect();
    assert!(!keys.contains(&"r"), "no switch-range-type: {keys:?}");
    assert!(!keys.contains(&"f"), "no flip-revisions: {keys:?}");
}

// ---------------------------------------------------------------------
// #16: the push popup's plain rows and switches.
// ---------------------------------------------------------------------

/// `-F` and `-n` are plain flags reaching `git push`'s argv, and `-F`
/// `--force` is not the `-f` `--force-with-lease` beside it. Asserted
/// through the `$` process buffer, since the flags are otherwise
/// invisible.
#[test]
fn the_push_popups_force_and_dry_run_switches_reach_the_argv() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('P'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('F'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('n'));
    driver.press(&mut app, key('p'));

    let pushed = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git push"))
        .expect("a push ran");
    assert!(pushed.contains("--force"), "{pushed}");
    assert!(pushed.contains("--dry-run"), "{pushed}");
    assert!(
        !pushed.contains("--force-with-lease"),
        "`-F` is not `-f`: {pushed}"
    );
}

/// `m` is `magit-push-matching`: one remote, then the bare `:` refspec.
#[test]
fn the_push_popups_matching_row_pushes_the_bare_refspec() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('P'));
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key_code(KeyCode::Enter)); // the sole remote

    let pushed = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git push"))
        .expect("a push ran");
    assert_eq!(pushed, "git push -v origin :", "magit's own argv");
}

/// `r` is `magit-push-refspecs`, whose reader is
/// `magit-completing-read-multiple` - so one typed line becomes several
/// refspecs, split on `crm-separator`.
///
/// Two refspecs deliberately: with one, "split on commas" and "take the
/// line whole" produce the same argv.
#[test]
fn the_push_popups_refspec_row_takes_a_comma_separated_list() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["branch", "side"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('P'));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key_code(KeyCode::Enter)); // the sole remote
    type_message(&mut driver, &mut app, "main, side");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let pushed = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git push"))
        .expect("a push ran");
    assert_eq!(
        pushed, "git push -v origin main side",
        "two refspecs, not one"
    );
    assert_eq!(
        remote_log_summaries(_remote.path(), "side"),
        vec!["initial commit"],
        "and the second one actually landed"
    );
}

fn process_commands(repo: &std::path::Path) -> Vec<String> {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo).expect("open repo"));
    service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .collect()
}

/// `o` is `magit-fetch-branch`: a remote (or url), then a branch, which
/// magit `cons`es ahead of the switches - so the argv is
/// `git fetch <remote> <branch> [switches]`.
///
/// The branch is typed rather than picked here on purpose. Magit's own
/// candidates are the *local* `refs/remotes/<remote>/*` refs, so a branch
/// the remote has and this repository has never fetched is exactly what
/// the reader's `'any` (free text) half is for - and exactly the case the
/// row exists to serve.
#[test]
fn the_fetch_popups_branch_row_fetches_one_branch() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(
        repo.path(),
        &["push", "-q", "origin", "main:refs/heads/side"],
    );
    // Pushing updates the tracking ref opportunistically, so drop it -
    // otherwise the fetch has nothing observable to do and the test
    // passes whether or not it ran.
    run(
        repo.path(),
        &["update-ref", "-d", "refs/remotes/origin/side"],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_fetch_transient();
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key_code(KeyCode::Enter)); // the prefilled remote
    type_message(&mut driver, &mut app, "side");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let fetched = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git fetch"))
        .expect("a fetch ran");
    assert_eq!(fetched, "git fetch origin side", "magit's own argv");
    assert!(
        ref_exists(repo.path(), "refs/remotes/origin/side"),
        "the branch was actually fetched"
    );
}

/// `o`'s second step is `magit-read-remote-branch`, whose candidates are
/// `magit-list-remote-branch-names REMOTE t`: the local
/// `refs/remotes/<remote>/*` refs, *relative* to the remote - and with the
/// symbolic `origin/HEAD` excluded, `magit-list-refs` dropping every
/// symref.
#[test]
fn the_fetch_popups_branch_row_offers_the_remotes_own_branches() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(
        repo.path(),
        &["push", "-q", "origin", "main:refs/heads/side"],
    );
    run(repo.path(), &["remote", "set-head", "origin", "main"]);
    run(repo.path(), &["branch", "local-only"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_fetch_transient();
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key_code(KeyCode::Enter)); // the prefilled remote

    let mut candidates = candidate_list(&app);
    candidates.sort();
    assert_eq!(
        candidates,
        vec!["main".to_string(), "side".to_string()],
        "relative to the remote, no local branch, and no symbolic HEAD"
    );
}

/// `r` is `magit-fetch-refspec`, which differs from `o` only in what it
/// reads: `magit-read-refspec` completes over `git ls-remote`'s own
/// refnames, where `o` completes over local tracking refs.
#[test]
fn the_fetch_popups_refspec_row_fetches_an_explicit_refspec() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(
        repo.path(),
        &["push", "-q", "origin", "main:refs/heads/side"],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_fetch_transient();
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key_code(KeyCode::Enter)); // the prefilled remote

    assert!(
        candidate_list(&app).contains(&"refs/heads/side".to_string()),
        "the candidates are `git ls-remote`'s full refnames, not the \
         relative branch names `o` offers: {:?}",
        candidate_list(&app)
    );

    type_message(&mut driver, &mut app, "refs/heads/side:refs/heads/fetched");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let fetched = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git fetch"))
        .expect("a fetch ran");
    assert_eq!(
        fetched, "git fetch origin refs/heads/side:refs/heads/fetched",
        "the refspec goes through whole"
    );
    assert!(
        ref_exists(repo.path(), "refs/heads/fetched"),
        "a refspec with a destination writes that destination"
    );
}

/// Both rows' first step is `magit-read-remote-or-url`, which offers the
/// remotes *and* three url prefixes to type over - and defaults to the
/// current remote, which wagit shows by prefilling the editor (the same
/// analogue of a `magit-completing-read` DEFAULT that `M`'s own `C` uses).
#[test]
fn the_fetch_popups_remote_step_offers_urls_beside_the_remotes() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_fetch_transient();
    driver.press(&mut app, key('r'));

    match app.view().modal {
        Some(ModalView::Input { prompt, typed, .. }) => {
            assert_eq!(prompt, "Fetch from remote or url");
            assert_eq!(typed, "origin", "magit's own DEFAULT for this reader");
        }
        _ => panic!("expected the remote step"),
    }

    // Clearing the prefill reveals the whole candidate list, url prefixes
    // included - `magit-read-remote-or-url` nconcs them onto the remotes.
    for _ in 0.."origin".len() {
        driver.press(&mut app, key_code(KeyCode::Backspace));
    }
    let candidates = candidate_list(&app);
    assert_eq!(
        candidates,
        vec![
            "origin".to_string(),
            "https://".to_string(),
            "git://".to_string(),
            "git@".to_string(),
        ],
        "magit's own order: the remotes, then the three url prefixes"
    );
}

fn ref_exists(repo: &std::path::Path, refname: &str) -> bool {
    std::process::Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", refname])
        .current_dir(repo)
        .output()
        .unwrap()
        .status
        .success()
}

/// The commit popup's switches, whole - the enumeration is the assertion,
/// the same bar `the_commit_popup_lists_every_row_magit_shows_and_no_others`
/// sets for its rows.
///
/// `-v --verbose` is the one permanently dim switch: it writes the diff
/// *into the commit-message buffer*, and wagit prompts on one line with no
/// buffer to put it in. `-D --date=` (level 7), `--gpg-sign` (5) and
/// `--signoff` (6) are absent because Magit hides them at Doom's own
/// default level.
#[test]
fn the_commit_popup_lists_every_switch_magit_shows() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    let switches = switch_rows(&app);
    assert_eq!(
        switches
            .iter()
            .map(|(chord, ..)| *chord)
            .collect::<Vec<_>>(),
        vec!["-a", "-e", "-v", "-n", "-R", "-A", "-C"],
    );
    assert_eq!(
        switches
            .iter()
            .filter(|(_, _, supported, _)| !*supported)
            .map(|(chord, ..)| *chord)
            .collect::<Vec<_>>(),
        vec!["-v"],
        "`-v` alone stays dim - it needs a message *buffer*, not a line"
    );
}

/// `-A` is `magit:--author`, a `transient-option` whose value goes on
/// `git commit`'s own argv.
#[test]
fn the_commit_popups_author_option_reaches_the_argv() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('A'));
    type_message(&mut driver, &mut app, "Other Person <other@example.com>");
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('c'));
    type_message(&mut driver, &mut app, "authored elsewhere");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        head_author(repo.path()),
        "Other Person <other@example.com>",
        "the commit carries the author the option named"
    );
}

/// `magit-transient-read-person` completes over `git shortlog -n -s -e
/// HEAD` - the people who have committed here, most commits first - with
/// the leading count stripped. `REQUIRE-MATCH` is nil, so a name that has
/// never committed here is still typeable, which the test above relies on.
#[test]
fn the_commit_popups_author_option_completes_over_this_repositorys_people() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('A'));

    assert_eq!(
        candidate_list(&app),
        vec!["Test <test@example.com>".to_string()],
        "`Name <email>`, with shortlog's own count and tab gone"
    );
}

/// `-C` is `magit-commit:--reuse-message`, and it is not merely a message:
/// `git commit --reuse-message=X` takes X's *authorship* along with its
/// log message. So the flag has to reach the argv - prefilling wagit's own
/// one-line prompt with X's message would produce a different commit.
///
/// It also replaces that prompt rather than seeding it, because git
/// refuses a message alongside it - measured both ways, since wagit feeds
/// the message on stdin: "options '-m' and '-C' cannot be used together",
/// and "options '-C' and '-F' cannot be used together". Magit has the
/// same shape from the other
/// side - its editor opens holding X's message and you accept it - and
/// wagit's standing rule for an editor step it cannot host is to accept
/// what git generated.
#[test]
fn the_commit_popups_reuse_message_option_replaces_the_message_prompt() {
    let repo = init_repo();
    run(repo.path(), &["tag", "reused"]);
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('C'));
    // A *prefix* of the tag, so the answer can only be right if the
    // highlighted candidate wins over the raw text - which is
    // `magit-completing-read`'s behaviour, and what a bare `read-string`
    // value option would not do.
    type_message(&mut driver, &mut app, "reus");
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('c'));
    assert!(
        app.view().modal.is_none(),
        "no message prompt opened: the row ran on the spot"
    );

    let committed = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git commit"))
        .expect("a commit ran");
    assert!(
        committed.contains("--reuse-message=reused") && !committed.contains("-F"),
        "the flag reaches the argv, and the message does not - wagit feeds \
         one on stdin with `-F -`, which git refuses beside `-C`: {committed}"
    );
    assert_eq!(
        head_summary(repo.path()),
        "initial commit",
        "and the message really came from the named commit"
    );
}

/// `magit-read-reuse-message` completes over `magit-list-refnames` -
/// branches, remote-tracking branches and tags, symrefs excluded - and
/// defaults to `ORIG_HEAD`, but only when that ref actually resolves.
/// `include-special` is nil there, so `ORIG_HEAD` is the *default* without
/// being one of the candidates.
#[test]
fn the_commit_popups_reuse_message_completes_over_refnames() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["branch", "side"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('C'));

    let mut candidates = candidate_list(&app);
    candidates.sort();
    assert_eq!(
        candidates,
        vec!["main".to_string(), "side".to_string(), "v1.0".to_string()],
        "branches and tags, short names"
    );
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => assert_eq!(
            typed, "",
            "no ORIG_HEAD in this repository, so nothing to default to"
        ),
        _ => panic!("expected the value editor"),
    }
}

#[test]
fn the_commit_popups_reuse_message_defaults_to_orig_head_when_it_resolves() {
    let repo = init_repo();
    run(repo.path(), &["update-ref", "ORIG_HEAD", "HEAD"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('C'));

    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => assert_eq!(typed, "ORIG_HEAD"),
        _ => panic!("expected the value editor"),
    }
    assert!(
        !candidate_list(&app).contains(&"ORIG_HEAD".to_string()),
        "the default is not one of the candidates - `magit-list-refnames` \
         is called with INCLUDE-SPECIAL nil"
    );
}

fn head_author(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["log", "-1", "--format=%an <%ae>"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn head_summary(repo: &std::path::Path) -> String {
    let output = std::process::Command::new("git")
        .args(["log", "-1", "--format=%s"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// `-C` rides along on every row that takes the popup's full switch set,
/// `e` Extend included - magit passes `magit-commit-arguments` to all of
/// them. `--no-edit` stays unconditional there, as
/// `magit-commit-extend`'s own `"commit" "--amend" "--no-edit" args`
/// does: git accepts it beside `--reuse-message=` (measured) where it
/// refuses a message of wagit's own.
#[test]
fn the_commit_popups_reuse_message_reaches_extend_too() {
    let repo = init_repo();
    run(repo.path(), &["tag", "reused"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "second"],
    );
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('C'));
    type_message(&mut driver, &mut app, "reused");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('e'));

    assert_eq!(
        head_summary(repo.path()),
        "initial commit",
        "the amended commit took the named commit's message"
    );
}

/// `n` is `magit-branch-create`: `git branch <name> <start-point>`, and
/// nothing else - no checkout, unlike `c` beside it.
///
/// Magit reads the *starting point first* and the name second
/// (`magit-branch-read-upstream-first` defaults to `t`), so wagit's two
/// steps come in that order.
#[test]
fn the_branch_popups_new_branch_row_creates_a_branch_without_checking_it_out() {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "second"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_branch_transient();

    driver.press(&mut app, key('n'));
    // A start point of its own, so the test can tell it apart from HEAD.
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "side");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        rev_parse(repo.path(), "side"),
        rev_parse(repo.path(), "HEAD~1"),
        "the branch was created at the start point that was named"
    );
    assert_eq!(
        current_branch(repo.path()),
        "main",
        "and `n` does not check it out - that is `c`'s job"
    );
}

/// `magit-read-starting-point`'s candidates: `HEAD`, then
/// `magit-list-refnames`, then the git dir's own `*_HEAD` files - which is
/// a *filename* listing (`(directory-files (magit-gitdir) nil "_HEAD\\'")`),
/// not the fixed `magit-list-special-refnames` set. Plain `HEAD` does not
/// match that suffix, which is why magit conses it on by hand.
///
/// The DEFAULT is `magit--default-starting-point`, whose last resort is
/// the checked-out branch. Its earlier clauses read the branch, commit or
/// stash *at point*, which a `Step` cannot see - it is handed `&Env` and
/// the answers so far, never the popup's `Ctx` - so wagit always offers
/// the fallback. The same honest narrowing `UPSTREAM_STEPS` records.
#[test]
fn the_new_branch_rows_starting_point_offers_head_refnames_and_pseudo_refs() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["update-ref", "ORIG_HEAD", "HEAD"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_branch_transient();

    driver.press(&mut app, key('n'));

    match app.view().modal {
        Some(ModalView::Input { prompt, typed, .. }) => {
            assert_eq!(prompt, "Create branch starting at");
            assert_eq!(typed, "main", "the checked-out branch is the fallback");
        }
        _ => panic!("expected the starting-point step"),
    }
    // The prefill is a live filter, as it is in every picker here, so the
    // whole list is only visible with the line empty.
    clear_input(&mut driver, &mut app);
    assert_eq!(
        candidate_list(&app),
        vec![
            "HEAD".to_string(),
            "main".to_string(),
            "v1.0".to_string(),
            "ORIG_HEAD".to_string(),
        ],
        "magit's own order: HEAD, the refnames, then the git dir's files"
    );
}

/// `magit-branch--read-name` offers one candidate, and only when the
/// starting point is a remote-tracking branch: the part of its name after
/// the first slash. Branching `origin/feature` almost always wants a local
/// `feature`, and that is the whole of the suggestion.
#[test]
fn the_new_branch_rows_name_step_suggests_the_remote_branchs_own_name() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(
        repo.path(),
        &["push", "-q", "origin", "main:refs/heads/feature"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_branch_transient();

    driver.press(&mut app, key('n'));
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "origin/feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) => assert_eq!(prompt, "Name for new branch"),
        _ => panic!("expected the name step"),
    }
    assert_eq!(
        candidate_list(&app),
        vec!["feature".to_string()],
        "the remote-relative name, and nothing else"
    );
}

/// Whether the new branch gets an upstream is git's business, not wagit's.
///
/// `magit-branch-maybe-adjust-upstream` runs after the creation, but both
/// options it consults - `magit-branch-prefer-remote-upstream` and
/// `magit-branch-adjust-remote-upstream-alist` - default to nil and are
/// unset in the reference machine's Doom, so both of its clauses are always nil and
/// it issues no command at all. What *does* set the upstream here is git's
/// own `branch.autoSetupMerge`, which `git branch <name> origin/<name>`
/// honours by itself.
#[test]
fn creating_from_a_remote_branch_leaves_the_upstream_to_git() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(
        repo.path(),
        &["push", "-q", "origin", "main:refs/heads/feature"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_branch_transient();

    driver.press(&mut app, key('n'));
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "origin/feature");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key_code(KeyCode::Enter)); // the suggested name

    assert_eq!(
        config_of(repo.path(), "branch.feature.remote"),
        "origin",
        "git's own branch.autoSetupMerge did this"
    );
    assert!(
        !process_commands(repo.path())
            .iter()
            .any(|c| c.contains("--set-upstream-to")),
        "and magit's own adjustment is a no-op at this configuration, so \
         wagit issues nothing: {:?}",
        process_commands(repo.path())
    );
}

/// Empties the open editor, so a step's prefill can be replaced rather
/// than typed over.
fn clear_input(driver: &mut TestDriver, app: &mut App) {
    let mut guard = 0;
    while matches!(app.view().modal, Some(ModalView::Input { typed, .. }) if !typed.is_empty()) {
        driver.press(app, key_code(KeyCode::Backspace));
        guard += 1;
        assert!(guard < 256, "the editor never emptied");
    }
}

fn rev_parse(repo: &std::path::Path, rev: &str) -> String {
    let output = std::process::Command::new("git")
        .args(["rev-parse", rev])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn config_of(repo: &std::path::Path, name: &str) -> String {
    let output = std::process::Command::new("git")
        .args(["config", "--get", name])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// `=s` is `magit-merge:--strategy`, a `transient-option` carrying
/// `:choices` - which in transient means a `completing-read` with
/// REQUIRE-MATCH `t` (`transient-infix-read`'s own `(choices
/// (completing-read prompt choices nil t ...))` arm), not the cycling a
/// `transient-switches` infix does. So the five names are the only
/// answers it takes.
#[test]
fn the_strategy_option_offers_gits_five_names_and_takes_no_other() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('A'));

    driver.press(&mut app, key('='));
    driver.press(&mut app, key('s'));
    assert_eq!(
        candidate_list(&app),
        vec![
            "resolve".to_string(),
            "recursive".to_string(),
            "octopus".to_string(),
            "ours".to_string(),
            "subtree".to_string(),
        ],
        "magit's own list, in magit's own order"
    );

    type_message(&mut driver, &mut app, "mine");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "a name git has no strategy for is refused, and the editor stays \
         open - REQUIRE-MATCH is `t` here, unlike every other picker in \
         wagit"
    );

    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "our");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(
        switch_values(&app)
            .into_iter()
            .find(|(chord, _)| *chord == "=s")
            .and_then(|(_, value)| value),
        Some("ours".to_string()),
        "and a prefix resolves to the candidate, as a completing-read does"
    );
}

/// `-m` is `magit-cherry-pick:--mainline`, whose reader is
/// `transient-read-number-N+`. wagit's value options have no validation
/// step, so a non-number is passed through and git complains - which the
/// ticket allows explicitly, and which is this repo's standing answer for
/// contradictory arguments (the pull popup's `--ff-only`/`--rebase`).
///
/// Both switches are only observable in the argv, so this asserts through
/// the `$` process buffer, as the push popup's own `-F`/`-n` test does.
#[test]
fn the_cherry_pick_popups_mainline_and_strategy_reach_the_argv() {
    let repo = merged_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let commit_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);

    driver.press(&mut app, key('A'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('m'));
    type_message(&mut driver, &mut app, "1");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('='));
    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "resolve");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('A'));
    // The row reads a commit now, defaulting to the one at point (#51).
    driver.press(&mut app, key_code(KeyCode::Enter));

    let picked = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git cherry-pick"))
        .expect("a cherry-pick ran");
    assert!(
        picked.contains("--mainline=1") && picked.contains("--strategy=resolve"),
        "{picked}"
    );
}

/// The same two switches on the revert popup, where the effect *is*
/// observable: reverting a merge is the case `--mainline` exists for, and
/// git needs it to know which parent's side to undo.
#[test]
fn the_revert_popups_mainline_undoes_a_merge() {
    let repo = merged_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let commit_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);

    driver.press(&mut app, key('V'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('m'));
    type_message(&mut driver, &mut app, "1");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('V'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    let reverted = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git revert"))
        .expect("a revert ran");
    assert!(reverted.contains("--mainline=1"), "{reverted}");
    assert!(
        log_summaries(repo.path())
            .first()
            .is_some_and(|s| s.starts_with("Revert")),
        "and it succeeded, which without `--mainline` it could not: {:?}",
        log_summaries(repo.path())
    );
    assert!(
        !repo.path().join("side.txt").exists(),
        "the merged side's file is gone again"
    );
}

/// The third popup referencing `magit-merge:--strategy`, under the key the
/// argument itself declares (`:key "-s"`; cherry-pick and revert override
/// it to `=s`).
///
/// A switch that only changes the argv is observable in the `$` process
/// buffer, which is what this asserts - the push popup's `-F`/`-n` set that
/// precedent. What git then *does* with `--strategy=ours` belongs beside
/// the other merge switches in `wagit-git/tests/merge_usecases.rs`, not
/// here.
#[test]
fn the_merge_popups_strategy_reaches_the_argv() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "other"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nTHEIRS\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "theirs"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    assert_eq!(
        candidate_list(&app),
        vec![
            "resolve".to_string(),
            "recursive".to_string(),
            "octopus".to_string(),
            "ours".to_string(),
            "subtree".to_string(),
        ],
        "the same five names, this popup declaring them"
    );

    type_message(&mut driver, &mut app, "octopoda");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "REQUIRE-MATCH is `t` on this copy too, not only cherry-pick's"
    );

    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "ours");
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('m'));
    type_message(&mut driver, &mut app, "other");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let merged = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git merge"))
        .expect("a merge ran");
    assert!(merged.contains("--strategy=ours"), "{merged}");
}

/// A repository whose newest commit is a merge, which is what
/// `--mainline` is about.
fn merged_repo() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.path().join("side.txt"), "from the side\n").unwrap();
    run(repo.path(), &["add", "side.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "a side commit"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("main.txt"), "from main\n").unwrap();
    run(repo.path(), &["add", "main.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "a main commit"]);
    run(
        repo.path(),
        &["merge", "-q", "--no-ff", "side", "-m", "merge side"],
    );
    repo
}

/// `m a` Absorb - `magit--merge-absorb`. With no push-branch configured
/// there is nothing to push, so it is merge-then-delete, in that order.
#[test]
fn absorb_merges_the_branch_and_then_deletes_it() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("f.txt"), "from feature\n").unwrap();
    run(repo.path(), &["add", "f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "a feature commit"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    assert_eq!(
        candidate_list(&app),
        vec!["feature".to_string()],
        "the local branches, minus the one we are standing on"
    );
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        app.view().modal.is_none(),
        "`feature` is not the main branch, so no question is asked"
    );
    assert!(
        repo.path().join("f.txt").exists(),
        "the branch's work landed"
    );
    assert!(
        !local_branches(repo.path()).contains(&"feature".to_string()),
        "and the branch is gone: {:?}",
        local_branches(repo.path())
    );
    // `Outcome::Dispatch` is the one arm `handle_modal_key` does not
    // refresh after, so a row that runs its own action has to refresh
    // itself or the buffer shows the repository as it was before.
    assert!(
        log_summaries(repo.path())
            .first()
            .is_some_and(|s| s.contains("feature")),
        "the merge is in the log"
    );
    assert!(
        app.view().rows.iter().any(
            |node| matches!(node, Node::Commit { summary, .. } if summary.contains("feature"))
        ),
        "and on screen without a manual refresh"
    );
}

/// The `yes-or-no-p` `magit--merge-absorb` opens with, which fires *only*
/// when the branch being absorbed is the main branch. Answering no must
/// leave the repository entirely alone - magit `user-error`s before running
/// anything, rather than undoing afterwards.
#[test]
fn absorbing_the_main_branch_asks_first_and_no_leaves_everything_alone() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => assert!(
            prompt.contains("really want to merge `main'"),
            "magit's own wording: {prompt}"
        ),
        other => panic!("expected a confirmation, got {:?}", other.is_some()),
    }

    driver.press(&mut app, key('n'));
    assert!(
        local_branches(repo.path()).contains(&"main".to_string()),
        "answering no deleted nothing"
    );
}

/// `m d` Dissolve - `magit-merge-dissolve`: check the target out *first*,
/// then absorb the branch you were standing on into it. The end state is
/// the mirror of absorb's, which is what distinguishes the two rows.
#[test]
fn dissolve_checks_the_target_out_and_absorbs_the_branch_you_were_on() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("f.txt"), "from feature\n").unwrap();
    run(repo.path(), &["add", "f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "a feature commit"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('d'));
    assert_eq!(candidate_list(&app), vec!["main".to_string()]);
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        current_branch_of(repo.path()),
        "main",
        "the target was checked out"
    );
    assert!(
        repo.path().join("f.txt").exists(),
        "and `feature`'s work came with it"
    );
    assert!(
        !local_branches(repo.path()).contains(&"feature".to_string()),
        "the dissolved branch is gone: {:?}",
        local_branches(repo.path())
    );
}

/// Absorb force-pushes the branch to its push-remote *before* merging, so a
/// pull request tracking it does not sit on commits about to be deleted.
/// The order is the point: a failed push must leave the branch intact.
#[test]
fn absorb_force_pushes_to_the_push_remote_before_merging() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("f.txt"), "one\n").unwrap();
    run(repo.path(), &["add", "f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "first feature commit"]);
    run(repo.path(), &["push", "-q", "origin", "feature"]);
    // Rewrite it, so the remote now holds a commit the local branch does
    // not - exactly what `--force-with-lease` exists to replace.
    run(repo.path(), &["commit", "-q", "--amend", "-m", "amended"]);
    run(
        repo.path(),
        &["config", "branch.feature.pushRemote", "origin"],
    );
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        remote_log_summaries(remote.path(), "refs/heads/feature").first(),
        Some(&"amended".to_string()),
        "the rewritten commit reached the remote before the merge"
    );
    let pushed = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git push"))
        .expect("a push ran");
    assert!(pushed.contains("--force-with-lease"), "{pushed}");
    assert!(
        pushed.contains("feature:feature"),
        "the remote branch already exists, so the target is unqualified: {pushed}"
    );
    // The order is the point, and asserting only that both happened does
    // not pin it: magit force-pushes *before* merging so a pull request
    // tracking the branch is not left on commits about to be deleted.
    let commands = process_commands(repo.path());
    let push_at = commands
        .iter()
        .position(|c| c.starts_with("git push"))
        .expect("a push ran");
    let merge_at = commands
        .iter()
        .position(|c| c.starts_with("git merge"))
        .expect("a merge ran");
    assert!(
        push_at < merge_at,
        "push must precede the merge, got {commands:?}"
    );
    assert!(
        !local_branches(repo.path()).contains(&"feature".to_string()),
        "and the whole sequence finished"
    );
}

fn local_branches(repo: &std::path::Path) -> Vec<String> {
    let out = std::process::Command::new("git")
        .args(["for-each-ref", "--format=%(refname:short)", "refs/heads/"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect()
}

fn current_branch_of(repo: &std::path::Path) -> String {
    let out = std::process::Command::new("git")
        .args(["branch", "--show-current"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `magit-read-other-local-branch` passes `magit-completing-read`
/// REQUIRE-MATCH `t`, so RET on an empty candidate list is refused **at the
/// prompt**: the minibuffer stays open and no git runs at all. Without the
/// flag a bare `git merge` ran and left its failure in the process buffer.
#[test]
fn absorb_with_no_other_branch_runs_no_git_at_all() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    assert!(
        candidate_list(&app).is_empty(),
        "the only branch is the one we are standing on"
    );
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "the step stays open, as the minibuffer does under REQUIRE-MATCH t"
    );
    assert!(
        process_commands(repo.path())
            .iter()
            .all(|c| !c.starts_with("git merge")),
        "no merge was attempted: {:?}",
        process_commands(repo.path())
    );
}

/// The same flag against typed text: a name that is not one of the offered
/// candidates cannot be exited with, so it never reaches git as a merge
/// target and the editor keeps what was typed.
#[test]
fn absorb_refuses_a_typed_name_that_is_not_a_branch() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    type_message(&mut driver, &mut app, "no-such-branch");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "refused at the prompt rather than after it"
    );
    assert!(
        process_commands(repo.path())
            .iter()
            .all(|c| !c.starts_with("git merge")),
        "nothing was merged: {:?}",
        process_commands(repo.path())
    );
    assert!(
        local_branches(repo.path()).contains(&"feature".to_string()),
        "and nothing was deleted"
    );
}

/// `magit-completing-read`'s three REQUIRE-MATCH values are three
/// behaviours, and `'any` is the middle one: "do not require a match but
/// do require non-empty input" (its own docstring). `magit-read-range`,
/// which `d r` reads with, passes `'any`.
#[test]
fn a_non_empty_picker_refuses_an_empty_answer_but_takes_free_text() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "`'any` requires non-empty input, so an empty line cannot exit"
    );

    // But a revision the candidate list does not hold is still accepted -
    // that is what distinguishes `'any` from `t`.
    type_message(&mut driver, &mut app, "HEAD");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        app.view().modal.is_none(),
        "typed text that matches no candidate still answers an `'any` step"
    );
}

/// And `nil` is the third: `magit-read-files`, which the diff popup's `--`
/// row reads with, takes an empty answer - that is how a file filter is
/// cleared rather than set.
#[test]
fn a_free_step_accepts_an_empty_answer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        !matches!(app.view().modal, Some(ModalView::Input { .. })),
        "an empty answer exits a REQUIRE-MATCH nil step"
    );
}

/// `magit-merge-dissolve`'s detached arm: with no branch to absorb, it
/// merges the commit HEAD was on and stops - no push, no push-remote to
/// unset, no branch to delete.
///
/// Reachable rather than dimmed because `GIT_EDITOR=true` already answers
/// the editor magit hands to Emacs here, which is the same answer wagit
/// gives every other merge.
#[test]
fn dissolve_while_detached_merges_the_commit_head_was_on() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("f.txt"), "from feature\n").unwrap();
    run(repo.path(), &["add", "f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "a feature commit"]);
    let detached = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    let sha = String::from_utf8_lossy(&detached.stdout).trim().to_string();
    run(repo.path(), &["checkout", "-q", "--detach"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('d'));
    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        current_branch_of(repo.path()),
        "main",
        "the target was checked out"
    );
    assert!(
        repo.path().join("f.txt").exists(),
        "and the detached commit's work merged in"
    );
    let merged = process_commands(repo.path())
        .into_iter()
        .find(|c| c.starts_with("git merge"))
        .expect("a merge ran");
    assert!(
        merged.contains(&sha),
        "by sha, not by branch name: {merged}"
    );
    assert!(
        local_branches(repo.path()).contains(&"feature".to_string()),
        "and nothing was deleted - there was no branch to absorb"
    );
}

/// Where the `yes-or-no-p` sits differs between the two rows, and follows
/// magit: `magit-merge-dissolve` runs `checkout` and only *then* enters
/// `magit--merge-absorb`, so answering no leaves you standing on the
/// target branch rather than where you began.
#[test]
fn dissolving_the_main_branch_away_asks_only_after_the_checkout() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    // Standing on `main`, dissolving it into `feature`: the branch being
    // absorbed is the main branch, which is the case that asks.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('d'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => assert!(
            prompt.contains("really want to merge `main'"),
            "the question is about the branch being absorbed: {prompt}"
        ),
        other => panic!("expected a confirmation, got {:?}", other.is_some()),
    }
    assert_eq!(
        current_branch_of(repo.path()),
        "feature",
        "and the checkout already happened - magit's order"
    );

    driver.press(&mut app, key('n'));
    assert!(
        local_branches(repo.path()).contains(&"main".to_string()),
        "answering no absorbed nothing"
    );
    assert_eq!(
        current_branch_of(repo.path()),
        "feature",
        "but leaves you on the target, which is what asking after the \
         checkout means"
    );
}

/// The buffer behind dissolve's question must already describe the branch
/// that was checked out: the question names the branch being merged
/// *away*, and reading it against a header still claiming that branch is
/// checked out inverts what it appears to be asking.
#[test]
fn dissolves_question_is_asked_over_an_already_refreshed_buffer() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('d'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        matches!(app.view().modal, Some(ModalView::Confirm { .. })),
        "the question is open"
    );
    assert_eq!(
        head_branch_name(&app),
        Some("feature".to_string()),
        "and the buffer behind it already shows the checkout"
    );

    driver.press(&mut app, key('n'));
    assert_eq!(
        head_branch_name(&app),
        Some("feature".to_string()),
        "answering no leaves the buffer describing where you actually are"
    );
}

/// Absorb accepts exactly what the picker offered - local branches *minus
/// the current one*. Naming the branch you are standing on used to pass the
/// looser `list_local_branches` check, and unset its push-remote before
/// `branch -D` failed on it.
#[test]
fn absorbing_the_branch_you_are_standing_on_is_refused_before_anything_runs() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    run(repo.path(), &["config", "branch.main.pushRemote", "origin"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    // Refused outright - not merely parked behind the main-branch
    // confirmation, which is where the damage would still be waiting.
    assert!(
        !matches!(app.view().modal, Some(ModalView::Confirm { .. })),
        "an answer outside the offered list is not a question to confirm"
    );
    // ...and answering yes anyway must find nothing pending.
    driver.press(&mut app, key('y'));

    assert!(
        process_commands(repo.path())
            .iter()
            .all(|c| !c.starts_with("git merge") && !c.starts_with("git config")),
        "no merge, and crucially no push-remote unset: {:?}",
        process_commands(repo.path())
    );
    assert_eq!(
        config_of(repo.path(), "branch.main.pushRemote"),
        "origin",
        "the configuration survived"
    );
}

/// A rejected answer keeps what was typed rather than clearing it or
/// closing: magit's completing-read stays in the minibuffer with the text
/// still there and `[No match]` after it, so pressing RET on a name that
/// matches nothing loses no keystrokes.
#[test]
fn a_rejected_branch_name_keeps_what_was_typed() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('a'));
    type_message(&mut driver, &mut app, "no-such-branch");
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => {
            assert_eq!(typed, "no-such-branch", "the answer is still editable")
        }
        _ => panic!("the step stays open under REQUIRE-MATCH t"),
    }
}

/// `d` on a repository with no commits: `current_branch` is `Some` (git
/// reports the unborn branch), so the value of HEAD is never wanted -
/// reading it eagerly aborted the command instead.
#[test]
fn dissolve_on_an_unborn_head_does_not_abort_on_reading_head() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "--orphan", "fresh"]);
    // Clear index *and* worktree: a leftover untracked file blocks the
    // checkout below for reasons that have nothing to do with HEAD.
    run(repo.path(), &["rm", "-q", "-rf", "."]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('m'));
    driver.press(&mut app, key('d'));
    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let complained_about_head = matches!(
        app.view().status,
        wagit_view::StatusLine::Error(m) if m.contains("HEAD")
    );
    assert!(!complained_about_head, "no rev-parse failure");
    assert_eq!(
        current_branch_of(repo.path()),
        "main",
        "the checkout happened"
    );
}

fn head_branch_name(app: &App) -> Option<String> {
    match &app.view().header {
        wagit_view::Header::Status(branch) => Some(branch.name.clone()),
        _ => None,
    }
}

/// `c` is `magit-branch-and-checkout`, which reads *the same two arguments*
/// `n` does (`magit-branch-read-args "Create and checkout branch"`) - the
/// starting point first, then the name. wagit's `c` used to ask for a name
/// only and always create at HEAD.
#[test]
fn create_and_checkout_reads_a_starting_point_before_the_name() {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "second"],
    );
    // Resolved now: after the checkout below, `HEAD~1` means something
    // else entirely.
    let start = rev_parse(repo.path(), "HEAD~1");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_branch_transient();

    driver.press(&mut app, key('c'));
    match app.view().modal {
        Some(ModalView::Input { prompt, typed, .. }) => {
            assert_eq!(prompt, "Create and checkout branch starting at");
            assert_eq!(typed, "main", "the same DEFAULT `n` prefills");
        }
        _ => panic!("expected the starting-point step first"),
    }

    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "side");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        rev_parse(repo.path(), "side"),
        start,
        "created at the named starting point, not at HEAD"
    );
    assert_eq!(
        current_branch(repo.path()),
        "side",
        "and checked out - which is what separates `c` from `n`"
    );
}

/// The branch `magit-branch-and-checkout` has that `magit-branch-create`
/// does not: a `stash@{N}` starting point runs `git stash branch`, which
/// creates the branch at the commit the stash was *made on* and applies
/// the stash onto it - not `checkout -b` at the stash commit.
#[test]
fn a_stash_as_the_starting_point_runs_git_stash_branch() {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "second"],
    );
    std::fs::write(repo.path().join("committed.txt"), "work in progress\n").unwrap();
    run(repo.path(), &["stash", "push", "-q", "-m", "wip"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('c'));
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "stash@{0}");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "resumed");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let ran = process_commands(repo.path());
    assert!(
        ran.iter().any(|c| c.starts_with("git stash branch")),
        "a stash starting point is its own command: {ran:?}"
    );
    assert!(
        ran.iter().all(|c| !c.contains("checkout -b")),
        "and not `checkout -b`: {ran:?}"
    );
    assert_eq!(
        current_branch(repo.path()),
        "resumed",
        "the branch is created and checked out"
    );
    // What `git stash branch` then *does* - branch at the stash point,
    // work applied, stash dropped - is git's contract, pinned in
    // `wagit-git/tests/stash_usecases.rs`. Re-asserting it here would be a
    // second real repo proving the same thing, which is what shrank the
    // `x`/`magit-reset-quickly` test.
}

/// The whole point of #36, proved against real git rather than a fake: a
/// switch shown as on has to reach a row that is not `c` Commit. `w`
/// Reword takes `--reset-author`, which magit passes there like everywhere
/// else - `magit-commit-reword` is `commit --amend --only args`.
#[test]
fn a_switch_set_in_the_popup_reaches_a_row_other_than_commit() {
    let repo = init_repo();
    run(repo.path(), &["config", "user.name", "Original"]);
    run(repo.path(), &["config", "user.email", "orig@example.com"]);
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "to be reworded"],
    );
    let before = commit_field(repo.path(), "%an");
    assert_eq!(before, "Original");

    // A different identity, so `--reset-author` has something to change.
    run(repo.path(), &["config", "user.name", "Claimant"]);
    run(repo.path(), &["config", "user.email", "claim@example.com"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('R'));
    assert!(
        switch_states(&app)
            .into_iter()
            .any(|(chord, on)| chord == "-R" && on),
        "-R is on"
    );

    driver.press(&mut app, key('w'));
    // The reword editor opens holding HEAD's message, as magit's does.
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "reworded");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        log_summaries(repo.path()).first().map(String::as_str),
        Some("reworded"),
        "the reword happened"
    );
    assert_eq!(
        commit_field(repo.path(), "%an"),
        "Claimant",
        "and `-R` reached it - the switch used to show as on and be dropped"
    );
}

fn commit_field(repo: &std::path::Path, format: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["log", "-1", &format!("--pretty=format:{format}")])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// With `-C` set, the message-reading rows must not open an editor at all:
/// `--reuse-message=` brings a message, git refuses one of ours beside it,
/// and magit's editor merely opens *holding* what `-C` supplies. Skipping
/// the prompt is that outcome.
///
/// Before this, `a`/`w` opened an editor prefilled from HEAD's summary -
/// not `-C`'s message - took what was typed, and then discarded it. The
/// switch showed as on, reached the command, and the typed text vanished.
#[test]
fn reuse_message_answers_the_message_step_instead_of_discarding_what_is_typed() {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "borrowed subject"],
    );
    let source = rev_parse(repo.path(), "HEAD");
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "to be amended"],
    );
    // Something to amend *in*: `--amend` with nothing staged refuses
    // outright ("would make it empty"), which would hide the question.
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('C'));
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, &source);
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('a'));
    assert!(
        app.view().modal.is_none(),
        "no message step opens - `-C` answered it, as it does for `c`"
    );
    assert_eq!(
        log_summaries(repo.path()).first().map(String::as_str),
        Some("borrowed subject"),
        "and the amended commit carries `-C`'s message"
    );
}

/// `P o` is `magit-push-other`: a local branch or commit to push, then
/// where to push it. The target's default follows magit's own `cond` -
/// a local branch's push-branch, else its upstream.
#[test]
fn push_another_branch_defaults_the_target_to_the_sources_upstream() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["branch", "feature"]);
    run(repo.path(), &["push", "-q", "origin", "feature"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=origin/feature", "feature"],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_push_transient();
    driver.press(&mut app, key('o'));

    assert!(
        input_prompt(&app).contains("Push"),
        "{}",
        input_prompt(&app)
    );
    assert!(
        candidate_list(&app).contains(&"feature".to_string()),
        "the source step offers the local branches: {:?}",
        candidate_list(&app)
    );
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().modal {
        Some(ModalView::Input { prompt, typed, .. }) => {
            // `magit-push-other`'s own `(format "Push %s to" source)`,
            // read from `magit-push.el:194` rather than recalled.
            assert_eq!(prompt, "Push feature to");
            assert_eq!(
                typed, "origin/feature",
                "the default is the source branch's own upstream, not the current branch's"
            );
        }
        _ => panic!("expected the target step"),
    }
    assert!(
        candidate_list(&app).contains(&"origin/feature".to_string()),
        "and the target step offers remote branches: {:?}",
        candidate_list(&app)
    );
}

/// `magit-read-remote-branch`'s candidate list is a `cl-union`: every
/// remote paired with the *source* name, then the remote-tracking branches.
/// The first half is what the row is usually for - pushing a branch that
/// has never been pushed, where there is no tracking ref to offer and the
/// computed default is empty too.
#[test]
fn the_target_picker_offers_the_source_under_every_remote() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());
    run(repo.path(), &["branch", "brand-new"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_push_transient();
    driver.press(&mut app, key('o'));
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "brand-new");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        input_typed(&app),
        "",
        "nothing to default to - never pushed, no upstream"
    );
    assert!(
        candidate_list(&app).contains(&"origin/brand-new".to_string()),
        "but the picker still offers where it would go: {:?}",
        candidate_list(&app)
    );
}

fn input_typed(app: &App) -> String {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => typed.to_string(),
        _ => panic!("expected an input step"),
    }
}

/// `d` Dwim is `magit-diff-dwim`, and on a commit it is **not** a second
/// spelling of `RET`: it runs `magit-diff-range "<v>^..<v>"`, a plain diff
/// buffer over a range, where `RET` (`magit-show-commit`) opens the
/// revision buffer with its headers, message and diffstat.
#[test]
fn dwim_on_a_commit_opens_a_range_diff_not_the_revision_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let commit_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    // A range buffer heads with its spec; the revision buffer heads with
    // the commit's refs and full hash (`Header::Revision`).
    match app.view().header {
        wagit_view::Header::Log { subject } => assert!(
            subject.contains("^.."),
            "a range buffer over <v>^..<v>: {subject}"
        ),
        wagit_view::Header::Revision { .. } => {
            panic!("that is RET's buffer, not `d d`'s")
        }
        _ => panic!("expected a diff buffer header"),
    }
    // Direction matters: `<v>^..<v>` shows what the commit *added*.
    // Reversing the endpoints leaves the spec text and the file list
    // identical, so only the line kind distinguishes them.
    assert!(
        app.view().rows.iter().any(|n| matches!(
            n,
            Node::DiffLine { kind: wagit_view::node::LineKind::Add, text, .. }
                if text.contains("CHANGED")
        )),
        "the commit's own change, as an addition"
    );

    // The contrast that makes this row worth having: `RET` on the *same*
    // row is `magit-show-commit`, and still opens the revision buffer.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.select(commit_row);
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().header, wagit_view::Header::Revision { .. }),
        "RET is unchanged - two different buffers from one commit"
    );
}

/// The same row on the Unstaged and Staged section headers, which
/// `magit-diff--dwim` answers with the plain `unstaged`/`staged` types.
#[test]
fn dwim_on_a_section_header_diffs_that_section() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nWIP\nline3\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // Changed *after* the snapshot: magit's `'unstaged` arm is
    // `magit-diff-unstaged`, a live `git diff`, where `d u` deliberately
    // serves the snapshot. Only new content distinguishes the two.
    std::fs::write(repo.path().join("committed.txt"), "line1\nLIVE\nline3\n").unwrap();
    let header = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(n, Node::SectionHeader { kind, .. }
                if *kind == wagit_view::node::SectionKind::Unstaged)
        })
        .expect("an unstaged header");
    app.select(header);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Unstaged changes"),
        "the unstaged diff buffer opened, not merely the popup closing over \
         a status buffer that already lists the file"
    );
    assert!(app.view().modal.is_none(), "and the popup closed");
    assert!(
        app.view()
            .rows
            .iter()
            .any(|n| matches!(n, Node::DiffLine { text, .. } if text.contains("LIVE"))),
        "and it is the live read magit's `'unstaged` arm makes, not the \
         snapshot `d u` serves"
    );
}

/// With nothing at point that `magit-diff--dwim` recognises, magit's own
/// fallback arm is `(call-interactively #'magit-diff-range)` - it asks,
/// rather than doing nothing.
///
/// **Untracked, not Recent commits.** `magit-insert-unpushed-to-upstream-or-recent`
/// inserts that heading as an *unpushed* section carrying `@{upstream}..`,
/// so dwim answers there through an arm wagit has not built (issue #43) -
/// standing on it would pin wagit's wrong behaviour as though it were
/// magit's. `magit-untracked-section-map` has no dwim arm at all.
#[test]
fn dwim_with_nothing_recognisable_falls_back_to_asking_for_a_range() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new.txt"), "untracked\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let header = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(n, Node::SectionHeader { kind, .. }
                if *kind == wagit_view::node::SectionKind::Untracked)
        })
        .expect("the untracked header");
    app.select(header);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "magit's `_` arm asks for a range"
    );
}

/// `magit-diff--dwim`'s section arms are `[* unstaged]`/`[* staged]`, which
/// match any section **inside** those - a file row, a hunk, a diff line -
/// not just the header. Dumped from a real magit: every row under
/// `Unstaged changes` answers `unstaged`.
///
/// Resolving this through `RET`'s header-only gate instead made `d d` ask
/// for a range on the commonest cursor position in the status buffer.
#[test]
fn dwim_answers_from_inside_a_section_not_only_on_its_header() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nWIP\nline3\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let file_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .expect("the unstaged file row");
    app.select(file_row);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Unstaged changes"),
        "the file row is inside Unstaged, so dwim answers `unstaged`"
    );
}

/// `magit-diff--dwim` tests `magit-buffer-revision` and `magit-diff-mode`
/// **above** its section-case, so in those buffers the cursor is not
/// consulted at all. Dumped: every row of a revision buffer answers with
/// that commit; a `d u` buffer answers `unstaged` throughout.
#[test]
fn dwim_in_a_diff_buffer_answers_from_the_buffer_not_the_cursor() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nWIP\nline3\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Open the unstaged diff, then ask again from inside it.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('u'));
    assert!(matches!(app.view().header, wagit_view::Header::Log { .. }));
    let last = app.view().rows.len() - 1;
    app.select(last);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Unstaged changes"),
        "the buffer's own type answers, and it does not fall back to asking"
    );
    assert!(app.view().modal.is_none(), "nothing was asked");
}

/// The buffer that answers is the one *showing*. wagit parks a diff
/// buffer in `App::diff` rather than dropping it - `bury` clears it only
/// when the diff buffer is the one being buried, so opening the log from
/// it and burying *that* walks back to the status buffer with the diff
/// still held. Asking whether a diff buffer exists therefore answered
/// from a buffer magit is no longer in at all, and `d d` on `Unstaged
/// changes` produced the parked buffer's diff instead of the section's.
#[test]
fn dwim_answers_from_the_showing_buffer_not_a_parked_one() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nWIP\nline3\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // `d w` (Worktree), then leave it: `l l` to the log, `q` back to
    // status. The diff buffer is still held, but nothing is showing it.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('q'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "back in the status buffer"
    );

    let header = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(n, Node::SectionHeader { kind, .. }
                if *kind == wagit_view::node::SectionKind::Unstaged)
        })
        .expect("an unstaged header");
    app.select(header);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Unstaged changes"),
        "the cursor's own section, not the diff buffer left parked behind"
    );
}

/// The `d d` half of `magit-diff-dwim`'s `unpulled` arm: the same resolver
/// `RET` reaches through `magit-log-section-map`'s remap, so one row and
/// one key must agree. `..@{upstream}` is the section's value; dwim swaps
/// the endpoints to `...@{upstream}`.
#[test]
fn dwim_on_a_log_section_header_diffs_the_range_with_its_endpoints_swapped() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=origin/main", "main"],
    );
    // A commit only the upstream has, so the Unpulled section exists.
    run(repo.path(), &["checkout", "-q", "-b", "tmp"]);
    std::fs::write(repo.path().join("theirs.txt"), "theirs\n").unwrap();
    run(repo.path(), &["add", "theirs.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "upstream side"]);
    run(repo.path(), &["push", "-q", "origin", "tmp:main"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["fetch", "-q", "origin"]);
    let _ = &remote;

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    let header = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(n, Node::SectionHeader { kind, .. }
                if *kind == wagit_view::node::SectionKind::UnpulledFromUpstream)
        })
        .expect("an Unpulled from origin/main header");
    app.select(header);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Changes in ...@{upstream}"),
        "the section's value with `..` swapped for `...`"
    );
    assert!(
        app.view()
            .rows
            .iter()
            .any(|n| matches!(n, Node::File { path, .. } if path == "theirs.txt")),
        "and it read that range: the commit only the upstream has"
    );
}

/// Opens the refs buffer (`y y`) and puts point on the row named `name`.
fn select_ref_row(driver: &mut TestDriver, app: &mut App, name: &str) {
    driver.press(app, key('y'));
    driver.press(app, key('y'));
    let row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Ref { name: n, .. } if n == name))
        .unwrap_or_else(|| panic!("no ref row named {name}"));
    app.select(row);
}

/// `magit-diff--dwim`'s `branch` arm is a four-clause cond, and its first
/// is "a branch other than the current one": `"<current>...<atpoint>"`.
/// Dumped from a real magit's refs buffer, where `d d` is the only key
/// that reaches this: `RET` on a branch row is `magit-visit-ref`, which
/// `magit-branch-section-map` remaps it to.
#[test]
fn dwim_on_another_branch_diffs_it_against_the_current_one() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    select_ref_row(&mut driver, &mut app, "feature");

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Changes in main...feature"),
        "the current branch against the one at point"
    );
}

/// The same clause on a *remote* branch row, which magit also makes a
/// `branch` section - dumped: its value is `origin/main`, the prefixed
/// name. wagit's `Node::Ref` shows the name with the remote stripped, so
/// the row's own `name` field is the wrong source and the refname is the
/// right one.
///
/// An upstream is configured here on purpose: the cond's first clause has
/// to win over its second, which only a fixture where *both* could fire
/// can show.
#[test]
fn dwim_on_a_remote_branch_names_it_with_its_remote() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=origin/main", "main"],
    );
    let _ = &remote;

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    let row = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::Ref {
                    kind: wagit_view::node::RefKind::Remote,
                    ..
                }
            )
        })
        .expect("a remote branch row");
    app.select(row);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Changes in main...origin/main"),
        "`origin/main`, not the bare `main` the row displays"
    );
}

/// Second clause: point is on the current branch, so the upstream stands
/// in for the other end - `"<upstream>...<current>"`, upstream first.
#[test]
fn dwim_on_the_current_branch_diffs_it_against_its_upstream() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(
        repo.path(),
        &["branch", "--set-upstream-to=origin/main", "main"],
    );
    let _ = &remote;

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    select_ref_row(&mut driver, &mut app, "main");

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Changes in origin/main...main"),
        "the upstream is the left end"
    );
}

/// Third clause: no upstream to fall back on, but the worktree is dirty -
/// `magit-anything-modified-p` - so dwim answers the bare branch name,
/// which `magit-diff-range` reads as *worktree against that revision*
/// (checked live: a dirty file shows there). Point is on the current
/// branch, so that is the worktree against `HEAD` - the diff `d w` opens.
#[test]
fn dwim_on_the_current_branch_shows_the_worktree_when_it_is_dirty() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nDIRTY\nline3\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    select_ref_row(&mut driver, &mut app, "main");

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Changes from HEAD to working tree"),
        "the working-tree diff, not a range"
    );
    assert!(
        app.view()
            .rows
            .iter()
            .any(|n| matches!(n, Node::DiffLine { text, .. } if text.contains("DIRTY"))),
        "and it is the change on disk"
    );
}

/// Fourth clause, the one left when nothing else applies: no upstream and
/// a clean worktree answer `(commit . <current>)`, which is the same
/// `"<v>^..<v>"` range a commit row produces.
///
/// An untracked file is present and must not divert this to the third
/// clause: `magit-anything-modified-p` is `git diff --quiet` twice, and
/// neither command reports untracked files.
#[test]
fn dwim_on_the_current_branch_shows_its_own_commit_when_nothing_else_applies() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nSECOND\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);
    std::fs::write(repo.path().join("untracked.txt"), "new\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    select_ref_row(&mut driver, &mut app, "main");

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().header, wagit_view::Header::Log { subject } if subject == "Changes in main^..main"),
        "the branch's own commit"
    );
    assert!(
        app.view().rows.iter().any(|n| matches!(
            n,
            Node::DiffLine { kind: wagit_view::node::LineKind::Add, text, .. }
                if text.contains("SECOND")
        )),
        "and in the direction that shows what it added"
    );
}

/// A tag is a `tag` section, not a `branch` one, and `magit-diff--dwim`
/// has no arm for it - dumped as `nil`, which is the `_` arm that asks.
#[test]
fn dwim_on_a_tag_falls_back_to_asking_for_a_range() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    select_ref_row(&mut driver, &mut app, "v1");

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "no `tag` arm, so magit's `_` arm asks"
    );
}

/// A root commit has no `^`. Magit refuses before opening anything -
/// `magit-commit-oid` signals "cannot be dereferenced as a commit" - and
/// without the guard gix's own message reaches the status row with a
/// crates.io path in it.
#[test]
fn dwim_on_a_root_commit_refuses_rather_than_leaking_gits_own_message() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let commit_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("the initial commit");
    app.select(commit_row);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    match app.view().status {
        wagit_view::StatusLine::Error(message) => {
            assert!(
                message.contains("cannot be dereferenced as a commit"),
                "magit's own wording: {message}"
            );
            assert!(
                !message.contains("crates.io") && !message.contains("gix-revision"),
                "and not gix's internals: {message}"
            );
        }
        _ => panic!("expected a refusal on the status row"),
    }
}

/// Magit's `_` arm runs `(call-interactively #'magit-diff-range)` inside
/// the transient's dynamic extent, so the switches just set are still what
/// it reads. wagit's popup is gone by then, so they are parked and picked
/// back up - without which `d d`'s fallback silently dropped them where
/// `d r` honoured them.
///
/// `-U5` is observable in the rows themselves: the diff is a gix read, not
/// a shelled `git diff`, so it never reaches the `$` buffer.
#[test]
fn the_dwim_fallback_keeps_the_switches_the_popup_was_carrying() {
    let repo = init_repo();
    let wide: String = (1..=21).map(|n| format!("line{n}\n")).collect();
    std::fs::write(repo.path().join("wide.txt"), &wide).unwrap();
    run(repo.path(), &["add", "wide.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "wide"]);
    std::fs::write(
        repo.path().join("wide.txt"),
        wide.replace("line11\n", "CHANGED\n"),
    )
    .unwrap();
    run(repo.path(), &["commit", "-q", "-am", "changed the middle"]);
    // An untracked row, so the dwim falls through to the range prompt.
    std::fs::write(repo.path().join("new.txt"), "untracked\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    let header = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(n, Node::SectionHeader { kind, .. }
                if *kind == wagit_view::node::SectionKind::Untracked)
        })
        .expect("the untracked header");
    app.select(header);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('U'));
    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "8");
    driver.press(&mut app, key_code(KeyCode::Enter));

    driver.press(&mut app, key('d'));
    type_message(&mut driver, &mut app, "HEAD~1..HEAD");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        app.view().modal.is_none(),
        "the range was answered and the buffer opened"
    );
    let context = app
        .view()
        .rows
        .iter()
        .filter(|n| {
            matches!(
                n,
                Node::DiffLine {
                    kind: wagit_view::node::LineKind::Context,
                    ..
                }
            )
        })
        .count();
    assert!(
        context > 6,
        "`-U8` survived the fallback - the default 3 would give at most 6 \
         context lines, this shows {context}"
    );
}

/// `magit-diff--dwim`'s `(stash . value)` arm dispatches to
/// `magit-stash-show` - the *same* command `d t` runs - so both rows must
/// produce the same buffer rather than two answers to one magit command.
#[test]
fn dwim_on_a_stash_shows_it_the_way_the_stash_row_does() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nSTASHED\nline3\n").unwrap();
    run(repo.path(), &["stash", "push", "-q", "-m", "wip"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // The Stashes section starts folded, as magit's does.
    let stashes = app
        .view()
        .rows
        .iter()
        .position(|n| {
            matches!(n, Node::SectionHeader { kind, .. }
                if *kind == wagit_view::node::SectionKind::Stashes)
        })
        .expect("a Stashes section");
    app.select(stashes);
    app.toggle().expect("unfold Stashes");
    let stash_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Stash { .. }))
        .expect("a stash row");
    app.select(stash_row);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(app.view().modal.is_none(), "it did not fall back to asking");
    assert!(
        app.view()
            .rows
            .iter()
            .any(|n| matches!(n, Node::DiffLine { text, .. } if text.contains("STASHED"))),
        "the stash's own content: {:?}",
        app.view().rows
    );
}

// ---- `d d` over a region (#130) ----

/// Emacs' `set-mark-command`, on the row point is on.
fn mark(driver: &mut TestDriver, app: &mut App) {
    driver.press(app, Key::ctrl(KeyCode::Char(' ')));
}

/// The showing buffer's own heading, as a string an assertion can print -
/// `wagit_view::Header` is deliberately not `Debug`, carrying borrowed
/// slices of the session's own state.
fn header_subject(app: &App) -> String {
    match app.view().header {
        wagit_view::Header::Log { subject } => subject.to_string(),
        wagit_view::Header::Status(_) => "<status buffer>".to_string(),
        wagit_view::Header::Revision { sha, .. } => format!("<revision buffer for {sha}>"),
        wagit_view::Header::Cherry { head, .. } => format!("<cherry buffer for {head}>"),
    }
}

/// Three commits on `main`, so a region can cover two and leave one out -
/// which is what tells "the region's endpoints" apart from "the whole
/// listing".
fn three_commits() -> tempfile::TempDir {
    let repo = init_repo();
    for name in ["one", "two", "three"] {
        std::fs::write(repo.path().join(format!("{name}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "."]);
        run(repo.path(), &["commit", "-q", "-m", name]);
    }
    repo
}

/// Put point on the commit row whose subject is `subject`, and hand back
/// the sha that row carries - the exact string that reaches the range,
/// rather than one re-derived from git at a possibly different
/// abbreviation.
fn to_commit_row(app: &mut App, subject: &str) -> String {
    let index = (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::Commit { summary, .. } if summary == subject))
        .unwrap_or_else(|| panic!("no commit row for {subject}"));
    let Node::Commit { sha, .. } = &app.nodes()[index] else {
        unreachable!()
    };
    let sha = sha.clone();
    app.select(index);
    sha
}

/// **The region is read as a range, not as a list of commits.**
///
/// `magit-diff--dwim`'s first clause is
/// `[commits (magit-region-values '(commit branch) t)] ... (concat (car
/// (last commits)) ".." (car commits))` (magit-diff.el:1342) - the
/// *endpoints*, oldest first, since a log lists newest at the top. That is
/// the same order `A`/`V` read the region in (#129), which is criterion 3:
/// the two rows must not disagree about what the region's commits are.
#[test]
fn dwim_over_a_region_of_commits_diffs_the_range_its_endpoints_span() {
    let repo = three_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    // `three` is the newest and so the *top* row; the region reads
    // top-to-bottom and the range must come out oldest-first.
    let three = to_commit_row(&mut app, "three");
    mark(&mut driver, &mut app);
    let two = to_commit_row(&mut app, "two");

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(app.view().modal.is_none(), "it did not fall back to asking");
    assert_eq!(header_subject(&app), format!("Changes in {two}..{three}"));
    // One commit's worth of change, and the right one: `three` is in the
    // range and `two` is its excluded base.
    assert!(
        app.view()
            .rows
            .iter()
            .any(|n| matches!(n, Node::File { path, .. } if path == "three.txt")),
        "the newer endpoint's own file: {:?}",
        app.view().rows
    );
    assert!(
        !app.view()
            .rows
            .iter()
            .any(|n| matches!(n, Node::File { path, .. } if path == "two.txt")),
        "and not the base's, which `two..three` excludes"
    );
}

/// The same clause's `'(commit branch)` condition, on its *branch* half:
/// a region of refs-buffer branch rows answers here too, which the branch
/// arm below it (#44) never sees, being reached only with no region.
#[test]
fn dwim_over_a_region_of_branch_rows_diffs_their_endpoints() {
    let repo = init_repo();
    run(repo.path(), &["branch", "alpha"]);
    run(repo.path(), &["branch", "zulu"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    // Whichever order the listing happens to be in: the two branch rows
    // that are actually adjacent, read off the buffer rather than assumed
    // from the names, since `magit-list-refs` sorts by committer date and
    // these three share one commit.
    let (top, bottom) = adjacent_local_branch_rows(&mut app);
    app.select(top.0);
    mark(&mut driver, &mut app);
    app.select(bottom.0);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert!(app.view().modal.is_none(), "it did not fall back to asking");
    assert_eq!(
        header_subject(&app),
        format!("Changes in {}..{}", bottom.1, top.1)
    );
}

/// The first two adjacent local-branch rows, as `(row index, name)` pairs.
fn adjacent_local_branch_rows(app: &mut App) -> ((usize, String), (usize, String)) {
    let local = |node: &Node| match node {
        Node::Ref {
            kind: wagit_view::node::RefKind::Local,
            name,
            ..
        } => Some(name.clone()),
        _ => None,
    };
    let rows: Vec<(usize, String)> = app
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(i, node)| local(node).map(|name| (i, name)))
        .collect();
    let pair = rows
        .windows(2)
        .find(|w| w[1].0 == w[0].0 + 1)
        .expect("two adjacent local branch rows");
    (pair[0].clone(), pair[1].clone())
}

/// **Criterion 5.** A one-row region is not a region at all - magit's
/// MULTIPLE argument, which `'(commit branch) t` passes - so the row at
/// point answers exactly as it does with no mark: `<v>^..<v>`.
#[test]
fn dwim_over_a_one_row_region_still_answers_from_the_row_at_point() {
    let repo = three_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    let three = to_commit_row(&mut app, "three");
    mark(&mut driver, &mut app);

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('d'));

    assert_eq!(
        header_subject(&app),
        format!("Changes in {three}^..{three}")
    );
}

/// `b l` is `magit-branch-checkout`, a dwim over one answer: an existing
/// local branch is checked out and nothing else happens.
#[test]
fn b_l_checks_out_an_existing_local_branch() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('l'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(current_branch(repo.path()), "feature");
    assert!(app.view().modal.is_none(), "and the popup is gone");
}

/// The second arm: a *remote* branch creates a local branch of its bare
/// name starting there, and configures that remote as the new branch's
/// push target - `magit-branch-checkout`'s sentinel, which is what makes
/// this row more than a `git checkout -b`.
#[test]
fn b_l_on_a_remote_branch_creates_a_local_one_and_sets_its_push_target() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    // A branch that exists only on the remote.
    run(repo.path(), &["checkout", "-q", "-b", "tmp"]);
    run(repo.path(), &["push", "-q", "origin", "tmp:published"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["branch", "-qD", "tmp"]);
    run(repo.path(), &["fetch", "-q", "origin"]);
    let _ = &remote;

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('l'));
    type_message(&mut driver, &mut app, "origin/published");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        current_branch(repo.path()),
        "published",
        "the bare name, not `origin/published`"
    );
    assert_eq!(
        config_of(repo.path(), "branch.published.pushRemote"),
        "origin",
        "the remote it came from is now its push target"
    );
}

/// The third arm, and the reason this row is not a one-step picker: a name
/// that is no branch at all is read as a new one, and magit then asks
/// where to start it.
#[test]
fn b_l_with_a_new_name_asks_where_to_start_it() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('l'));
    type_message(&mut driver, &mut app, "brand-new");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        input_prompt(&app).starts_with("Create branch starting at"),
        "a second question: {}",
        input_prompt(&app)
    );
    assert_eq!(
        current_branch(repo.path()),
        "main",
        "and nothing has happened yet"
    );

    // The second question opens prefilled with the current branch -
    // `magit-read-starting-point`'s DEFAULT, offered here as editable text
    // - so Enter alone answers it.
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => {
            assert_eq!(typed, "main", "prefilled with the default")
        }
        _ => panic!("expected the starting-point step"),
    }
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(current_branch(repo.path()), "brand-new");
}

/// Creating over uncommitted changes is refused - `(when
/// (magit-anything-modified-p t) (user-error "Cannot checkout when there
/// are uncommitted changes"))`, which guards the start-point arms only.
/// Checking out an *existing* branch has no such guard, as `git checkout`
/// has none.
#[test]
fn b_l_refuses_to_create_a_branch_over_uncommitted_changes() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('l'));
    type_message(&mut driver, &mut app, "brand-new");
    driver.press(&mut app, key_code(KeyCode::Enter));
    type_message(&mut driver, &mut app, "main");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(current_branch(repo.path()), "main", "no branch was created");
    assert!(
        !local_branches(repo.path()).contains(&"brand-new".to_string()),
        "not even left behind unchecked-out"
    );
    match app.view().status {
        wagit_view::StatusLine::Error(message) => assert!(
            message.contains("uncommitted changes"),
            "magit's own wording: {message}"
        ),
        _ => panic!("expected a refusal on the status row"),
    }
}

/// The candidate list is neither `b b`'s nor the local-only one: locals
/// without the branch you are on, then remote branches that have no local
/// counterpart yet - "Omit remote branches for which a local branch by the
/// same name exists", as its docstring puts it.
#[test]
fn b_l_offers_locals_without_the_current_and_remotes_without_a_twin() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["branch", "feature"]);
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["push", "-q", "origin", "feature"]);
    run(repo.path(), &["checkout", "-q", "-b", "tmp"]);
    run(repo.path(), &["push", "-q", "origin", "tmp:published"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["branch", "-qD", "tmp"]);
    run(repo.path(), &["fetch", "-q", "origin"]);
    let _ = &remote;

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('l'));

    let candidates = candidate_list(&app);
    assert!(
        candidates.contains(&"feature".to_string()),
        "a local branch: {candidates:?}"
    );
    assert!(
        !candidates.contains(&"main".to_string()),
        "not the one checked out: {candidates:?}"
    );
    assert!(
        candidates.contains(&"origin/published".to_string()),
        "a remote branch with no local twin: {candidates:?}"
    );
    assert!(
        !candidates.contains(&"origin/feature".to_string()),
        "but not one whose bare name is already local: {candidates:?}"
    );
    assert!(
        !candidates.iter().any(|c| c.ends_with("/HEAD")),
        "and never the remote's own HEAD: {candidates:?}"
    );
}

/// `magit-read-upstream-branch` offers `(delete branch (magit-list-branch-
/// names))` - every branch *except* the one whose upstream is being set,
/// which its docstring spells out as "Only existing branches can be
/// selected". Setting a branch's upstream to itself is not an answer git
/// accepts, and now that the picker requires a match, the list it offers
/// is the whole of what it accepts.
#[test]
fn u_does_not_offer_the_branch_whose_upstream_it_is_setting() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('u'));
    let candidates = candidate_list(&app);
    assert!(
        candidates.contains(&"feature".to_string()),
        "other branches are offered: {candidates:?}"
    );
    assert!(
        !candidates.contains(&"main".to_string()),
        "but not the branch being configured: {candidates:?}"
    );
}

/// The same exclusion in `C`'s sub-popup, where the branch is the one
/// picked rather than the one checked out - which is why the step's own
/// `items` cannot compute it.
#[test]
fn u_excludes_the_configured_branch_not_merely_the_current_one() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_branch_transient();
    driver.press(&mut app, key('C'));
    // The pick step opens prefilled with the checked-out branch, so clear
    // it before naming another one.
    for _ in 0.."main".len() {
        driver.press(&mut app, key_code(KeyCode::Backspace));
    }
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));
    driver.press(&mut app, key('u'));

    let candidates = candidate_list(&app);
    assert!(
        !candidates.contains(&"feature".to_string()),
        "the branch `C` is configuring: {candidates:?}"
    );
    assert!(
        candidates.contains(&"main".to_string()),
        "and the checked-out one is a perfectly good upstream: {candidates:?}"
    );
}

/// `magit-branch-reset` reads which branch to move with
/// `magit-read-local-branch` - local only. A remote-tracking ref cannot be
/// reset by rewriting it, so offering one was an answer git would refuse.
#[test]
fn x_offers_only_local_branches_as_the_one_to_reset() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    let _ = &remote;

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('x'));

    let candidates = candidate_list(&app);
    assert!(
        candidates.contains(&"main".to_string()),
        "the local branch: {candidates:?}"
    );
    assert!(
        !candidates.iter().any(|c| c.starts_with("origin/")),
        "no remote-tracking refs: {candidates:?}"
    );
}

/// `magit-update-default-branch`'s second reading branch asks which branch
/// is the old default, with `magit-read-other-local-branch` - the same
/// reader absorb and dissolve use, which drops the branch you are on.
#[test]
fn b_upper_does_not_offer_the_current_branch_as_the_old_default() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["branch", "feature"]);
    let _ = &remote;

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('B'));

    // `origin/HEAD` is unset until the row's own `set-head --auto` runs,
    // so there is no local record of an old name and magit asks for one.
    let candidates = candidate_list(&app);
    assert!(
        candidates.contains(&"feature".to_string()),
        "another local branch: {candidates:?}"
    );
    assert!(
        !candidates.contains(&"main".to_string()),
        "but not the one checked out: {candidates:?}"
    );
}

/// The stash popup's four one-sided rows, which needed magit's
/// temp-commit dance rather than a `git stash` flag: `z i`/`z w` stash one
/// half, `Z I`/`Z W` record one half and change nothing.
///
/// Driven through the keys, so this is about the rows being wired to the
/// right use case - what each one does to the index and the worktree is
/// asserted against `git status --porcelain` in
/// `wagit-git/tests/stash_sides.rs`, which is the only view that can tell
/// the two sides apart.
#[test]
fn the_one_sided_stash_rows_run() {
    let staged_and_dirty = |repo: &std::path::Path| {
        std::fs::write(repo.join("committed.txt"), "staged\n").unwrap();
        run(repo, &["add", "committed.txt"]);
        std::fs::write(repo.join("committed.txt"), "worktree\n").unwrap();
    };

    // `z i`: the staged half, which comes back out of both sides.
    let repo = init_repo();
    staged_and_dirty(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('i'));
    type_message(&mut driver, &mut app, "index half");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(stash_count(repo.path()), 1);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "worktree\n",
        "the unstaged edit survives"
    );

    // `z w`: the unstaged half, leaving the index staged.
    let repo = init_repo();
    staged_and_dirty(repo.path());
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('z'));
    driver.press(&mut app, key('w'));
    type_message(&mut driver, &mut app, "worktree half");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(stash_count(repo.path()), 1);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "staged\n",
        "the worktree came back from the index"
    );

    // The Snapshot column's `I` and `W`: a stash each, and nothing else
    // moves. Neither reads a message - magit's snapshots have an empty
    // `interactive`.
    for row in ['I', 'W'] {
        let repo = init_repo();
        staged_and_dirty(repo.path());
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        // The Snapshot column lives inside the stash popup, so `z` first -
        // top-level `Z` is `magit-worktree`.
        driver.press(&mut app, key('z'));
        driver.press(&mut app, key(row));
        assert!(app.view().modal.is_none(), "{row} asked nothing");
        assert_eq!(stash_count(repo.path()), 1, "{row} stored a stash");
        assert_eq!(
            std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
            "worktree\n",
            "{row} left the worktree alone"
        );
    }
}

/// `d`'s `-M`/`-C`, magit's "Tune arguments" pair. They are
/// `transient-option`s with `:allow-empty t`, so each is set bare or with
/// a similarity percentage - and what they change is what the *read*
/// detects, which reaches the buffer as a `renamed old -> new` row where
/// an undetected rename is a delete and an add.
///
/// Driven through `d r`, a range, because that row re-reads with the
/// popup's own arguments; `d u`/`d s` answer from the status snapshot,
/// which is read at the defaults (see `status::diff_unstaged`).
#[test]
fn the_detect_renames_switch_reaches_the_diff_buffer() {
    let repo = init_repo();
    let original: String = (1..=10).map(|n| format!("line{n}\n")).collect();
    std::fs::write(repo.path().join("original.txt"), &original).unwrap();
    run(repo.path(), &["add", "original.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add original"]);
    std::fs::remove_file(repo.path().join("original.txt")).unwrap();
    std::fs::write(
        repo.path().join("moved.txt"),
        original.replace("line1\n", "CHANGED\n"),
    )
    .unwrap();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "move it"]);

    let rows = |app: &App| {
        app.nodes()
            .iter()
            .filter_map(|node| match node {
                Node::File {
                    path,
                    old_path,
                    kind,
                    ..
                } => Some(format!("{kind:?} {old_path:?} {path}")),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let mut driver = new_driver(repo.path());
    let range = |driver: &mut TestDriver, app: &mut App| {
        driver.press(app, key('r'));
        type_message(driver, app, "HEAD~1..HEAD");
        driver.press(app, key_code(KeyCode::Enter));
    };

    // A bare `-M`, which `:allow-empty t` makes an answer rather than an
    // unset: git's own 50%, which this move clears.
    let mut app = new_app(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key_code(KeyCode::Enter));
    range(&mut driver, &mut app);
    assert_eq!(
        rows(&app),
        vec!["Renamed Some(\"original.txt\") moved.txt".to_string()],
        "one row, naming both paths"
    );

    // `-M95`: too strict for this move, so it is a delete and an add.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('M'));
    type_message(&mut driver, &mut app, "95");
    driver.press(&mut app, key_code(KeyCode::Enter));
    range(&mut driver, &mut app);
    assert_eq!(
        rows(&app),
        vec![
            "Added None moved.txt".to_string(),
            "Deleted None original.txt".to_string(),
        ],
        "the threshold reached the read"
    );
}

/// `:allow-empty t`, which magit gives `-M` and `-C` alone: answering
/// their editor with nothing *sets* the bare argument rather than unsetting
/// the option. `-U` beside them is the ordinary rule - an empty answer
/// there means "no `-U`".
#[test]
fn an_empty_answer_sets_the_bare_switch_only_where_magit_allows_it() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('M'));
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert_eq!(
        switch_values(&app)
            .into_iter()
            .find(|(chord, _)| *chord == "-M"),
        Some(("-M", None)),
        "set, and carrying no value - which is git's own threshold"
    );
    assert!(
        switch_states(&app)
            .iter()
            .any(|(chord, on)| *chord == "-M" && *on)
    );

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('U'));
    clear_input(&mut driver, &mut app);
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        switch_states(&app)
            .iter()
            .any(|(chord, on)| *chord == "-U" && !*on),
        "and the ordinary rule is unchanged"
    );
}

/// `b s` and `b S`, `magit--branch-spinoff`: the unpushed commits move to
/// a new branch and the source goes back to its merge base with the
/// upstream. The two rows differ in one thing - where you end up.
///
/// What each does to the refs is asserted against real git in
/// `wagit-git/tests/spinoff_usecases.rs`; this is about the rows being
/// wired, and about the message the dirty-worktree case produces, which
/// only the session can show.
#[test]
fn the_spin_rows_move_the_unpushed_work_to_a_new_branch() {
    let with_unpushed_work = || {
        let repo = init_repo();
        let remote = add_bare_remote(repo.path());
        run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
        std::fs::write(repo.path().join("committed.txt"), "unpushed\n").unwrap();
        run(repo.path(), &["commit", "-q", "-am", "unpushed"]);
        (repo, remote)
    };
    let head_branch = |repo: &std::path::Path| {
        let out = std::process::Command::new("git")
            .args(["symbolic-ref", "--short", "HEAD"])
            .current_dir(repo)
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().to_string()
    };

    // `b s`: onto the new branch.
    let (repo, _remote) = with_unpushed_work();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('b'));
    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(head_branch(repo.path()), "feature");

    // `b S`: stay put.
    let (repo, _remote) = with_unpushed_work();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('b'));
    driver.press(&mut app, key('S'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(head_branch(repo.path()), "main");

    // And the case that reports itself: uncommitted changes promote a
    // spin-out into a spin-off, which is only visible in the message.
    let (repo, _remote) = with_unpushed_work();
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('b'));
    driver.press(&mut app, key('S'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(head_branch(repo.path()), "feature", "promoted");
    assert!(
        matches!(app.view().status, wagit_view::StatusLine::Message(text)
            if text == "Staying on HEAD due to uncommitted changes"),
        "magit's own message, which is the only sign it did so"
    );
}

/// `magit--branch-spinoff` refuses a name already taken with a
/// `user-error`, which raises the message and nothing else. wagit wrapped
/// it as `GitError::Command`, whose `Display` prefixes `git command
/// failed:` - and no git command failed, or ran. Same mis-wrapping the
/// cherry-move guards were written to avoid.
#[test]
fn spinning_off_onto_a_name_already_taken_says_so_without_blaming_git() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('b'));
    driver.press(&mut app, key('s'));
    type_message(&mut driver, &mut app, "feature");
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().status {
        wagit_view::StatusLine::Error(text) => assert_eq!(
            text, "Cannot spin off feature.  It already exists",
            "magit's own wording - two spaces after the stop, and \"spin \
             off\" even when the row was `S`"
        ),
        _ => panic!("expected magit's refusal in the status row"),
    }
}

// ---------------------------------------------------------------------
// The live/dim partition, pinned. Three prose claims about which rows run
// went stale in the same way (issue #11's failure mode): each was written
// when true, falsified by a later feature, and never revised, because
// nothing executable said otherwise. Keys were already enumerated; which
// of them *run* was not.
// ---------------------------------------------------------------------

/// `d`'s thirteen switches, partitioned. Named rather than counted, on
/// purpose: a count is the half a new feature invalidates in silence, and
/// this exact claim has now been wrong twice - "every diff switch is
/// dimmed" until `-U`/`-w`/`-b` landed, then "nine of thirteen are
/// dimmed" until `-M`/`-C`/`-s` did.
#[test]
fn the_diff_popup_partitions_its_switches_into_a_named_live_set() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_diff_transient();

    let switches = switch_rows(&app);
    let live: Vec<&str> = switches
        .iter()
        .filter(|(_, _, supported, _)| *supported)
        .map(|(chord, ..)| *chord)
        .collect();
    let dim: Vec<&str> = switches
        .iter()
        .filter(|(_, _, supported, _)| !*supported)
        .map(|(chord, ..)| *chord)
        .collect();

    assert_eq!(
        live,
        vec![
            "--", "-i", "-b", "-w", "-U", "-W", "-A", "-X", "-M", "-C", "-s", "=g"
        ],
        "the live set - update `diff_actions.rs`'s module doc \
         with it, not just this list"
    );
    assert_eq!(
        dim,
        vec!["-x"],
        "-x is the only permanent one: no external diff driver exists here. \
         `-A` is live (#109) - three of its four values are servable and \
         `patience` refuses by name, which is what the `diff.algorithm` \
         config path has done since #66"
    );
}

/// `-A`'s own value option (#109): `magit-diff-select-algorithm`'s four
/// settable answers, in its own order. Its fifth, `[u]nspecified`,
/// returns nil and unsets - which an empty line already does here, so it
/// is not offered as a candidate, exactly as for `-X`.
///
/// Magit's reader is a `magit-read-char-case`, one keystroke; wagit reads
/// it through the completing-picker `ValueReader` the `:choices` options
/// use. That is the divergence `-i` and `-X` already record - presentation
/// mechanics, not behaviour: which values are reachable, and what each one
/// does, matches magit exactly.
#[test]
fn the_diff_algorithm_option_offers_magits_four_names_and_takes_no_other() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_diff_transient();

    let value_of = |app: &App, chord: &str| {
        switch_values(app)
            .into_iter()
            .find(|(c, _)| *c == chord)
            .and_then(|(_, value)| value)
    };

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('A'));
    assert_eq!(
        candidate_list(&app),
        vec![
            "default".to_string(),
            "minimal".to_string(),
            "patience".to_string(),
            "histogram".to_string()
        ],
        "magit's own order - `default` stands in for git's `myers`, which \
         the chooser does not name"
    );

    type_message(&mut driver, &mut app, "bogus");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "an answer matching no candidate is refused - REQUIRE-MATCH is `t`"
    );

    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "histogram");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(value_of(&app, "-A"), Some("histogram".to_string()));

    // `:always-read t`, like `-X`: a second press re-reads rather than
    // unsetting, because this reader's own `[u]nspecified` is how it is
    // unset - otherwise a set row would have two routes to "unset" and
    // none to its siblings.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('A'));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "`:always-read t` re-reads rather than unsetting"
    );
    driver.press(&mut app, key_code(KeyCode::Esc));
    assert_eq!(value_of(&app, "-A"), Some("histogram".to_string()));
}

/// `-X`'s own value option (#73): `magit-diff-select-merges`' four
/// settable answers. Its fifth, `[u]nspecified`, returns nil and unsets -
/// which an empty line already does here, so it is not offered as a
/// candidate.
#[test]
fn the_diff_merges_option_offers_gits_four_names_and_takes_no_other() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_diff_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('X'));
    assert_eq!(
        candidate_list(&app),
        vec![
            "off".to_string(),
            "first-parent".to_string(),
            "combined".to_string(),
            "dense-combined".to_string()
        ],
        "magit's own four, in magit's own order"
    );

    type_message(&mut driver, &mut app, "sideways");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "a value git has no reading for is refused - REQUIRE-MATCH is `t` here"
    );

    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "first-parent");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(
        switch_values(&app)
            .into_iter()
            .find(|(chord, _)| *chord == "-X")
            .and_then(|(_, value)| value),
        Some("first-parent".to_string())
    );
}

/// **`-X` is the one infix here carrying transient's `:always-read t`**,
/// and that is a real behavioural difference rather than a detail: every
/// other value option unsets on a second press *without reading*
/// (`transient-infix-read`'s own rule), where this one re-reads.
///
/// It has to, because this reader's `[u]nspecified` answer is what unsets
/// the option - without the opt-out a set row would reach "unset" two
/// ways and its three sibling values none, short of clearing it first.
///
/// Pinned against `-i`, the neighbouring value option that does *not*
/// carry the flag: without that half the test would pass for an engine
/// that had simply stopped unsetting anything.
#[test]
fn always_read_makes_a_set_diff_merges_reopen_its_picker() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_diff_transient();

    let value_of = |app: &App, chord: &str| {
        switch_values(app)
            .into_iter()
            .find(|(c, _)| *c == chord)
            .and_then(|(_, v)| v)
    };

    // Set `-X`, then press its chord again.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('X'));
    type_message(&mut driver, &mut app, "combined");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(value_of(&app, "-X"), Some("combined".to_string()));

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('X'));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "`:always-read t` re-reads rather than unsetting"
    );
    // Esc abandons the read and leaves the option as it was, so the value
    // surviving is the second half of the claim: the press opened a
    // reader rather than clearing anything on its way.
    driver.press(&mut app, key_code(KeyCode::Esc));
    assert_eq!(
        value_of(&app, "-X"),
        Some("combined".to_string()),
        "the press opened a picker without unsetting what was there"
    );

    // `-i` is the control: no `:always-read`, so a second press unsets it
    // outright and opens nothing.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    type_message(&mut driver, &mut app, "all");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(value_of(&app, "-i"), Some("all".to_string()));

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    assert_eq!(
        value_of(&app, "-i"),
        None,
        "a value option without `:always-read` unsets on the second press"
    );
}

/// `-W` reaches the diff a buffer is actually built from (#72), which the
/// switch-list test above cannot show: a live-but-unwired switch would
/// still appear in that list. Asserted by *row count* rather than by the
/// argv, because a plain diff's hunks are computed in-process by gix +
/// imara-diff and never reach the `$` process buffer at all - so the only
/// observable effect is more context rows on screen.
///
/// **`d w` rather than `d u`, and that is not interchangeable**: `d u`/`d
/// s` are `DiffQuery::Snapshot*`, served from the status snapshot with no
/// second read at all (magit's own deliberate split, recorded at length in
/// this repo's notes), so *no* `DiffArgs` reaches them and this test would
/// pass against a completely unwired switch. `d w` is a real
/// `diff_worktree` read that takes the popup's arguments.
#[test]
fn the_function_context_switch_reaches_the_diff_a_buffer_is_built_from() {
    let repo = init_repo();
    let body = "\
alpha() {
    a = 1;
    b = 2;
    c = 3;
    d = 4;
    e = 5;
    f = 6;
    return a;
}
";
    std::fs::write(repo.path().join("f.txt"), body).unwrap();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);
    std::fs::write(repo.path().join("f.txt"), body.replace("d = 4;", "d = 40;")).unwrap();

    let rows_with = |app: &App| app.view().rows.len();

    let mut plain = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut plain, key('d'));
    driver.press(&mut plain, key('w'));
    let without = rows_with(&plain);

    let mut extended = new_app(repo.path());
    driver.press(&mut extended, key('d'));
    driver.press(&mut extended, key('-'));
    driver.press(&mut extended, key('W'));
    driver.press(&mut extended, key('w'));

    assert!(
        rows_with(&extended) > without,
        "-W should pull the rest of the function in: {without} rows without it, \
         {} with",
        rows_with(&extended)
    );
}

/// `-X` reaches the revision buffer `d c` opens (#73) - the switch-list
/// test above cannot show it, and neither can `diff_merges.rs`, which
/// drives `commit_detail` directly rather than through the popup. Without
/// this, dropping the field from `args_from` leaves the whole workspace
/// green (mutation-confirmed).
///
/// A **merge** commit, because that is the only kind the flag means
/// anything for: unset, its buffer carries no diff at all, which is git's
/// own rule and the state wagit was in before this ticket.
#[test]
fn the_diff_merges_switch_reaches_the_revision_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), "base\n").unwrap();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);
    run(repo.path(), &["checkout", "-q", "-b", "feature"]);
    std::fs::write(repo.path().join("g.txt"), "from feature\n").unwrap();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "feature work"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("h.txt"), "from main\n").unwrap();
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "main work"]);
    run(
        repo.path(),
        &["merge", "--no-ff", "-q", "-m", "the merge", "feature"],
    );

    let mut driver = new_driver(repo.path());

    let show_merge = |driver: &mut TestDriver, app: &mut App, set_switch: bool| {
        driver.press(app, key('d'));
        if set_switch {
            driver.press(app, key('-'));
            driver.press(app, key('X'));
            type_message(driver, app, "first-parent");
            driver.press(app, key_code(KeyCode::Enter));
        }
        driver.press(app, key('c'));
        type_message(driver, app, "HEAD");
        driver.press(app, key_code(KeyCode::Enter));
    };

    let mut plain = new_app(repo.path());
    show_merge(&mut driver, &mut plain, false);
    let without = plain.view().rows.len();

    let mut with = new_app(repo.path());
    show_merge(&mut driver, &mut with, true);

    assert!(
        with.view().rows.len() > without,
        "-X first-parent should give the merge a diff it otherwise has none of: \
         {without} rows without it, {} with",
        with.view().rows.len()
    );
}

/// `-i`'s own value option: `magit-diff-select-ignore-submodules`'s
/// `u`/`d`/`a` char-case reproduced as a REQUIRE-MATCH picker (#71) -
/// `=s --strategy=`'s own `:choices` shape, since wagit has no
/// one-keystroke value-setting mechanism of its own.
///
/// **This does not, and cannot, prove `ignore_submodules_from_str` maps
/// "dirty" to `Dirty` rather than `Untracked`** - tried by hand (swapping
/// the two arms) and confirmed: `switch_values` reads the raw string the
/// picker stored, which is "dirty" either way, and the two enum values
/// are behaviourally identical everywhere the filter can observe them
/// (see `IgnoreSubmodules`'s own doc comment). An equivalent mutant,
/// recorded here rather than chased with a test - there is no
/// observable difference to assert on.
#[test]
fn the_ignore_submodules_option_offers_gits_three_names_and_takes_no_other() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_diff_transient();

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    assert_eq!(
        candidate_list(&app),
        vec![
            "untracked".to_string(),
            "dirty".to_string(),
            "all".to_string()
        ],
        "magit's own list, in magit's own order"
    );

    type_message(&mut driver, &mut app, "everything");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "a name git has no ignore level for is refused, and the editor \
         stays open - REQUIRE-MATCH is `t` here"
    );

    clear_input(&mut driver, &mut app);
    type_message(&mut driver, &mut app, "dirty");
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert_eq!(
        switch_values(&app)
            .into_iter()
            .find(|(chord, _)| *chord == "-i")
            .and_then(|(_, value)| value),
        Some("dirty".to_string()),
        "not \"all\" - the two are not the same value even though they \
         currently filter identically"
    );
}

/// `D`, `magit-diff-refresh`. The enumeration **is** the assertion: this
/// popup had no row listing of any kind until `s` went live in it, so a
/// row changing sides here was invisible to the whole suite - the same
/// gap that let ten rows Magit does not show survive in the commit and
/// log popups (issue #10).
#[test]
fn the_diff_refresh_popup_partitions_its_rows_into_a_named_live_set() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");
    // A *plain* diff, so the `[Do]` group is listed at all - it carries
    // `:if-mode magit-diff-mode`, and a revision or a stash is a derived
    // mode that does not match it.
    app.open_diff_transient();
    driver.press(&mut app, key('w'));
    app.open_diff_refresh();

    let rows = action_rows(&app);
    let live: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| *enabled)
        .map(|(key, ..)| *key)
        .collect();
    let dim: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| !*enabled)
        .map(|(key, ..)| *key)
        .collect();

    assert_eq!(
        live,
        vec!["g", "s", "t", "F", "r", "f"],
        "refresh, set-defaults, hunk refinement, the file filter, and \
         the two `[Do]` rows a plain diff has a range for"
    );
    assert_eq!(
        dim,
        vec!["w", "T", "b"],
        "`w` writes `transient-values.el` and wagit writes no \
         configuration; `T` is `magit-diff-toggle-fontify-hunk`, and \
         syntect was removed on purpose; `b` locks a buffer to its \
         subject and wagit has one pane"
    );
}

/// `L`'s rows, partitioned. This one said "only `g` runs" while `L` and
/// `d` had been dispatching to the margin for some time.
#[test]
fn the_log_refresh_popup_partitions_its_rows_into_a_named_live_set() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    // `L` is a log-buffer binding, as magit's own
    // `magit-log-infix-arguments--show-p` gating makes it - so the buffer
    // has to be showing before the popup will open at all.
    app.open_log_menu();
    driver.press(&mut app, key('l'));
    app.open_log_refresh();

    let rows = action_rows(&app);
    let live: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| *enabled)
        .map(|(key, ..)| *key)
        .collect();
    let dim: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| !*enabled)
        .map(|(key, ..)| *key)
        .collect();

    assert_eq!(
        live,
        vec!["g", "s", "L", "l", "d", "x"],
        "refresh, set-defaults, and the whole of the margin group"
    );
    assert_eq!(
        dim,
        vec!["w", "b"],
        "`w` is `transient-save-and-exit`, which reaches \
         `transient-save-values` and writes `transient-values.el` - the \
         one row here wagit's no-configuration rule really does rule out, \
         where `s` beside it is session-scoped memory and landed with \
         `magit-log--get-value`'s cascade (#105); `b` locks a buffer to \
         its subject and wagit has one pane"
    );
}

/// `l`'s eighteen switches, partitioned. The module doc has counted these
/// three different ways as rows landed - a count, and so the same trap,
/// which is why the set is written out here where a change has to touch
/// it. It has now caught that drift four times.
#[test]
fn the_log_popup_partitions_its_switches_into_a_named_live_set() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log_menu();

    let switches = switch_rows(&app);
    let dim: Vec<&str> = switches
        .iter()
        .filter(|(_, _, supported, _)| !*supported)
        .map(|(chord, ..)| *chord)
        .collect();

    assert!(
        dim.is_empty(),
        "the dim set is empty now - `-h` left with #76, `-c` with #77, \
         `=S` with #85, `-p`/`-s` with #87 and `-L` with #78, and this \
         assertion is what said so each time. A switch appearing here \
         again means one went dim, which is a regression rather than a \
         count to update: {dim:?}"
    );
    assert_eq!(
        switches.len(),
        18,
        "and magit's own eighteen are all listed: {switches:?}"
    );
}

/// `l`'s action rows, partitioned - the third of the three claims. `u`
/// (`magit-log-related`) went live on 2026-08-30 and left the module doc
/// saying "eight of the ten".
#[test]
fn the_log_popup_partitions_its_rows_into_a_named_live_set() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log_menu();

    let dim: Vec<&str> = action_rows(&app)
        .iter()
        .filter(|(_, _, enabled)| !*enabled)
        .map(|(key, ..)| *key)
        .collect();

    assert_eq!(
        dim,
        Vec::<&str>::new(),
        "the log popup's last dim row, `s` shortlog, went live with #82"
    );
}

/// **A modified key is not the bare key inside a popup either.**
///
/// The dropped-modifier bug #123 fixed at the composition root (`to_key`
/// read only `ALT`, so `C-u` arrived as `u` and unstaged) had a sibling
/// one layer down: the transient engine matches on `key.code` alone, so a
/// ctrl or alt chord pressed in an open popup presses whatever row that
/// *character* is bound to. `d C-w` ran the `w` row; `P C-u` pushed to
/// the upstream.
///
/// Fixing only the boundary would have left the sentence the fix itself
/// added - "a dropped modifier is a different key wearing another one's
/// binding" - live one layer below where it was written.
///
/// No row or switch in any table is bound to a modified key, so the rule
/// is simply that a modified key matches nothing here. That is also what
/// #124 needs: `C-u` inside a transient has to be free to *arm* the
/// prefix argument rather than press a row.
#[test]
fn a_modified_key_presses_no_popup_row() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    for modified in [Key::ctrl(KeyCode::Char('w')), Key::alt(KeyCode::Char('w'))] {
        driver.press(&mut app, key('d'));
        assert_eq!(transient_title(&app), Some("Diff"), "the popup opened");

        driver.press(&mut app, modified);

        assert_eq!(
            transient_title(&app),
            Some("Diff"),
            "{modified:?} matched no row, so the popup is still showing"
        );
        assert!(
            !matches!(app.view().header, wagit_view::Header::Log { .. }),
            "{modified:?} must not have run `w` and opened the worktree diff"
        );
        driver.press(&mut app, key_code(KeyCode::Esc));
    }

    // The control: the *unmodified* key really does run that row, so the
    // assertions above are about the modifier and not about `w`.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { .. }),
        "a bare `w` opens the worktree diff"
    );
}

/// **A `Parent:` row is a commit at point**, so the commit popup offers
/// its targeted rows there and aims them at that parent.
///
/// Not in #151's acceptance criteria, which are about `RET` - but giving
/// `Node::RevisionField` the `VisitCommit` id is what makes
/// `ContextProvider::current_commit` answer for it, and that resolver
/// gates four things, not one: `visit()`, the commit popup's `has_target`
/// rows, the rebase popup's targeted rows, and `branch_or_commit_at_point`.
/// Two independent reviews measured the row set going 4 -> 11 here with
/// nothing asserting it.
///
/// It is parity-correct: `magit-commit-at-point` is `(magit-section-value-if
/// 'commit)` and a `Parent:` line *is* a `commit` section - and magit's
/// own commit transient carries no `:if` on these rows at all, listing
/// them always, so wagit offering them here moves toward magit rather
/// than away. `magit-reflog-mode`'s rows set the same precedent.
///
/// The row list is deliberately the same literal
/// `the_commit_popup_lists_every_row_magit_shows_and_no_others` asserts
/// from a `Node::Commit`: the claim is that these two rows are the same
/// kind of target, so a divergence in either direction should fail.
#[test]
fn the_commit_popup_treats_a_parent_row_as_the_commit_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let parent = (0..app.nodes().len())
        .find(|&i| {
            matches!(
                &app.nodes()[i],
                Node::RevisionField {
                    label: "Parent:",
                    ..
                }
            )
        })
        .expect("a Parent: row");
    app.select(parent);
    app.open_commit_transient();

    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(key, ..)| *key)
            .collect::<Vec<_>>(),
        vec!["c", "e", "a", "w", "f", "s", "A", "n", "W", "F", "S"],
        "the same rows a `Node::Commit` offers - both are `commit` sections"
    );
}

/// And the identity lines are *not* a commit at point, so the popup falls
/// back to the rows it offers with the cursor nowhere in particular.
///
/// The control for the test above: without it, `available_actions`
/// offering `VisitCommit` on the whole `Node::RevisionField` kind would
/// pass just as well if `current_commit` had stopped narrowing on
/// `section` and started answering for every header line.
#[test]
fn the_commit_popup_does_not_treat_an_identity_line_as_a_commit() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second commit"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, key_code(KeyCode::Enter));

    let author = (0..app.nodes().len())
        .find(|&i| {
            matches!(
                &app.nodes()[i],
                Node::RevisionField {
                    label: "Author:",
                    ..
                }
            )
        })
        .expect("an Author: row");
    app.select(author);
    app.open_commit_transient();

    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(key, ..)| *key)
            .collect::<Vec<_>>(),
        vec!["c", "e", "a", "w"],
        "no targeted rows: an identity line names no commit"
    );
}

// ---- `b k` over a region (#131) ----

/// Two branches whose rows are adjacent - the refs buffer lists local
/// branches by refname, so these sort above `main` and nothing of the
/// current branch comes between them.
fn two_deletable_branches() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["branch", "aa"]);
    run(repo.path(), &["branch", "ab"]);
    repo
}

/// **`b k` over a region deletes every branch it covers, after one
/// confirmation.**
///
/// `magit-branch-delete`'s reader (magit-branch.el:626) is
/// `(let ((branches (magit-region-values 'branch t))) (if (length> branches
/// 1) (magit-confirm t nil "Delete %d branches" nil branches) ...))`, and
/// its multi-branch arm runs one `git branch -d` for the whole set.
#[test]
fn deleting_a_region_of_branches_asks_once_and_deletes_them_all() {
    let repo = two_deletable_branches();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    let (top, bottom) = adjacent_local_branch_rows(&mut app);
    app.select(top.0);
    mark(&mut driver, &mut app);
    app.select(bottom.0);

    app.open_branch_transient();
    driver.press(&mut app, key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(prompt.contains("Delete 2 branches"), "{prompt:?}");
            assert!(prompt.contains(&top.1), "it names them: {prompt:?}");
            assert!(prompt.contains(&bottom.1), "it names them: {prompt:?}");
        }
        _ => panic!("expected one confirmation"),
    }
    driver.press(&mut app, key('y'));

    assert_eq!(branch_list(repo.path()), vec!["main"]);
}

/// **The checked-out branch is dropped from the set rather than refused.**
///
/// `(setq branches (delete (magit-get-current-branch) branches))` sits in
/// the multi-branch arm of the body, *after* the confirmation - so the
/// question names it and the command leaves it alone. #131's own criterion
/// called for a refusal; magit has none, and refusing would take the two
/// branches beside it down with the answer.
#[test]
fn a_region_covering_the_checked_out_branch_leaves_that_branch_alone() {
    let repo = init_repo();
    // These sort either side of `main`, so the span covers it.
    run(repo.path(), &["branch", "alpha"]);
    run(repo.path(), &["branch", "zulu"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    let rows: Vec<usize> = app
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            matches!(
                node,
                Node::Ref {
                    kind: wagit_view::node::RefKind::Local,
                    ..
                }
            )
            .then_some(i)
        })
        .collect();
    assert_eq!(rows.len(), 3, "alpha, main, zulu");
    app.select(rows[0]);
    mark(&mut driver, &mut app);
    app.select(rows[2]);

    app.open_branch_transient();
    driver.press(&mut app, key('k'));
    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(
                prompt.contains("main"),
                "the question still names it: {prompt:?}"
            )
        }
        _ => panic!("expected one confirmation"),
    }
    driver.press(&mut app, key('y'));

    assert_eq!(branch_list(repo.path()), vec!["main"]);
}

/// **Criterion 5.** A one-row region is not a region, so the picker opens
/// as it does with no mark.
#[test]
fn deleting_over_a_one_row_region_still_opens_the_picker() {
    let repo = two_deletable_branches();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    let (top, _) = adjacent_local_branch_rows(&mut app);
    app.select(top.0);
    mark(&mut driver, &mut app);

    app.open_branch_transient();
    driver.press(&mut app, key('k'));

    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input {
                candidates: Some(_),
                ..
            })
        ),
        "the picker, not a confirmation over a region of one"
    );
}

/// A region of *remote* branch rows leaves the picker to open.
///
/// magit's condition here is a bare `'branch`, which its remote-tracking
/// sections match too - and the body's **first** arm is then
/// `git push --delete`, plus a sentinel that cleans up the tracking refs
/// when the remote turns out not to have them. wagit ports none of that,
/// so taking the region branch would send `origin/main` to `git branch -d`,
/// which fails on a name the user never typed. Declining the shortcut is
/// the "exactly, or not at all" rule applied to one arm of one row.
#[test]
fn deleting_over_a_region_of_remote_branch_rows_still_opens_the_picker() {
    let repo = init_repo();
    let remote = add_bare_remote(repo.path());
    run(repo.path(), &["push", "-q", "origin", "main"]);
    run(repo.path(), &["push", "-q", "origin", "main:other"]);
    run(repo.path(), &["fetch", "-q", "origin"]);
    let _ = &remote;
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    let rows: Vec<usize> = app
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            matches!(
                node,
                Node::Ref {
                    kind: wagit_view::node::RefKind::Remote,
                    ..
                }
            )
            .then_some(i)
        })
        .collect();
    assert!(rows.len() >= 2, "two remote-tracking rows: {rows:?}");
    app.select(rows[0]);
    mark(&mut driver, &mut app);
    app.select(rows[1]);

    app.open_branch_transient();
    driver.press(&mut app, key('k'));

    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input {
                candidates: Some(_),
                ..
            })
        ),
        "the picker, not a `git branch -d origin/other`"
    );
}

/// **The unmerged escalation is a question, not a refusal** - and this is
/// the behaviour `b k` shipped without.
///
/// `magit-branch-delete`'s `cond-let` (magit-branch.el:634) removes the
/// merged branches from the set and, if any remain, asks
/// `"Delete unmerged branch %s"` / `"Delete %d unmerged branches"`. A `y`
/// sets `force`, so the whole set goes through `git branch -D`. wagit used
/// to hand the set to `git branch -d` and let git's own refusal reach the
/// status row, which is a different program's answer to a question magit
/// asks first.
#[test]
fn deleting_an_unmerged_branch_asks_before_forcing() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "unmerged"]);
    std::fs::write(repo.path().join("new.txt"), "work\n").unwrap();
    run(repo.path(), &["add", "new.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "unmerged work"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('k'));
    type_message(&mut driver, &mut app, "unmerged");
    driver.press(&mut app, key_code(KeyCode::Enter));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => assert!(
            prompt.contains("Delete unmerged branch unmerged"),
            "magit's singular wording: {prompt:?}"
        ),
        _ => panic!("expected the unmerged question"),
    }
    driver.press(&mut app, key('y'));

    assert_eq!(branch_list(repo.path()), vec!["main"], "forced through");
}

/// Declining leaves the unmerged branch and deletes the rest, which is
/// what `'noabort` plus `(cl-set-difference branches unmerged)` does: the
/// question is about forcing, not about the whole command.
#[test]
fn declining_the_unmerged_question_still_deletes_the_merged_ones() {
    let repo = init_repo();
    run(repo.path(), &["branch", "aa"]);
    run(repo.path(), &["checkout", "-q", "-b", "ab"]);
    std::fs::write(repo.path().join("new.txt"), "work\n").unwrap();
    run(repo.path(), &["add", "new.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "unmerged work"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));
    let (top, bottom) = adjacent_local_branch_rows(&mut app);
    assert_eq!((top.1.as_str(), bottom.1.as_str()), ("aa", "ab"));
    app.select(top.0);
    mark(&mut driver, &mut app);
    app.select(bottom.0);

    app.open_branch_transient();
    driver.press(&mut app, key('k'));
    // The set question first, then the unmerged one.
    driver.press(&mut app, key('y'));
    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => {
            assert!(prompt.contains("Delete unmerged branch ab"), "{prompt:?}")
        }
        _ => panic!("expected the unmerged question"),
    }
    driver.press(&mut app, key('n'));

    assert_eq!(branch_list(repo.path()), vec!["ab", "main"]);
}
