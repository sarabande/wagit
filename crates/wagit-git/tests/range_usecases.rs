// `magit-split-range`'s resolution half, which the pure parser tests in
// `wagit-domain` cannot reach: an omitted side means `HEAD`, and `...`
// resolves through a real `git merge-base`.

mod support;

use support::{init_repo, run};
use wagit_domain::range;
use wagit_git::Repository;

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `main` and `side` diverged, so their merge base is neither tip.
fn diverged(repo: &std::path::Path) {
    run(repo, &["checkout", "-q", "-b", "side"]);
    std::fs::write(repo.join("side.txt"), "side\n").expect("write");
    run(repo, &["add", "side.txt"]);
    run(repo, &["commit", "-q", "-m", "side"]);
    run(repo, &["checkout", "-q", "main"]);
    std::fs::write(repo.join("main.txt"), "main\n").expect("write");
    run(repo, &["add", "main.txt"]);
    run(repo, &["commit", "-q", "-m", "main"]);
}

/// `magit-split-range`'s `(or beg "HEAD")` / `(or end "HEAD")`. Nothing
/// else exercises it: every other test names both sides, and a mutation
/// defaulting to the empty string survived all of them.
#[test]
fn an_omitted_side_resolves_to_head() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    let (from, to) = range::parse("side..").unwrap().resolve(&service).unwrap();
    assert_eq!((from.as_str(), to.as_str()), ("side", "HEAD"));

    let (from, to) = range::parse("..side").unwrap().resolve(&service).unwrap();
    assert_eq!((from.as_str(), to.as_str()), ("HEAD", "side"));
}

/// `...` resolves its left side through `git merge-base`, which on a
/// diverged history is neither tip.
#[test]
fn a_symmetric_range_resolves_through_the_merge_base() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");
    let base = git(repo.path(), &["merge-base", "main", "side"]);

    let (from, to) = range::parse("main...side")
        .unwrap()
        .resolve(&service)
        .unwrap();

    assert_eq!(from, base, "git's own merge base");
    assert_ne!(from, git(repo.path(), &["rev-parse", "main"]), "not a tip");
    assert_eq!(to, "side");
}

/// `..` names the two revisions as written, with no merge base involved.
#[test]
fn a_two_dot_range_names_the_revisions_as_written() {
    let repo = init_repo();
    diverged(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    let (from, to) = range::parse("main..side")
        .unwrap()
        .resolve(&service)
        .unwrap();

    assert_eq!((from.as_str(), to.as_str()), ("main", "side"));
}
