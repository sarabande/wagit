//! `o`, magit's `magit-submodule`.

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

fn candidates(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Input { candidates, .. }) => candidates
            .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn typed(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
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

/// A superproject with one module recorded but *not* populated - which is
/// what a fresh clone of a repository with submodules looks like.
fn super_project() -> (tempfile::TempDir, tempfile::TempDir) {
    let module = init_repo();
    let sup = init_repo();
    run(
        sup.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "--",
            module.path().to_str().expect("utf-8 path"),
            "mod",
        ],
    );
    run(sup.path(), &["commit", "-q", "-m", "add module"]);
    (sup, module)
}

/// Magit's seven switches and nine rows, with `l` the only dim one -
/// `magit-list-submodules` opens a tabulated list, a widget wagit has not
/// got.
#[test]
fn the_submodule_popup_lists_magits_rows_with_only_list_dim() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('o'));

    let Some(ModalView::Transient {
        switches, groups, ..
    }) = app.view().modal
    else {
        panic!("o opens the submodule popup");
    };
    assert_eq!(
        switches.iter().map(|s| s.chord).collect::<Vec<_>>(),
        vec!["-f", "-r", "-N", "-C", "-R", "-M", "-U"]
    );
    assert!(switches.iter().all(|s| s.supported));

    let rows: Vec<(String, &str, bool)> = groups
        .into_iter()
        .flat_map(|(group, rows)| {
            rows.into_iter()
                .map(move |(key, _, enabled)| (group.clone(), key, enabled))
        })
        .collect();
    assert_eq!(
        rows.iter().map(|(_, key, _)| *key).collect::<Vec<_>>(),
        vec!["a", "r", "p", "u", "s", "d", "k", "l", "f"]
    );
    assert_eq!(
        rows.iter()
            .filter(|(_, _, enabled)| !enabled)
            .map(|(_, key, _)| *key)
            .collect::<Vec<_>>(),
        vec!["l"]
    );
    assert_eq!(
        rows.last().map(|(group, ..)| group.as_str()),
        Some("Populated modules actions")
    );
}

/// Which modules a row offers is magit's own predicate: Register and
/// Populate want modules with no working directory, Update and
/// Synchronize ones that have one, and Unpopulate takes either.
#[test]
fn each_row_offers_the_modules_magits_predicate_allows() {
    let (sup, _module) = super_project();
    // A fresh clone records the module but does not populate it.
    let clone = tempfile::TempDir::new().expect("temp dir");
    let into = clone.path().join("copy");
    run(
        sup.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "clone",
            "-q",
            sup.path().to_str().expect("utf-8 path"),
            into.to_str().expect("utf-8 path"),
        ],
    );

    let mut app = new_app(&into);
    let offered = |app: &mut App, row: char| {
        app.handle_key(key('o'));
        app.handle_key(key(row));
        let out = candidates(app);
        app.handle_key(Key::new(KeyCode::Esc));
        out
    };

    assert_eq!(offered(&mut app, 'r'), vec!["mod".to_string()], "register");
    assert_eq!(offered(&mut app, 'p'), vec!["mod".to_string()], "populate");
    assert!(offered(&mut app, 'u').is_empty(), "update wants a worktree");
    assert!(offered(&mut app, 's').is_empty(), "so does synchronize");
    assert_eq!(
        offered(&mut app, 'd'),
        vec!["mod".to_string()],
        "unpopulate takes either - deinit also drops a registered url"
    );

    // Populate it, and the predicates swap over.
    run(
        &into,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "update",
            "--init",
        ],
    );
    let mut app = new_app(&into);
    assert!(offered(&mut app, 'r').is_empty());
    assert_eq!(offered(&mut app, 'u'), vec!["mod".to_string()]);
}

/// Each row passes only the switches magit's `magit-submodule-arguments`
/// filter lets through: Populate sees `--recursive` and not `--force`,
/// even with both toggled.
#[test]
fn a_row_passes_only_the_switches_magit_gives_it() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());

    app.handle_key(key('o'));
    for chord in ['f', 'r', 'N', 'U'] {
        app.handle_key(key('-'));
        app.handle_key(key(chord));
    }
    app.handle_key(key('p'));
    type_text(&mut app, "mod");
    press(&mut app, sup.path(), Key::new(KeyCode::Enter));

    let commands = ran(&mut app, "git submodule update --init");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(commands[0].contains("--recursive"), "{}", commands[0]);
    assert!(
        !commands[0].contains("--force") && !commands[0].contains("--remote"),
        "populate takes neither: {}",
        commands[0]
    );
    assert!(
        commands[0].ends_with("-- mod"),
        "the module is separated: {}",
        commands[0]
    );
}

/// `a` reads a url, a path prefilled from it, and a name prefilled from
/// the path - magit's three questions.
#[test]
fn add_prefills_the_path_from_the_url_and_the_name_from_the_path() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('o'));
    app.handle_key(key('a'));

    type_text(&mut app, "https://example.com/owner/widgets.git");
    app.handle_key(Key::new(KeyCode::Enter));
    assert_eq!(typed(&app).as_deref(), Some("widgets"));

    app.handle_key(Key::new(KeyCode::Enter));
    assert_eq!(typed(&app).as_deref(), Some("widgets"), "the name follows");
}

/// `k` refuses a module with uncommitted changes outright, and only
/// `--force` offers to stash and remove it anyway. Magit's own wording
/// both times.
#[test]
fn remove_refuses_a_dirty_module_unless_forced() {
    let (sup, _module) = super_project();
    std::fs::write(sup.path().join("mod").join("dirty.txt"), "x\n").expect("write");

    let mut app = new_app(sup.path());
    app.handle_key(key('o'));
    app.handle_key(key('k'));
    type_text(&mut app, "mod");
    app.handle_key(Key::new(KeyCode::Enter));

    assert!(app.view().modal.is_none(), "no question, just a refusal");
    assert!(sup.path().join("mod").is_dir(), "and nothing removed");

    // With `--force` it asks instead.
    app.handle_key(key('o'));
    app.handle_key(key('-'));
    app.handle_key(key('f'));
    app.handle_key(key('k'));
    type_text(&mut app, "mod");
    app.handle_key(Key::new(KeyCode::Enter));

    assert_eq!(
        match app.view().modal {
            Some(ModalView::Confirm { prompt }) => Some(prompt.to_string()),
            _ => None,
        },
        Some("Remove dirty module mod? (y or n)".to_string())
    );

    app.handle_key(key('y'));
    assert!(!sup.path().join("mod").exists(), "removed after all");
    // The backup magit takes first runs *inside* the module, so its cwd is
    // not this repository's and the `$` buffer does not show it - see
    // `wagit-git/tests/submodule.rs`, where it is observable.
}

/// A clean module is removed with magit's three commands, in its order.
#[test]
fn remove_runs_magits_three_commands_in_order() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());

    app.handle_key(key('o'));
    app.handle_key(key('k'));
    type_text(&mut app, "mod");
    app.handle_key(Key::new(KeyCode::Enter));

    assert!(!sup.path().join("mod").exists());
    let commands = ran(&mut app, "git ");
    let submodule: Vec<&String> = commands
        .iter()
        .filter(|c| c.starts_with("git submodule") || c.starts_with("git rm"))
        .collect();
    assert_eq!(
        submodule
            .iter()
            .map(|c| c.split_whitespace().nth(2).unwrap_or(""))
            .collect::<Vec<_>>(),
        vec!["absorbgitdirs", "deinit", "--"],
        "absorbgitdirs, deinit, rm: {submodule:?}"
    );
}

/// `f` is `magit-fetch-modules` invoked without a prefix argument, whose
/// prefix carries `("--verbose" "--jobs=4")`.
#[test]
fn fetch_modules_runs_magits_own_argv() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());

    app.handle_key(key('o'));
    press(&mut app, sup.path(), key('f'));

    assert_eq!(
        ran(&mut app, "git fetch"),
        vec!["git fetch --recurse-submodules --verbose --jobs=4".to_string()]
    );
}
