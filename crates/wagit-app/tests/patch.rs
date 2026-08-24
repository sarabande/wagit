//! `W`, magit's `magit-patch` - the last of its dispatch popups - and
//! `magit-patch-create`, where the `C-m` chords live.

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

fn rows(app: &App) -> Vec<(&'static str, bool)> {
    match app.view().modal {
        Some(ModalView::Transient { groups, .. }) => groups
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|(key, _, enabled)| (key, enabled))
            .collect(),
        _ => Vec::new(),
    }
}

fn switch_value(app: &App, chord: &str) -> Option<Option<String>> {
    match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => switches
            .iter()
            .find(|s| s.chord == chord)
            .map(|s| s.value.clone().or(s.on.then(|| String::new()))),
        _ => None,
    }
}

fn title(app: &App) -> Option<&'static str> {
    match app.view().modal {
        Some(ModalView::Transient { title, .. }) => Some(title),
        _ => None,
    }
}

fn ran(app: &mut App, prefix: &str) -> Vec<String> {
    app.handle_key(key('$'));
    let out = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            wagit_view::node::Node::Process { command, .. } if command.starts_with(prefix) => {
                Some(command.clone())
            }
            _ => None,
        })
        .collect();
    app.handle_key(key('q'));
    out
}

/// Magit's five rows. `s` is dim outside a diff buffer - its own
/// `user-error` - and `r` is dim everywhere, `magit-request-pull` ending
/// in a mail draft.
#[test]
fn the_patch_popup_lists_magits_five_rows() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('W'));

    assert_eq!(
        rows(&app),
        vec![
            ("c", true),
            ("w", true),
            ("a", true),
            ("s", false),
            ("r", false)
        ]
    );
}

/// `W w` and `W a` reach the popups `w` and `w a` already open.
#[test]
fn w_and_a_open_the_apply_popups() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    app.handle_key(key('W'));
    app.handle_key(key('w'));
    assert_eq!(title(&app), Some("Apply patches"));

    while app.view().modal.is_some() {
        app.handle_key(Key::new(KeyCode::Esc));
    }
    app.handle_key(key('W'));
    app.handle_key(key('a'));
    assert_eq!(title(&app), Some("Apply plain patch"));
}

/// **`magit-patch-create` binds seven arguments behind `RET`**, which
/// magit writes `C-m` - and `C-m d r` differs from `C-m r` only in a
/// middle keystroke, so they must stay different arguments.
#[test]
fn the_ret_chords_are_distinct_arguments() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('W'));
    app.handle_key(key('c'));

    // `C-m r` is a plain toggle.
    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('r'));
    assert_eq!(switch_value(&app, "C-m r"), Some(Some(String::new())));
    assert_eq!(switch_value(&app, "C-m d r"), Some(None), "untouched");

    // `C-m d r` reads a value, and `C-m d` alone resolves nothing.
    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('d'));
    assert!(
        matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "a half-typed chord is still the popup"
    );
    app.handle_key(key('r'));
    type_text(&mut app, "v1");
    app.handle_key(Key::new(KeyCode::Enter));

    assert_eq!(switch_value(&app, "C-m d r"), Some(Some("v1".to_string())));
    assert_eq!(
        switch_value(&app, "C-m r"),
        Some(Some(String::new())),
        "and the shorter chord is still on"
    );
}

/// `--subject-prefix=` and `--rfc` are magit's one incompatible pair here:
/// `--rfc` *is* a subject prefix.
#[test]
fn the_subject_prefix_and_rfc_exclude_each_other() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('W'));
    app.handle_key(key('c'));

    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('p'));
    type_text(&mut app, "PATCH v2");
    app.handle_key(Key::new(KeyCode::Enter));
    assert_eq!(
        switch_value(&app, "C-m p"),
        Some(Some("PATCH v2".to_string()))
    );

    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('r'));
    assert_eq!(switch_value(&app, "C-m p"), Some(None), "cleared by --rfc");
}

/// `W c c` runs `git format-patch`, with the arguments the popup holds -
/// including the Diff group's, which this popup passes straight to git
/// even though the `d` popup leaves them dim.
#[test]
fn create_runs_format_patch_with_its_arguments() {
    let repo = init_repo();
    std::fs::write(repo.path().join("second.txt"), "s\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    let out = tempfile::TempDir::new().expect("temp dir");

    let mut app = new_app(repo.path());
    app.handle_key(key('W'));
    app.handle_key(key('c'));
    // Output directory, and a Diff-group argument.
    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('o'));
    type_text(&mut app, out.path().to_str().expect("utf-8 path"));
    app.handle_key(Key::new(KeyCode::Enter));
    app.handle_key(key('-'));
    app.handle_key(key('M'));
    type_text(&mut app, "50");
    app.handle_key(Key::new(KeyCode::Enter));

    app.handle_key(key('c'));
    type_text(&mut app, "HEAD~1..HEAD");
    press(&mut app, repo.path(), Key::new(KeyCode::Enter));

    let commands = ran(&mut app, "git format-patch");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(commands[0].contains("HEAD~1..HEAD"), "{}", commands[0]);
    assert!(commands[0].contains("-M50"), "{}", commands[0]);
    assert!(
        std::fs::read_dir(out.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .any(|e| e.path().extension().is_some_and(|x| x == "patch")),
        "a patch file is written"
    );
}

/// `W s` saves the *showing diff buffer's* own diff - magit writes
/// `git diff`'s text, so it re-runs the query rather than dumping the
/// rows. Outside a diff buffer the row is dim, which is magit's
/// `user-error`.
#[test]
fn save_writes_the_showing_diffs_own_patch() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");

    let mut app = new_app(repo.path());
    // `d u` opens the unstaged diff.
    app.handle_key(key('d'));
    app.handle_key(key('u'));

    app.handle_key(key('W'));
    assert_eq!(
        rows(&app).into_iter().find(|(key, _)| *key == "s"),
        Some(("s", true)),
        "live in a diff buffer"
    );

    let out = tempfile::TempDir::new().expect("temp dir");
    let file = out.path().join("saved.patch");
    app.handle_key(key('s'));
    type_text(&mut app, file.to_str().expect("utf-8 path"));
    app.handle_key(Key::new(KeyCode::Enter));

    let text = std::fs::read_to_string(&file).expect("the patch is written");
    assert!(text.contains("committed.txt"), "{text}");
    assert!(text.contains("+changed"), "{text}");
}

/// A *relative* filename resolves against the repository's own toplevel,
/// not wherever the wagit process itself happens to have been started
/// from - matching real Magit, whose `with-temp-file` always resolves
/// against `default-directory`, a magit buffer's being the repository
/// root unconditionally. The test above only ever typed an absolute path,
/// so it never exercised this; a real (if latent) bug until fixed.
#[test]
fn save_with_a_relative_filename_resolves_against_the_repository_root() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");

    let mut app = new_app(repo.path());
    app.handle_key(key('d'));
    app.handle_key(key('u'));
    app.handle_key(key('W'));
    app.handle_key(key('s'));
    type_text(&mut app, "relative.patch");
    app.handle_key(Key::new(KeyCode::Enter));

    let text = std::fs::read_to_string(repo.path().join("relative.patch"))
        .expect("written under the repository root, not the process's own cwd");
    assert!(text.contains("+changed"), "{text}");
}
