//! The popups whose *rendering* lives here: an open input step and a
//! confirmation both come out of `modal_view::lines`, so exercising them
//! needs `wagit-render`'s own code and not just `App`.
//!
//! Everything else this file used to hold - twenty-seven tests that only
//! drive `App` and assert on `view().modal` - moved to
//! `wagit-app/tests/popups.rs`. A test needing no `wagit-render` code has
//! no business making `wagit-app` a dev-dependency of the crate that
//! renders it.

mod support;

use support::{TestDriver, init_repo, new_driver, run};
use wagit_app::App;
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

/// Flat text for the two popups that render as lines: the log view, and any
/// open input sub-step.
/// `modal_view::lines` returns styled `Line`s now that the log popup
/// renders its diff with the same faces as the status buffer; these tests
/// assert on text, so flatten each line's spans back to a `String`.
fn lines(app: &App) -> Vec<String> {
    wagit_render::modal_view::lines(&modal_of(app), &wagit_render::theme::default_theme(), 40)
        .expect("this modal renders as lines")
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect()
        })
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

fn head_message(repo: &std::path::Path) -> String {
    let o = std::process::Command::new("git")
        .args(["log", "-1", "--format=%B"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

fn commit_count(repo: &std::path::Path) -> usize {
    let o = std::process::Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .current_dir(repo)
        .output()
        .unwrap();
    String::from_utf8_lossy(&o.stdout)
        .trim()
        .parse()
        .unwrap_or(0)
}

#[test]
fn branch_transient_b_is_a_picker_that_lists_and_filters_branches() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature-one"]);
    run(repo.path(), &["branch", "feature-two"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('b'));
    let l = lines(&app);
    assert!(l.iter().any(|l| l.contains("feature-one")));
    assert!(l.iter().any(|l| l.contains("feature-two")));
    assert!(l.iter().any(|l| l.contains("main")));

    type_message(&mut driver, &mut app, "feature-t");
    let l = lines(&app);
    assert!(l.iter().any(|l| l.contains("feature-two")));
    assert!(!l.iter().any(|l| l.contains("feature-one")));
    assert!(!l.iter().any(|l| l.contains("main")));

    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), "feature-two");
}

#[test]
fn branch_transient_b_falls_back_to_typed_text_when_nothing_matches() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v1"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_branch_transient();
    driver.press(&mut app, key('b'));
    type_message(&mut driver, &mut app, "v1"); // a tag, not a branch - absent from the picker's candidate list
    let l = lines(&app);
    assert!(
        !l.iter()
            .any(|line| line.starts_with('>') || line.starts_with("  main"))
    );

    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(app.view().modal.is_none());
    assert_eq!(current_branch(repo.path()), ""); // detached HEAD at the tag
    let describe = std::process::Command::new("git")
        .args(["describe", "--tags", "--exact-match"])
        .current_dir(repo.path())
        .output()
        .unwrap();
    assert_eq!(String::from_utf8_lossy(&describe.stdout).trim(), "v1");
}

/// End to end through the popup: `z` prompts for a message, Enter stashes.
/// Before this the Stash column was entirely dimmed - wagit could apply,
/// pop and drop stashes, but had no way to make one.
#[test]
fn stash_transient_z_prompts_for_a_message_and_creates_a_stash() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_stash_transient();
    driver.press(&mut app, key('z'));

    // The switch/action grid gives way to the input step.
    assert!(
        lines(&app).iter().any(|l| l.contains("Stash message")),
        "prompt is shown: {:?}",
        lines(&app)
    );

    type_message(&mut driver, &mut app, "from the popup");
    driver.press(&mut app, key_code(KeyCode::Enter));

    assert!(
        app.view().modal.is_none(),
        "the popup closes once the command runs"
    );
    assert_eq!(stash_count(repo.path()), 1);
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nline2\nline3\n",
        "the working tree is reverted, and the status buffer refreshed behind the popup"
    );
}

/// Dropping a stash is irreversible and had no test at all until now - the
/// `k` path was live but unexercised, so routing it through a confirmation
/// broke nothing and proved nothing.
#[test]
fn stash_transient_drop_asks_first_and_names_the_stash() {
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

    let prompt = lines(&app).join(" ");
    assert!(
        prompt.contains("stash@{0}"),
        "the prompt names which stash: {prompt}"
    );
    assert_eq!(
        stash_count(repo.path()),
        1,
        "nothing dropped until answered"
    );

    driver.press(&mut app, key('y'));
    assert!(app.view().modal.is_none());
    assert_eq!(stash_count(repo.path()), 0, "and now it is gone");
}

/// Magit's `c a` opens HEAD's existing message for editing. Starting blank
/// made "amend the staged changes, keep the message" inexpressible - and
/// submitting the blank field made git abort.
#[test]
fn amend_opens_with_heads_existing_message() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key('a'));

    assert!(
        lines(&app).iter().any(|l| l == "initial commit"),
        "prefilled: {:?}",
        lines(&app)
    );

    // Accepting it unchanged now amends instead of aborting.
    driver.press(&mut app, key_code(KeyCode::Enter));
    assert!(
        app.view().modal.is_none(),
        "no error: {:?}",
        app.view().modal.is_some()
    );
    assert_eq!(head_message(repo.path()), "initial commit");
    assert_eq!(
        commit_count(repo.path()),
        1,
        "amended rather than adding a commit"
    );
}

#[test]
fn reword_also_opens_with_the_existing_message() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_commit_transient();
    driver.press(&mut app, key('w'));
    assert!(
        lines(&app).iter().any(|l| l == "initial commit"),
        "prefilled: {:?}",
        lines(&app)
    );
}

/// `K` over a region renders `magit-confirm`'s **multi-line** prompt: the
/// files one per line, a blank line, then the count question
/// (magit-base.el:889). `modal_view::lines` had been folding a whole
/// `Confirm` prompt into a single `Line`, which drew the embedded
/// newlines rather than breaking on them (#128).
///
/// **Not the first prompt of this shape**, though #128 said so:
/// `dispatch::rebase`'s published/amend asserts have built it since #59
/// and rendered wrongly all along - see the test below, which is the
/// regression that bug never had.
#[test]
fn a_region_confirmation_renders_one_line_per_file() {
    let repo = init_repo();
    for name in ["a.txt", "b.txt"] {
        std::fs::write(repo.path().join(name), "x\n").unwrap();
    }
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "two"]);
    for name in ["a.txt", "b.txt"] {
        std::fs::write(repo.path().join(name), "y\n").unwrap();
    }

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let row = |app: &App, path: &str| {
        (0..app.nodes().len())
            .find(|&i| matches!(&app.nodes()[i], Node::File { path: p, .. } if p == path))
            .unwrap_or_else(|| panic!("no File row for {path}"))
    };

    app.select(row(&app, "a.txt"));
    driver.press(&mut app, Key::ctrl(KeyCode::Char(' ')));
    app.select(row(&app, "b.txt"));
    driver.press(&mut app, key('K'));

    assert_eq!(
        lines(&app),
        vec![
            "a.txt".to_string(),
            "b.txt".to_string(),
            String::new(),
            "Untrack 2 files? (y or n)".to_string(),
        ],
        "one line per file, magit's blank separator, then the question"
    );
}

/// The regression the pre-existing bug never had.
///
/// `dispatch::rebase`'s `published_prompt` and `amend_prompt` have built
/// `branches.join("\n") + "\n\n" + question` since #59 - magit's
/// `magit-confirm` shape for several items - and a `Confirm` was rendered
/// as **one** `Line`, so those newlines were drawn rather than broken on.
/// #128 fixed it as a side effect of needing the same shape for `K` and
/// claimed to be the first user of it; it was the third.
///
/// Driven through `modal_view::lines` directly rather than through a
/// rebase: the bug is in the renderer, and staging a rebase over commits
/// published to several branches would test `published_prompt`'s wording
/// instead, which is not what broke.
#[test]
fn a_confirm_prompt_breaks_on_its_own_newlines() {
    let prompt = "origin/main\norigin/release\n\n\
                  Some of these commits have already been published to 2 \
                  public branches. Do you really want to modify them?";
    let modal = ModalView::Confirm {
        prompt: std::borrow::Cow::Borrowed(prompt),
    };

    let rendered: Vec<String> =
        wagit_render::modal_view::lines(&modal, &wagit_render::theme::default_theme(), 60)
            .expect("a confirmation renders as lines")
            .iter()
            .map(|line| {
                line.spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>()
            })
            .collect();

    assert_eq!(rendered.len(), 4, "two branches, a blank, the question");
    assert_eq!(rendered[0], "origin/main");
    assert_eq!(rendered[1], "origin/release");
    assert_eq!(rendered[2], "", "magit's blank separator survives");
    assert!(rendered[3].starts_with("Some of these commits"));
    assert!(
        rendered.iter().all(|line| !line.contains('\n')),
        "no line still carries a newline of its own: {rendered:?}"
    );
}
