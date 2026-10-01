//! `!`'s `[Launch]` rows, which spawn a windowed program rather than
//! running one - `(magit-process-file <program> nil 0 <args>)`, whose `0`
//! destination is emacs' "discard the output and do not wait".
//!
//! The rows themselves name `gitk` and `git gui`, neither of which a test
//! machine can be assumed to have (or to have a display for). What wagit
//! owns is the *spawn*: detached, silent, and reporting a program that
//! isn't there. That is what these exercise, with programs every POSIX
//! system does have.

mod support;

use support::init_repo;

use wagit_git::commands;

/// The happy path, proven by the child's own side effect rather than by
/// the call returning `Ok` - a spawn that never actually started anything
/// would return `Ok` just the same.
///
/// `sh -c` is used rather than a bare program because the effect has to be
/// observable after the fact: the row returns immediately, so there is
/// nothing to wait on and nothing captured.
#[test]
fn a_launched_program_really_starts_and_runs_in_the_worktree() {
    let repo = init_repo();
    let marker = repo.path().join("launched.txt");

    commands::launch_detached(repo.path(), "sh", &["-c", "pwd > launched.txt"]).expect("spawned");

    // Detached means unwaited, so the file appears on the child's own
    // schedule rather than this one's.
    let mut waited = 0;
    while !marker.exists() && waited < 200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        waited += 1;
    }
    let wrote = std::fs::read_to_string(&marker).expect("the child ran");
    assert_eq!(
        wrote.trim(),
        repo.path()
            .canonicalize()
            .expect("canonical")
            .to_string_lossy(),
        "and ran in the repository, which is `magit-with-toplevel`'s doing"
    );
}

/// A program that isn't installed is reported, not swallowed - magit's
/// `magit-process-file` signals here too, so a `gitk` row on a machine
/// without gitk says so rather than appearing to work.
#[test]
fn a_missing_program_is_reported() {
    let repo = init_repo();

    let outcome = commands::launch_detached(repo.path(), "wagit-no-such-program", &[]);

    let err = outcome.expect_err("a missing program cannot be launched");
    assert!(
        format!("{err:?}").contains("wagit-no-such-program"),
        "the message names what could not be launched: {err:?}"
    );
}

/// **The child gets none of wagit's stdio**, which is what lets a windowed
/// program outlive the press without drawing on the alternate screen or
/// eating its keys. A child that inherited stdin would read the test
/// harness's; one that inherited stdout would write into it.
///
/// Asserted by having the child *try* to read stdin and record what it
/// got: `/dev/null` gives it immediate EOF, so it writes an empty line.
#[test]
fn a_launched_program_inherits_no_stdio() {
    let repo = init_repo();

    commands::launch_detached(
        repo.path(),
        "sh",
        &["-c", "cat > from-stdin.txt; echo done > finished.txt"],
    )
    .expect("spawned");

    let finished = repo.path().join("finished.txt");
    let mut waited = 0;
    while !finished.exists() && waited < 200 {
        std::thread::sleep(std::time::Duration::from_millis(10));
        waited += 1;
    }
    assert!(
        finished.exists(),
        "the child finished, so its stdin reached EOF rather than blocking"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("from-stdin.txt")).expect("the child wrote"),
        "",
        "and it read nothing, stdin being /dev/null rather than wagit's"
    );
}
