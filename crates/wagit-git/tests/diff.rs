//! wagit's hunk headers against `git diff`'s own, on the same worktree.
//!
//! wagit computes diffs with gix + imara-diff rather than by shelling out,
//! so nothing keeps the two in step automatically. These pin the parts a
//! reader actually sees: which lines a hunk spans, and what `-U`/`-w`/`-b`
//! do to that.

mod support;

use support::{init_repo, run};

use wagit_domain::service::prelude::*;
use wagit_domain::types::{DiffArgs, Whitespace};

/// `git diff`'s `@@` lines, which are the same text `Hunk::header()`
/// produces - `--no-ext-diff` because a global
/// `diff.external` would otherwise substitute output nothing can parse.
fn git_headers(repo: &std::path::Path, extra: &[&str]) -> Vec<String> {
    let mut args = vec!["diff", "--no-ext-diff"];
    args.extend_from_slice(extra);
    let out = std::process::Command::new("git")
        .args(&args)
        .current_dir(repo)
        .output()
        .expect("run git diff");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|line| line.starts_with("@@ "))
        // Git appends the enclosing function to the header; wagit does not
        // read one, so compare the range half.
        .map(|line| {
            let end = line.rfind("@@").expect("a closing @@");
            line[..end + 2].to_string()
        })
        .collect()
}

fn wagit_headers(repo: &std::path::Path, args: &DiffArgs) -> Vec<String> {
    let handle = wagit_git::Repository::open(repo).expect("open repository");
    handle
        .diff_unstaged(args)
        .expect("diff unstaged")
        .into_iter()
        .flat_map(|entry| entry.hunks)
        .map(|hunk| hunk.header())
        .collect()
}

fn write(repo: &std::path::Path, name: &str, text: &str) {
    std::fs::write(repo.path_join(name), text).expect("write file");
}

trait PathJoin {
    fn path_join(&self, name: &str) -> std::path::PathBuf;
}
impl PathJoin for std::path::Path {
    fn path_join(&self, name: &str) -> std::path::PathBuf {
        self.join(name)
    }
}

/// A change close to the top of a file: the hunk has to be numbered from
/// the line it actually starts on.
///
/// This was wrong before wagit stopped rendering imara-diff's unified text
/// and parsing it back - `UnifiedDiff`'s `Display` starts its cursor at 0
/// but seeds the header at `first.start - context`, so a first change
/// beginning in `(context, 2 * context]` produced a header naming a line
/// the content did not start at, and the whole hunk's line-number gutter
/// was off by one.
#[test]
fn hunk_headers_match_git_for_a_change_near_the_top() {
    let repo = init_repo();
    write(repo.path(), "f.txt", "1\n2\n3\n4\nfive\n6\n7\n8\n9\n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "add f"]);
    write(repo.path(), "f.txt", "1\n2\n3\n4\nFIVE\n6\n7\n8\n9\n");

    for context in [0, 1, 2, 3, 4] {
        let flag = format!("-U{context}");
        assert_eq!(
            wagit_headers(
                repo.path(),
                &DiffArgs {
                    context,
                    ..DiffArgs::default()
                }
            ),
            git_headers(repo.path(), &[&flag]),
            "at -U{context}"
        );
    }
}

/// Two changes far enough apart to be separate hunks, and near enough to
/// be one - git's rule is that they merge when at most `2 * context`
/// unchanged lines separate them.
#[test]
fn hunk_headers_match_git_when_changes_merge_or_split() {
    let repo = init_repo();
    let lines: String = (1..=20).map(|n| format!("{n}\n")).collect();
    write(repo.path(), "f.txt", &lines);
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "add f"]);
    // Changes at lines 5 and 12: seven unchanged lines between them, so
    // they merge at -U4 and above and split below it.
    let changed: String = (1..=20)
        .map(|n| match n {
            5 | 12 => format!("CHANGED{n}\n"),
            _ => format!("{n}\n"),
        })
        .collect();
    write(repo.path(), "f.txt", &changed);

    for context in [1, 2, 3, 4, 5] {
        let flag = format!("-U{context}");
        assert_eq!(
            wagit_headers(
                repo.path(),
                &DiffArgs {
                    context,
                    ..DiffArgs::default()
                }
            ),
            git_headers(repo.path(), &[&flag]),
            "at -U{context}"
        );
    }
}

/// `-w` and `-b`, against git's own. A pure re-indent disappears under
/// both; a real change beside one still shows, and takes its line numbers
/// from where it is.
#[test]
fn whitespace_switches_match_gits_own() {
    let repo = init_repo();
    write(
        repo.path(),
        "f.txt",
        "one\n    indented\nthree\nfour\nfive\nsix\n",
    );
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "add f"]);
    write(
        repo.path(),
        "f.txt",
        "one\n\t\tindented\nCHANGED\nfour  \nfive\nsix\n",
    );

    for (whitespace, flag) in [
        (Whitespace::IgnoreAll, "-w"),
        (Whitespace::IgnoreChange, "-b"),
    ] {
        for context in [1, 3] {
            let ctx = format!("-U{context}");
            assert_eq!(
                wagit_headers(
                    repo.path(),
                    &DiffArgs {
                        context,
                        whitespace
                    }
                ),
                git_headers(repo.path(), &[flag, &ctx]),
                "{flag} at -U{context}"
            );
        }
    }
}

/// A file whose *only* change is whitespace has no hunks at all under
/// either switch - git reports the file as unchanged.
#[test]
fn a_pure_whitespace_change_produces_no_hunks() {
    let repo = init_repo();
    write(repo.path(), "f.txt", "one\n  two\nthree   \n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "add f"]);
    write(repo.path(), "f.txt", "one\n\ttwo\nthree\n");

    for whitespace in [Whitespace::IgnoreAll, Whitespace::IgnoreChange] {
        assert!(
            wagit_headers(
                repo.path(),
                &DiffArgs {
                    whitespace,
                    ..DiffArgs::default()
                }
            )
            .is_empty(),
            "{whitespace:?} should see nothing"
        );
    }
    assert!(
        !wagit_headers(repo.path(), &DiffArgs::default()).is_empty(),
        "without the switch it is a change like any other"
    );
}
