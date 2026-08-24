//! What wagit does with a repository whose index is in git's
//! sparse-directory format.
//!
//! gix cannot diff such an index at all (`gix-diff` refuses outright, and
//! every wagit read of the working tree goes through that diff), so this
//! is a refusal rather than a feature. What the tests pin is that the
//! refusal is *useful*: it says what to run, and running it works.

mod support;

use support::{init_repo, run};

use wagit_domain::service::prelude::*;
use wagit_git::Repository;

/// Turns the fixture into a cone-mode sparse checkout with a **sparse
/// index**, which is the opt-in that actually triggers this: plain
/// `git sparse-checkout init --cone` leaves the index full, and wagit
/// reads such a repository fine.
fn sparsify(repo: &std::path::Path) {
    std::fs::create_dir_all(repo.join("inside")).unwrap();
    std::fs::create_dir_all(repo.join("outside")).unwrap();
    std::fs::write(repo.join("inside/kept.txt"), "kept\n").unwrap();
    std::fs::write(repo.join("outside/gone.txt"), "gone\n").unwrap();
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "two directories"]);
    run(
        repo,
        &["sparse-checkout", "init", "--cone", "--sparse-index"],
    );
    run(repo, &["sparse-checkout", "set", "inside"]);
}

fn status_error(repo: &std::path::Path) -> String {
    let handle = Repository::open(repo).expect("a sparse index still opens as a repository");
    match handle.status() {
        Ok(_) => panic!("expected a sparse index to be refused"),
        Err(err) => err.to_string(),
    }
}

/// The refusal names the one command that fixes it, and does not leak
/// gix's own wording - "Cannot diff indices that contain sparse entries"
/// describes wagit's internals rather than the user's repository, and
/// tells them nothing to do about it.
#[test]
fn a_sparse_index_is_refused_with_a_message_that_says_what_to_run() {
    let repo = init_repo();
    sparsify(repo.path());

    let message = status_error(repo.path());

    assert!(
        message.contains("git sparse-checkout reapply --no-sparse-index"),
        "the message has to carry the command: {message}"
    );
    assert!(
        !message.contains("Cannot diff indices"),
        "gix's own error text should not reach the user: {message}"
    );
}

/// The test the ticket itself needed: the advice is *run*, and wagit then
/// works. The obvious remedy - `git config index.sparse false` - does
/// nothing on its own (the index stays sparse on disk), so a message
/// naming it would have been confidently wrong; asserting only on the
/// wording of the refusal could never have caught that.
#[test]
fn the_command_the_refusal_names_actually_clears_it() {
    let repo = init_repo();
    sparsify(repo.path());
    let message = status_error(repo.path());

    // Run exactly what the message told the user to run, taken from the
    // line it puts the command on - which is also where the status row
    // needs it, since that row truncates rather than wraps.
    let command = message
        .lines()
        .find_map(|line| line.trim().strip_prefix("git "))
        .expect("the message gives a git command on a line of its own");
    let args: Vec<&str> = command.split(' ').collect();
    run(repo.path(), &args);

    let handle = Repository::open(repo.path()).expect("open");
    handle
        .status()
        .expect("wagit reads the repository after the fix");

    // And the fix kept what the user actually wanted: a sparse checkout.
    assert!(
        repo.path().join("inside").exists() && !repo.path().join("outside").exists(),
        "the worktree is still sparse - only the index's storage changed"
    );
}

/// A read that fails for an unrelated reason keeps its own message. This
/// is the discrimination the check is actually capable of getting wrong:
/// it runs *after* a failure, so it can never lock anyone out of a
/// repository that works - but it can misattribute someone else's error.
///
/// The fixture is a repository whose objects are gone but whose index is
/// intact: `status` has to read HEAD's tree and cannot, while the index
/// parses fine and holds no sparse entry. A commit-less repository would
/// *not* do here - `status` succeeds there, and only the reads around it
/// fail.
#[test]
fn an_unrelated_failure_is_not_blamed_on_the_index() {
    let repo = init_repo();
    for entry in std::fs::read_dir(repo.path().join(".git/objects")).expect("objects dir") {
        let path = entry.expect("entry").path();
        if path.is_dir() {
            std::fs::remove_dir_all(&path).expect("remove loose objects");
        }
    }

    let handle = Repository::open(repo.path()).expect("open");
    let message = handle
        .status()
        .expect_err("HEAD's tree is unreadable, so there is no status to read")
        .to_string();

    assert!(
        !message.contains("sparse"),
        "this failure has nothing to do with the index format: {message}"
    );
}

/// `index.sparse=true` is *not* the condition, and this pins the wrong
/// implementation rather than the right one: the obvious reading - check
/// the config at open, refuse if set - would lock a user out of this
/// repository, which git reads and wagit reads and which contains no
/// sparse entry at all. The config says what git *prefers* when it next
/// writes an index; only the index says what it currently holds. (The
/// converse is just as real: an index written while the config was on
/// stays sparse after it is turned off - see `explain_if_sparse`.)
#[test]
fn the_config_alone_does_not_make_open_refuse() {
    let repo = init_repo();
    run(repo.path(), &["config", "index.sparse", "true"]);

    let handle = Repository::open(repo.path()).expect("open");
    handle
        .status()
        .expect("an ordinary index, whatever the config says");
}
