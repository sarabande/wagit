//! The log popup's four rows that log over *other* refs - `o`
//! (`magit-log-other`), `L` (`magit-log-branches`), `b`
//! (`magit-log-all-branches`) and `a` (`magit-log-all`).
//!
//! They are one read with four ref sets, and the sets are not guessable
//! from the row names: `L` and `b` name `HEAD` explicitly when it is
//! detached (`--branches` alone would not reach a detached head) and `a`
//! never does, because `--all` already includes it.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::Node;
use wagit_view::{Header, ModalView};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn header(app: &App) -> Option<String> {
    match app.view().header {
        Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

fn summaries(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect()
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

/// One commit per ref kind, each reachable from exactly one place:
///
/// * `initial commit` - on `main`, so every row shows it
/// * `on topic` - a local branch other than the checked-out one (`L`)
/// * `on the remote` - a remote-tracking ref only (`b`)
/// * `tagged only` - a tag only (`a`)
///
/// The last two are made by committing on a scratch branch and then
/// deleting it, which is what leaves the commit reachable from one ref and
/// nothing else.
fn repo_with_every_ref_kind() -> tempfile::TempDir {
    let repo = init_repo();
    let commit = |branch: &str, file: &str, message: &str| {
        run(repo.path(), &["checkout", "-q", "-b", branch]);
        std::fs::write(repo.path().join(file), "x\n").expect("write");
        run(repo.path(), &["add", file]);
        run(repo.path(), &["commit", "-q", "-m", message]);
    };

    commit("topic", "topic.txt", "on topic");
    run(repo.path(), &["checkout", "-q", "main"]);

    commit("scratch-remote", "remote.txt", "on the remote");
    run(
        repo.path(),
        &["update-ref", "refs/remotes/origin/other", "HEAD"],
    );
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["branch", "-qD", "scratch-remote"]);

    commit("scratch-tag", "tagged.txt", "tagged only");
    run(repo.path(), &["tag", "v1"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    run(repo.path(), &["branch", "-qD", "scratch-tag"]);

    repo
}

/// `magit-log-branches`: `("--branches")` with a branch checked out. The
/// remote-only and tag-only commits are absent, which is what makes this
/// row different from `b` and `a` rather than a wording change.
#[test]
fn l_l_upper_logs_the_local_branches() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('L'));

    assert!(app.view().modal.is_none(), "the popup closed");
    assert_eq!(header(&app).as_deref(), Some("Commits in --branches"));
    let shown = summaries(&app);
    assert!(shown.contains(&"on topic".to_string()), "{shown:?}");
    assert!(shown.contains(&"initial commit".to_string()), "{shown:?}");
    assert!(!shown.contains(&"on the remote".to_string()), "{shown:?}");
    assert!(!shown.contains(&"tagged only".to_string()), "{shown:?}");
}

/// Detached, the same row passes `("HEAD" "--branches")`. `--branches`
/// alone would not reach a detached head, which is the whole reason magit
/// writes the conditional - and the reason this cannot be read off the
/// row's name.
#[test]
fn l_l_upper_names_head_as_well_when_it_is_detached() {
    let repo = repo_with_every_ref_kind();
    run(repo.path(), &["checkout", "-q", "--detach", "v1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('L'));

    assert_eq!(header(&app).as_deref(), Some("Commits in HEAD --branches"));
    let shown = summaries(&app);
    assert!(
        shown.contains(&"tagged only".to_string()),
        "the detached head's own commit: {shown:?}"
    );
    assert!(shown.contains(&"on topic".to_string()), "{shown:?}");
}

/// `magit-log-all-branches`: local branches *and* remotes, so the
/// remote-only commit appears where `L` left it out. The tag-only one
/// still does not.
#[test]
fn l_b_adds_the_remote_branches() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('b'));

    assert_eq!(
        header(&app).as_deref(),
        Some("Commits in --branches --remotes")
    );
    let shown = summaries(&app);
    assert!(shown.contains(&"on the remote".to_string()), "{shown:?}");
    assert!(shown.contains(&"on topic".to_string()), "{shown:?}");
    assert!(!shown.contains(&"tagged only".to_string()), "{shown:?}");
}

#[test]
fn l_b_names_head_as_well_when_it_is_detached() {
    let repo = repo_with_every_ref_kind();
    run(repo.path(), &["checkout", "-q", "--detach", "v1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('b'));

    assert_eq!(
        header(&app).as_deref(),
        Some("Commits in HEAD --branches --remotes")
    );
}

/// `magit-log-all` is `("--all")` and nothing else - **no** `HEAD` arm,
/// detached or not, because `--all` includes `HEAD` already. That is the
/// "more than one flag" difference between this row and `b`, and the one
/// a name-based guess gets wrong.
#[test]
fn l_a_is_all_references_and_never_names_head() {
    let repo = repo_with_every_ref_kind();
    run(repo.path(), &["checkout", "-q", "--detach", "v1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('a'));

    assert_eq!(
        header(&app).as_deref(),
        Some("Commits in --all"),
        "detached, and still no HEAD arm"
    );
    let shown = summaries(&app);
    assert!(shown.contains(&"tagged only".to_string()), "{shown:?}");
    assert!(shown.contains(&"on the remote".to_string()), "{shown:?}");
    assert!(shown.contains(&"on topic".to_string()), "{shown:?}");
}

/// `magit-log-other` reads its revs: `magit-log-read-revs` completes over
/// `magit-list-refnames nil t` and passes REQUIRE-MATCH `'any`, so a rev
/// git resolves but no ref names is accepted too.
#[test]
fn l_o_reads_a_rev_and_logs_it() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));
    type_text(&mut driver, &mut app, "topic");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(header(&app).as_deref(), Some("Commits in topic"));
    let shown = summaries(&app);
    assert!(shown.contains(&"on topic".to_string()), "{shown:?}");
    assert!(!shown.contains(&"tagged only".to_string()), "{shown:?}");
}

/// "one or more revs read from the minibuffer", split on magit's own
/// `[, ]` - `magit-completing-read-multiple` with `crm-separator`, then
/// `(split-string ... "[, ]" t)`.
#[test]
fn l_o_takes_more_than_one_rev() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));
    type_text(&mut driver, &mut app, "topic v1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(header(&app).as_deref(), Some("Commits in topic v1"));
    let shown = summaries(&app);
    assert!(shown.contains(&"on topic".to_string()), "{shown:?}");
    assert!(shown.contains(&"tagged only".to_string()), "{shown:?}");
}

/// REQUIRE-MATCH `'any` "does not require a match but does require
/// non-empty input", so an empty answer leaves the question standing.
#[test]
fn l_o_refuses_an_empty_answer() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "still asking"
    );
}

/// The candidates are `magit-list-refnames nil t` - branches, remotes and
/// tags, *plus* the special refnames that exist. This is the one call site
/// in wagit that passes INCLUDE-SPECIAL non-nil, so `HEAD` is a candidate
/// here where it is only ever a default elsewhere.
#[test]
fn l_o_completes_over_refnames_and_head() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('o'));

    let Some(ModalView::Input {
        candidates: Some(list),
        ..
    }) = app.view().modal
    else {
        panic!("a picker")
    };
    let shown: Vec<&str> = list.matches;
    assert!(shown.contains(&"topic"), "{shown:?}");
    assert!(shown.contains(&"origin/other"), "{shown:?}");
    assert!(shown.contains(&"v1"), "{shown:?}");
    assert!(shown.contains(&"HEAD"), "the special refname: {shown:?}");
}

/// The revs are the buffer's, not the row's: `magit-log-refresh` re-reads
/// `magit-buffer-revisions` and only replaces the *arguments*. Refreshing
/// a log opened over `--all` must not quietly walk back to `HEAD`.
#[test]
fn refreshing_the_buffer_keeps_the_revs_it_was_opened_over() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('a'));

    driver.press(&mut app, key('L'));
    driver.press(&mut app, key('g'));

    assert_eq!(header(&app).as_deref(), Some("Commits in --all"));
    assert!(
        summaries(&app).contains(&"tagged only".to_string()),
        "still every reference: {:?}",
        summaries(&app)
    );
}

/// `--graph` and `--reverse` cannot be passed together - git refuses - and
/// `magit-log-refresh-buffer` drops the graph. That rule is the read's,
/// not the row's, so it applies to a log over every ref exactly as it does
/// to one over `HEAD`.
///
/// The same row without `-r` is what makes this mean anything: `--all`
/// over four separate tips draws lanes, so the absence of graph lines
/// afterwards is the graph being *dropped* rather than never drawn.
#[test]
fn reversing_drops_the_graph_over_all_references() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    let graph_lines = |app: &App| {
        app.nodes()
            .iter()
            .filter(|node| matches!(node, Node::GraphLine { .. }))
            .count()
    };

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('a'));
    assert!(graph_lines(&app) > 0, "lanes, with the graph on");

    driver.press(&mut app, key('l'));
    // `-r`, the reverse switch, then `a`.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('r'));
    driver.press(&mut app, key('a'));

    assert_eq!(header(&app).as_deref(), Some("Commits in --all in reverse"));
    assert_eq!(
        summaries(&app).len(),
        4,
        "git ran rather than refusing: {:?}",
        summaries(&app)
    );
    assert_eq!(graph_lines(&app), 0, "the graph was dropped");
}

/// `magit-log-header-line-sentence`'s third clause, which the revs work
/// brought with it: a log limited to files says so. Its fourth, `-L`'s own
/// argument, has nothing to print here - wagit does not trace lines.
#[test]
fn the_header_says_what_the_log_is_limited_to() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    // The `--` chord is the two characters `-` `-`, then the value.
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('-'));
    type_text(&mut driver, &mut app, "topic.txt");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('L'));

    assert_eq!(
        header(&app).as_deref(),
        Some("Commits in --branches touching topic.txt")
    );
    assert_eq!(summaries(&app), vec!["on topic".to_string()]);
}

/// `l` itself is unchanged: `magit-log-current` logs the checked-out
/// branch, and `magit-log-header-line-sentence` names it.
#[test]
fn l_l_still_logs_the_current_branch() {
    let repo = repo_with_every_ref_kind();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('l'));
    driver.press(&mut app, key('l'));

    assert_eq!(header(&app).as_deref(), Some("Commits in main"));
    let shown = summaries(&app);
    assert_eq!(shown, vec!["initial commit".to_string()]);
}
