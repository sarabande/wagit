//! `G` - `magit-refresh-all`: every buffer of the repository, not just
//! the one showing.
//!
//! The distinction only bites on a buffer that is **not** active, and a
//! buffer that is re-opened is re-read - so a test that reaches its
//! subject through `open_log` proves nothing at all. These reach it the
//! way the session does: `l`, `RET` into a revision buffer, then `q`,
//! which buries back onto the log's *captured* entries without a read.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn commit(repo: &std::path::Path, message: &str) {
    std::fs::write(repo.join("committed.txt"), format!("{message}\n")).unwrap();
    run(repo, &["commit", "-q", "-am", message]);
}

fn diff_line_texts(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::DiffLine { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn commit_summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

/// Opens the log, then steps into a commit's revision buffer - leaving
/// the log buffer holding entries that `q` will come back to without
/// re-reading them.
fn park_on_a_revision(driver: &mut TestDriver, app: &mut App) {
    app.open_log().expect("open_log");
    let commit_row = app
        .nodes()
        .iter()
        .position(|node| matches!(node, Node::Commit { .. }))
        .expect("the log lists a commit");
    app.select(commit_row);
    driver.press(app, Key::new(KeyCode::Enter));
}

/// The case the whole ticket is about. The log buffer is open but not
/// active, the repository moves underneath it, and `G` has to bring it
/// up to date - `q` then lands on entries that include the new commit.
#[test]
fn refresh_all_updates_a_log_buffer_that_is_not_showing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    park_on_a_revision(&mut driver, &mut app);

    commit(repo.path(), "made while the log was parked");
    app.refresh_all().expect("refresh_all");

    driver.press(&mut app, Key::char('q'));
    assert!(
        commit_summaries(&app)
            .iter()
            .any(|summary| summary == "made while the log was parked"),
        "the log buffer caught up: {:?}",
        commit_summaries(&app)
    );
}

/// The control, and the reason the test above means anything: plain `g`
/// refreshes the buffer point is in and the status snapshot, so the
/// parked log buffer stays exactly as it was. Without this, `G` being a
/// mere synonym for `g` would pass unnoticed.
#[test]
fn plain_refresh_leaves_a_parked_log_buffer_alone() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    park_on_a_revision(&mut driver, &mut app);

    commit(repo.path(), "made while the log was parked");
    app.refresh().expect("refresh");

    driver.press(&mut app, Key::char('q'));
    assert!(
        !commit_summaries(&app)
            .iter()
            .any(|summary| summary == "made while the log was parked"),
        "plain `g` refreshes only the buffer point is in: {:?}",
        commit_summaries(&app)
    );
}

/// `G` is bound in `magit-mode-map` beside `g`, not in the status
/// buffer's own map, so it works wherever you are - here, from inside the
/// revision buffer the log was parked behind.
#[test]
fn the_g_key_refreshes_from_any_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    park_on_a_revision(&mut driver, &mut app);

    commit(repo.path(), "made while the log was parked");
    driver.press(&mut app, Key::char('G'));

    driver.press(&mut app, Key::char('q'));
    assert!(
        commit_summaries(&app)
            .iter()
            .any(|summary| summary == "made while the log was parked"),
        "pressing G from the revision buffer refreshed the log behind it"
    );
}

/// The diff buffer is re-read too, which is the point of it holding its
/// `DiffQuery` beside the answer that query produced. Plain `g` does not
/// touch it - that predates `G` and is left alone by it - so this is a
/// second, independent way `G` differs.
#[test]
fn refresh_all_re_reads_an_open_diff_buffer() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "first edit\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('d'));
    driver.press(&mut app, Key::char('w'));
    assert!(
        diff_line_texts(&app)
            .iter()
            .any(|line| line == "first edit"),
        "the diff buffer opened on the first edit: {:?}",
        diff_line_texts(&app)
    );

    std::fs::write(repo.path().join("committed.txt"), "second edit\n").unwrap();
    driver.press(&mut app, Key::char('G'));

    assert!(
        diff_line_texts(&app)
            .iter()
            .any(|line| line == "second edit"),
        "and `G` re-ran its query: {:?}",
        diff_line_texts(&app)
    );
}

/// A buffer that can no longer be read must not take `G` down with it,
/// and above all must not take it down *permanently*. Open a cherry
/// buffer against a branch, bury it, delete the branch: `bury` does not
/// drop the buffer, so the query stays unrunnable for the rest of the
/// session. `?`-chaining made every later `G` fail on it - from any
/// buffer, refreshing nothing else - which is how this was found.
///
/// Magit gets here by ignoring git's exit code (`magit--git-insert` with
/// `magit-git-debug` nil), so its `dolist` simply carries on. wagit
/// reports the failure, because the status row is where a failed command
/// belongs - but only after refreshing everything it could.
#[test]
fn a_buffer_that_can_no_longer_be_read_does_not_stop_the_others() {
    let repo = init_repo();
    run(repo.path(), &["branch", "feature"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_cherry_buffer("feature", "main")
        .expect("open the cherry buffer");
    driver.press(&mut app, Key::char('q'));
    park_on_a_revision(&mut driver, &mut app);
    run(repo.path(), &["branch", "-D", "feature"]);

    commit(repo.path(), "made while the log was parked");
    let reported = app.refresh_all();

    assert!(
        reported.is_err(),
        "the unreadable buffer is reported, not swallowed"
    );
    driver.press(&mut app, Key::char('q'));
    assert!(
        commit_summaries(&app)
            .iter()
            .any(|summary| summary == "made while the log was parked"),
        "and the log was refreshed anyway: {:?}",
        commit_summaries(&app)
    );
}

/// The refs buffer's own query is re-run - the focus lives on the buffer
/// precisely so it can be. Nothing pinned this for `g` either, so the
/// claim was untested in both directions until now.
///
/// Reached by parking on a revision, exactly like the log test: a first
/// cut asserted after calling `open_refs_buffer` again, which re-reads,
/// and so passed with `the refs buffer's own re-read` stubbed out entirely. The mutation
/// caught it.
#[test]
fn refresh_all_updates_a_refs_buffer_that_is_not_showing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_refs_buffer("HEAD".to_string(), Default::default())
        .expect("open the refs buffer");
    let ref_row = app
        .nodes()
        .iter()
        .position(|node| matches!(node, Node::Ref { .. }))
        .expect("the refs buffer lists a ref");
    app.select(ref_row);
    driver.press(&mut app, Key::new(KeyCode::Enter));

    run(repo.path(), &["branch", "added-while-away"]);
    app.refresh_all().expect("refresh_all");

    driver.press(&mut app, Key::char('q'));
    assert!(
        app.nodes()
            .iter()
            .any(|node| matches!(node, Node::Ref { id, .. } if id.ends_with("added-while-away"))),
        "the refs buffer lists the new branch without being re-opened"
    );
}

/// The `$` buffer is a snapshot taken when it opens, so `G` re-takes it -
/// and re-takes it *in place*, keeping point where it was. Rebuilding it
/// with `ProcessBuffer::open` would jump the cursor to the last row and
/// re-expand every entry you had folded, in the buffer you are standing
/// in.
#[test]
fn refresh_all_re_reads_the_process_log_without_moving_point() {
    let repo = init_repo();
    // The change has to exist *before* the app takes its snapshot, or
    // `stage_all` finds nothing to stage and runs no git at all - leaving
    // an empty process log and a test that proves nothing. It did, on the
    // first cut of this test.
    std::fs::write(repo.path().join("committed.txt"), "changed\n").unwrap();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.stage_all().expect("a git write, which the log records");
    app.unstage_all().expect("and a second one");

    driver.press(&mut app, Key::char('$'));
    assert!(
        app.nodes()
            .iter()
            .filter(|node| matches!(node, Node::Process { .. }))
            .count()
            >= 2,
        "two recorded commands, so there is somewhere to move point *from*"
    );
    app.select(0);

    app.refresh_all().expect("refresh_all");

    assert_eq!(
        app.selected(),
        Some(0),
        "point stayed at the top rather than snapping to the newest entry, \
         which is what rebuilding with `ProcessBuffer::open` would do"
    );
    assert!(
        app.nodes()
            .iter()
            .any(|node| matches!(node, Node::Process { .. })),
        "and the log still renders"
    );
}

/// The stashes buffer, parked the same way: `z l` opens it, `RET` on a
/// row parks it behind the stash's own diff, and `q` comes back to the
/// rows it was holding - never to a fresh read, which is what makes this
/// about `G` rather than about re-opening.
#[test]
fn refresh_all_updates_a_stashes_buffer_that_is_not_showing() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "first\n").unwrap();
    run(repo.path(), &["stash", "push", "-q", "-m", "first stash"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('z'));
    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    std::fs::write(repo.path().join("committed.txt"), "second\n").unwrap();
    run(
        repo.path(),
        &["stash", "push", "-q", "-m", "made while parked"],
    );
    app.refresh_all().expect("refresh_all");

    driver.press(&mut app, Key::char('q'));
    let messages: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Stash { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        messages,
        vec![
            "On main: made while parked".to_string(),
            "On main: first stash".to_string(),
        ],
        "the stashes buffer caught up"
    );
}

/// A buffer that was never opened is never read: magit refreshes the
/// repository's *live* buffers, and until `Y` there is no cherry buffer
/// here at all.
///
/// The trap this guards is concrete, not hypothetical. Held as a value
/// with an `empty()` default, the cherry buffer's query is two empty
/// strings, and refreshing it runs `git cherry -v "" ""` - checked
/// against a real git, which answers `fatal: unknown commit`. So a
/// version that refreshed unconditionally would fail this call rather
/// than quietly wasting a read.
///
/// Under `Option` that is structurally impossible, which makes this a
/// guard against a future refactor rather than against today's code -
/// worth saying plainly, since a green test otherwise implies more than
/// it proves.
#[test]
fn refresh_all_is_a_no_op_when_nothing_has_been_opened() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.refresh_all()
        .expect("nothing has been opened, so there is nothing to re-read");
}

/// `G` refreshes the reflog buffer. It sits in `refresh_all`'s list and was
/// asserted by nothing until this test - one of two arms the hand-written
/// array carried unobserved.
///
/// **The buffer is never reopened**, which is the whole difficulty: `l r`
/// re-reads, so observing the result through a second `l r` would pass
/// with `refresh_all` gutted. Only the *diff* buffer has a `return_to`, so
/// there is no burying back onto captured entries here either. Leaving it
/// active and calling `refresh_all` directly is what isolates the array.
#[test]
fn refresh_all_updates_a_reflog_buffer() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('r'));
    let before = reflog_summaries(&app);

    commit(repo.path(), "made behind the buffer's back");
    app.refresh_all().expect("refresh_all");

    let after = reflog_summaries(&app);
    assert!(
        after.len() > before.len(),
        "the reflog buffer caught up without being reopened: {before:?} then {after:?}"
    );
}

/// And the modules-list buffer - the other unobserved arm, by the same
/// route and for the same reason.
#[test]
fn refresh_all_updates_a_modules_buffer() {
    let repo = init_repo();
    let module = init_repo();
    let second = init_repo();
    let add = |path: &std::path::Path, name: &str| {
        run(
            repo.path(),
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                path.to_str().expect("utf-8"),
                name,
            ],
        );
        run(repo.path(), &["commit", "-q", "-m", "add a module"]);
    };
    add(module.path(), "mod");

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('o'));
    driver.press(&mut app, Key::char('l'));
    assert_eq!(module_paths(&app), vec!["mod".to_string()]);

    add(second.path(), "other");
    app.refresh_all().expect("refresh_all");

    assert_eq!(
        module_paths(&app),
        vec!["mod".to_string(), "other".to_string()],
        "the modules buffer caught up without being reopened"
    );
}

fn reflog_summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Reflog { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

fn module_paths(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Submodule { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect()
}

/// `magit-log-select`'s buffer is refreshable like any other (#121), and
/// this is the test ADR 0007 asks for: a buffer that gains a `Refresh`
/// impl and a `refresh_buffer` arm with nothing asserting it is exactly
/// the silent gap that ADR exists to close - *"two of its eight entries
/// had nothing asserting them"*.
///
/// It reaches the buffer the way the session does rather than by
/// re-opening it, which would re-read and prove nothing: `r k` opens the
/// selection, `RET` visits a candidate's revision buffer, and `q` buries
/// back onto the selection's *captured* entries.
///
/// **That return is the affordance the whole buffer exists for** - going
/// to look at a commit and coming back to the still-pending pick is what
/// a single-select picker cannot do - so this pins it as well as the
/// refresh.
#[test]
fn refresh_all_updates_a_log_select_buffer_that_is_not_showing() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('r'));
    driver.press(&mut app, Key::char('k'));
    assert!(
        matches!(
            app.view().header,
            wagit_view::Header::Log { subject } if subject.contains("to remove it")
        ),
        "the selection is open"
    );

    // Park it: visit a candidate, which is an ordinary log binding.
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(
        matches!(app.view().header, wagit_view::Header::Revision { .. }),
        "RET visited the candidate"
    );

    commit(repo.path(), "made while away");
    app.refresh_all().expect("refresh_all");

    driver.press(&mut app, Key::char('q'));
    assert!(
        matches!(
            app.view().header,
            wagit_view::Header::Log { subject } if subject.contains("to remove it")
        ),
        "`q` came back to the still-pending selection, not to status"
    );
    assert!(
        app.nodes().iter().any(
            |node| matches!(node, Node::Commit { summary, .. } if summary == "made while away")
        ),
        "and it lists the commit made while the buffer was parked, \
         without having been re-opened"
    );
}
