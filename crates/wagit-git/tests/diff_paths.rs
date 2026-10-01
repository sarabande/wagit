// `--`, magit's "Limit to files" (`magit:--`). The limit narrows which
// *files* a diff lists and leaves each surviving file whole, which is what
// `git diff -- <path>` does - so the check that matters is against git's
// own output, not against wagit's idea of it.

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_domain::types::DiffArgs;
use wagit_git::Repository;

/// Three tracked files, two of them under a directory, all modified - so a
/// limit has something to keep and something to drop, at both a file and a
/// directory granularity.
fn spread(repo: &std::path::Path) {
    std::fs::create_dir(repo.join("src")).expect("mkdir");
    for (path, body) in [
        ("top.txt", "top\n"),
        ("src/a.rs", "a\n"),
        ("src/b.rs", "b\n"),
    ] {
        std::fs::write(repo.join(path), body).expect("write");
    }
    run(repo, &["add", "-A"]);
    run(repo, &["commit", "-q", "-m", "spread"]);
    for (path, body) in [
        ("top.txt", "top changed\n"),
        ("src/a.rs", "a changed\n"),
        ("src/b.rs", "b changed\n"),
    ] {
        std::fs::write(repo.join(path), body).expect("write");
    }
}

fn args(paths: &[&str]) -> DiffArgs {
    DiffArgs {
        paths: paths.iter().map(|p| p.to_string()).collect(),
        ..DiffArgs::default()
    }
}

/// The files `git diff --name-only -- <paths>` reports, which is the
/// answer wagit's limit has to agree with.
fn git_files(repo: &std::path::Path, paths: &[&str]) -> Vec<String> {
    let mut argv = vec!["diff", "--no-ext-diff", "--name-only", "HEAD", "--"];
    argv.extend(paths);
    let out = std::process::Command::new("git")
        .args(&argv)
        .current_dir(repo)
        .output()
        .expect("git");
    let mut files: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    files.sort();
    files
}

fn wagit_files(repo: &Repository, paths: &[&str]) -> Vec<String> {
    let mut files: Vec<String> = repo
        .diff_worktree(None, &args(paths))
        .expect("diff")
        .into_iter()
        .map(|entry| entry.path)
        .collect();
    files.sort();
    files
}

/// The assertion the whole feature rests on: for every shape of pathspec
/// `magit-read-files` can produce, wagit lists what git lists.
#[test]
fn the_limit_agrees_with_git_diffs_own_pathspec() {
    let repo = init_repo();
    spread(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    for paths in [
        &["top.txt"][..],
        &["src/a.rs"][..],
        &["src"][..],
        &["src/"][..],
        &["top.txt", "src/b.rs"][..],
        &["does/not/exist"][..],
    ] {
        assert_eq!(
            wagit_files(&service, paths),
            git_files(repo.path(), paths),
            "pathspec {paths:?}"
        );
    }
}

/// An empty pathspec is transient's unset state, and must not be read as
/// "match nothing".
#[test]
fn an_empty_pathspec_limits_nothing() {
    let repo = init_repo();
    spread(repo.path());
    let service = Repository::open(repo.path()).expect("open repo");

    assert_eq!(
        wagit_files(&service, &[]),
        vec!["src/a.rs", "src/b.rs", "top.txt"],
        "every changed file survives"
    );
}

/// The limit narrows the file *list* and leaves a surviving file whole -
/// it is not a hunk filter. Without this, an implementation that dropped
/// hunks as well would pass every list-shaped assertion above.
#[test]
fn a_surviving_file_keeps_all_of_its_hunks() {
    let repo = init_repo();
    std::fs::write(
        repo.path().join("wide.txt"),
        (1..=40).map(|n| format!("{n}\n")).collect::<String>(),
    )
    .expect("write");
    std::fs::write(repo.path().join("other.txt"), "x\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "wide"]);
    // Two changes far enough apart that git keeps them in separate hunks.
    let edited: String = (1..=40)
        .map(|n| match n {
            2 => "TWO\n".to_string(),
            38 => "THIRTY-EIGHT\n".to_string(),
            other => format!("{other}\n"),
        })
        .collect();
    std::fs::write(repo.path().join("wide.txt"), edited).expect("write");
    std::fs::write(repo.path().join("other.txt"), "y\n").expect("write");
    let service = Repository::open(repo.path()).expect("open repo");

    let entries = service
        .diff_worktree(None, &args(&["wide.txt"]))
        .expect("diff");

    assert_eq!(entries.len(), 1, "only the named file");
    assert_eq!(
        entries[0].hunks.len(),
        2,
        "and it keeps both of its hunks - the limit is on files, not hunks"
    );
}

/// A directory name includes what is under it, and must not match a
/// sibling that merely shares its prefix as a string.
#[test]
fn a_directory_limit_does_not_match_a_prefix_sibling() {
    let repo = init_repo();
    std::fs::create_dir(repo.path().join("src")).expect("mkdir");
    std::fs::write(repo.path().join("src/a.rs"), "a\n").expect("write");
    std::fs::write(repo.path().join("srcfile.txt"), "s\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "prefix"]);
    std::fs::write(repo.path().join("src/a.rs"), "a2\n").expect("write");
    std::fs::write(repo.path().join("srcfile.txt"), "s2\n").expect("write");
    let service = Repository::open(repo.path()).expect("open repo");

    assert_eq!(
        wagit_files(&service, &["src"]),
        vec!["src/a.rs"],
        "srcfile.txt shares the prefix but is not under src/"
    );
    assert_eq!(
        wagit_files(&service, &["src"]),
        git_files(repo.path(), &["src"])
    );
}
