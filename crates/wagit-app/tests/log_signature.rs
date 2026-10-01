//! `l`'s `=S`, `--show-signature` - which magit **never passes to git**.
//!
//! ```elisp
//! (if (not (member "--show-signature" args))
//!     ""
//!   (setq args (remove "--show-signature" args))
//!   (let ((limit (magit-log-get-commit-limit args)))
//!     (cond ((not limit) (message "Dropping --show-signature because -n isn't set ...") "")
//!           ((> limit magit-log-show-signatures-limit) (message "Dropping ..." ) "")
//!           ("%G?"))))
//! ```
//!
//! It removes the argument and puts `%G?` in the `--format` instead: git
//! does the gpg work and reports one character, which
//! `magit-log-wash-rev` uses for exactly one thing - the face on the hash.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key};
use wagit_domain::service::prelude::*;
use wagit_domain::types::{LogArgs, SignatureStatus};
use wagit_git::Repository;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn verdicts(app: &App) -> Vec<Option<SignatureStatus>> {
    app.nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Commit { signature, .. } => Some(*signature),
            _ => None,
        })
        .collect()
}

fn log_with(repo: &std::path::Path, args: LogArgs) -> App {
    let mut app = new_app(repo);
    let mut driver = new_driver(repo);
    app.open_log_with(args, false).expect("open the log");
    app
}

/// An unsigned commit is `N` - git saying there is no signature, which is
/// a different answer from the field not being asked for.
#[test]
fn an_unsigned_commit_reads_as_none_rather_than_absent() {
    let repo = init_repo();
    let app = log_with(
        repo.path(),
        LogArgs {
            show_signature: true,
            ..LogArgs::default()
        },
    );

    assert_eq!(verdicts(&app), vec![Some(SignatureStatus::None)]);
}

/// Without the switch there is no verdict at all, because `%G?` is not in
/// the format - gpg per commit being the cost the limit exists for.
#[test]
fn without_the_switch_no_verdict_is_asked_for() {
    let repo = init_repo();
    let app = log_with(repo.path(), LogArgs::default());

    assert_eq!(verdicts(&app), vec![None]);
}

/// **Dropped past 256 commits**, as magit drops it: "checking the
/// signature of a large number of commits is just too slow". The same
/// rule `--color` carries, and the same boundary - 256 survives, 257 does
/// not.
#[test]
fn the_switch_is_dropped_past_magits_signature_limit() {
    let repo = init_repo();

    let at_the_limit = log_with(
        repo.path(),
        LogArgs {
            show_signature: true,
            limit: Some(256),
            ..LogArgs::default()
        },
    );
    assert_eq!(
        verdicts(&at_the_limit),
        vec![Some(SignatureStatus::None)],
        "256 survives"
    );

    let past_it = log_with(
        repo.path(),
        LogArgs {
            show_signature: true,
            limit: Some(257),
            ..LogArgs::default()
        },
    );
    assert_eq!(verdicts(&past_it), vec![None], "257 does not");
}

/// **An unset `-n` drops it too** - magit's `((not limit) ...)` arm
/// (magit-log.el:1266), which sits *above* the over-the-limit one and has
/// its own message. The sibling of `--color`'s own unset arm, and wrong in
/// the same direction if read as "no limit, nothing to exceed".
///
/// This one is worth more than a tidy parallel: `signatures_survive` also
/// tells the **parser** how many form-feed fields to expect, so getting it
/// wrong shifts the author, date and summary into the wrong slots rather
/// than merely colouring a hash.
#[test]
fn the_switch_is_dropped_when_the_limit_is_unset_entirely() {
    let repo = init_repo();

    let unlimited = log_with(
        repo.path(),
        LogArgs {
            show_signature: true,
            limit: None,
            ..LogArgs::default()
        },
    );
    assert_eq!(verdicts(&unlimited), vec![None], "an unlimited log");
}

/// The row is live, and the rest of the row survives the extra field -
/// a mis-placed `%G?` would shift the author, date and summary behind it.
#[test]
fn the_signature_switch_runs_and_leaves_the_row_intact() {
    let repo = init_repo();
    run(
        repo.path(),
        &["commit", "-q", "--allow-empty", "-m", "second"],
    );
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('l'));
    driver.press(&mut app, Key::char('='));
    driver.press(&mut app, Key::char('S'));
    driver.press(&mut app, Key::char('l'));

    assert!(app.view().modal.is_none(), "the popup closed");
    let summaries: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            Node::Commit { summary, .. } => Some(summary.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(summaries, vec!["second", "initial commit"]);
    assert!(
        verdicts(&app)
            .iter()
            .all(|v| *v == Some(SignatureStatus::None)),
        "{:?}",
        verdicts(&app)
    );
}
