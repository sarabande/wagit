//! `T`, magit's `magit-notes`: the popup whose rows a notes-ref merge
//! swaps out, the sequencer shape again.

mod support;

use support::{init_repo, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

/// A keypress plus the part the event loop plays afterwards: a popup row
/// comes back as work to do, and something has to dispatch it and hand the
/// result back. A no-op when the key produced none.
fn press(app: &mut App, repo: &std::path::Path, key: Key) {
    app.handle_key(key);
    while let Some((job, label)) = app.take_job() {
        let service: Box<dyn GitService> = Box::new(Repository::open(repo).expect("open repo"));
        let result = job(service.as_ref());
        app.job_finished(label, result);
    }
}

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(c));
    }
}

fn rows(app: &App) -> Vec<(String, String, bool)> {
    match app.view().modal {
        Some(ModalView::Transient { groups, .. }) => groups
            .into_iter()
            .flat_map(|(group, rows)| {
                rows.into_iter().map(move |(key, label, enabled)| {
                    (group.clone(), key.to_string(), label, enabled)
                })
            })
            .map(|(group, key, _label, enabled)| (group, key, enabled))
            .collect(),
        _ => Vec::new(),
    }
}

fn switch_chords(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => {
            switches.iter().map(|s| s.chord.to_string()).collect()
        }
        _ => Vec::new(),
    }
}

fn note_on(repo: &std::path::Path, commit: &str) -> String {
    let out = std::process::Command::new("git")
        .args(["notes", "show", commit])
        .current_dir(repo)
        .output()
        .expect("git notes show");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Magit's rows: the two Configure groups always, then the idle Actions.
/// `T` Edit is the one dim row - `git notes edit` exists to open an
/// editor, and its whole content is what you would type there.
#[test]
fn the_notes_popup_lists_magits_rows_with_only_edit_dim() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('T'));

    assert_eq!(
        rows(&app),
        vec![
            (
                "Configure local settings".to_string(),
                "c".to_string(),
                true
            ),
            (
                "Configure local settings".to_string(),
                "d".to_string(),
                true
            ),
            (
                "Configure global settings".to_string(),
                "C".to_string(),
                true
            ),
            (
                "Configure global settings".to_string(),
                "D".to_string(),
                true
            ),
            ("Actions".to_string(), "T".to_string(), false),
            ("Actions".to_string(), "r".to_string(), true),
            ("Actions".to_string(), "m".to_string(), true),
            ("Actions".to_string(), "p".to_string(), true),
        ]
    );
    assert_eq!(
        switch_chords(&app),
        vec!["-n".to_string(), "-r".to_string(), "-s".to_string()],
        "`-s`'s key is its `:shortarg`, which a layout dump prints blank"
    );
}

/// `r` removes the note on a commit, through a picker for it.
#[test]
fn r_removes_a_note() {
    let repo = init_repo();
    run(repo.path(), &["notes", "add", "-m", "a note", "HEAD"]);
    assert_eq!(note_on(repo.path(), "HEAD"), "a note");

    let mut app = new_app(repo.path());
    app.handle_key(key('T'));
    app.handle_key(key('r'));
    type_text(&mut app, "main");
    press(&mut app, repo.path(), Key::new(KeyCode::Enter));

    assert_eq!(note_on(repo.path(), "HEAD"), "");
}

/// `-r --ref=` puts the note on another ref, and `r` removes from that one -
/// the switch is shared by edit and remove, which is what its group
/// heading says.
#[test]
fn the_ref_switch_selects_which_notes_ref_is_touched() {
    let repo = init_repo();
    run(repo.path(), &["notes", "add", "-m", "default note", "HEAD"]);
    run(
        repo.path(),
        &["notes", "--ref=review", "add", "-m", "review note", "HEAD"],
    );

    let mut app = new_app(repo.path());
    app.handle_key(key('T'));
    app.handle_key(key('-'));
    app.handle_key(key('r'));
    type_text(&mut app, "review");
    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('r'));
    type_text(&mut app, "main");
    press(&mut app, repo.path(), Key::new(KeyCode::Enter));

    assert_eq!(
        note_on(repo.path(), "HEAD"),
        "default note",
        "the default ref is untouched"
    );
    let out = std::process::Command::new("git")
        .args(["notes", "--ref=review", "show", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("git notes show");
    assert!(!out.status.success(), "the review note is gone");
}

/// `p` prunes, and `-n` makes it a dry run - which magit follows by
/// *showing the process buffer*, that being where the report goes.
///
/// What git then removes is git's business (`prune` drops notes for
/// objects that no longer exist, so a plain reset leaves them); what wagit
/// decides is the argv, and where it leaves you.
#[test]
fn p_prunes_and_the_dry_run_switch_shows_the_process_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.handle_key(key('T'));
    app.handle_key(key('p'));
    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "a plain prune leaves you where you were"
    );

    app.handle_key(key('T'));
    app.handle_key(key('-'));
    app.handle_key(key('n'));
    app.handle_key(key('p'));
    assert!(
        matches!(
            app.view().header,
            wagit_view::Header::Log {
                subject: "Process log"
            }
        ),
        "a dry run shows the report"
    );

    let commands: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            wagit_view::node::Node::Process { command, .. } => Some(command.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        commands
            .iter()
            .filter(|c| c.starts_with("git notes"))
            .cloned()
            .collect::<Vec<_>>(),
        vec![
            "git notes prune".to_string(),
            "git notes prune --dry-run".to_string()
        ]
    );
}

/// `-s --strategy=` cycles a fixed set of values, as `transient-option`
/// with `:choices` does - and it is the merge row's argument.
#[test]
fn the_strategy_switch_cycles_magits_five_values() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('T'));

    let value = |app: &App| match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => switches
            .iter()
            .find(|s| s.chord == "-s")
            .and_then(|s| s.value.clone()),
        _ => None,
    };
    assert_eq!(value(&app), None);
    let mut seen = Vec::new();
    for _ in 0..5 {
        app.handle_key(key('-'));
        app.handle_key(key('s'));
        seen.push(value(&app));
    }
    assert_eq!(
        seen,
        ["manual", "ours", "theirs", "union", "cat_sort_uniq"]
            .iter()
            .map(|v| Some(v.to_string()))
            .collect::<Vec<_>>()
    );
    // Past the last it goes back to unset, as magit's cycling switches do.
    app.handle_key(key('-'));
    app.handle_key(key('s'));
    assert_eq!(value(&app), None);
}

/// A notes merge under way *replaces* the popup's rows - four groups carry
/// `:if-not magit-notes-merging-p` and the last `:if`. The two Configure
/// groups carry no predicate and stay.
#[test]
fn a_notes_merge_in_progress_swaps_the_rows() {
    let repo = init_repo();
    // Magit's own test is a non-empty `NOTES_MERGE_WORKTREE`.
    let worktree = repo.path().join(".git").join("NOTES_MERGE_WORKTREE");
    std::fs::create_dir_all(&worktree).expect("create dir");

    let mut app = new_app(repo.path());
    app.handle_key(key('T'));
    assert!(
        rows(&app).iter().any(|(_, key, _)| key == "p"),
        "an empty directory is not a merge in progress"
    );
    app.handle_key(Key::new(KeyCode::Esc));

    std::fs::write(worktree.join("some-conflict"), "x\n").expect("write");
    app.handle_key(key('T'));

    assert_eq!(
        rows(&app),
        vec![
            (
                "Configure local settings".to_string(),
                "c".to_string(),
                true
            ),
            (
                "Configure local settings".to_string(),
                "d".to_string(),
                true
            ),
            (
                "Configure global settings".to_string(),
                "C".to_string(),
                true
            ),
            (
                "Configure global settings".to_string(),
                "D".to_string(),
                true
            ),
            ("Actions".to_string(), "c".to_string(), true),
            ("Actions".to_string(), "a".to_string(), true),
        ]
    );
    assert!(
        switch_chords(&app).is_empty(),
        "the switches live in groups that vanish with the rows"
    );
}

/// The `[Configure …]` rows are `magit--git-variable` infixes, and they
/// write. The editor opens holding the variable's current value, so
/// editing one is not a blind overwrite - transient's own behaviour.
#[test]
fn a_configure_row_edits_the_variable_it_names() {
    let repo = init_repo();
    run(
        repo.path(),
        &["config", "core.notesRef", "refs/notes/review"],
    );
    let mut app = new_app(repo.path());

    app.handle_key(key('T'));
    app.handle_key(key('c'));
    assert_eq!(
        match app.view().modal {
            Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
            _ => None,
        },
        Some("refs/notes/review".to_string()),
        "opened holding what the variable already says"
    );

    for _ in 0.."refs/notes/review".len() {
        app.handle_key(Key::new(KeyCode::Backspace));
    }
    type_text(&mut app, "refs/notes/other");
    press(&mut app, repo.path(), Key::new(KeyCode::Enter));

    assert_eq!(config(repo.path(), &["core.notesRef"]), "refs/notes/other");
}

/// Answering with nothing unsets it, as it does for every other
/// value-carrying prompt.
#[test]
fn an_empty_answer_unsets_the_variable() {
    let repo = init_repo();
    run(
        repo.path(),
        &["config", "core.notesRef", "refs/notes/review"],
    );
    let mut app = new_app(repo.path());

    app.handle_key(key('T'));
    app.handle_key(key('c'));
    for _ in 0.."refs/notes/review".len() {
        app.handle_key(Key::new(KeyCode::Backspace));
    }
    press(&mut app, repo.path(), Key::new(KeyCode::Enter));

    assert_eq!(config(repo.path(), &["core.notesRef"]), "");
}

/// The two global rows read *and* write `--global`, which matters: the
/// ordinary read consults the whole cascade and would show a
/// repository-local value about to be overwritten globally.
#[test]
fn the_global_rows_read_and_write_the_global_config() {
    let repo = init_repo();
    run(
        repo.path(),
        &["config", "core.notesRef", "refs/notes/local"],
    );
    let mut app = new_app(repo.path());

    app.handle_key(key('T'));
    app.handle_key(key('C'));
    let shown = match app.view().modal {
        Some(ModalView::Input { typed, .. }) => typed.to_string(),
        _ => panic!("an editor"),
    };
    assert_ne!(
        shown, "refs/notes/local",
        "the local value is not what a global row is about to replace"
    );

    // Writing is `--global` too, which the `$` buffer records.
    app.handle_key(Key::new(KeyCode::Esc));
    app.handle_key(key('T'));
    app.handle_key(key('c'));
    for _ in 0..40 {
        app.handle_key(Key::new(KeyCode::Backspace));
    }
    type_text(&mut app, "refs/notes/x");
    press(&mut app, repo.path(), Key::new(KeyCode::Enter));

    // A `magit--git-variable` infix keeps the popup open, as every
    // transient infix does - so `$` has to close it first, the same way a
    // real keystroke would.
    app.handle_key(Key::new(KeyCode::Esc));
    app.handle_key(key('$'));
    let ran: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            wagit_view::node::Node::Process { command, .. } if command.contains("config") => {
                Some(command.clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        ran,
        vec!["git config --replace-all core.notesRef refs/notes/x".to_string()],
        "a write shows in the process buffer; the reads are probes"
    );
}

fn config(repo: &std::path::Path, args: &[&str]) -> String {
    let mut argv = vec!["config", "--get"];
    argv.extend_from_slice(args);
    let out = std::process::Command::new("git")
        .args(&argv)
        .current_dir(repo)
        .output()
        .expect("git config");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}
