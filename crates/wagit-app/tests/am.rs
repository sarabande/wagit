//! `w`, magit's `magit-am`, and `magit-patch-apply` - the prefix its `a`
//! row opens.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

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

fn rows(app: &App) -> Vec<(String, &'static str)> {
    match app.view().modal {
        Some(ModalView::Transient { groups, .. }) => groups
            .into_iter()
            .flat_map(|(group, rows)| rows.into_iter().map(move |(key, ..)| (group.clone(), key)))
            .collect(),
        _ => Vec::new(),
    }
}

fn switch_state(app: &App) -> Vec<(&'static str, bool)> {
    match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => {
            switches.iter().map(|s| (s.chord, s.on)).collect()
        }
        _ => Vec::new(),
    }
}

fn ran(driver: &mut TestDriver, app: &mut App, prefix: &str) -> Vec<String> {
    driver.press(app, key('$'));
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
    driver.press(app, key('q'));
    out
}

/// A patch file from a second commit, ready to apply elsewhere.
fn patch_from(repo: &std::path::Path, into: &std::path::Path) -> std::path::PathBuf {
    std::fs::write(repo.join("added.txt"), "added\n").expect("write");
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "a patch to apply"]);
    run(
        repo,
        &[
            "format-patch",
            "-1",
            "-o",
            into.to_str().expect("utf-8 path"),
        ],
    );
    std::fs::read_dir(into)
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "patch"))
        .expect("a .patch file")
}

/// Magit's seven visible switches, with `-3` already on - its prefix
/// carries `:value '("--3way")`. `--gpg-sign` and `--signoff` are levels 5
/// and 6, hidden by Doom.
#[test]
fn the_am_popup_opens_with_three_way_already_on() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('w'));

    assert_eq!(
        switch_state(&app),
        vec![
            ("-3", true),
            ("-p", false),
            ("-c", false),
            ("-k", false),
            ("-b", false),
            ("-d", false),
            ("-t", false),
        ]
    );
    assert_eq!(
        rows(&app).into_iter().collect::<Vec<_>>(),
        vec![
            ("Apply".to_string(), "m"),
            ("Apply".to_string(), "w"),
            ("Apply".to_string(), "a"),
        ]
    );
}

/// **A sequence under way swaps the rows**, so `w` and `a` mean different
/// things: "patches" and "plain patch" idle, "Continue" and "Abort"
/// mid-sequence. The switches vanish with the group holding them.
#[test]
fn a_sequence_in_progress_swaps_the_rows() {
    let repo = init_repo();
    // Magit's own test is `$GIT_DIR/rebase-apply/applying`.
    let applying = repo.path().join(".git").join("rebase-apply");
    std::fs::create_dir_all(&applying).expect("create dir");
    std::fs::write(applying.join("applying"), "").expect("write");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('w'));

    assert_eq!(
        rows(&app),
        vec![
            ("Actions".to_string(), "w"),
            ("Actions".to_string(), "s"),
            ("Actions".to_string(), "a"),
        ]
    );
    assert!(switch_state(&app).is_empty());
}

/// `w w` applies a patch file, with the switches the popup holds. The
/// patch list is separated by `--`, as magit passes it.
#[test]
fn w_applies_a_patch_file() {
    let source = init_repo();
    let target = init_repo();
    let out = tempfile::TempDir::new().expect("temp dir");
    let patch = patch_from(source.path(), out.path());

    let mut app = new_app(target.path());

    let mut driver = new_driver(target.path());
    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('w'));
    type_text(&mut driver, &mut app, patch.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        target.path().join("added.txt").is_file(),
        "the patch is applied"
    );
    let commands = ran(&mut driver, &mut app, "git am");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(
        commands[0].starts_with("git am --3way -- "),
        "{}",
        commands[0]
    );
}

/// `w m` takes a maildir or mbox, which magit passes *without* the `--`
/// its patch-file form uses.
#[test]
fn m_passes_a_maildir_without_the_separator() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('m'));
    type_text(&mut driver, &mut app, "/tmp/nowhere.mbox");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let commands = ran(&mut driver, &mut app, "git am");
    assert_eq!(
        commands,
        vec!["git am --3way /tmp/nowhere.mbox".to_string()],
        "no `--` for a maildir"
    );
}

/// `-p` carries a value, which git takes as `-p<n>`.
#[test]
fn the_strip_switch_is_appended_to_its_flag() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, "2");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('m'));
    type_text(&mut driver, &mut app, "/tmp/nowhere.mbox");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        ran(&mut driver, &mut app, "git am"),
        vec!["git am --3way -p2 /tmp/nowhere.mbox".to_string()]
    );
}

/// Continue refuses over unstaged changes, with magit's own wording -
/// `magit-am-continue` checks before running anything.
#[test]
fn continue_refuses_over_unstaged_changes() {
    let repo = init_repo();
    let applying = repo.path().join(".git").join("rebase-apply");
    std::fs::create_dir_all(&applying).expect("create dir");
    std::fs::write(applying.join("applying"), "").expect("write");
    std::fs::write(repo.path().join("committed.txt"), "dirty\n").expect("write");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('w'));

    assert!(
        ran(&mut driver, &mut app, "git am").is_empty(),
        "nothing ran; magit checks first"
    );
}

/// `w a` opens `magit-patch-apply`, a prefix of its own with three
/// switches - and it really applies the patch.
#[test]
fn a_opens_the_plain_patch_prefix_and_applies() {
    let source = init_repo();
    let target = init_repo();
    let out = tempfile::TempDir::new().expect("temp dir");
    let patch = patch_from(source.path(), out.path());

    let mut app = new_app(target.path());

    let mut driver = new_driver(target.path());
    driver.press(&mut app, key('w'));
    driver.press(&mut app, key('a'));

    assert_eq!(
        switch_state(&app),
        vec![("-i", false), ("-c", false), ("-3", false)],
        "its own three, none defaulted on"
    );
    assert_eq!(rows(&app), vec![("Actions".to_string(), "a")]);

    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('a'));
    type_text(&mut driver, &mut app, patch.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(target.path().join("added.txt").is_file());
    let commands = ran(&mut driver, &mut app, "git apply");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(
        commands[0].starts_with("git apply --index -- "),
        "{}",
        commands[0]
    );
}
