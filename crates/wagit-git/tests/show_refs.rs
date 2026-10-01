//! The refs buffer's read - magit's `magit-refs-mode` sections, which are
//! `for-each-ref` over `refs/heads` and `refs/remotes/<remote>` plus
//! `git tag --list -n`.
//!
//! Checked against a real repository rather than the fake, because every
//! interesting value here is something git computes: `%(upstream:track)`'s
//! ahead/behind counts, which remote a symbolic HEAD names, and whether a
//! tag's message is its own or the commit's.

mod support;

use support::{init_repo, run};
use wagit_domain::types::{RefArgs, RefCounts};

fn repo_handle(path: &std::path::Path) -> wagit_git::Repository {
    wagit_git::Repository::open(path).expect("open repository")
}

#[test]
fn local_branches_carry_their_upstream_and_its_ahead_behind_counts() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("temp dir");
    run(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let url = remote.path().to_str().expect("utf-8 path");
    run(repo.path(), &["remote", "add", "origin", url]);
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);

    // One commit past the upstream, so `%(upstream:track)` reads `ahead 1`.
    std::fs::write(repo.path().join("a.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "ahead by one"]);
    run(repo.path(), &["branch", "sidecar"]);

    let listing = wagit_git::show_refs::list_refs(
        &repo_handle(repo.path()),
        "HEAD",
        RefCounts::Off,
        &RefArgs::default(),
        false,
    )
    .expect("list refs");

    let main = listing
        .locals
        .iter()
        .find(|b| b.name.as_deref() == Some("main"))
        .expect("main is listed");
    assert!(main.is_head, "main is checked out: {main:?}");
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
    assert!(!main.upstream_gone);
    assert_eq!((main.ahead, main.behind), (1, 0));
    assert_eq!(main.summary, "ahead by one");

    let sidecar = listing
        .locals
        .iter()
        .find(|b| b.name.as_deref() == Some("sidecar"))
        .expect("sidecar is listed");
    assert!(!sidecar.is_head);
    assert_eq!(sidecar.upstream, None, "no upstream configured");
    assert_eq!((sidecar.ahead, sidecar.behind), (0, 0));

    // Magit sorts local branches by refname, which is `for-each-ref`'s own
    // default order.
    let names: Vec<_> = listing
        .locals
        .iter()
        .filter_map(|b| b.name.as_deref())
        .collect();
    assert_eq!(names, vec!["main", "sidecar"]);
}

/// A detached HEAD has no branch row of its own, so magit pushes a
/// pseudo-row carrying HEAD's subject - rendered `(detached)`, and made a
/// `commit` section rather than a `branch` one because there is no branch
/// name to act on.
#[test]
fn a_detached_head_becomes_a_nameless_row_carrying_its_subject() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "--detach", "HEAD"]);

    let listing = wagit_git::show_refs::list_refs(
        &repo_handle(repo.path()),
        "HEAD",
        RefCounts::Off,
        &RefArgs::default(),
        false,
    )
    .expect("list refs");

    let detached = listing
        .locals
        .iter()
        .find(|b| b.name.is_none())
        .expect("a nameless row for the detached HEAD");
    assert!(detached.is_head);
    assert_eq!(detached.summary, "initial commit");
    assert_eq!(detached.upstream, None);
}

/// The remote's own `HEAD` is not a row: magit reads it only to mark the
/// branch it points at, and skips it in the listing (`%(symref:short)`
/// naming the branch rather than the ref).
#[test]
fn a_remotes_symbolic_head_marks_a_branch_rather_than_becoming_one() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("temp dir");
    run(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let url = remote.path().to_str().expect("utf-8 path");
    run(repo.path(), &["remote", "add", "origin", url]);
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("t.txt"), "t\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "a topic commit"]);
    run(repo.path(), &["push", "-q", "-u", "origin", "topic"]);
    run(repo.path(), &["remote", "set-head", "origin", "main"]);

    let listing = wagit_git::show_refs::list_refs(
        &repo_handle(repo.path()),
        "HEAD",
        RefCounts::Off,
        &RefArgs::default(),
        false,
    )
    .expect("list refs");

    assert_eq!(listing.remotes.len(), 1);
    let origin = &listing.remotes[0];
    assert_eq!(origin.name, "origin");
    assert_eq!(origin.url, url);

    let names: Vec<_> = origin.branches.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(
        names,
        vec!["main", "topic"],
        "the remote prefix is stripped, and HEAD is not a row"
    );
    assert!(origin.branches[0].is_head, "origin/HEAD points at main");
    assert!(!origin.branches[1].is_head);
    assert_eq!(origin.branches[1].summary, "a topic commit");
}

/// `git tag -n` prints an annotated tag's own message, and falls back to
/// the subject of the commit a lightweight tag points at.
#[test]
fn a_tags_message_is_its_own_when_annotated_and_the_commits_otherwise() {
    let repo = init_repo();
    run(repo.path(), &["tag", "v0.1.0"]);
    run(repo.path(), &["tag", "-a", "v0.2.0", "-m", "annotated tag"]);

    let listing = wagit_git::show_refs::list_refs(
        &repo_handle(repo.path()),
        "HEAD",
        RefCounts::Off,
        &RefArgs::default(),
        false,
    )
    .expect("list refs");

    let names: Vec<_> = listing.tags.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, vec!["v0.1.0", "v0.2.0"]);
    assert_eq!(listing.tags[0].message, "initial commit");
    assert_eq!(listing.tags[1].message, "annotated tag");
}

/// An upstream that no longer exists is git's `[gone]`. Magit keeps the
/// name and reddens it rather than dropping it - the configuration is
/// still there, and that is the fact worth showing.
#[test]
fn a_deleted_upstream_is_reported_gone_rather_than_dropped() {
    let repo = init_repo();
    let remote = tempfile::TempDir::new().expect("temp dir");
    run(remote.path(), &["init", "-q", "--bare", "-b", "main"]);
    let url = remote.path().to_str().expect("utf-8 path");
    run(repo.path(), &["remote", "add", "origin", url]);
    run(repo.path(), &["push", "-q", "-u", "origin", "main"]);
    // Drop the tracking ref, leaving `branch.main.merge` pointing at a ref
    // that is no longer there.
    run(
        repo.path(),
        &["update-ref", "-d", "refs/remotes/origin/main"],
    );

    let listing = wagit_git::show_refs::list_refs(
        &repo_handle(repo.path()),
        "HEAD",
        RefCounts::Off,
        &RefArgs::default(),
        false,
    )
    .expect("list refs");
    let main = &listing.locals[0];
    assert_eq!(main.upstream.as_deref(), Some("origin/main"));
    assert!(main.upstream_gone, "{main:?}");
    assert_eq!((main.ahead, main.behind), (0, 0));
}

/// The focus column's counts, which are a *different* comparison from the
/// upstream marks beside the name: every ref against the ref the buffer
/// was opened on. Magit reads them with `rev-list --count --left-right`
/// and prints ahead-of-focus as `<N` but behind-of-focus as `N>` - the
/// opposite arrow convention from the upstream marks, which is exactly why
/// the two live in separate fields.
#[test]
fn the_focus_column_counts_every_ref_against_the_ref_the_buffer_opened_on() {
    let repo = init_repo();
    // main: initial -> second. topic branches off initial and adds two.
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    for n in ["one", "two"] {
        std::fs::write(repo.path().join(format!("{n}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-q", "-m", n]);
    }
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("m.txt"), "m\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "on main"]);
    run(repo.path(), &["branch", "alias", "main"]);
    run(repo.path(), &["tag", "v1", "topic"]);

    let handle = repo_handle(repo.path());
    let counted = |counts| {
        wagit_git::show_refs::list_refs(&handle, "HEAD", counts, &RefArgs::default(), false)
            .expect("list refs")
    };

    let listing = counted(RefCounts::Branches);
    let of = |name: &str| {
        listing
            .locals
            .iter()
            .find(|b| b.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("{name} is listed"))
            .focus_count
    };
    // topic is 2 ahead of main and 1 behind it.
    assert_eq!(of("topic"), Some((2, 1)));
    // alias points at main, so it is level with the focus.
    assert_eq!(of("alias"), Some((0, 0)));
    // The focused row is counted too - magit marks it instead of printing
    // the count, but that is the *renderer's* choice, not the read's.
    assert_eq!(of("main"), Some((0, 0)));
    assert_eq!(
        listing.tags[0].focus_count, None,
        "`branch` verbosity excludes tags"
    );

    assert_eq!(
        counted(RefCounts::All).tags[0].focus_count,
        Some((2, 1)),
        "`all` counts tags too, and v1 points at topic"
    );

    let off = counted(RefCounts::Off);
    assert!(
        off.locals.iter().all(|b| b.focus_count.is_none()) && off.tags[0].focus_count.is_none(),
        "counts off means the read does not compute them at all"
    );
}

/// Magit forces the counts off when the focus ref does not resolve -
/// `magit-refs-refresh-buffer`'s `(unless (magit-rev-verify …))`. Without
/// that every row would be counted against nothing.
#[test]
fn a_focus_ref_that_does_not_resolve_turns_the_counts_off() {
    let repo = init_repo();
    let listing = wagit_git::show_refs::list_refs(
        &repo_handle(repo.path()),
        "no-such-branch",
        RefCounts::All,
        &RefArgs::default(),
        false,
    )
    .expect("list refs");
    assert!(listing.locals.iter().all(|b| b.focus_count.is_none()));
}

/// `git cherry -v <focus> <ref>`, which is the body of a ref row.
///
/// The one thing magit does to git's output is **reverse it**
/// (`magit-log-wash-log`'s `reverse-region` for the `cherry` style), so
/// the newest commit is at the top like every other commit list it draws.
///
/// The `-` marker is parsed but not asserted on here: `magit-log-cherry-re`
/// accepts `[-+]`, and git 2.55 was measured *omitting* a commit whose
/// patch is already on the focus side rather than marking it. Which of the
/// two git does is git's business; the parser handles both.
#[test]
fn cherries_list_what_a_ref_has_that_the_focus_does_not_newest_first() {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    for n in ["first on topic", "second on topic"] {
        std::fs::write(repo.path().join(format!("{n}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "-A"]);
        run(repo.path(), &["commit", "-q", "-m", n]);
    }
    run(repo.path(), &["checkout", "-q", "main"]);

    let handle = repo_handle(repo.path());
    let cherries =
        wagit_git::commands::cherry(handle.workdir(), "HEAD", "refs/heads/topic").expect("cherry");

    let summaries: Vec<_> = cherries.iter().map(|c| c.summary.as_str()).collect();
    assert_eq!(
        summaries,
        vec!["second on topic", "first on topic"],
        "newest first - git lists them the other way and magit reverses"
    );
    assert!(
        cherries.iter().all(|c| !c.equivalent),
        "neither commit is on main in any form"
    );
    assert!(
        cherries[0].sha.len() < 40 && !cherries[0].sha.is_empty(),
        "abbreviated, as magit's `--abbrev` asks for: {:?}",
        cherries[0].sha
    );

    // A ref level with the focus has no cherries at all, and magit renders
    // that as a section with an empty body rather than as anything.
    assert!(
        wagit_git::commands::cherry(handle.workdir(), "HEAD", "refs/heads/main")
            .expect("cherry")
            .is_empty()
    );
}

/// The `y` popup's six arguments, as predicates over reachability rather
/// than flags passed to git - `--contains` asks whether a commit is an
/// *ancestor* of the ref, `--merged`/`--no-merged` whether the ref's tip
/// is reachable from a rev. Cross-checked against
/// `git for-each-ref --contains=/--merged=` on the same shape.
#[test]
fn the_ref_filters_are_reachability_predicates() {
    let repo = init_repo();
    run(repo.path(), &["branch", "level"]);
    run(repo.path(), &["checkout", "-q", "-b", "ahead"]);
    std::fs::write(repo.path().join("a.txt"), "a\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "past main"]);
    run(repo.path(), &["checkout", "-q", "main"]);

    let handle = repo_handle(repo.path());
    let names = |args: &RefArgs| {
        wagit_git::show_refs::list_refs(&handle, "HEAD", RefCounts::Off, args, false)
            .expect("list refs")
            .locals
            .into_iter()
            .filter_map(|b| b.name)
            .collect::<Vec<_>>()
    };

    assert_eq!(
        names(&RefArgs {
            merged_head: true,
            ..RefArgs::default()
        }),
        vec!["level", "main"],
        "`ahead` has a commit HEAD does not"
    );
    assert_eq!(
        names(&RefArgs {
            not_merged_head: true,
            ..RefArgs::default()
        }),
        vec!["ahead"]
    );
    assert_eq!(
        names(&RefArgs {
            merged: Some("ahead".into()),
            ..RefArgs::default()
        }),
        vec!["ahead", "level", "main"],
        "everything is merged into the branch that is furthest along"
    );
    assert_eq!(
        names(&RefArgs {
            contains: Some("ahead".into()),
            ..RefArgs::default()
        }),
        vec!["ahead"],
        "`--contains` runs the other way: only `ahead` has that commit"
    );

    // ANDed, as git ANDs repeated predicates - and the combination magit
    // can produce but git refuses (`-m` with `-M`) simply applies both.
    assert_eq!(
        names(&RefArgs {
            merged_head: true,
            not_merged_head: true,
            ..RefArgs::default()
        }),
        Vec::<String>::new()
    );
    assert_eq!(
        names(&RefArgs {
            merged_head: true,
            merged: Some("ahead".into()),
            ..RefArgs::default()
        }),
        vec!["level", "main"],
        "git is fatal on this pair; wagit ANDs them, which is the narrower of the two"
    );

    // Tags and remote branches are filtered by the same arguments, since
    // magit hands one `magit-buffer-refs-args` to all three sections.
    run(repo.path(), &["tag", "on-main"]);
    run(repo.path(), &["tag", "on-ahead", "ahead"]);
    let tags = |args: &RefArgs| {
        wagit_git::show_refs::list_refs(&handle, "HEAD", RefCounts::Off, args, false)
            .expect("list refs")
            .tags
            .into_iter()
            .map(|t| t.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        tags(&RefArgs {
            merged_head: true,
            ..RefArgs::default()
        }),
        vec!["on-main"]
    );
}

/// `--sort=` reorders each section. Magit's reader offers four keys and
/// accepts anything; wagit implements those four and leaves refname order
/// - `for-each-ref`'s own default - for anything else.
#[test]
fn an_unimplemented_sort_key_leaves_refname_order() {
    let repo = init_repo();
    run(repo.path(), &["branch", "zulu"]);
    run(repo.path(), &["branch", "alpha"]);

    let handle = repo_handle(repo.path());
    let names = |sort: Option<&str>| {
        wagit_git::show_refs::list_refs(
            &handle,
            "HEAD",
            RefCounts::Off,
            &RefArgs {
                sort: sort.map(str::to_string),
                ..RefArgs::default()
            },
            false,
        )
        .expect("list refs")
        .locals
        .into_iter()
        .filter_map(|b| b.name)
        .collect::<Vec<_>>()
    };

    assert_eq!(names(None), vec!["alpha", "main", "zulu"]);
    assert_eq!(
        names(Some("creatordate")),
        vec!["alpha", "main", "zulu"],
        "a key wagit does not implement is refname order, not an error"
    );
}
