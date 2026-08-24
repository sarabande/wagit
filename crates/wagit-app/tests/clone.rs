//! `C`, magit's `magit-clone`: its four rows, its six switches, and the
//! `magit-read-char-case` its repository prompt opens with.

mod support;

use support::init_repo;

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

fn type_text(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(key(c));
    }
}

fn prompt(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) | Some(ModalView::Confirm { prompt }) => {
            Some(prompt.to_string())
        }
        _ => None,
    }
}

fn typed(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
        _ => None,
    }
}

/// A bare repository to clone *from*, so the tests need no network.
fn source() -> (tempfile::TempDir, String) {
    let dir = tempfile::TempDir::new().expect("temp dir");
    let seed = init_repo();
    let url = dir.path().to_str().expect("utf-8 path").to_string();
    support::run(seed.path(), &["clone", "-q", "--bare", ".", &url]);
    (dir, url)
}

/// Magit's own rows and switches at Doom's default verbosity. `-s` is
/// present despite its layout entry carrying `:level 7`: that level sits
/// *inside* the argument list, which `transient--parse-suffix` discards.
#[test]
fn the_clone_popup_lists_magits_rows_and_switches() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('C'));

    let Some(ModalView::Transient {
        switches, groups, ..
    }) = app.view().modal
    else {
        panic!("C opens the clone popup");
    };
    assert_eq!(
        switches
            .iter()
            .map(|s| (s.chord, s.supported))
            .collect::<Vec<_>>(),
        vec![
            ("-B", true),
            ("-n", true),
            ("-o", true),
            ("-b", true),
            ("-s", true),
            ("-h", true)
        ]
    );
    assert_eq!(
        groups
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|(key, label, enabled)| (key, label, enabled))
            .collect::<Vec<_>>(),
        vec![
            ("C", "regular".to_string(), true),
            ("s", "shallow".to_string(), true),
            ("b", "bare".to_string(), true),
            ("m", "mirror".to_string(), true),
        ]
    );
}

/// The repository is read in two questions, the first a
/// `magit-read-char-case` - and the *second* is worded by the answer to
/// the first, as magit words it.
#[test]
fn the_repository_is_read_by_a_char_case_then_a_prompt() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    app.handle_key(key('C'));
    app.handle_key(key('C'));

    assert_eq!(
        prompt(&app).as_deref(),
        Some("Clone from [u]rl or name, [p]ath, [l]ocal url, [b]undle")
    );
    assert!(
        typed(&app).is_none(),
        "a char-case has nothing to edit, so it is not drawn as an editor"
    );
    // A key that is not offered is ignored, as magit's own prompt loops.
    app.handle_key(key('z'));
    assert_eq!(
        prompt(&app).as_deref(),
        Some("Clone from [u]rl or name, [p]ath, [l]ocal url, [b]undle")
    );

    app.handle_key(key('l'));
    assert_eq!(prompt(&app).as_deref(), Some("Clone repository: file://"));
}

/// The destination is prefilled from the url, as
/// `magit-clone--url-to-name` does: the last segment, minus `.git`.
#[test]
fn the_destination_is_prefilled_from_the_url() {
    let repo = init_repo();
    let mut app = new_app(repo.path());

    for (kind, entered, expected) in [
        ('u', "https://example.com/owner/widgets.git", "widgets"),
        ('u', "git@example.com:owner/widgets.git", "widgets"),
        ('u', "gh:owner/widgets", "widgets"),
        ('p', "/tmp/some/place", "place"),
        ('b', "/tmp/some/thing.bundle", "thing.bundle"),
    ] {
        app.handle_key(key('C'));
        app.handle_key(key('C'));
        app.handle_key(key(kind));
        type_text(&mut app, entered);
        app.handle_key(Key::new(KeyCode::Enter));

        assert_eq!(prompt(&app).as_deref(), Some("Clone to"));
        assert_eq!(typed(&app).as_deref(), Some(expected), "for {entered}");
        app.handle_key(Key::new(KeyCode::Esc));
    }
}

/// **The `[u]`/`[p]` choice is the whole reason magit asks.** Magit's
/// github entry makes its prefix *optional* (`\`\(?:github:\|gh:\)?...`),
/// so under `[u]` any colon-free name becomes a github url - and a
/// relative path is a colon-free name. `[p]` hands it to git untouched.
#[test]
fn a_bare_name_is_a_github_url_under_u_and_a_path_under_p() {
    let repo = init_repo();
    support::run(repo.path(), &["config", "github.user", "someone"]);
    let mut app = new_app(repo.path());

    let destination = |app: &mut App, kind: char, typed_in: &str| {
        app.handle_key(key('C'));
        app.handle_key(key('C'));
        app.handle_key(key(kind));
        type_text(app, typed_in);
        app.handle_key(Key::new(KeyCode::Enter));
        let prefill = typed(app);
        app.handle_key(Key::new(KeyCode::Esc));
        prefill
    };

    // Under `[u]` an owner/name pair is a github url, so the destination
    // is the repository's own name.
    assert_eq!(
        destination(&mut app, 'u', "owner/widgets"),
        Some("widgets".to_string())
    );
    // Under `[p]` the same string is a path, and its last segment is the
    // directory - the same answer here, so the *url* is what separates
    // them, checked through the argv below.
    assert_eq!(
        destination(&mut app, 'p', "owner/widgets"),
        Some("widgets".to_string())
    );

    let ran = |app: &mut App, kind: char| {
        app.handle_key(key('C'));
        app.handle_key(key('C'));
        app.handle_key(key(kind));
        type_text(app, "owner/widgets");
        app.handle_key(Key::new(KeyCode::Enter));
        app.handle_key(Key::new(KeyCode::Enter));
        app.handle_key(key('$'));
        let out = app
            .nodes()
            .iter()
            .filter_map(|node| match node {
                wagit_view::node::Node::Process { command, .. }
                    if command.starts_with("git clone") =>
                {
                    Some(command.clone())
                }
                _ => None,
            })
            .next_back()
            .expect("the clone is recorded");
        app.handle_key(key('q'));
        out
    };

    assert!(
        ran(&mut app, 'u').contains("git@github.com:owner/widgets.git"),
        "[u] expands a bare name"
    );
    assert!(
        ran(&mut app, 'p').contains(" -- owner/widgets "),
        "[p] does not"
    );
}

/// A regular clone runs and re-points the session, as magit's own last act
/// is `magit-status-setup-buffer`.
#[test]
fn a_regular_clone_runs_and_repoints_the_session() {
    let repo = init_repo();
    let (_source_dir, url) = source();
    let into = tempfile::TempDir::new().expect("temp dir");
    let target = into.path().join("clone-here");
    let mut app = new_app(repo.path());

    app.handle_key(key('C'));
    app.handle_key(key('C'));
    app.handle_key(key('p'));
    type_text(&mut app, &url);
    app.handle_key(Key::new(KeyCode::Enter));
    // Replace the prefilled name with the path we want.
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        app.handle_key(Key::new(KeyCode::Backspace));
    }
    type_text(&mut app, target.to_str().expect("utf-8 path"));
    app.handle_key(Key::new(KeyCode::Enter));

    assert!(target.join(".git").is_dir(), "the clone has a worktree");
    assert_eq!(app.take_reopen().as_deref(), Some(target.as_path()));
}

/// A bare clone runs but does not re-point: `Repository::open` refuses a
/// bare repository, so magit's "then show the status buffer" half has
/// nowhere to go. The status row says where it landed instead.
#[test]
fn a_bare_clone_runs_but_does_not_repoint() {
    let repo = init_repo();
    let (_source_dir, url) = source();
    let into = tempfile::TempDir::new().expect("temp dir");
    let target = into.path().join("bare-here");
    let mut app = new_app(repo.path());

    app.handle_key(key('C'));
    app.handle_key(key('b'));
    app.handle_key(key('p'));
    type_text(&mut app, &url);
    app.handle_key(Key::new(KeyCode::Enter));
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        app.handle_key(Key::new(KeyCode::Backspace));
    }
    type_text(&mut app, target.to_str().expect("utf-8 path"));
    app.handle_key(Key::new(KeyCode::Enter));

    assert!(
        target.join("HEAD").is_file(),
        "a bare clone, so no .git dir"
    );
    assert!(!target.join(".git").exists());
    assert!(app.take_reopen().is_none(), "nothing wagit can open");
}

/// The row's own argument goes on the front of the switches, and the
/// switches are the popup's - checked through the `$` process buffer,
/// which records the argv as run.
#[test]
fn the_row_and_the_switches_both_reach_the_argv() {
    let repo = init_repo();
    let (_source_dir, url) = source();
    let into = tempfile::TempDir::new().expect("temp dir");
    let target = into.path().join("shallow-here");
    let mut app = new_app(repo.path());

    app.handle_key(key('C'));
    // -B --single-branch, and -o with a value.
    app.handle_key(key('-'));
    app.handle_key(key('B'));
    app.handle_key(key('-'));
    app.handle_key(key('o'));
    type_text(&mut app, "upstream");
    app.handle_key(Key::new(KeyCode::Enter));

    app.handle_key(key('s'));
    app.handle_key(key('p'));
    type_text(&mut app, &url);
    app.handle_key(Key::new(KeyCode::Enter));
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        app.handle_key(Key::new(KeyCode::Backspace));
    }
    type_text(&mut app, target.to_str().expect("utf-8 path"));
    app.handle_key(Key::new(KeyCode::Enter));

    app.handle_key(key('$'));
    let ran = app
        .nodes()
        .iter()
        .find_map(|node| match node {
            wagit_view::node::Node::Process { command, .. } if command.starts_with("git clone") => {
                Some(command.clone())
            }
            _ => None,
        })
        .expect("the clone is recorded");
    assert!(ran.contains("--depth=1"), "{ran}");
    assert!(ran.contains("--single-branch"), "{ran}");
    assert!(ran.contains("--origin=upstream"), "{ran}");
    assert!(ran.contains(" -- "), "the repository is separated: {ran}");
    assert_eq!(
        ran.find("--depth=1") < ran.find("--single-branch"),
        true,
        "the row's own argument comes first, as magit conses it on: {ran}"
    );
}
