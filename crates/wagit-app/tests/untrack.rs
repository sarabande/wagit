//! `K`, `magit-file-untrack` - `git rm --cached` on the file at point.
//! Real Magit defaults its completing-read to `magit-current-file`
//! (`magit-read-file`, checked against `magit-files.el`) and only
//! confirms when a *region* selects several files - wagit has no
//! multi-select cursor, so the single-file path this exercises is the
//! whole feature: no picker, no confirmation, matching the same
//! act-on-point directness `s`/`u`/`k` already have.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::node::{Node, SectionKind};

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn tracked_files(repo: &std::path::Path) -> Vec<String> {
    String::from_utf8(
        std::process::Command::new("git")
            .args(["ls-files"])
            .current_dir(repo)
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap()
    .lines()
    .map(str::to_string)
    .collect()
}

fn file_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::File { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no File node for {path}"))
}

fn hunk_row_index(app: &App, path: &str) -> usize {
    (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::Hunk { path: p, .. } if p == path))
        .unwrap_or_else(|| panic!("no Hunk node for {path}"))
}

/// `K` on an unstaged file's row untracks it - the file itself is
/// untouched (`git rm --cached`, not `rm`), it just falls out of the
/// index and reappears as untracked.
#[test]
fn untrack_on_a_file_removes_it_from_the_index_but_not_the_worktree() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('K'));

    assert!(
        !tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "no longer in the index"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "line1\nCHANGED\nline3\n",
        "the worktree file is untouched - `--cached` only touches the index"
    );
}

/// `K` is bound in the base keymap Magit shares across every buffer
/// (`magit-mode-map`, not `magit-status-mode-map` alone - checked against
/// a real keymap dump), so it acts on a revision buffer's file row too,
/// not only the status buffer's.
#[test]
fn untrack_works_from_the_revision_buffer_too() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(matches!(
        app.view().header,
        wagit_view::Header::Revision { .. }
    ));
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('K'));

    assert!(
        !tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "untrack acts on the real working file, not something scoped to the revision shown"
    );
}

/// `magit-file-untrack`'s own candidate list (`magit-list-files`, with
/// `magit-untracked-files` explicitly excluded - checked against
/// `magit-files.el`) never includes an untracked path, so real Magit's
/// prompt would open with no default from an Untracked row rather than
/// naming it. This matters most for a *stash* buffer's own "Untracked
/// files" section, which shows a frozen snapshot - the path at point
/// there may not name the same file today, so acting on it at all (rather
/// than declining) risks untracking an unrelated live file. The status
/// buffer's own Untracked section is the simpler case pinned here.
#[test]
fn untrack_does_nothing_on_an_untracked_file_row() {
    let repo = init_repo();
    std::fs::write(repo.path().join("new.txt"), "brand new\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "new.txt"));

    driver.press(&mut app, key('K'));

    assert!(
        repo.path().join("new.txt").exists(),
        "the untracked file is left alone entirely"
    );
    assert!(
        !tracked_files(repo.path()).contains(&"new.txt".to_string()),
        "still untracked - not accidentally added to the index either"
    );
}

/// Real Magit's own default (`magit-section-value-if '(file submodule)`)
/// matches only the section *at point*, with no walk up to an enclosing
/// file - a hunk's section class is `hunk`, not `file`, so pressing `K`
/// from inside one opens Magit's prompt with nothing filled in rather
/// than naming the file the hunk belongs to. wagit has no completing-read
/// to hand that "no default" case to, so it declines instead of guessing.
#[test]
fn untrack_does_nothing_from_a_hunk_row() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(hunk_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('K'));

    assert!(
        tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "a hunk row's default does not walk up to its file, unlike `i`'s"
    );
}

/// The scenario `untrack_does_nothing_on_an_untracked_file_row` cannot
/// reach: the status buffer's own Untracked row is self-limiting even
/// without the fix above (`git rm --cached` on a path that was never in
/// the index just errors), but a *stash* buffer's "Untracked files"
/// section shows a frozen snapshot - the live worktree can easily have
/// moved on since. Here a different, currently-*tracked* file ends up at
/// the same path the stashed snapshot names; `K` there must not touch it.
#[test]
fn untrack_does_nothing_on_a_stashed_untracked_row_even_when_the_path_is_now_a_live_tracked_file() {
    let repo = init_repo();
    std::fs::write(repo.path().join("shared.txt"), "stashed away\n").unwrap();
    run(repo.path(), &["stash", "push", "-u", "-m", "mixed", "-q"]);
    // The stash pop above cleared the worktree; a *different* shared.txt
    // now exists and is genuinely tracked.
    std::fs::write(repo.path().join("shared.txt"), "a real tracked file\n").unwrap();
    run(repo.path(), &["add", "shared.txt"]);
    run(
        repo.path(),
        &["commit", "-q", "-m", "add shared.txt for real"],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    let stashes_header = app
        .nodes()
        .iter()
        .position(|n| {
            matches!(
                n,
                Node::SectionHeader {
                    kind: SectionKind::Stashes,
                    ..
                }
            )
        })
        .expect("a Stashes section");
    app.select(stashes_header);
    app.toggle().expect("unfold Stashes");
    let stash_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, Node::Stash { .. }))
        .expect("a stash row");
    app.select(stash_row);
    app.visit().expect("RET shows the stash");

    app.select(file_row_index(&app, "shared.txt"));
    driver.press(&mut app, key('K'));

    assert!(
        tracked_files(repo.path()).contains(&"shared.txt".to_string()),
        "the live tracked file must survive untouched, even though a \
         stashed snapshot names the same path"
    );
}

/// No file at point - a section header, say - is a silent no-op, the same
/// shape as every other row action this repo declines rather than
/// approximates.
#[test]
fn untrack_does_nothing_without_a_file_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.select(0); // the "Staged changes" section header

    driver.press(&mut app, key('K'));

    assert!(
        tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "a section header names no file, so untrack has nothing to act on"
    );
}

/// `C-u K` is `git rm --cached --force`, which untracks a path even when
/// it carries staged *and* unstaged changes - the one case plain
/// `git rm --cached` refuses.
///
/// `magit-file-untrack` is `(files &optional force)` with `force` read off
/// `current-prefix-arg`, ending in
/// `(magit-run-git "rm" "--cached" (and force "--force") "--" files)`
/// (magit-files.el:632). Its docstring names exactly this case: "do so
/// even when the files have staged as well as unstaged changes".
///
/// Measured against git 2.55 rather than assumed - a path in that state
/// gets `error: the following file has staged content different from both
/// the file and the HEAD` and exit 1, and `-f` removes it.
#[test]
fn ctrl_u_before_untrack_forces_a_path_with_staged_and_unstaged_changes() {
    let repo = init_repo();
    // Staged *and* then modified again: `MM` in `git status --porcelain`,
    // which is the only state that makes the two commands differ.
    std::fs::write(repo.path().join("committed.txt"), "staged\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(repo.path().join("committed.txt"), "and then dirtied\n").unwrap();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('K'));

    assert!(
        !tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "`--force` untracks it where the plain command refuses"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path().join("committed.txt")).unwrap(),
        "and then dirtied\n",
        "and the worktree file is left alone, as `--cached` means"
    );
}

/// The control for the test above, and the reason it is not vacuous: the
/// *same* keypress without arming the prefix must leave the path tracked.
///
/// Without this, an implementation that always passed `--force` would pass
/// the test above - and `--force` is not a harmless default here, it is
/// the difference between git refusing and git discarding the staged
/// content's only reference.
#[test]
fn untrack_without_the_prefix_still_refuses_that_path() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "staged\n").unwrap();
    run(repo.path(), &["add", "committed.txt"]);
    std::fs::write(repo.path().join("committed.txt"), "and then dirtied\n").unwrap();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "committed.txt"));

    driver.press(&mut app, key('K'));

    assert!(
        tracked_files(repo.path()).contains(&"committed.txt".to_string()),
        "git refuses this without `-f`, and wagit must not force it for you"
    );
}

// ---- `K` over a region (#128) ----

/// Three tracked files, so a region can cover two and leave one out -
/// which is what tells "the region" from "everything tracked".
///
/// **Named for their row order, not their creation order.** The status
/// buffer lists a section's files sorted, so a first cut using
/// `one`/`two`/`three` drew them `one, three, two` and a region from
/// `one` to `two` swept up `three` in between - the fill-in working
/// correctly against a fixture that read as though it should not.
fn three_tracked() -> tempfile::TempDir {
    let repo = init_repo();
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(repo.path().join(name), "x\n").unwrap();
    }
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "three"]);
    // Dirty them so they draw as Unstaged file rows.
    for name in ["a.txt", "b.txt", "c.txt"] {
        std::fs::write(repo.path().join(name), "y\n").unwrap();
    }
    repo
}

fn mark(app: &mut App, driver: &mut TestDriver) {
    driver.press(app, Key::ctrl(KeyCode::Char(' ')));
}

/// `magit-file-untrack`'s region branch: every file the region covers,
/// after **one** confirmation, in one `git rm --cached` invocation.
///
///     (interactive (list (or (if-let ((files (magit-region-values 'file t)))
///                                (if (magit-file-tracked-p (car files))
///                                    (magit-confirm-files 'untrack files "Untrack")
///                                  (user-error "Already untracked"))
///                              (list (magit-read-tracked-file "Untrack file"))))
///                        current-prefix-arg))
#[test]
fn untrack_over_a_region_removes_every_file_it_covers() {
    let repo = three_tracked();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(file_row_index(&app, "a.txt"));
    mark(&mut app, &mut driver);
    app.select(file_row_index(&app, "b.txt"));
    driver.press(&mut app, key('K'));
    driver.press(&mut app, key('y'));

    let tracked = tracked_files(repo.path());
    assert!(!tracked.contains(&"a.txt".to_string()), "{tracked:?}");
    assert!(!tracked.contains(&"b.txt".to_string()), "{tracked:?}");
    assert!(
        tracked.contains(&"c.txt".to_string()),
        "the file outside the region is untouched: {tracked:?}"
    );
}

/// The confirmation **names them**, which is `magit-confirm`'s own shape
/// for more than one item: the files newline-joined, a blank line, then
/// the count prompt (magit-base.el:889).
#[test]
fn the_region_confirmation_names_every_file() {
    let repo = three_tracked();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(file_row_index(&app, "a.txt"));
    mark(&mut app, &mut driver);
    app.select(file_row_index(&app, "b.txt"));
    driver.press(&mut app, key('K'));

    let prompt = match app.view().modal {
        Some(wagit_view::ModalView::Confirm { prompt }) => prompt.to_string(),
        other => panic!("expected a confirmation, got {:?}", other.is_some()),
    };
    assert!(prompt.contains("a.txt"), "{prompt:?}");
    assert!(prompt.contains("b.txt"), "{prompt:?}");
    assert!(
        !prompt.contains("c.txt"),
        "and only the region's files: {prompt:?}"
    );
    assert!(prompt.contains("Untrack 2 files"), "{prompt:?}");
}

/// A single row still asks nothing, which is the branch that reads
/// `magit-read-tracked-file` and never reaches `magit-confirm-files`.
#[test]
fn untrack_on_one_row_still_asks_nothing() {
    let repo = three_tracked();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(file_row_index(&app, "a.txt"));
    driver.press(&mut app, key('K'));

    assert!(
        app.view().modal.is_none(),
        "no confirmation for the single-file branch"
    );
    assert!(!tracked_files(repo.path()).contains(&"a.txt".to_string()));
}

/// Aborting leaves the index alone - `magit-confirm`'s `user-error
/// "Abort"` when the answer is not yes.
#[test]
fn declining_the_region_confirmation_untracks_nothing() {
    let repo = three_tracked();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.select(file_row_index(&app, "a.txt"));
    mark(&mut app, &mut driver);
    app.select(file_row_index(&app, "b.txt"));
    driver.press(&mut app, key('K'));
    driver.press(&mut app, key('n'));

    let tracked = tracked_files(repo.path());
    for name in ["a.txt", "b.txt", "c.txt"] {
        assert!(tracked.contains(&name.to_string()), "{tracked:?}");
    }
}

/// `C-u K` over a region passes `--force` for the whole set - magit reads
/// `current-prefix-arg` once in the `interactive` spec, not per file.
///
/// Unpinned until a review mutated `force` to `false` and watched every
/// other test here pass: the only `--force` coverage took the single-file
/// path. The fixture needs a path carrying **staged and unstaged** changes,
/// which is the one shape plain `git rm --cached` refuses.
#[test]
fn ctrl_u_before_a_region_untrack_forces_every_file_in_it() {
    let repo = three_tracked();
    // a.txt staged *and* dirtied again - `git rm --cached` refuses this
    // without `--force`.
    std::fs::write(repo.path().join("a.txt"), "staged\n").unwrap();
    run(repo.path(), &["add", "a.txt"]);
    std::fs::write(repo.path().join("a.txt"), "dirtied\n").unwrap();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "a.txt"));
    mark(&mut app, &mut driver);
    app.select(file_row_index(&app, "b.txt"));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('K'));
    driver.press(&mut app, key('y'));

    let tracked = tracked_files(repo.path());
    assert!(
        !tracked.contains(&"a.txt".to_string()),
        "the forced path is gone from the index: {tracked:?}"
    );
    assert!(!tracked.contains(&"b.txt".to_string()), "{tracked:?}");
}

/// The same region without the prefix is refused by git, leaving the index
/// alone - the control that makes the test above about `--force` rather
/// than about untracking working at all.
#[test]
fn a_region_untrack_without_the_prefix_still_refuses_that_path() {
    let repo = three_tracked();
    std::fs::write(repo.path().join("a.txt"), "staged\n").unwrap();
    run(repo.path(), &["add", "a.txt"]);
    std::fs::write(repo.path().join("a.txt"), "dirtied\n").unwrap();

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "a.txt"));
    mark(&mut app, &mut driver);
    app.select(file_row_index(&app, "b.txt"));
    driver.press(&mut app, key('K'));
    driver.press(&mut app, key('y'));

    assert!(
        tracked_files(repo.path()).contains(&"a.txt".to_string()),
        "git refuses the whole invocation, so nothing is untracked"
    );
}

/// **Criterion 3**, and the shape of it is not what the ticket's wording
/// suggests.
///
/// "K still declines inside an Untracked section, **including when the
/// region spans one**" reads as a region reaching *from* Untracked *into*
/// the tracked rows. That region cannot exist: the two sections are
/// different parents, so `Outline::region` refuses the span outright and
/// `K` falls back to the row at point - which is the correct magit
/// behaviour for an invalid region, and was measured here before this
/// test was rewritten.
///
/// The reachable case is a region **within** the Untracked section. Every
/// row's `enclosing_section_at` answers Untracked, `file_to_untrack_at`
/// declines each, and `over_rows` being all-or-nothing (#127) makes the
/// whole selection empty - so `K` declines rather than confirming.
///
/// The reason is not tidiness: a stash buffer's frozen "Untracked files"
/// section can name a path that is tracked in the live worktree, so
/// `git rm --cached` there would act on an unrelated live file.
#[test]
fn a_region_inside_the_untracked_section_untracks_nothing() {
    let repo = three_tracked();
    for name in ["fresh-one.txt", "fresh-two.txt"] {
        std::fs::write(repo.path().join(name), "new\n").unwrap();
    }

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.select(file_row_index(&app, "fresh-one.txt"));
    mark(&mut app, &mut driver);
    app.select(file_row_index(&app, "fresh-two.txt"));
    driver.press(&mut app, key('K'));

    assert!(
        app.view().modal.is_none(),
        "nothing to confirm - the whole selection is declined"
    );
    let tracked = tracked_files(repo.path());
    for name in ["a.txt", "b.txt", "c.txt"] {
        assert!(
            tracked.contains(&name.to_string()),
            "and nothing tracked was touched: {tracked:?}"
        );
    }
}
