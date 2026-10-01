//! `T`, magit's `magit-notes`: the popup whose rows a notes-ref merge
//! swaps out, the sequencer shape again.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::driver::Ran;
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

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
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

/// Where `refs/notes/commits` points, which moves on every `git notes`
/// write - including one whose content did not change.
fn notes_ref(repo: &std::path::Path) -> String {
    let out = std::process::Command::new("git")
        .args(["rev-parse", "refs/notes/commits"])
        .current_dir(repo)
        .output()
        .expect("git rev-parse");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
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
/// Every one of them runs - `T` Edit was dim while `git notes edit`'s
/// editor had nowhere to go, and wagit hands the terminal over now.
#[test]
fn the_notes_popup_lists_magits_rows_and_all_of_them_run() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));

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
            ("Actions".to_string(), "T".to_string(), true),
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

/// What the open prompt holds - the prefill included, which is the point
/// of the tests below.
fn typed(app: &App) -> String {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => typed.to_string(),
        _ => panic!("expected an input prompt"),
    }
}

/// **`T T`/`T r` open on a default, because magit's never opens without
/// one.** `magit-notes-read-args` reads through `magit-read-branch-or-commit`,
/// whose DEF is `(or branch-at-point commit-at-point secondary-default
/// current)` - four links, of which the last always answers. An empty
/// prompt here would be wagit inventing a state magit has no way to reach.
///
/// The status buffer's own point is on no ref, so this exercises the last
/// link, the current branch. That the first link wins when there *is* one
/// is what the sibling test below asks.
#[test]
fn the_commit_prompt_opens_on_magits_own_default() {
    let repo = init_repo();

    for row in ['T', 'r'] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        driver.press(&mut app, key('T'));
        driver.press(&mut app, key(row));
        assert_eq!(
            typed(&app),
            "main",
            "`T {row}` opens on the current branch, magit's last DEF link"
        );
    }
}

/// The *first* link, which is why [`Ctx`] carries a revision at all: point
/// on a commit means that commit, not the branch HEAD happens to be on.
///
/// Pinned separately from the test above because the links only disagree
/// where they disagree - on the tip they agree (`magit-branch-or-commit-at-point`
/// names a decorated commit after its branch, which is why this walks one
/// row further down, to the commit carrying no decoration).
///
/// [`Ctx`]: wagit_app
#[test]
fn the_commit_prompt_prefers_the_revision_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("b.txt"), "b").expect("write");
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-m", "second"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    // "Recent commits", then the tip (decorated `main`), then the commit
    // below it - the one row where the two links answer differently.
    driver.press(&mut app, Key::new(KeyCode::Down));
    driver.press(&mut app, Key::new(KeyCode::Down));
    let under_point = match &app.view().rows[2] {
        wagit_view::Node::Commit { sha, .. } => sha.clone(),
        other => panic!("expected a commit row, got {other:?}"),
    };

    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('T'));

    assert_eq!(
        typed(&app),
        under_point,
        "the commit at point wins over the current branch"
    );
    assert_ne!(typed(&app), "main", "and it really is the other answer");
}

/// `r` removes the note on a commit, through a picker for it.
#[test]
fn r_removes_a_note() {
    let repo = init_repo();
    run(repo.path(), &["notes", "add", "-m", "a note", "HEAD"]);
    assert_eq!(note_on(repo.path(), "HEAD"), "a note");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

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

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('r'));
    type_text(&mut driver, &mut app, "review");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('p'));
    assert!(app.view().modal.is_none(), "the popup closed");
    assert!(
        matches!(app.view().header, wagit_view::Header::Status(_)),
        "a plain prune leaves you where you were"
    );

    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('n'));
    driver.press(&mut app, key('p'));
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
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));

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
        driver.press(&mut app, key('-'));
        driver.press(&mut app, key('s'));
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
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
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

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));
    assert!(
        rows(&app).iter().any(|(_, key, _)| key == "p"),
        "an empty directory is not a merge in progress"
    );
    driver.press(&mut app, Key::new(KeyCode::Esc));

    std::fs::write(worktree.join("some-conflict"), "x\n").expect("write");
    driver.press(&mut app, key('T'));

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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('c'));
    assert_eq!(
        match app.view().modal {
            Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
            _ => None,
        },
        Some("refs/notes/review".to_string()),
        "opened holding what the variable already says"
    );

    for _ in 0.."refs/notes/review".len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    type_text(&mut driver, &mut app, "refs/notes/other");
    driver.press(&mut app, Key::new(KeyCode::Enter));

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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('c'));
    for _ in 0.."refs/notes/review".len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('C'));
    let shown = match app.view().modal {
        Some(ModalView::Input { typed, .. }) => typed.to_string(),
        _ => panic!("an editor"),
    };
    assert_ne!(
        shown, "refs/notes/local",
        "the local value is not what a global row is about to replace"
    );

    // Writing is `--global` too, which the `$` buffer records. `Esc`
    // closes the *step*, not the popup - so `c` is the next row pressed,
    // with no `T` to reopen anything. (An earlier version pressed one,
    // which was inert only while `T` Edit was dim.)
    driver.press(&mut app, Key::new(KeyCode::Esc));
    driver.press(&mut app, key('c'));
    for _ in 0..40 {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    type_text(&mut driver, &mut app, "refs/notes/x");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // A `magit--git-variable` infix keeps the popup open, as every
    // transient infix does - so `$` has to close it first, the same way a
    // real keystroke would.
    driver.press(&mut app, Key::new(KeyCode::Esc));
    driver.press(&mut app, key('$'));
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

/// The invariant `press_on_terminal` used to assert by hand, now a claim
/// about what the runner was actually asked to do. `git notes edit` opens
/// an editor, so it needs *this* terminal; a worker has none.
fn assert_took_the_terminal(driver: &TestDriver) {
    let ran = driver.runner().ran();
    assert!(
        ran.iter().any(|r| matches!(r, Ran::Terminal(_))),
        "the edit should have taken the terminal: {ran:?}"
    );
    assert!(
        !ran.iter().any(|r| matches!(r, Ran::Background(_))),
        "an editor row must never go to a worker: {ran:?}"
    );
}

/// **`T T` really reaches `git notes edit`, editor and all.**
///
/// The fixture pins `core.editor=true`, so the editor accepts what git
/// put in front of it - which is what makes the outcome the same in a
/// shell that exports `GIT_EDITOR` and one that does not, the hazard this
/// repo records at length. That leaves the note's *text* alone, so the
/// text is not the proof.
///
/// The proof is that the notes ref moved. Checked against real git rather
/// than assumed: `git notes edit` writes a fresh notes commit even when
/// the content it read back is identical, so a row that quietly did
/// nothing would leave `refs/notes/commits` exactly where it was.
#[test]
fn t_edits_the_note_through_an_editor_of_gits_own_choosing() {
    let repo = init_repo();
    run(repo.path(), &["notes", "add", "-m", "a note", "HEAD"]);
    let before = notes_ref(repo.path());

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('T'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_took_the_terminal(&driver);

    match app.view().status {
        wagit_view::StatusLine::Message(text) => {
            assert_eq!(text, "Note finished.", "the edit ran and succeeded")
        }
        _ => panic!("expected the row's success message"),
    }
    assert_eq!(
        note_on(repo.path(), "HEAD"),
        "a note",
        "the editor accepted what git gave it"
    );
    assert_ne!(before, notes_ref(repo.path()), "and git rewrote the note");
}

/// **Nothing pins `GIT_EDITOR` here, and that is the whole row.**
///
/// It is also the hardest thing in this file to prove, because the two
/// runners are indistinguishable by *outcome*: the captured one pins
/// `GIT_EDITOR=true` and the fixture pins `core.editor=true`, so both end
/// with git accepting what it generated. Routing this row through the
/// captured runner passed every other test in this file.
///
/// What separates them is what wagit *records*. The terminal runner
/// captures nothing - the output went to the screen - so its process-log
/// entry has none, while the captured runner keeps whatever git printed.
/// So this asks on a commit with no note, which is the case where git
/// prints something: `Removing note for object <sha>`, checked against
/// real git rather than assumed.
#[test]
fn editing_a_note_leaves_the_editor_to_git_rather_than_pinning_one() {
    let repo = init_repo();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('T'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_took_the_terminal(&driver);

    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open repo"));
    let entry = service
        .process_log()
        .into_iter()
        .find(|entry| entry.command.contains(" edit "))
        .expect("the edit was recorded");
    assert_eq!(
        entry.output, "",
        "the terminal runner captures nothing; the captured one would hold \
         git's `Removing note for object ...` here"
    );
}

/// **The switches `T T` must *not* pick up, which is the other half of the
/// group headings.**
///
/// The popup's three argument groups say which row each switch is for, and
/// magit's commands honour that split in their own bodies: `magit-notes-edit`
/// passes `(and ref (concat "--ref=" ref))` and nothing else. wagit built
/// every row's argv from one shared function instead, so `-s`/`-n` - both
/// live in this same popup, and neither belongs to edit - rode along.
///
/// Not a cosmetic divergence: `git notes --ref=X edit --strategy=Y
/// --dry-run <commit>` is rejected outright, so setting an unrelated
/// switch broke the row. Asserted on the argv rather than on the outcome,
/// because argv is what the row decides - and a rejected command and a
/// silently skipped one leave the same empty notes ref behind.
#[test]
fn the_edit_ignores_the_switches_belonging_to_other_rows() {
    let repo = init_repo();
    run(repo.path(), &["notes", "add", "-m", "a note", "HEAD"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));
    // `-s` (merge's strategy) and `-n` (prune's dry run), both set.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('n'));
    driver.press(&mut app, key('T'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_took_the_terminal(&driver);

    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open repo"));
    let ran = service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .find(|command| command.contains(" edit "))
        .expect("an edit ran");
    assert_eq!(
        ran, "git notes edit main",
        "`magit-notes-edit` reads only `--ref=`, so neither of the two \
         switches set above may appear"
    );
}

/// `--ref=` is in the group headed "Arguments for edit and remove", and
/// `r` already honours it - so `T` has to as well.
#[test]
fn the_ref_switch_reaches_the_edit() {
    let repo = init_repo();
    run(
        repo.path(),
        &["notes", "--ref=review", "add", "-m", "review note", "HEAD"],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('T'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('r'));
    type_text(&mut driver, &mut app, "review");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('T'));
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_took_the_terminal(&driver);

    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open repo"));
    let ran = service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .find(|command| command.contains(" edit "))
        .expect("an edit ran");
    assert!(
        ran.starts_with("git notes --ref=review edit "),
        "`--ref=` comes before the subcommand, as git and magit both put it: {ran}"
    );
}
