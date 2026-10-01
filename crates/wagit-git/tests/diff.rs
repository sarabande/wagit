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
                        whitespace,
                        ..DiffArgs::default()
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

/// `git diff --name-status`'s own verdict per path, which is what
/// rename/copy detection changes: `R100 old new` where an undetected
/// rename would read `D old` and `A new`.
fn git_name_status(repo: &std::path::Path, extra: &[&str]) -> Vec<String> {
    let mut args = vec!["diff", "--no-ext-diff", "--name-status", "--cached"];
    args.extend_from_slice(extra);
    let out = std::process::Command::new("git")
        .args(&args)
        .current_dir(repo)
        .output()
        .expect("run git diff");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|line| {
            // The similarity index rides on the status letter (`R100`);
            // wagit's row model records only the kind, so compare that.
            let (status, rest) = line.split_once('\t').expect("a tab");
            format!("{}\t{rest}", &status[..1])
        })
        .collect()
}

/// The same verdict from wagit's staged read - `<letter>\t<old>\t<new>`
/// for a rename or copy, `<letter>\t<path>` otherwise, so the two can be
/// compared line for line.
fn wagit_name_status(repo: &std::path::Path, args: &DiffArgs) -> Vec<String> {
    let handle = wagit_git::Repository::open(repo).expect("open repository");
    handle
        .diff_staged(args)
        .expect("diff staged")
        .into_iter()
        .map(|entry| {
            let letter = match entry.kind {
                wagit_domain::types::ChangeKind::Added => "A",
                wagit_domain::types::ChangeKind::Deleted => "D",
                wagit_domain::types::ChangeKind::Modified => "M",
                wagit_domain::types::ChangeKind::Renamed => "R",
                wagit_domain::types::ChangeKind::Copied => "C",
                other => panic!("unexpected kind {other:?}"),
            };
            match entry.old_path {
                Some(old) => format!("{letter}\t{old}\t{}", entry.path),
                None => format!("{letter}\t{}", entry.path),
            }
        })
        .collect()
}

/// A file moved with a small edit, staged - alike enough for `-M50` and
/// not for `-M90`, which is what makes the threshold observable.
fn repo_with_a_rename() -> tempfile::TempDir {
    let repo = init_repo();
    let original: String = (1..=10).map(|n| format!("line{n}\n")).collect();
    write(repo.path(), "original.txt", &original);
    run(repo.path(), &["add", "original.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add original"]);

    std::fs::remove_file(repo.path().join("original.txt")).expect("remove");
    let edited = original
        .replace("line1\n", "CHANGED\n")
        .replace("line2\n", "ALSO\n");
    write(repo.path(), "moved.txt", &edited);
    run(repo.path(), &["add", "-A"]);
    repo
}

/// `-M`, magit's "Detect renames": the threshold reaches gix, and the
/// answer is git's. A bare `-M` is git's own 50%.
#[test]
fn the_rename_switch_moves_the_similarity_threshold() {
    let repo = repo_with_a_rename();

    let lenient = DiffArgs {
        renames: Some(wagit_domain::types::Similarity::Percent(50)),
        ..DiffArgs::default()
    };
    assert_eq!(
        wagit_name_status(repo.path(), &lenient),
        git_name_status(repo.path(), &["-M50"]),
        "detected as a rename by both"
    );
    assert!(
        wagit_name_status(repo.path(), &lenient)
            .iter()
            .any(|line| line.starts_with("R\t")),
        "{:?}",
        wagit_name_status(repo.path(), &lenient)
    );

    let strict = DiffArgs {
        renames: Some(wagit_domain::types::Similarity::Percent(95)),
        ..DiffArgs::default()
    };
    assert_eq!(
        wagit_name_status(repo.path(), &strict),
        git_name_status(repo.path(), &["-M95"]),
        "too different for either"
    );
    assert!(
        wagit_name_status(repo.path(), &strict)
            .iter()
            .all(|line| !line.starts_with("R\t")),
        "an add and a delete at 95%: {:?}",
        wagit_name_status(repo.path(), &strict)
    );
}

/// The bare switch is git's own default threshold, so it agrees with a
/// bare `-M` rather than with any particular number.
#[test]
fn a_bare_rename_switch_is_gits_own_threshold() {
    let repo = repo_with_a_rename();

    let args = DiffArgs {
        renames: Some(wagit_domain::types::Similarity::Default),
        ..DiffArgs::default()
    };

    assert_eq!(
        wagit_name_status(repo.path(), &args),
        git_name_status(repo.path(), &["-M"])
    );
}

/// `-C`, "Detect copies": a file that was *copied* reads as a copy rather
/// than as an addition, which no `-M` alone reports.
#[test]
fn the_copy_switch_finds_a_copied_file() {
    let repo = init_repo();
    let original: String = (1..=10).map(|n| format!("line{n}\n")).collect();
    write(repo.path(), "original.txt", &original);
    run(repo.path(), &["add", "original.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add original"]);
    // The source has to be modified too: git's default copy source is the
    // set of files the diff already touches.
    write(
        repo.path(),
        "original.txt",
        &original.replace("line1\n", "CHANGED\n"),
    );
    write(repo.path(), "copy.txt", &original);
    run(repo.path(), &["add", "-A"]);

    let with_copies = DiffArgs {
        copies: Some(wagit_domain::types::Similarity::Default),
        ..DiffArgs::default()
    };
    assert_eq!(
        wagit_name_status(repo.path(), &with_copies),
        git_name_status(repo.path(), &["-C"]),
        "the same verdict git reaches"
    );
    assert!(
        wagit_name_status(repo.path(), &with_copies)
            .iter()
            .any(|line| line.starts_with("C\t")),
        "{:?}",
        wagit_name_status(repo.path(), &with_copies)
    );

    // The negative half is about the *switch*, not the reader's own
    // `diff.renames` - which #153 made this section honour, so a bare
    // `DiffArgs::default()` here would answer differently depending on
    // the host's config (the reference machine's own global is `copies`, which
    // would otherwise make this assertion fail on exactly the machine
    // this suite runs on). Pinned locally rather than in `init_repo`,
    // since most tests in this file are not about `diff.renames` at all.
    run(repo.path(), &["config", "diff.renames", "true"]);
    assert!(
        wagit_name_status(repo.path(), &DiffArgs::default())
            .iter()
            .all(|line| !line.starts_with("C\t")),
        "and without the switch it is an addition, as git says without -C"
    );
}

/// **`diff.algorithm` reaches the diff, which is #66.** wagit computed
/// every diff with `Histogram` whatever the repository said, so it agreed
/// with `git diff` only where the configuration happened to name that one -
/// true of the machine parity is measured against, and of nowhere else.
///
/// Headers rather than bodies, and an ordinary change rather than one the
/// algorithms answer differently: what is pinned here is that each accepted
/// value produces git's own answer. That the value is *used* is pinned in
/// `diff.rs`'s unit tests, on an input where imara's two disagree.
#[test]
fn hunk_headers_match_git_under_each_configured_diff_algorithm() {
    let repo = init_repo();
    write(repo.path(), "f.txt", "1\n2\n3\n4\nfive\n6\n7\n8\n9\n");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "add f"]);
    write(repo.path(), "f.txt", "1\n2\n3\n4\nFIVE\n6\n7\n8\nNINE\n");

    for algorithm in ["myers", "minimal", "histogram", "default"] {
        run(repo.path(), &["config", "diff.algorithm", algorithm]);
        assert_eq!(
            wagit_headers(repo.path(), &DiffArgs::default()),
            git_headers(repo.path(), &[]),
            "under diff.algorithm = {algorithm}"
        );
    }
}

/// `patience` is the one value git accepts and wagit cannot serve, so a
/// route that refuses is a route that read the variable - which makes this
/// the check that every port boundary resolves it, not just the one a
/// diff-buffer test happens to walk.
///
/// The status buffer needs its own line here rather than coverage by
/// proximity: it reads through `StatusOps`, which magit keeps apart from a
/// diff buffer's arguments and which resolves this separately.
#[test]
fn every_read_refuses_a_patience_configuration_rather_than_approximating() {
    let repo = init_repo();
    write(repo.path(), "committed.txt", "line1\nCHANGED\nline3\n");
    run(repo.path(), &["config", "diff.algorithm", "patience"]);

    let handle = wagit_git::Repository::open(repo.path()).expect("open repository");
    let named_patience = |err: wagit_domain::GitError| {
        assert!(
            err.to_string().contains("patience"),
            "{err} should name the value it cannot produce"
        );
    };

    named_patience(
        handle
            .diff_unstaged(&DiffArgs::default())
            .expect_err("the diff buffer's route"),
    );
    named_patience(handle.status().expect_err("the status buffer's route"));
    named_patience(
        handle
            .commit_detail("HEAD", &DiffArgs::default())
            .expect_err("the revision buffer's route"),
    );
    named_patience(
        handle
            .commit_diff("HEAD", &DiffArgs::default())
            .expect_err("a commit's own diff"),
    );
    named_patience(
        handle
            .diff_range("HEAD", "HEAD", &DiffArgs::default())
            .expect_err("a range's diff"),
    );
    named_patience(
        handle
            .diff_staged(&DiffArgs::default())
            .expect_err("the staged half"),
    );
    named_patience(
        handle
            .diff_worktree(None, &DiffArgs::default())
            .expect_err("worktree against HEAD"),
    );
    named_patience(
        handle
            .stash_diff(0, &DiffArgs::default())
            .expect_err("a stash's route"),
    );

    let one = repo.path().join("a.txt");
    let two = repo.path().join("b.txt");
    std::fs::write(&one, "a\n").expect("write");
    std::fs::write(&two, "b\n").expect("write");
    named_patience(
        handle
            .diff_no_index(one.to_str().expect("utf-8"), two.to_str().expect("utf-8"))
            .expect_err("`d p`'s route"),
    );
}
