// Real-git tests for `wagit_domain::sparse` - `>`, magit's
// `magit-sparse-checkout`.
//
// These belong against a real repository rather than the domain fake:
// every question here is about what git actually *does* - whether a
// directory leaves the worktree, whether `add` extends or replaces, and
// whether gix still reads a sparse checkout as clean - which the recording
// fake cannot simulate.

mod support;

use support::{init_repo, run};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::sparse;
use wagit_git::Repository;

/// Three directories plus a top-level file, all committed - so a sparse
/// checkout has something to exclude and something that always stays.
fn with_directories(repo: &std::path::Path) {
    for dir in ["alpha", "beta", "gamma"] {
        std::fs::create_dir(repo.join(dir)).expect("mkdir");
        std::fs::write(repo.join(dir).join("f.txt"), "content\n").expect("write");
    }
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "three directories"]);
}

fn present(repo: &std::path::Path, dir: &str) -> bool {
    repo.join(dir).exists()
}

fn dirs(strings: &[&str]) -> Vec<String> {
    strings.iter().map(|s| s.to_string()).collect()
}

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

#[test]
fn set_restricts_the_worktree_and_disable_restores_it() {
    let repo = init_repo();
    with_directories(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    sparse::set_directories(&service, &dirs(&["alpha"])).expect("set");

    assert!(
        present(repo.path(), "alpha"),
        "the included directory stays"
    );
    assert!(!present(repo.path(), "beta"), "an excluded one leaves");
    assert!(!present(repo.path(), "gamma"), "and so does the other");
    assert!(
        repo.path().join("committed.txt").exists(),
        "cone mode always keeps the top-level files"
    );

    service.sparse_checkout_disable().expect("disable");

    assert!(present(repo.path(), "beta"), "disable brings them back");
    assert!(present(repo.path(), "gamma"));
}

/// The assertion that pins the finding this feature was gated on: gix
/// honours `SKIP_WORKTREE`, so wagit's status read agrees with git's that
/// an excluded directory is not a pile of deletions. If a gix upgrade
/// regressed that, wagit would show a sparse checkout as catastrophically
/// dirty, and this is what would catch it.
#[test]
fn a_sparse_checkout_still_reads_as_clean() {
    let repo = init_repo();
    with_directories(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    sparse::set_directories(&service, &dirs(&["alpha"])).expect("set");

    assert_eq!(
        git(repo.path(), &["status", "--porcelain"]),
        "",
        "git agrees"
    );
    let (_branch, untracked, unstaged, staged) = service.status().expect("status");
    assert!(unstaged.is_empty(), "no phantom deletions");
    assert!(staged.is_empty());
    assert!(untracked.is_empty());
}

/// `add` extends where `set` replaces - magit's two rows exist for exactly
/// this difference, and a test that only ever called one could not tell
/// them apart.
#[test]
fn add_extends_the_rules_where_set_replaces_them() {
    let repo = init_repo();
    with_directories(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    sparse::set_directories(&service, &dirs(&["alpha"])).expect("set");
    sparse::add_directories(&service, &dirs(&["beta"])).expect("add");

    assert!(present(repo.path(), "alpha"), "the first survives the add");
    assert!(present(repo.path(), "beta"), "and the second arrives");
    assert!(!present(repo.path(), "gamma"), "the unnamed one stays out");

    sparse::set_directories(&service, &dirs(&["gamma"])).expect("set again");

    assert!(
        !present(repo.path(), "alpha"),
        "set replaces rather than adds"
    );
    assert!(!present(repo.path(), "beta"));
    assert!(present(repo.path(), "gamma"));
}

/// `magit-sparse-checkout--auto-enable`'s second branch: `s` on an
/// ordinary repository initialises cone mode on the spot rather than
/// failing, which is why neither `s` nor `a` carries the `:if-not`
/// predicate the popup's other rows do.
///
/// **The order is the assertion, and it has to be** - a first cut asserted
/// only that the repository was sparse and in cone mode afterwards, and
/// passed with wagit's whole auto-enable deleted, because `git
/// sparse-checkout set` enables cone mode *itself*. The one observable
/// difference between "wagit ran the procedure" and "git did it on the way
/// past" is that wagit issues two commands, `init --cone` first. Confirmed
/// by mutation: dropping the `sparse_checkout_init` call, and separately
/// dropping its `--cone`, each leave every other test in this file green.
#[test]
fn set_runs_the_auto_enable_before_the_set_itself() {
    let repo = init_repo();
    with_directories(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    assert!(!sparse::enabled(&service), "not sparse to begin with");

    sparse::set_directories(&service, &dirs(&["alpha"])).expect("set");

    let commands: Vec<String> = service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .collect();
    let init = commands
        .iter()
        .position(|c| c == "git sparse-checkout init --cone")
        .unwrap_or_else(|| panic!("no auto-enable ran: {commands:?}"));
    let set = commands
        .iter()
        .position(|c| c == "git sparse-checkout set alpha")
        .unwrap_or_else(|| panic!("no set ran: {commands:?}"));
    assert!(init < set, "the enable comes first: {commands:?}");

    assert!(
        sparse::enabled(&service),
        "and the repository is sparse now"
    );
    assert!(
        service.config_bool("core.sparseCheckoutCone"),
        "in *cone* mode, as every magit invocation asks for"
    );
    assert!(!present(repo.path(), "beta"), "with the set applied");
}

/// `--auto-enable`'s first branch: already sparse but *not* in cone mode
/// is the one state it refuses, with magit's own wording.
///
/// The refusal has to be checked by its effect as well as its message - a
/// version that reported the error and ran `set` anyway would produce the
/// identical `Err`.
#[test]
fn set_refuses_a_non_cone_sparse_checkout_without_touching_it() {
    let repo = init_repo();
    with_directories(repo.path());
    run(repo.path(), &["sparse-checkout", "set", "--no-cone", "/*"]);
    let service = Repository::open(repo.path()).expect("open repo");

    assert!(sparse::enabled(&service), "sparse");
    assert!(
        !service.config_bool("core.sparseCheckoutCone"),
        "but not in cone mode"
    );

    let error = sparse::set_directories(&service, &dirs(&["alpha"])).expect_err("refused");

    assert!(
        matches!(&error, GitError::Refused(message) if message == sparse::CONE_REQUIRED),
        "magit's own user-error, unprefixed: {error}"
    );
    assert!(
        present(repo.path(), "beta"),
        "and it refused *before* writing - beta would be gone otherwise"
    );
}

/// `add` goes through the same procedure, and a mutation that dropped the
/// call from one of the two would otherwise pass.
#[test]
fn add_refuses_a_non_cone_sparse_checkout_too() {
    let repo = init_repo();
    with_directories(repo.path());
    run(repo.path(), &["sparse-checkout", "set", "--no-cone", "/*"]);
    let service = Repository::open(repo.path()).expect("open repo");

    let error = sparse::add_directories(&service, &dirs(&["alpha"])).expect_err("refused");

    assert!(matches!(&error, GitError::Refused(message) if message == sparse::CONE_REQUIRED));
    assert!(present(repo.path(), "beta"), "nothing was written");
}

/// `magit-get-boolean` reads through `git config --bool`, which
/// normalises. A raw string read compared against `"true"` would call this
/// repository non-sparse and offer the popup's wrong half.
#[test]
fn enabled_reads_gits_own_boolean_spellings() {
    let repo = init_repo();
    let service = Repository::open(repo.path()).expect("open repo");

    for spelling in ["true", "yes", "on", "1"] {
        run(repo.path(), &["config", "core.sparseCheckout", spelling]);
        assert!(sparse::enabled(&service), "{spelling} means enabled");
    }
    for spelling in ["false", "no", "off", "0"] {
        run(repo.path(), &["config", "core.sparseCheckout", spelling]);
        assert!(!sparse::enabled(&service), "{spelling} means disabled");
    }
    run(repo.path(), &["config", "--unset", "core.sparseCheckout"]);
    assert!(!sparse::enabled(&service), "and unset means disabled");
}

/// `r`, `magit-sparse-checkout-reapply`: an operation outside wagit can
/// restore a file the rules exclude, and this is the row that undoes that.
#[test]
fn reapply_restores_the_sparse_state() {
    let repo = init_repo();
    with_directories(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    sparse::set_directories(&service, &dirs(&["alpha"])).expect("set");

    // What a merge or rebase does: materialise a path the rules exclude.
    // A plain `checkout -- beta` cannot express it - git refuses a
    // pathspec outside the cone - so this is the flag that reaches past
    // the `SKIP_WORKTREE` bit, which is the same bit those operations
    // step around.
    run(
        repo.path(),
        &["checkout", "--ignore-skip-worktree-bits", "--", "beta"],
    );
    assert!(present(repo.path(), "beta"), "back, outside the rules");

    service.sparse_checkout_reapply().expect("reapply");

    assert!(!present(repo.path(), "beta"), "and gone again");
}

/// Every one of these writes belongs in the `$` process buffer - none of
/// them is a probe. `sparse-checkout` is absent from `READ_ONLY`, and this
/// is what says so rather than leaving it to be assumed.
#[test]
fn the_writes_are_recorded_in_the_process_log() {
    let repo = init_repo();
    with_directories(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    sparse::set_directories(&service, &dirs(&["alpha"])).expect("set");
    service.sparse_checkout_disable().expect("disable");

    let commands: Vec<String> = service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .collect();
    assert!(
        commands
            .iter()
            .any(|c| c == "git sparse-checkout set alpha"),
        "{commands:?}"
    );
    assert!(
        commands.iter().any(|c| c == "git sparse-checkout disable"),
        "{commands:?}"
    );
    assert!(
        !commands.iter().any(|c| c.starts_with("git config --bool")),
        "but the predicate read is a probe: {commands:?}"
    );
}
