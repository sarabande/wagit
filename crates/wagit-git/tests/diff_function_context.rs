//! `-W --function-context` (#72): wagit's hunk headers against real
//! `git diff --function-context`'s own, across the shapes the algorithm
//! actually branches on.
//!
//! **Why every case here compares against git rather than an expectation
//! written by hand.** `wagit_git::diff::function_context` reproduces
//! `xdiff/xemit.c`'s `XDL_EMIT_FUNCCONTEXT` handling - the backward walk
//! to the enclosing function's line and then up over its leading comment,
//! the forward walk to the next function's line and then back over the
//! blank lines above it, and the re-merge when an extension reaches a
//! neighbouring hunk. Each of those is a place a plausible-but-wrong
//! implementation lands one line off, which only git's own output can
//! settle.
//!
//! **All fixtures use an extension git has no built-in driver for.** git's
//! per-language `userdiff.c` table is reachable only through an explicit
//! `.gitattributes diff=<name>` entry - checked live, an unconfigured
//! `.py` file reports `diff: unspecified` from `git check-attr` and its
//! hunk headers match an unknown extension's exactly - and wagit reads no
//! gitattributes at all, so the *default* boundary rule (`def_ff`) is what
//! both sides are being compared on. A fixture named `.c` would compare
//! wagit's default against git's default too, since nothing configures the
//! `cpp` driver either, but `.txt` says so without needing the reader to
//! know that.

mod support;

use support::{init_repo, run};

use wagit_domain::service::prelude::*;
use wagit_domain::types::DiffArgs;

/// `git diff --function-context`'s `@@` ranges, with the trailing function
/// name git appends stripped - wagit reads no function name, so only the
/// range half is comparable.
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

fn function_context() -> DiffArgs {
    DiffArgs {
        function_context: true,
        ..DiffArgs::default()
    }
}

/// Commits `before`, then writes `after` unstaged, and asserts wagit's
/// `-W` headers are git's `--function-context` ones.
///
/// **Also asserts the two differ from the plain diff's headers**, which is
/// what stops every case here passing for an implementation that ignores
/// the flag entirely: without it, a fixture whose change happens to fill
/// its own function would agree with `git diff` under both, and prove
/// nothing about `-W`.
fn assert_matches_git(before: &str, after: &str) {
    let repo = init_repo();
    std::fs::write(repo.path().join("f.txt"), before).expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);
    std::fs::write(repo.path().join("f.txt"), after).expect("write");

    let expected = git_headers(repo.path(), &["--function-context"]);
    assert_eq!(
        wagit_headers(repo.path(), &function_context()),
        expected,
        "wagit's -W headers should be git's --function-context ones"
    );
    assert_ne!(
        git_headers(repo.path(), &[]),
        expected,
        "this fixture does not exercise -W at all - its plain diff and its \
         --function-context diff are the same, so it would pass with the \
         flag ignored"
    );
}

/// The ordinary case: a change in the middle of one function, whose whole
/// body is pulled in either side of it.
#[test]
fn a_change_inside_a_function_pulls_in_the_whole_function() {
    let before = "\
top_level_one() {
    a = 1;
    b = 2;
    c = 3;
    d = 4;
    e = 5;
    return a;
}

top_level_two() {
    return 0;
}
";
    let after = before.replace("d = 4;", "d = 40;");
    assert_matches_git(before, &after);
}

/// `xdl_emit_diff`'s backward walk does not stop at the function's own
/// line: `while (fs1 > 0 && !is_empty_rec(...) && !is_func_rec(...)) fs1--`
/// keeps going up over whatever sits directly above it, stopping at a
/// blank line. An indented comment block above the function is therefore
/// part of the hunk - the case an implementation that stopped at the
/// function line would get wrong by exactly that many rows.
#[test]
fn an_indented_comment_above_the_function_is_absorbed() {
    let before = "\
first() {
    return 1;
}

    // this comment is indented, so it is not a function boundary
    // and the backward walk absorbs both of its lines
second() {
    x = 1;
    y = 2;
    z = 3;
    return x;
}
";
    let after = before.replace("y = 2;", "y = 20;");
    assert_matches_git(before, &after);
}

/// The forward walk backs up over the blank lines above the *next*
/// function rather than running into it:
/// `while (fe1 > 0 && is_empty_rec(&xe->xdf1, fe1 - 1)) fe1--`. With two
/// blank lines between functions, an implementation missing this ends the
/// hunk two rows late.
#[test]
fn the_blank_lines_before_the_next_function_are_left_out() {
    let before = "\
alpha() {
    a = 1;
    b = 2;
    c = 3;
    d = 4;
    e = 5;
    f = 6;
    return a;
}


beta() {
    return 0;
}
";
    let after = before.replace("b = 2;", "b = 20;");
    assert_matches_git(before, &after);
}

/// Two changes in two different functions far enough apart that a plain
/// diff keeps them in separate hunks - so `-W` has to produce two hunks
/// too, each covering its own function, rather than one spanning both.
#[test]
fn two_changes_in_two_functions_stay_two_hunks() {
    let before = "\
alpha() {
    a = 1;
    b = 2;
    c = 3;
    d = 4;
    return a;
}

filler_one() {
    return 1;
}

filler_two() {
    return 2;
}

filler_three() {
    return 3;
}

omega() {
    w = 0;
    x = 1;
    y = 2;
    z = 2;
    return y;
}
";
    let after = before
        .replace("b = 2;", "b = 20;")
        .replace("z = 2;", "z = 20;");
    assert_matches_git(before, &after);
}

/// Two changes in the *same* function: their extended spans overlap, so
/// git emits one hunk covering the function once rather than two
/// overlapping ones - `xdl_emit_diff`'s
/// `goto post_context_calculation` re-merge, reproduced by
/// `function_context::extend`'s own merge loop.
#[test]
fn two_changes_in_one_function_merge_into_a_single_hunk() {
    let before = "\
before_it() {
    return -1;
}

solo() {
    a = 1;
    b = 2;
    c = 3;
    d = 4;
    e = 5;
    f = 6;
    g = 7;
    h = 8;
    i = 9;
    j = 10;
    k = 11;
    l = 12;
    m = 13;
    n = 14;
    o = 15;
    return a;
}

after_it() {
    return -2;
}
";
    let after = before
        .replace("b = 2;", "b = 20;")
        .replace("o = 15;", "o = 150;");
    assert_matches_git(before, &after);
}

/// A change before the first function boundary in the file. The backward
/// walk finds nothing and git's `if (fs1 < 0) fs1 = 0;` extends to line 1.
#[test]
fn a_change_above_every_function_extends_to_the_start_of_the_file() {
    let before = "\
    leading indented line
    another indented line
    a third indented line
    a fourth indented line
    a fifth indented line
    a sixth indented line

first_function() {
    return 1;
}
";
    let after = before.replace("a fifth", "a FIFTH");
    assert_matches_git(before, &after);
}

/// A change after the last function boundary. The forward walk finds
/// nothing and extends to the end of the file.
#[test]
fn a_change_below_every_function_extends_to_the_end_of_the_file() {
    let before = "\
only_function() {
    return 1;
}

    trailing indented line
    another trailing line
    a third trailing line
    a fourth trailing line
    a fifth trailing line
    a sixth trailing line
";
    let after = before.replace("another trailing", "ANOTHER trailing");
    assert_matches_git(before, &after);
}

/// `def_ff` accepts `_` and `$` as identifier starts alongside ASCII
/// letters (git's own comment: "identifiers from VMS and other
/// esoterico"), so a function named `_private` or `$dollar` is a boundary
/// like any other. Without this the two extra bytes are an untested arm -
/// mutation-confirmed: dropping them from `is_func_line` left every other
/// case in this file green.
#[test]
fn underscore_and_dollar_start_a_function_like_a_letter_does() {
    let before = "\
_private() {
    a = 1;
    b = 2;
    c = 3;
    d = 4;
    e = 5;
    return a;
}

$dollar() {
    p = 1;
    q = 2;
    r = 3;
    s = 4;
    t = 5;
    return p;
}
";
    let after = before
        .replace("c = 3;", "c = 30;")
        .replace("r = 3;", "r = 30;");
    assert_matches_git(before, &after);
}

/// `-W` and `-U` together: git applies the function extension *on top of*
/// the context padding rather than instead of it, so a wide `-U` that
/// already reaches past the function is not narrowed back to it.
#[test]
fn a_wide_context_is_not_narrowed_back_to_the_function() {
    let repo = init_repo();
    let before = "\
alpha() {
    a = 1;
    return a;
}

beta() {
    b = 1;
    c = 2;
    return b;
}

gamma() {
    d = 1;
    return d;
}
";
    std::fs::write(repo.path().join("f.txt"), before).expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);
    std::fs::write(
        repo.path().join("f.txt"),
        before.replace("c = 2;", "c = 20;"),
    )
    .expect("write");

    for context in [0, 3, 8] {
        let flag = format!("-U{context}");
        assert_eq!(
            wagit_headers(
                repo.path(),
                &DiffArgs {
                    context,
                    ..function_context()
                }
            ),
            git_headers(repo.path(), &["--function-context", &flag]),
            "at -U{context} with --function-context"
        );
    }
}

/// **Two neighbouring hunks that git keeps separate stay separate**, which
/// the first cut got wrong and no test then caught: it merged whenever the
/// two *extended* spans touched, where git decides before extending the
/// next hunk backwards and on a different question entirely - the next
/// change joins only if its own context already reaches this hunk's end,
/// or if no function starts between them.
///
/// A change's backward walk absorbs the comment block above its function,
/// which can reach the previous hunk's end without either of git's
/// conditions holding. Found by fuzzing wagit's headers against
/// `git diff --function-context`'s over ~1600 generated pairs - 24 took
/// this shape, and `two_changes_in_one_function_merge_into_a_single_hunk`
/// could not have caught any of them, being a *positive* case only.
#[test]
fn hunks_git_keeps_separate_are_not_merged() {
    let before = "\
    body 0
func_1():
    body 2
    body 3
    body 4
    body 5
    body 6
func_7():
    body 8
    body 9
    body 10
    body 11
    body 12
    body 13
    body 14
    body 15
";
    let after = before
        .replace("    body 3\n", "")
        .replace("    body 12\n", "");
    assert_matches_git(before, &after);
}

/// **The flag is off by default and changes nothing when off** - the
/// control every other case here depends on, since they all assert
/// `-W`'s headers differ from the plain diff's.
#[test]
fn without_the_switch_the_headers_are_the_plain_diffs() {
    let repo = init_repo();
    let before = "\
alpha() {
    a = 1;
    b = 2;
    c = 3;
    d = 4;
    e = 5;
    return a;
}
";
    std::fs::write(repo.path().join("f.txt"), before).expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "base"]);
    std::fs::write(
        repo.path().join("f.txt"),
        before.replace("c = 3;", "c = 30;"),
    )
    .expect("write");

    assert_eq!(
        wagit_headers(repo.path(), &DiffArgs::default()),
        git_headers(repo.path(), &[]),
    );
    assert!(!DiffArgs::default().function_context);
}
