//! `l s`, `magit-shortlog` - the first popup wagit opens from a popup on
//! purpose, and the first buffer that is not a section outline.
//!
//! ```elisp
//! (transient-define-prefix magit-shortlog ()
//!   :man-page "git-shortlog"
//!   :value '("--numbered" "--summary")
//!   ["Arguments"
//!    ("-n" "Sort by number of commits"      ("-n" "--numbered"))
//!    ("-s" "Show commit count summary only" ("-s" "--summary"))
//!    ("-e" "Show email addresses"           ("-e" "--email"))
//!    ("-g" "Group commits by" "--group=" :choices ("author" "committer" "trailer:"))
//!    (7 "-f" "Format string" "--format=")
//!    (7 "-w" "Linewrap" "-w" :class transient-option)]
//!   ["Shortlog"
//!    ("s" "since" magit-shortlog-since)
//!    ("r" "range" magit-shortlog-range)])
//!
//! (defun magit-git-shortlog (rev args)
//!   (with-current-buffer (get-buffer-create "*magit-shortlog*")
//!     (setq buffer-read-only t)
//!     (erase-buffer)
//!     (magit-git-insert "shortlog" args rev)
//!     (switch-to-buffer-other-window (current-buffer))))
//! ```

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

fn title(app: &App) -> Option<&'static str> {
    match app.view().modal {
        Some(ModalView::Transient { title, .. }) => Some(title),
        _ => None,
    }
}

fn switches(app: &App) -> Vec<(&'static str, bool, bool)> {
    let Some(ModalView::Transient { switches, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    switches
        .iter()
        .map(|s| (s.chord, s.supported, s.on))
        .collect()
}

fn rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let Some(ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

fn lines(app: &App) -> Vec<String> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Output { text } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, Key::char(c));
    }
    driver.press(app, Key::new(KeyCode::Enter));
}

/// Two authors, so `--numbered` has something to sort and `--summary` has
/// something to count.
fn two_authors() -> tempfile::TempDir {
    let repo = init_repo();
    for (n, (name, email)) in [("Ada", "ada@example.com"), ("Ada", "ada@example.com")]
        .into_iter()
        .enumerate()
    {
        std::fs::write(repo.path().join(format!("a{n}")), "x\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        let done = std::process::Command::new("git")
            .args(["commit", "-q", "-m", &format!("ada {n}")])
            .env("GIT_AUTHOR_NAME", name)
            .env("GIT_AUTHOR_EMAIL", email)
            .current_dir(repo.path())
            .status()
            .expect("commit");
        assert!(done.success());
    }
    repo
}

/// `l s` opens the popup magit's layout describes, with the two switches
/// its `:value` turns on already on and `-g` listed but off.
#[test]
fn l_s_opens_the_shortlog_popup_with_two_switches_already_on() {
    let repo = two_authors();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));

    assert_eq!(title(&app), Some("Shortlog"));
    assert_eq!(
        switches(&app),
        vec![
            ("-n", true, true),
            ("-s", true, true),
            ("-e", true, false),
            ("-g", true, false),
        ],
        "`:value '(\"--numbered\" \"--summary\")` is on the prefix itself"
    );
    assert_eq!(
        rows(&app)
            .iter()
            .map(|(k, _, on)| (*k, *on))
            .collect::<Vec<_>>(),
        vec![("s", true), ("r", true)],
        "both rows run; `s` landed with #83"
    );
}

/// **It is stacked over `l`, not instead of it** - a prefix invoked from a
/// prefix, which is `transient--do-stack`.
#[test]
fn the_shortlog_popup_is_stacked_over_the_log_popup() {
    let repo = two_authors();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    assert_eq!(app.suspended_popups(), 0);
    driver.press(&mut app, Key::char('s'));
    assert_eq!(app.suspended_popups(), 1);

    driver.press(&mut app, Key::new(KeyCode::Esc));
    assert_eq!(title(&app), Some("Log"), "quitting returns to `l`");
}

/// `r` reads a range and shows what `git shortlog` printed, verbatim.
#[test]
fn l_s_r_shows_the_shortlog_for_a_range() {
    let repo = two_authors();
    let expected = std::process::Command::new("git")
        .args(["shortlog", "--numbered", "--summary", "HEAD"])
        .current_dir(repo.path())
        .output()
        .expect("git shortlog");
    let expected: Vec<String> = String::from_utf8_lossy(&expected.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    assert!(!expected.is_empty(), "the fixture has commits to summarise");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('r'));
    type_text(&mut driver, &mut app, "HEAD");

    assert!(app.view().modal.is_none(), "the popup is over");
    assert_eq!(lines(&app), expected, "git's own output, line for line");
}

/// The switches reach the command: turning `--summary` off changes what
/// git prints, and the header names the invocation.
#[test]
fn the_switches_reach_the_command() {
    let repo = two_authors();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    // `-s` is on by default; turn it off.
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('r'));
    type_text(&mut driver, &mut app, "HEAD");

    match app.view().header {
        Header::Log { subject } => assert_eq!(subject, "git shortlog --numbered HEAD"),
        _ => panic!("expected a log-shaped header"),
    }
    assert!(
        lines(&app).iter().any(|line| line.contains("ada 0")),
        "without --summary the commit subjects are listed: {:?}",
        lines(&app)
    );
}

/// The buffer is **not a section outline**: every row is plain output, the
/// same non-section row a process entry's output uses.
#[test]
fn the_shortlog_buffer_is_plain_text_rather_than_sections() {
    let repo = two_authors();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('r'));
    type_text(&mut driver, &mut app, "HEAD");

    assert!(
        app.nodes()
            .iter()
            .all(|node| matches!(node, Node::Output { .. })),
        "no headings, no sections: {:?}",
        app.nodes().len()
    );
}

/// A read, so it stays out of the `$` buffer - `magit-git-insert` never
/// touches magit's process buffer, and `shortlog` is in `READ_ONLY` for
/// that reason.
#[test]
fn the_shortlog_read_stays_out_of_the_process_buffer() {
    let repo = two_authors();
    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));

    service
        .shortlog(&Default::default(), "HEAD")
        .expect("git shortlog");

    assert!(
        !service
            .process_log()
            .iter()
            .any(|entry| entry.command.contains("shortlog")),
        "a read, not a command"
    );
}

/// `s` prompts with magit's own wording, prefilled from the chain
/// `magit-read-branch-or-commit` uses - **not** the tag alone.
///
/// `(or branch-at-point commit-at-point secondary-default current)`: the
/// tag `magit-shortlog-since` passes is third in line, and the current
/// branch catches the case where there is no tag.
#[test]
fn l_s_s_prefills_from_the_current_tag() {
    let repo = two_authors();
    run(repo.path(), &["tag", "v1", "HEAD~1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('s'));

    match app.view().modal {
        Some(ModalView::Input { prompt, typed, .. }) => {
            assert!(prompt.starts_with("Shortlog since"), "{prompt}");
            assert_eq!(typed, "v1", "the current tag, prefilled");
        }
        _ => panic!("expected a read"),
    }
}

/// With no tag, the chain falls through to the current *branch* - which is
/// what `magit-read-branch-or-commit`'s own DEF ends with. A reading that
/// stopped at `magit-get-current-tag` would leave the prompt empty here.
#[test]
fn with_no_tag_the_prompt_falls_through_to_the_current_branch() {
    let repo = two_authors();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('s'));

    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => assert_eq!(typed, "main"),
        _ => panic!("expected a read"),
    }
}

/// The commit is sent as `<commit>..` - magit appends the dots itself, so
/// the user types a commit and gets a range.
#[test]
fn l_s_s_sends_the_commit_as_a_range() {
    let repo = two_authors();
    run(repo.path(), &["tag", "v1", "HEAD~1"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    match app.view().header {
        Header::Log { subject } => {
            assert_eq!(subject, "git shortlog --numbered --summary v1..")
        }
        _ => panic!("expected a log-shaped header"),
    }
    let expected = std::process::Command::new("git")
        .args(["shortlog", "--numbered", "--summary", "v1.."])
        .current_dir(repo.path())
        .output()
        .expect("git shortlog");
    let expected: Vec<String> = String::from_utf8_lossy(&expected.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    assert_eq!(lines(&app), expected);
}

/// `magit-get-current-tag` is `describe --long --tags` with the distance
/// stripped, **not** `describe --tags`. On the tag itself the two agree;
/// off it, plain `--tags` returns `v1-1-gabc` where magit returns `v1`.
///
/// The status header asks the *same* question and keeps the digits
/// (`magit-insert-tags-header`, #116), so the contrast is now between two
/// shapes of one read rather than between two commands: this prompt wants
/// the name alone, the header wants `v1 (1)`.
#[test]
fn the_current_tag_is_the_name_alone_even_away_from_the_tag() {
    let repo = two_authors();
    run(repo.path(), &["tag", "v1", "HEAD~1"]);
    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));

    assert_eq!(service.current_tag().as_deref(), Some("v1"));

    let header_tag = service.status().expect("status").0.tag.expect("a tag");
    assert_eq!(
        (header_tag.tag.as_str(), header_tag.commits_since),
        ("v1", 1),
        "the header's read carries the distance the prompt's drops"
    );
}

/// **Why magit passes `--long`.** With `HEAD` sitting on the tag, plain
/// `git describe --tags` answers `v1` where `--long` answers `v1-0-gabc`
/// - and a parse that strips `-N-gHASH` needs the suffix to always be
///   there. Without `--long` this case has nothing to strip and the read
///   returns nothing at all.
#[test]
fn the_current_tag_is_found_with_head_on_the_tag() {
    let repo = two_authors();
    run(repo.path(), &["tag", "v1"]);
    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));

    assert_eq!(service.current_tag().as_deref(), Some("v1"));
}

/// And the other half of that reason: a tag whose own name carries dashes.
/// `--long` makes the last two fields unambiguous, so `v2-rc-1` comes back
/// whole rather than truncated at the first dash from the right.
#[test]
fn a_tag_name_with_dashes_survives_the_distance_strip() {
    let repo = two_authors();
    run(repo.path(), &["tag", "v2-rc-1", "HEAD~1"]);
    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));

    assert_eq!(service.current_tag().as_deref(), Some("v2-rc-1"));
}

/// **`-g` is a `transient-option` with `:choices`, not a cycling infix.**
/// Read off the live layout rather than inferred:
///
/// ```text
/// (transient-option :key "-g" :description "Group commits by"
///                   :argument "--group=" :choices ("author" "committer" "trailer:"))
/// ```
///
/// So its reader is `(completing-read prompt choices nil t ...)` -
/// REQUIRE-MATCH `t`, the three names and nothing else, the same arm
/// `=s --strategy=` takes.
#[test]
fn the_group_option_offers_magits_three_choices_and_refuses_others() {
    let repo = two_authors();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('g'));

    match app.view().modal {
        Some(ModalView::Input {
            candidates: Some(candidates),
            ..
        }) => assert_eq!(
            candidates.matches,
            vec!["author", "committer", "trailer:"],
            "magit's `:choices`, in its own order"
        ),
        _ => panic!("expected a value reader offering candidates"),
    }

    // REQUIRE-MATCH `t`, the half the name of this test promises: typed
    // text that is not one of the three does not answer the prompt.
    // `=s --strategy=` is the only other picker in wagit that refuses.
    type_text(&mut driver, &mut app, "bogus");
    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "the reader is still asking"
    );
}

/// The chosen value reaches git as `--group=<choice>`.
#[test]
fn the_group_choice_reaches_the_command() {
    let repo = two_authors();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('s'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('g'));
    type_text(&mut driver, &mut app, "committer");
    driver.press(&mut app, Key::char('r'));
    type_text(&mut driver, &mut app, "HEAD");

    match app.view().header {
        Header::Log { subject } => assert_eq!(
            subject,
            "git shortlog --numbered --summary --group=committer HEAD"
        ),
        _ => panic!("expected a log-shaped header"),
    }
}

/// **The bare `trailer:` is offered, and git takes it.** This row was
/// filed on the theory that it would be an argument git rejects, the real
/// form being `--group=trailer:<token>`. It is not: git exits 0 and
/// prints nothing, having grouped by a trailer whose name is empty. So
/// there is no half-parity to avoid, and wagit shows the empty result
/// magit would.
#[test]
fn a_bare_trailer_prefix_is_accepted_and_prints_nothing() {
    let repo = two_authors();
    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));

    let args = wagit_domain::types::ShortlogArgs {
        group: Some("trailer:".to_string()),
        ..Default::default()
    };
    let text = service.shortlog(&args, "HEAD").expect("git accepts it");
    assert!(text.trim().is_empty(), "an empty grouping: {text:?}");
}
