//! Popup behaviour: which rows each transient offers, what its switches
//! do, and what running a row does to the repository.
//!
//! These drive `App` and assert on `view().modal`, with no `wagit-render`
//! code involved - which is why they live here rather than in
//! `wagit-render/tests/modal.rs`, where they grew up alongside the few
//! tests that really do need the renderer.

mod support;

use support::{init_repo, run};
use wagit_app::App;
use wagit_app::{Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

/// A keypress, plus the part the event loop plays afterwards: a popup row
/// comes back as work to do, and something has to dispatch it and hand the
/// result back. A no-op when the key produced no work.
fn press(app: &mut App, repo: &std::path::Path, key: Key) {
    app.handle_key(key);
    while let Some((job, label)) = app.take_job() {
        let service: Box<dyn GitService> = Box::new(Repository::open(repo).expect("open repo"));
        let result = job(service.as_ref());
        app.job_finished(label, result);
    }
}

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

fn type_message(app: &mut App, message: &str) {
    for c in message.chars() {
        app.handle_key(key(c));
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
    app.open_commit_transient();
    press(&mut app, repo.path(), key('c')); // -> CommitInput
    type_message(&mut app, "second commit");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    app.open_commit_transient();
    press(&mut app, repo.path(), key('e'));

    assert!(app.view().modal.is_none());
    assert_eq!(log_summaries(repo.path()), vec!["initial commit"]);
}

#[test]
fn escape_cancels_the_commit_transient_without_running_anything() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_commit_transient();
    press(&mut app, repo.path(), key_code(KeyCode::Esc));

    assert!(app.view().modal.is_none());
}

#[test]
fn commit_transient_on_a_commit_row_exposes_edit_columns_and_alter_works() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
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
    press(&mut app, repo.path(), key('A'));
    type_message(&mut app, "altered message");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('a'));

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
    app.open_stash_transient();
    press(&mut app, repo.path(), key('a'));
    assert!(
        app.view().modal.is_some(),
        "an unbound key shouldn't dismiss the popup"
    );

    press(&mut app, repo.path(), key_code(KeyCode::Esc));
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

    press(&mut app, repo.path(), key('B'));
    press(&mut app, repo.path(), key('r'));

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

    // `t`: shared at toplevel.
    press(&mut app, repo.path(), key('i'));
    press(&mut app, repo.path(), key('t'));
    for c in "/junk.log".chars() {
        press(&mut app, repo.path(), key(c));
    }
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('i'));
    press(&mut app, repo.path(), key('p'));
    for c in "*.tmp".chars() {
        press(&mut app, repo.path(), key(c));
    }
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

    // Onto the untracked row, which is what you usually want to ignore.
    for _ in 0..10 {
        if matches!(
            app.focused_node(),
            Some(wagit_view::node::Node::File { path, .. }) if path == "junk.log"
        ) {
            break;
        }
        press(&mut app, repo.path(), key('n'));
    }

    press(&mut app, repo.path(), key('i'));
    press(&mut app, repo.path(), key('t'));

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

/// Typing a value option's chord opens an editor prefilled with what it
/// already holds, and the answer replaces it.
#[test]
fn typing_the_limit_options_chord_edits_its_value() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_log_menu();

    press(&mut app, repo.path(), key('-'));
    press(&mut app, repo.path(), key('n'));
    press(&mut app, repo.path(), key_code(KeyCode::Backspace));
    press(&mut app, repo.path(), key_code(KeyCode::Backspace));
    press(&mut app, repo.path(), key_code(KeyCode::Backspace));
    press(&mut app, repo.path(), key('5'));
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

    app.open_log_menu();
    assert!(transient_title(&app) == Some("Log"));
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "l" && help.contains("current") && *enabled)
    );
    assert!(
        rows.iter()
            .any(|(key, help, enabled)| *key == "o" && help.contains("other") && !*enabled)
    );

    press(&mut app, repo.path(), key('l'));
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
    app.open_push_transient();
    press(&mut app, repo.path(), key('p'));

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
    app.open_push_transient();
    press(&mut app, repo.path(), key('u'));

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
    app.open_push_transient();
    press(&mut app, repo.path(), key('e'));
    type_message(&mut app, "origin HEAD:refs/heads/feature");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    app.open_push_transient();

    assert!(switch_states(&app).contains(&("-f", false)));

    press(&mut app, repo.path(), key('-'));
    press(&mut app, repo.path(), key('f'));
    assert!(switch_states(&app).contains(&("-f", true)));

    press(&mut app, repo.path(), key_code(KeyCode::Esc));
    assert!(app.view().modal.is_none());
}

#[test]
fn branch_transient_b_prompts_for_a_target_and_checks_it_out() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);

    let mut app = new_app(repo.path());
    app.open_branch_transient();
    press(&mut app, repo.path(), key('b'));
    type_message(&mut app, "feature");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), "feature");
}

#[test]
fn branch_transient_c_prompts_for_a_name_and_creates_and_checks_it_out() {
    let repo = init_repo();

    let mut app = new_app(repo.path());
    app.open_branch_transient();
    press(&mut app, repo.path(), key('c'));
    type_message(&mut app, "new-feature");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), "new-feature");
}

#[test]
fn pressing_branch_in_the_dispatch_popup_opens_the_branch_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_help();

    press(&mut app, repo.path(), key('b'));

    assert!(transient_title(&app) == Some("Branch"));
}

#[test]
fn pressing_diff_in_the_dispatch_popup_opens_the_diff_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_help();

    press(&mut app, repo.path(), key('d'));

    assert!(transient_title(&app) == Some("Diff"));
}

#[test]
fn help_modal_is_a_real_magit_dispatch_popup_with_unimplemented_rows_marked() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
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
    app.open_help();

    press(&mut app, repo.path(), key('c'));

    assert!(transient_title(&app) == Some("Commit"));
}

#[test]
fn pressing_an_unimplemented_dispatch_row_does_nothing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_help();

    // `E` (Ediff) - permanently out, needs Emacs. Was `B` (Bisect), which
    // is a shipped feature the table failed to route; see #9.
    press(&mut app, repo.path(), key('E'));

    assert!(transient_title(&app) == Some("Transient and dwim commands"));

    press(&mut app, repo.path(), key_code(KeyCode::Esc));
    assert!(app.view().modal.is_none());
}

#[test]
fn commit_transient_grouped_view_has_the_four_named_columns() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_commit_transient();

    let titles = group_titles(&app);
    assert_eq!(titles, vec!["Create", "Edit HEAD"]); // "Edit"/"Edit and rebase" need a commit target
}

#[test]
fn push_transient_names_the_current_branch_in_its_group_header() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "feature-x"]);
    let mut app = new_app(repo.path());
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
    app.open_stash_transient();
    assert!(switch_states(&app).contains(&("-u", false)));

    press(&mut app, repo.path(), key('-'));
    press(&mut app, repo.path(), key('u'));
    assert!(
        switch_states(&app).contains(&("-u", true)),
        "the switch now toggles"
    );

    press(&mut app, repo.path(), key('z'));
    type_message(&mut app, "with untracked");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('k'));
    press(&mut app, repo.path(), key('n'));

    assert!(app.view().modal.is_none());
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
    app.open_commit_transient();
    press(&mut app, repo.path(), key('c')); // Commit
    press(&mut app, repo.path(), key_code(KeyCode::Enter)); // ... with nothing staged: git refuses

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
    press(&mut app, repo.path(), key_code(KeyCode::Down));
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
        vec!["p", "u", "e", "a", "m", "C"],
        "every Fetch-from row works, `m` submodules - which is \
         `magit-fetch-modules` invoked without a prefix argument, the same \
         command the submodule popup's own `f` runs - and `C`, which opens \
         magit-branch-configure directly on the checked-out branch"
    );

    let dimmed: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| !*enabled)
        .map(|(key, ..)| *key)
        .collect();
    assert_eq!(
        dimmed,
        vec!["o", "r"],
        "and Magit's remaining rows are listed, dimmed, in place"
    );
}

#[test]
fn the_pull_popup_matches_magits_own_layout_and_names_the_branch() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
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
        vec!["p", "u", "e", "f", "F", "r", "C"],
        "the pull rows, the popup's own fetch rows, and its two Configure \
         rows - `r` cycles branch.<name>.rebase on the checked-out branch, \
         `C` opens magit-branch-configure directly on it"
    );

    let dimmed: Vec<&str> = rows
        .iter()
        .filter(|(_, _, enabled)| !*enabled)
        .map(|(key, ..)| *key)
        .collect();
    assert_eq!(dimmed, vec!["o", "s", "m"]);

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

    press(&mut app, repo.path(), key('f'));
    assert_eq!(transient_title(&app), Some("Fetch"));
}

/// `{}` is substituted into group titles from the popup's subject, but not
/// into row help - so no action row may carry one, or the placeholder shows
/// up on screen unfilled.
#[test]
fn no_action_row_leaks_an_unsubstituted_subject_placeholder() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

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
    app.open_merge_transient();

    assert_eq!(transient_title(&app), Some("Merge"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, ..)| *chord)
            .collect::<Vec<_>>(),
        vec!["-f", "-n"]
    );

    let rows = action_rows(&app);
    let live: Vec<&str> = rows
        .iter()
        .filter(|(_, _, on)| *on)
        .map(|(k, ..)| *k)
        .collect();
    assert_eq!(
        live,
        vec!["m", "n", "s"],
        "merge, merge-without-committing, squash"
    );

    let dimmed: Vec<&str> = rows
        .iter()
        .filter(|(_, _, on)| !*on)
        .map(|(k, ..)| *k)
        .collect();
    assert_eq!(
        dimmed,
        vec!["e", "a", "p", "d"],
        "Magit's remaining rows, in place"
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
    press(&mut app, repo.path(), key('m'));
    press(&mut app, repo.path(), key('a'));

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

    app.open_help();
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "m" && help == "Merge" && *on)
    );

    press(&mut app, repo.path(), key('m'));
    assert_eq!(transient_title(&app), Some("Merge"));
}

/// `k` and `m` were dimmed placeholders; both are live now, and `m`'s field
/// opens on the existing name the way Magit's rename prompt does.
#[test]
fn the_branch_popup_can_delete_and_rename() {
    let repo = init_repo();
    run(repo.path(), &["branch", "doomed"]);
    let mut app = new_app(repo.path());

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
    press(&mut app, repo.path(), key('m'));
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => assert_eq!(typed, "main"),
        _ => panic!("expected a prefilled input step"),
    }
    type_message(&mut app, "-renamed");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert_eq!(current_branch(repo.path()), "main-renamed");

    // Delete picks from the branch list.
    app.open_branch_transient();
    press(&mut app, repo.path(), key('k'));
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
    type_message(&mut app, "doomed");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

/// git refuses to delete unmerged work, and that refusal now has somewhere
/// to be seen: the status row, not a modal.
#[test]
fn refusing_to_delete_unmerged_work_reports_in_the_status_row() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "unmerged"]);
    std::fs::write(repo.path().join("new.txt"), "work\n").unwrap();
    run(repo.path(), &["add", "new.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "unmerged work"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());
    app.open_branch_transient();
    press(&mut app, repo.path(), key('k'));
    type_message(&mut app, "unmerged");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    match app.view().status {
        wagit_view::StatusLine::Error(text) => {
            assert!(text.contains("not fully merged"), "{text:?}")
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
    assert!(
        !app.nodes().iter().any(|n| matches!(n, Node::File { .. })),
        "clean to start with"
    );

    press(&mut app, repo.path(), key('m'));
    press(&mut app, repo.path(), key('m'));
    type_message(&mut app, "other");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    assert!(
        !headings(&app).iter().any(|h| h.starts_with("Merging")),
        "not merging yet"
    );

    press(&mut app, repo.path(), key('m'));
    press(&mut app, repo.path(), key('m'));
    type_message(&mut app, "other");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    let shown = headings(&app);
    assert!(shown.iter().any(|h| h == "Merging other (1)"), "{shown:?}");
    assert_eq!(
        shown.first().map(String::as_str),
        Some("Merging other (1)"),
        "and it comes first"
    );

    // Abort, and it stops being reported.
    press(&mut app, repo.path(), key('m'));
    press(&mut app, repo.path(), key('a'));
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

    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .expect("the conflicted file");
    app.select(file);
    press(&mut app, repo.path(), key('k'));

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

    press(&mut app, repo.path(), key('t'));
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
    let file = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::File { path, .. } if path == "committed.txt"))
        .expect("the conflicted file");
    app.select(file);
    press(&mut app, repo.path(), key('k'));

    press(&mut app, repo.path(), key('z'));
    assert!(app.view().modal.is_some(), "still asking");

    press(&mut app, repo.path(), key_code(KeyCode::Esc));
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
    press(&mut app, repo.path(), key('k'));

    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => assert!(prompt.contains("Keep ours"), "{prompt:?}"),
        _ => panic!("expected a confirmation naming the side"),
    }
    press(&mut app, repo.path(), key('y'));

    let text = std::fs::read_to_string(repo.path().join("committed.txt")).unwrap();
    assert_eq!(text, "line1\nOURS\nline3\n", "our version, markers gone");
}

/// On a marker line there is no current side, so magit asks - in these
/// words, and offering the base as well.
#[test]
fn discard_on_a_conflict_marker_asks_which_side_including_the_base() {
    let repo = conflicted();
    let mut app = new_app(repo.path());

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
    press(&mut app, repo.path(), key('k'));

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

    press(&mut app, repo.path(), key('t'));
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
    press(&mut app, repo.path(), key('k'));
    press(&mut app, repo.path(), key('y'));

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

    press(&mut app, repo.path(), key('P')); // push popup
    press(&mut app, repo.path(), key('p')); // ...to the configured remote, which fails
    assert!(matches!(
        app.view().status,
        wagit_view::StatusLine::Error(_)
    ));

    // A later keypress clears the status row - the failure is gone from there.
    press(&mut app, repo.path(), key_code(KeyCode::Down));
    assert!(matches!(app.view().status, wagit_view::StatusLine::Hints));

    press(&mut app, repo.path(), key('$'));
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
        matches!(app.handle_key(key('q')), wagit_app::Flow::Continue),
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
    press(&mut app, repo.path(), key('z')); // stash popup
    press(&mut app, repo.path(), key('z')); // both
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    press(&mut app, repo.path(), key('$'));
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

    press(&mut app, repo.path(), key_code(KeyCode::Tab));
    assert_eq!(
        app.nodes()
            .iter()
            .filter(|n| matches!(n, Node::Output { .. }))
            .count(),
        0,
        "folded away"
    );

    press(&mut app, repo.path(), key_code(KeyCode::Tab));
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

    // With no stash under point, neither is offered at all.
    app.open_stash_transient();
    let rows = action_rows(&app);
    assert!(
        !rows.iter().any(|(k, ..)| *k == "b" || *k == "B"),
        "nothing to transform: {rows:?}"
    );

    // Make one, then stand on it.
    press(&mut app, repo.path(), key('z'));
    press(&mut app, repo.path(), key('z'));
    type_message(&mut app, "wip");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
            press(&mut app, repo.path(), key_code(KeyCode::Tab));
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

    press(&mut app, repo.path(), key('b'));
    type_message(&mut app, "from-stash");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

    std::fs::write(repo.path().join("committed.txt"), "line1\nFIRST\nline3\n").unwrap();
    app.open_stash_transient();
    press(&mut app, repo.path(), key('z'));
    press(&mut app, repo.path(), key('z'));
    type_message(&mut app, "first");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    std::fs::write(repo.path().join("committed.txt"), "line1\nSECOND\nline3\n").unwrap();
    app.open_stash_transient();
    press(&mut app, repo.path(), key('z'));
    press(&mut app, repo.path(), key('z'));
    type_message(&mut app, "second");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
        press(&mut app, repo.path(), key_code(KeyCode::Tab));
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

    press(&mut app, repo.path(), key('f'));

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

/// `X`. Magit's reset popup, with the one row that needs machinery wagit
/// hasn't got left dimmed in place.
#[test]
fn the_reset_popup_matches_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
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
        vec!["b", "f", "m", "s", "h", "k", "i"],
        "the five plain resets, plus moving a branch and checking out a file"
    );

    let dimmed: Vec<&str> = rows
        .iter()
        .filter(|(_, _, on)| !*on)
        .map(|(k, ..)| *k)
        .collect();
    assert_eq!(
        dimmed,
        vec!["w"],
        "and the one that needs machinery wagit hasn't got"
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
    press(&mut app, repo.path(), key('X'));
    press(&mut app, repo.path(), key('h')); // hard
    type_message(&mut app, "HEAD~1");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

/// `?` lists Reset; it used to be a dead row.
#[test]
fn the_dispatch_popup_reaches_reset() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_help();
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "X" && help == "Reset" && *on)
    );

    press(&mut app, repo.path(), key('X'));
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
    app.open_push_transient();

    press(&mut app, repo.path(), key('T'));
    assert!(input_prompt(&app).contains("tag"), "{}", input_prompt(&app));
    assert_eq!(
        candidate_list(&app),
        vec!["v1.0".to_string()],
        "the repo's own tags"
    );

    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert!(
        input_prompt(&app).contains("remote"),
        "the second step asks where to send it"
    );
    assert_eq!(candidate_list(&app), vec!["origin".to_string()]);

    press(&mut app, repo.path(), key_code(KeyCode::Enter));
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
    press(&mut app, repo.path(), key('X'));
    press(&mut app, repo.path(), key('b'));
    assert!(
        input_prompt(&app).contains("branch"),
        "{}",
        input_prompt(&app)
    );
    assert!(candidate_list(&app).contains(&"feature".to_string()));

    type_message(&mut app, "feature");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert!(
        input_prompt(&app).starts_with("Reset it to"),
        "{}",
        input_prompt(&app)
    );

    type_message(&mut app, "main");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('X'));
    press(&mut app, repo.path(), key('f'));
    assert!(
        input_prompt(&app).contains("revision"),
        "{}",
        input_prompt(&app)
    );

    type_message(&mut app, "HEAD~2");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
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

    type_message(&mut app, "committed.txt");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('b'));
    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "x" && help == "reset" && *on)
    );

    press(&mut app, repo.path(), key('x'));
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

    press(&mut app, repo.path(), key('Z'));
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
    let dir = repo.path().join("wt-new");

    press(&mut app, repo.path(), key('Z'));
    press(&mut app, repo.path(), key('b'));
    type_message(&mut app, "topic");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    // The directory step opens prefilled with magit's sibling default, so
    // clear it before typing a path inside the temp dir - a test must not
    // create a worktree next to the tempdir and leave it there.
    for _ in 0..400 {
        press(&mut app, repo.path(), key_code(KeyCode::Backspace));
    }
    type_message(&mut app, dir.to_str().expect("utf-8"));
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(dir.join("committed.txt").exists(), "the worktree exists");
    assert_eq!(
        app.take_reopen(),
        Some(dir.clone()),
        "and the session was handed it to visit"
    );
    assert!(app.take_reopen().is_none(), "taken once only");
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

    press(&mut app, repo.path(), key('Z'));
    press(&mut app, repo.path(), key('g'));
    // The picker offers only the *other* worktree: visiting the one you
    // are standing in is a no-op, so magit deletes it from the candidates.
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    let handed = app.take_reopen().expect("a worktree to visit");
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
    press(&mut app, repo.path(), key('Z'));
    press(&mut app, repo.path(), key('k'));
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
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
    press(&mut app, repo.path(), key('Z'));
    press(&mut app, repo.path(), key('k'));
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    match modal_of(&app) {
        ModalView::Confirm { prompt } => assert!(
            prompt.contains("despite uncommitted changes"),
            "magit's own wording: {prompt}"
        ),
        _ => panic!("expected a confirmation"),
    }

    // Answering y removes it.
    press(&mut app, repo.path(), key('y'));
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

    press(&mut app, repo.path(), key('Z'));
    press(&mut app, repo.path(), key('b'));
    type_message(&mut app, "feat/x");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    app.open_help();

    press(&mut app, repo.path(), key('Z'));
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
    press(&mut app, repo.path(), key('j'));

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
    press(&mut app, repo.path(), key('j'));
    press(&mut app, repo.path(), key('u'));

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
    press(&mut app, repo.path(), key('j'));

    press(&mut app, repo.path(), key('p'));
    assert!(
        app.view().modal.is_some(),
        "`p` alone completes no row, so the popup is still up"
    );

    press(&mut app, repo.path(), key('u'));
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
    press(&mut app, repo.path(), key('j'));

    assert!(
        action_rows(&app)
            .iter()
            .any(|(k, help, on)| *k == "z" && help == "Stashes" && !*on),
        "no stashes, so the row is listed and dim"
    );
    press(&mut app, repo.path(), key('z'));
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
    press(&mut app, repo.path(), key('j'));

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

/// `magit-status-jump` is bound in `magit-status-mode-map` alone; the log
/// buffer's `j` is a different command wagit doesn't have.
#[test]
fn j_opens_nothing_outside_the_status_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('l'));
    press(&mut app, repo.path(), key('l'));

    press(&mut app, repo.path(), key('j'));
    assert!(app.view().modal.is_none());
}

/// The dispatch popup's `j` is mode-gated in Magit: `magit-status-jump` in
/// the status buffer, `magit-status-quick` anywhere else. And `H`, which
/// wagit omitted entirely, is listed dimmed in its own position.
#[test]
fn the_dispatch_popup_gates_its_j_row_on_the_buffer_and_lists_section_info() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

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

    press(&mut app, repo.path(), key('j'));
    assert_eq!(transient_title(&app), Some("Jump to section"));
}

/// In the log buffer the same key shows Magit's other row instead, dimmed:
/// `magit-status-quick` is not something wagit implements.
#[test]
fn the_dispatch_popups_j_row_reads_display_status_outside_the_status_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('l'));
    press(&mut app, repo.path(), key('l'));

    app.open_help();
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "j" && help == "Display status" && !*on)
    );
    assert!(!rows.iter().any(|(_, help, _)| help == "Jump to section"));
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

    press(&mut app, clone.path(), key('j'));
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

    press(&mut app, clone.path(), key('f'));
    press(&mut app, clone.path(), key('u'));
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
    assert_eq!(
        app.view().margin.map(|m| (m.style, m.author_width)),
        Some((MarginStyle::Abbreviated, 18)),
        "magit-status-margin, as the reference configuration sets it"
    );

    press(&mut app, repo.path(), key('l'));
    press(&mut app, repo.path(), key('l'));
    assert_eq!(
        app.view().margin.map(|m| (m.style, m.author_width)),
        Some((MarginStyle::Age, 18)),
        "magit-log-margin's own default, which that config does not touch"
    );

    // The process buffer lists commands, not commits.
    press(&mut app, repo.path(), key('$'));
    assert_eq!(app.view().margin, None);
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
/// Four of the five switches are dimmed: `--annotate`/`--edit` open an
/// editor wagit cannot host, and `--sign`/`--local-user=` want a gpg
/// passphrase on the same terminal.
#[test]
fn the_tag_popup_is_magits_rows_with_the_editor_switches_dimmed() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    press(&mut app, repo.path(), key('t'));
    assert_eq!(transient_title(&app), Some("Tag"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, label, supported, _)| (*chord, label.as_str(), *supported))
            .collect::<Vec<_>>(),
        vec![
            ("-f", "Force", true),
            ("-e", "Edit message", false),
            ("-a", "Annotate", false),
            ("-s", "Sign", false),
            ("-u", "Sign as", false),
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
            ("r", "release", false),
            ("k", "delete", true),
            ("p", "prune", false),
        ]
    );
}

/// `t t` reads a name and then a revision, in that order - magit's
/// "Create tag" followed by "Place tag on".
#[test]
fn creating_a_tag_asks_for_a_name_then_a_revision() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    press(&mut app, repo.path(), key('t'));
    press(&mut app, repo.path(), key('t'));
    type_message(&mut app, "v1.0");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    type_message(&mut app, "main");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('t'));
    press(&mut app, repo.path(), key('-'));
    press(&mut app, repo.path(), key('f'));
    press(&mut app, repo.path(), key('t'));
    type_message(&mut app, "v1.0");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    type_message(&mut app, "HEAD");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

/// `t k` deletes without a confirmation, as magit does for a single tag -
/// its own prompt is only for a region marking several, and wagit has no
/// region.
#[test]
fn deleting_a_tag_goes_straight_through() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1.0"]);
    run(repo.path(), &["tag", "v2.0"]);

    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('t'));
    press(&mut app, repo.path(), key('k'));
    type_message(&mut app, "v1.0");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(tag_list(repo.path()), vec!["v2.0"]);
}

/// `t` reaches the tag popup from the dispatch popup too, as
/// `magit-dispatch` lists it.
#[test]
fn pressing_tag_in_the_dispatch_popup_opens_the_tag_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_help();

    press(&mut app, repo.path(), key('t'));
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
    press(&mut app, repo.path(), key('M'));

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
            ("P", "Prune stale refspecs", false),
            ("d u", "Update default branch", false),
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

    press(&mut app, repo.path(), key('M'));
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
    press(&mut app, repo.path(), key('M'));
    press(&mut app, repo.path(), key('a'));
    type_message(&mut app, "upstream");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    type_message(&mut app, elsewhere.path().to_str().unwrap());
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(remote_list(repo.path()), vec!["upstream"]);
}

#[test]
fn renaming_and_removing_a_remote_both_work() {
    let repo = init_repo();
    let _remote = add_bare_remote(repo.path());

    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('M'));
    press(&mut app, repo.path(), key('r'));
    type_message(&mut app, "origin");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    type_message(&mut app, "upstream");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert_eq!(remote_list(repo.path()), vec!["upstream"]);

    press(&mut app, repo.path(), key('M'));
    press(&mut app, repo.path(), key('k'));
    type_message(&mut app, "upstream");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert!(remote_list(repo.path()).is_empty());
}

/// `d u` is written in Emacs' `kbd` notation, where the space *separates*
/// keys rather than being one - so it is reached by `d` then `u`, and the
/// space survives only in the label.
#[test]
fn a_spaced_key_is_typed_without_the_space() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('M'));

    press(&mut app, repo.path(), key('d'));
    assert!(app.view().modal.is_some(), "`d` alone completes nothing");
    press(&mut app, repo.path(), key('u'));
    assert!(
        app.view().modal.is_some(),
        "and `d u` resolves to an inapt row, which consumes the key"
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
    press(&mut app, repo.path(), key('M'));
    press(&mut app, repo.path(), key('a'));
    type_message(&mut app, "upstream");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    type_message(&mut app, elsewhere.path().to_str().unwrap());
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    press(&mut app, repo.path(), key('$'));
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
    press(&mut app, repo.path(), key('A'));

    assert_eq!(transient_title(&app), Some("Cherry-pick"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, label, supported, on)| (*chord, label.as_str(), *supported, *on))
            .collect::<Vec<_>>(),
        vec![
            ("-m", "Replay merge relative to parent", false, false),
            ("=s", "Strategy", false, false),
            ("-F", "Attempt fast-forward", true, true),
            ("-x", "Reference cherry in commit message", true, false),
            ("-e", "Edit commit messages", false, false),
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
    press(&mut app, repo.path(), key('A'));

    let on = |app: &App, chord: &str| {
        switch_states(app)
            .into_iter()
            .find(|(c, _)| *c == chord)
            .map(|(_, on)| on)
            .unwrap()
    };
    assert!(on(&app, "-F") && !on(&app, "-x"));

    press(&mut app, repo.path(), key('-'));
    press(&mut app, repo.path(), key('x'));
    assert!(on(&app, "-x") && !on(&app, "-F"), "-x cleared -F");

    press(&mut app, repo.path(), key('-'));
    press(&mut app, repo.path(), key('x'));
    assert!(
        !on(&app, "-x") && !on(&app, "-F"),
        "turning -x off frees -F rather than re-forcing it"
    );
}

/// A pick needs a commit at point: with the cursor on a section header
/// both Apply-here rows are dimmed, which is `has_target`.
#[test]
fn the_apply_rows_are_dimmed_without_a_commit_at_point() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.select(0); // the first section header, not a commit

    press(&mut app, repo.path(), key('A'));
    let rows = action_rows(&app);
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "A" && help == "Pick" && !*on)
    );
    assert!(
        rows.iter()
            .any(|(k, help, on)| *k == "a" && help == "Apply" && !*on)
    );
}

/// `V V` reverts the commit at point, creating a commit. `--no-edit` is
/// unconditional: magit defaults to `--edit` and hands the message to
/// Emacs, which wagit cannot do - so `-E` is the switch that starts on.
#[test]
fn the_revert_popup_starts_with_no_edit_on_and_reverts_the_commit_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["commit", "-q", "-am", "second"]);

    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('V'));
    assert_eq!(transient_title(&app), Some("Revert"));
    assert_eq!(
        switch_states(&app),
        vec![("-m", false), ("-e", false), ("-E", true), ("=s", false)],
        "-E starts on where magit starts -e on"
    );
    press(&mut app, repo.path(), key_code(KeyCode::Esc));

    // Point starts on the newest commit row.
    let commit_row = app
        .view()
        .rows
        .iter()
        .position(|n| matches!(n, Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);
    press(&mut app, repo.path(), key('V'));
    press(&mut app, repo.path(), key('V'));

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
    press(&mut app, repo.path(), key('A'));
    assert!(switch_rows(&app).is_empty(), "no arguments mid-sequence");
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, _)| (*k, help.as_str()))
            .collect::<Vec<_>>(),
        vec![("A", "Continue"), ("s", "Skip"), ("a", "Abort")]
    );
    press(&mut app, repo.path(), key_code(KeyCode::Esc));

    press(&mut app, repo.path(), key('V'));
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, _)| (*k, help.as_str()))
            .collect::<Vec<_>>(),
        vec![("V", "Continue"), ("s", "Skip"), ("a", "Abort")],
        "the same three rows, with revert's own Continue key"
    );

    // Abort puts the worktree back.
    press(&mut app, repo.path(), key('a'));
    assert!(!repo.path().join(".git/CHERRY_PICK_HEAD").exists());
}

/// `A` and `V` reach their popups from the dispatch popup too.
#[test]
fn apply_and_revert_open_from_the_dispatch_popup() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.open_help();
    press(&mut app, repo.path(), key('A'));
    assert_eq!(transient_title(&app), Some("Cherry-pick"));
    press(&mut app, repo.path(), key_code(KeyCode::Esc));

    app.open_help();
    press(&mut app, repo.path(), key('V'));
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
    press(&mut app, repo.path(), key('r'));

    assert_eq!(transient_title(&app), Some("Rebase"));
    assert_eq!(
        switch_rows(&app)
            .iter()
            .map(|(chord, label, supported, on)| (*chord, label.as_str(), *supported, *on))
            .collect::<Vec<_>>(),
        vec![
            ("-k", "Keep empty commits", true, false),
            ("-r", "Rebase merges", false, false),
            ("-u", "Update branches", true, false),
            ("-d", "Use author date as committer date", true, false),
            ("-t", "Use current time as author date", true, false),
            ("-a", "Autosquash", true, false),
            ("-A", "Autostash", true, true),
            ("-i", "Interactive", false, false),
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

/// The interactive rows are dimmed together: `i`/`m`/`w`/`k` are all
/// `magit-rebase-interactive` with a different todo pre-filled, and wagit
/// cannot host the editor any of them opens. `f` autosquash is the one that
/// survives, because accepting the generated todo list is the whole step.
#[test]
fn every_interactive_rebase_row_is_dimmed_except_autosquash() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('r'));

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
            rows.iter().any(|(k, h, on)| *k == key && h == help && !*on),
            "{key} should be listed and dim"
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
    press(&mut app, repo.path(), key('r'));
    press(&mut app, repo.path(), key('e'));
    type_message(&mut app, "base");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('r'));

    assert!(switch_rows(&app).is_empty(), "no arguments mid-rebase");
    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("r", "Continue", true),
            ("s", "Skip", true),
            ("e", "Edit", false),
            ("a", "Abort", true),
        ]
    );

    press(&mut app, repo.path(), key('a'));
    assert!(!repo.path().join(".git/rebase-merge").exists());
}

#[test]
fn pressing_rebase_in_the_dispatch_popup_opens_the_rebase_transient() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_help();

    press(&mut app, repo.path(), key('r'));
    assert_eq!(transient_title(&app), Some("Rebase"));
}

/// `magit-run`'s rows. Only `!` runs: `p` would be the same command as `!`
/// in a repository with one worktree root, `s`/`S` need a shell wagit has
/// no loop for, and the five `[Launch]` rows start GUI programs.
#[test]
fn the_run_popup_offers_only_the_git_subcommand_row() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    press(&mut app, repo.path(), key('!'));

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
            ("p", "in working directory", false),
            ("s", "in repository root", false),
            ("S", "in working directory", false),
            ("k", "gitk", false),
            ("a", "gitk --all", false),
            ("b", "gitk --branches", false),
            ("g", "git gui", false),
            ("m", "git mergetool --gui", false),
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

    press(&mut app, repo.path(), key('!'));
    press(&mut app, repo.path(), key('!'));
    type_message(&mut app, "tag v9.9");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(tag_list(repo.path()), vec!["v9.9"], "the command ran");

    press(&mut app, repo.path(), key('$'));
    assert!(
        app.view().rows.iter().any(|n| matches!(
            n,
            Node::Process { command, .. } if command.contains("tag v9.9")
        )),
        "and it is in the process buffer"
    );
}

/// A failed subcommand reports on the status row rather than a modal, as
/// every other git failure does.
#[test]
fn a_failed_run_reports_without_blocking() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    press(&mut app, repo.path(), key('!'));
    press(&mut app, repo.path(), key('!'));
    type_message(&mut app, "checkout does-not-exist");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    app.open_help();

    press(&mut app, repo.path(), key('!'));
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
    press(&mut app, repo.path(), key('M'));
    press(&mut app, repo.path(), key('s'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { typed: "", .. })),
        "remote.origin.pushurl is unset - `git remote add` only sets .url and .fetch"
    );
    for c in "https://example.com/repo.git".chars() {
        app.handle_key(key(c));
    }
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('s'));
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
    let get = || {
        std::process::Command::new("git")
            .args(["config", "--get", "remote.origin.tagOpt"])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    };

    press(&mut app, repo.path(), key('M'));
    assert_eq!(get(), "", "unset to start");

    press(&mut app, repo.path(), key('O'));
    assert_eq!(get(), "--no-tags", "unset -> the first choice");
    assert!(
        matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "no editor opens - the keypress is the whole answer"
    );
    assert_eq!(transient_title(&app), Some("Remote"), "stays open");

    press(&mut app, repo.path(), key('O'));
    assert_eq!(get(), "--tags", "first choice -> second");

    press(&mut app, repo.path(), key('O'));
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
    press(&mut app, repo.path(), key('M'));
    press(&mut app, repo.path(), key('C'));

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
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('M'));
    press(&mut app, repo.path(), key('C'));
    for _ in 0.."origin".len() {
        app.handle_key(key_code(KeyCode::Backspace));
    }
    type_message(&mut app, "upstream");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
    press(&mut app, repo.path(), key('O'));
    assert_eq!(get("upstream"), "--tags", "advanced the remote configured");
    assert_eq!(get("origin"), "", "not the branch's current remote");
}

/// The branch popup's own Configure columns, ported from `magit-branch`'s
/// layout: `r`/`p`/`R`/`P`/`u` now run, `d`/`B` stay dim (the editor wall,
/// and the wall shared with the remote popup's `d u`), and `C` now runs too.
#[test]
fn the_branch_popups_configure_rows_match_magits_layout() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.open_branch_transient();

    assert_eq!(
        action_rows(&app)
            .iter()
            .map(|(k, help, on)| (*k, help.as_str(), *on))
            .collect::<Vec<_>>(),
        vec![
            ("d", "description", false),
            ("u", "merge/remote", true),
            ("r", "branch.main.rebase", true),
            ("p", "branch.main.pushRemote", true),
            ("b", "branch/revision", true),
            ("l", "local branch", false),
            ("c", "new branch", true),
            ("s", "new spin-off", false),
            ("n", "new branch", false),
            ("S", "new spin-out", false),
            ("C", "configure...", true),
            ("m", "rename", true),
            ("x", "reset", true),
            ("k", "delete", true),
            ("R", "pull.rebase", true),
            ("P", "remote.pushDefault", true),
            ("B", "Update default branch", false),
        ]
    );
}

/// `r` is `branch.<name>.rebase`, a `magit--git-variable:choices` - same
/// cycle-and-wrap shape the remote popup's `O`/`h` already pin, checked
/// here for the branch-scoped, dynamically-substituted variant.
#[test]
fn a_branch_cycle_row_advances_through_its_fixed_choices_and_wraps_to_unset() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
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

    press(&mut app, repo.path(), key('r'));
    assert_eq!(get(), "true", "unset -> the first choice");
    assert_eq!(transient_title(&app), Some("Branch"), "stays open");

    press(&mut app, repo.path(), key('r'));
    assert_eq!(get(), "false", "first choice -> second");

    press(&mut app, repo.path(), key('r'));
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
    let get = |var: &str| {
        std::process::Command::new("git")
            .args(["config", "--get", var])
            .current_dir(repo.path())
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default()
    };

    app.open_branch_transient();
    press(&mut app, repo.path(), key('p'));
    assert_eq!(get("branch.main.pushRemote"), "origin");
    press(&mut app, repo.path(), key('P'));
    assert_eq!(get("remote.pushDefault"), "origin");

    press(&mut app, repo.path(), key('p'));
    assert_eq!(get("branch.main.pushRemote"), "upstream");
    press(&mut app, repo.path(), key('P'));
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
    app.open_branch_transient();
    press(&mut app, repo.path(), key('C'));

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

    app.open_branch_transient();
    press(&mut app, repo.path(), key('C'));
    assert!(
        matches!(
            app.view().modal,
            Some(ModalView::Input { typed: "main", .. })
        ),
        "prefilled with the checked-out branch"
    );
    for _ in 0.."main".len() {
        app.handle_key(key_code(KeyCode::Backspace));
    }
    type_message(&mut app, "feature");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

    press(&mut app, repo.path(), key('a'));
    press(&mut app, repo.path(), key('m'));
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

    app.open_branch_transient();
    press(&mut app, repo.path(), key('u'));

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

    app.open_branch_transient();
    press(&mut app, repo.path(), key('u'));
    type_message(&mut app, "feature");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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
/// sub-popup - proves `pending_upstream`'s own popup-kind flag, not just
/// the branch name, since the reopened popup has to be the *other* kind.
#[test]
fn picking_an_upstream_from_the_configure_popup_returns_there() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());

    app.open_branch_transient();
    press(&mut app, repo.path(), key('C'));
    press(&mut app, repo.path(), key_code(KeyCode::Enter));
    assert_eq!(transient_title(&app), Some("Configure branch"));

    press(&mut app, repo.path(), key('u'));
    type_message(&mut app, "feature");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

    app.open_branch_transient();
    press(&mut app, repo.path(), key('u'));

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
    let mut app = new_app(repo.path());

    app.open_branch_transient();
    press(&mut app, repo.path(), key('u'));
    type_message(&mut app, "does-not-exist");
    press(&mut app, repo.path(), key_code(KeyCode::Enter));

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

    app.open_fetch_transient();
    press(&mut app, repo.path(), key('C'));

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

/// The pull popup's own `r` cycles `branch.<name>.rebase` on the
/// checked-out branch directly - the identical row (and identical
/// mutation-tested algorithm) the branch popup's `r` runs, just reached
/// without a `Ctx` to carry the branch in.
#[test]
fn the_pull_popups_own_rebase_row_cycles_the_checked_out_branch() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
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
    press(&mut app, repo.path(), key('r'));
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
        app.open_help();

        // The row must be live on screen, not merely routable underneath.
        let rows = action_rows(&app);
        assert!(
            rows.iter()
                .any(|(key, _, enabled)| key.starts_with(k) && *enabled),
            "`{k}` still renders dimmed in the dispatch popup"
        );

        press(&mut app, repo.path(), key(k));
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

    app.open_log_menu();
    press(&mut app, repo.path(), key('l'));
    assert!(
        matches!(app.view().header, wagit_view::Header::Log { .. }),
        "precondition: the log buffer is showing"
    );

    app.open_help();
    press(&mut app, repo.path(), key('L'));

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
/// `dispatch_key`'s modal arm used to hardcode `Flow::Continue`.
#[test]
fn q_in_the_dispatch_popup_buries_and_can_end_the_session() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.open_log_menu();
    press(&mut app, repo.path(), key('l'));
    assert!(matches!(app.view().header, wagit_view::Header::Log { .. }));

    // `handle_key` raw rather than the `press` helper: this is the one
    // test that needs the `Flow` back, which `press` discards. Safe here
    // only because `bury` produces no job for `press` to drain - copy this
    // shape to a job-producing action and it would silently skip the job.
    app.open_help();
    assert!(matches!(
        app.handle_key(key('q')),
        wagit_app::Flow::Continue
    ));
    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "`q` from the log buried back to the status buffer"
    );

    app.open_help();
    assert!(
        matches!(app.handle_key(key('q')), wagit_app::Flow::Quit),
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

    // The one legitimate exception, and it is not a wagit shortfall: Magit
    // binds `j` twice and picks by mode. In the status buffer it is
    // `magit-status-jump` (wired, live); anywhere else it is
    // `magit-status-quick`, which displays *another repository's* status -
    // meaningless when a session is scoped to one repository and one
    // buffer. wagit's own `j` binding is the jump popup, i.e. the first row.
    const EXPECTED_DIM_DESPITE_A_BOUND_KEY: &[(&str, &str)] = &[("j", "Display status")];

    let repo = init_repo();
    for buffer in ["status", "log"] {
        let mut app = new_app(repo.path());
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

    // `d` then `w` - the diff popup's "Diff worktree" row opens a buffer.
    press(&mut app, repo.path(), key('d'));
    press(&mut app, repo.path(), key('w'));
    assert!(
        app.view().modal.is_none(),
        "precondition: the diff popup closed into a buffer"
    );

    app.open_help();
    press(&mut app, repo.path(), key('D'));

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
        app.open_help();
        // A multi-keystroke row is typed one key at a time, as the engine
        // holds a prefix; none of `?`'s own rows use one today, but typing
        // the whole string keeps this honest if one ever does.
        for ch in k.chars().filter(|c| !c.is_whitespace()) {
            press(&mut app, repo.path(), key(ch));
        }
        // Reaching here without a debug_assert panic from `unhandled` is
        // the assertion. The row may have opened a popup, swapped the
        // buffer or done nothing (a self-gating row like `L`/`D` outside
        // its buffer) - all fine, all routed.
        let _ = (&app, &help);
    }
}
