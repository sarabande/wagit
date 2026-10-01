//! `C`, magit's `magit-clone`: its four rows, its six switches, and the
//! `magit-read-char-case` its repository prompt opens with.

mod support;

use support::{TestDriver, init_repo, new_driver};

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
/// The `git clone` the issuing repository recorded. The session
/// re-points after a clone, so the entry lives with the repository that
/// ran it rather than the new one.
fn cloned_with(repo: &std::path::Path) -> String {
    let issuing: Box<dyn GitService> = Box::new(Repository::open(repo).expect("open repo"));
    issuing
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .find(|command| command.starts_with("git clone"))
        .expect("the clone is recorded")
}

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
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('C'));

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
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('C'));
    driver.press(&mut app, key('C'));

    assert_eq!(
        prompt(&app).as_deref(),
        Some("Clone from [u]rl or name, [p]ath, [l]ocal url, [b]undle")
    );
    assert!(
        typed(&app).is_none(),
        "a char-case has nothing to edit, so it is not drawn as an editor"
    );
    // A key that is not offered is ignored, as magit's own prompt loops.
    driver.press(&mut app, key('z'));
    assert_eq!(
        prompt(&app).as_deref(),
        Some("Clone from [u]rl or name, [p]ath, [l]ocal url, [b]undle")
    );

    driver.press(&mut app, key('l'));
    assert_eq!(prompt(&app).as_deref(), Some("Clone repository: file://"));
}

/// The destination is prefilled from the url, as
/// `magit-clone--url-to-name` does: the last segment, minus `.git`.
#[test]
fn the_destination_is_prefilled_from_the_url() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    for (kind, entered, expected) in [
        ('u', "https://example.com/owner/widgets.git", "widgets"),
        ('u', "git@example.com:owner/widgets.git", "widgets"),
        ('u', "gh:owner/widgets", "widgets"),
        ('p', "/tmp/some/place", "place"),
        ('b', "/tmp/some/thing.bundle", "thing.bundle"),
    ] {
        driver.press(&mut app, key('C'));
        driver.press(&mut app, key('C'));
        driver.press(&mut app, key(kind));
        type_text(&mut driver, &mut app, entered);
        driver.press(&mut app, Key::new(KeyCode::Enter));

        assert_eq!(prompt(&app).as_deref(), Some("Clone to"));
        assert_eq!(typed(&app).as_deref(), Some(expected), "for {entered}");
        driver.press(&mut app, Key::new(KeyCode::Esc));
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
    let mut driver = new_driver(repo.path());

    let mut destination = |app: &mut App, kind: char, typed_in: &str| {
        driver.press(app, key('C'));
        driver.press(app, key('C'));
        driver.press(app, key(kind));
        type_text(&mut driver, app, typed_in);
        driver.press(app, Key::new(KeyCode::Enter));
        let prefill = typed(app);
        driver.press(app, Key::new(KeyCode::Esc));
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

    let mut ran = |app: &mut App, kind: char| {
        driver.press(app, key('C'));
        driver.press(app, key('C'));
        driver.press(app, key(kind));
        type_text(&mut driver, app, "owner/widgets");
        driver.press(app, Key::new(KeyCode::Enter));
        driver.press(app, Key::new(KeyCode::Enter));
        driver.press(app, key('$'));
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
        driver.press(app, key('q'));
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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('C'));
    driver.press(&mut app, key('C'));
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, &url);
    driver.press(&mut app, Key::new(KeyCode::Enter));
    // Replace the prefilled name with the path we want.
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(target.join(".git").is_dir(), "the clone has a worktree");
    assert_eq!(driver.last_reopen(), Some(target.as_path()));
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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('C'));
    driver.press(&mut app, key('b'));
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, &url);
    driver.press(&mut app, Key::new(KeyCode::Enter));
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        target.join("HEAD").is_file(),
        "a bare clone, so no .git dir"
    );
    assert!(!target.join(".git").exists());
    assert!(driver.last_reopen().is_none(), "nothing wagit can open");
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
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('C'));
    // -B --single-branch, and -o with a value.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('B'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('o'));
    type_text(&mut driver, &mut app, "upstream");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, &url);
    driver.press(&mut app, Key::new(KeyCode::Enter));
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // Read from the repository the clone was *issued* in, not through `$`.
    // The session has re-pointed at the new clone by now - which is what
    // the event loop has always done and what the driver now does in a
    // test too - so its process buffer is the new repository's, and empty.
    // The process log is scoped per repository, so the entry lives with
    // the one that ran it.
    let issuing: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open repo"));
    let ran = issuing
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .find(|command| command.starts_with("git clone"))
        .expect("the clone is recorded");
    assert!(ran.contains("--depth=1"), "{ran}");
    assert!(ran.contains("--single-branch"), "{ran}");
    assert!(ran.contains("--origin=upstream"), "{ran}");
    assert!(ran.contains(" -- "), "the repository is separated: {ran}");
    assert!(
        ran.find("--depth=1") < ran.find("--single-branch"),
        "the row's own argument comes first, as magit conses it on: {ran}"
    );
}

/// **`C -s` reads a depth under a prefix argument** (#155).
///
/// `(interactive (append (magit-clone-read-args) (list (if
/// current-prefix-arg (read-number "Depth: " 1) 1))))` - magit-clone.el:185.
/// The prefix is a *gate* on a separate read; it never supplies the number
/// itself, which is what an older doc on `CloneKind::Shallow` claimed.
///
/// The depth is asked **last**, after the repository and the directory,
/// because that is where `magit-clone-read-args` leaves off. That is also
/// what makes this row need a prefix surviving an open step sequence:
/// magit does all of it inside one command invocation, wagit over several
/// keypresses.
#[test]
fn a_prefix_argument_reads_the_shallow_clone_depth() {
    let repo = init_repo();
    let dest = tempfile::tempdir().expect("dest");
    let target = dest.path().join("shallow");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('C'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('s'));
    // The three ordinary reads first.
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, repo.path().to_str().unwrap());
    driver.press(&mut app, Key::new(KeyCode::Enter));
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // Then, and only under the prefix, the depth.
    assert_eq!(
        prompt(&app).as_deref(),
        Some("Depth"),
        "the depth is asked last, as magit asks it last"
    );
    type_text(&mut driver, &mut app, "2");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        cloned_with(repo.path()).contains("--depth=2"),
        "the answer reached git: {}",
        cloned_with(repo.path())
    );
}

/// The control: without the prefix there is no question, and magit's
/// own default depth of 1 is used.
#[test]
fn without_a_prefix_the_shallow_clone_takes_depth_one() {
    let repo = init_repo();
    let dest = tempfile::tempdir().expect("dest");
    let target = dest.path().join("shallow");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('C'));
    driver.press(&mut app, key('s'));
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, repo.path().to_str().unwrap());
    driver.press(&mut app, Key::new(KeyCode::Enter));
    let prefill = typed(&app).expect("a prefilled destination");
    for _ in 0..prefill.len() {
        driver.press(&mut app, Key::new(KeyCode::Backspace));
    }
    type_text(&mut driver, &mut app, target.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        cloned_with(repo.path()).contains("--depth=1"),
        "magit's own default, with nothing asked: {}",
        cloned_with(repo.path())
    );
}
