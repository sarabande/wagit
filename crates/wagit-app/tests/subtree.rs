//! `O`, magit's `magit-subtree`: two rows opening two further prefixes,
//! and a `--prefix=` that replaces a prompt rather than seeding it.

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

fn rows(app: &App) -> Vec<&'static str> {
    match app.view().modal {
        Some(ModalView::Transient { groups, .. }) => groups
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|(key, ..)| key)
            .collect(),
        _ => Vec::new(),
    }
}

fn switches(app: &App) -> Vec<&'static str> {
    match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => switches.iter().map(|s| s.chord).collect(),
        _ => Vec::new(),
    }
}

fn prompt(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) => Some(prompt.to_string()),
        _ => None,
    }
}

fn candidates(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Input { candidates, .. }) => candidates
            .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
            .unwrap_or_default(),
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

/// `O` carries no arguments of its own and opens the two prefixes below
/// it, which is magit's own nesting.
#[test]
fn o_opens_two_prefixes_with_their_own_arguments() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('O'));
    assert_eq!(rows(&app), vec!["i", "e"]);
    assert!(switches(&app).is_empty(), "the root prefix has none");

    driver.press(&mut app, key('i'));
    assert_eq!(switches(&app), vec!["-P", "-m", "-s"]);
    assert_eq!(rows(&app), vec!["a", "c", "m", "f"]);

    while app.view().modal.is_some() {
        driver.press(&mut app, Key::new(KeyCode::Esc));
    }
    driver.press(&mut app, key('O'));
    driver.press(&mut app, key('e'));
    assert_eq!(switches(&app), vec!["-P", "-a", "-b", "-o", "-i", "-j"]);
    assert_eq!(rows(&app), vec!["p", "s"]);
}

/// Each row words the prefix question its own way - magit passes the
/// wording to `magit-subtree-prefix` per command.
#[test]
fn each_row_words_the_prefix_question_its_own_way() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // Esc in an open step returns to the popup rather than closing it, so
    // getting back to the buffer takes one press per level.
    let mut asked = |app: &mut App, popup: char, row: char| {
        driver.press(app, key('O'));
        driver.press(app, key(popup));
        driver.press(app, key(row));
        let out = prompt(app);
        while app.view().modal.is_some() {
            driver.press(app, Key::new(KeyCode::Esc));
        }
        out
    };

    assert_eq!(asked(&mut app, 'i', 'a').as_deref(), Some("Add subtree"));
    assert_eq!(
        asked(&mut app, 'i', 'm').as_deref(),
        Some("Merge into subtree")
    );
    assert_eq!(
        asked(&mut app, 'i', 'f').as_deref(),
        Some("Pull into subtree")
    );
    assert_eq!(asked(&mut app, 'e', 'p').as_deref(), Some("Push subtree"));
    assert_eq!(asked(&mut app, 'e', 's').as_deref(), Some("Split subtree"));
}

/// **`--prefix=` replaces the question rather than seeding it.** With the
/// switch set, `magit-subtree-prefix` returns it and no prompt opens at
/// all - so `s` Split goes straight to its second question.
#[test]
fn the_prefix_switch_answers_the_prefix_step_outright() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('O'));
    driver.press(&mut app, key('e'));
    driver.press(&mut app, key('s'));
    assert_eq!(
        prompt(&app).as_deref(),
        Some("Split subtree"),
        "asked when unset"
    );
    while app.view().modal.is_some() {
        driver.press(&mut app, Key::new(KeyCode::Esc));
    }

    driver.press(&mut app, key('O'));
    driver.press(&mut app, key('e'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('P'));
    type_text(&mut driver, &mut app, "lib/vendored");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('s'));

    assert_eq!(
        prompt(&app).as_deref(),
        Some("Commit"),
        "the prefix question is skipped, not prefilled"
    );
}

/// The repository picker is `magit-read-remote-or-url`: the remotes plus
/// the three url prefixes magit offers to type over. The ref picker that
/// follows reads *that* remote's refs.
#[test]
fn the_repository_picker_offers_remotes_and_url_prefixes() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("temp dir");
    run(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    run(
        repo.path(),
        &[
            "remote",
            "add",
            "origin",
            remote.path().to_str().expect("utf-8 path"),
        ],
    );
    run(repo.path(), &["push", "-q", "origin", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('O'));
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('a'));
    type_text(&mut driver, &mut app, "lib/vendored");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(prompt(&app).as_deref(), Some("From repository"));
    assert_eq!(
        candidates(&app),
        vec![
            "origin".to_string(),
            "https://".to_string(),
            "git://".to_string(),
            "git@".to_string()
        ]
    );

    type_text(&mut driver, &mut app, "origin");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(prompt(&app).as_deref(), Some("Ref"));
    assert!(
        candidates(&app).contains(&"refs/heads/main".to_string()),
        "the chosen remote's own refs: {:?}",
        candidates(&app)
    );
}

/// The prefix goes right after the subcommand and the row's operands last
/// - magit's `magit-git-subtree` order - and the switches sit between.
#[test]
fn the_argv_puts_the_prefix_first_and_the_operands_last() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('O'));
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('m'));
    type_text(&mut driver, &mut app, "vendor it");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    driver.press(&mut app, key('c'));
    type_text(&mut driver, &mut app, "lib/vendored");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    type_text(&mut driver, &mut app, "HEAD");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let commands = ran(&mut driver, &mut app, "git subtree");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert_eq!(
        commands[0],
        "git subtree add --prefix=lib/vendored --message=vendor it --squash HEAD"
    );
}

/// A subtree really is added, which is the point of all of it.
#[test]
fn add_commit_creates_the_subtree() {
    let repo = init_repo();
    // A second root commit to graft in, so `add` has something to take.
    run(repo.path(), &["checkout", "-q", "--orphan", "vendor"]);
    run(repo.path(), &["rm", "-q", "-f", "committed.txt"]);
    std::fs::write(repo.path().join("vendored.txt"), "v\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "vendor root"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('O'));
    driver.press(&mut app, key('i'));
    driver.press(&mut app, key('c'));
    type_text(&mut driver, &mut app, "lib/vendored");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    type_text(&mut driver, &mut app, "vendor");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        repo.path().join("lib/vendored/vendored.txt").is_file(),
        "the subtree is grafted in"
    );
}
