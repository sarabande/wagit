//! `A A`/`A a` and `V V`/`V v`: the four rows that read a commit.
//!
//! ```elisp
//! (defun magit-cherry-pick-read-args (prompt)
//!   (list (or (nreverse (magit-region-values 'commit))
//!             (magit-read-other-branch-or-commit prompt))
//!         (transient-args 'magit-cherry-pick)))
//!
//! (defun magit-revert-read-args (prompt)
//!   (list (or (magit-region-values 'commit)
//!             (magit-read-branch-or-commit prompt))
//!         (transient-args 'magit-revert)))
//! ```
//!
//! wagit has no region, so the `or`'s second arm is the only one: all four
//! rows **always** read a commit, defaulting to the one at point. They used
//! to take the commit at point directly and dim when there was none, which
//! made them refuse work magit does - and made a dimmed row mean "point is
//! in the wrong place" here, where everywhere else it means "wagit cannot
//! run this".
//!
//! The two popups read with *different* functions:
//! `magit-read-other-branch-or-commit` excludes the current branch,
//! `magit-read-branch-or-commit` does not.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::driver::Ran;
use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;
use wagit_view::node::Node;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

/// Replace whatever the reader opened holding, then accept. The editor is
/// prefilled with magit's DEF now, so typing alone would append to it.
fn answer(driver: &mut TestDriver, app: &mut App, text: &str) {
    while typed(app).is_some_and(|t| !t.is_empty()) {
        driver.press(app, Key::new(KeyCode::Backspace));
    }
    for c in text.chars() {
        driver.press(app, key(c));
    }
    driver.press(app, Key::new(KeyCode::Enter));
}

fn typed(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
        _ => None,
    }
}

fn candidates(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Input { candidates, .. }) => candidates
            .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
            .unwrap_or_default(),
        _ => panic!("no input modal"),
    }
}

fn action_rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let Some(ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn to_commit(driver: &mut TestDriver, app: &mut App, nth: usize) {
    let mut seen = 0;
    for _ in 0..60 {
        if matches!(app.focused_node(), Some(Node::Commit { .. })) {
            if seen == nth {
                return;
            }
            seen += 1;
        }
        driver.press(app, key('n'));
    }
    panic!("no commit row {nth} in the status buffer");
}

/// `main`, with `topic` holding one commit `main` does not have.
fn topic_ahead() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("cherry.txt"), "cherry\n").expect("write");
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "cherry"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    repo
}

/// **`A a` was broken in the popup's default state.**
/// `magit-cherry-apply` is `(magit--cherry-pick commits (cons "--no-commit"
/// (remove "--ff" args)))` - it *removes* `--ff`, and that removal is
/// load-bearing: `git cherry-pick --no-commit --ff` is a fatal error, and
/// `--ff` is the prefix's own `:value`. wagit passed the switch straight
/// through, so the row failed every time it was pressed without someone
/// first turning `-F` off.
#[test]
fn apply_drops_the_fast_forward_switch_the_prefix_starts_with() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('a'));
    answer(&mut driver, &mut app, "topic");

    assert_eq!(
        git(repo.path(), &["diff", "--cached", "--name-only"]),
        "cherry.txt",
        "the change is staged and uncommitted - `--no-commit` without the \
         `--ff` git refuses to pair it with"
    );
}

/// The rows read rather than requiring something at point, so they are
/// live wherever the cursor is.
#[test]
fn the_reading_rows_are_live_with_nothing_at_point() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    assert!(!matches!(app.focused_node(), Some(Node::Commit { .. })));

    app.open_cherry_pick_transient();
    for key in ["A", "a"] {
        let rows = action_rows(&app);
        let row = rows.iter().find(|(k, ..)| *k == key).expect("row");
        assert!(
            row.2,
            "`A {key}` ({}) still dims with nothing at point",
            row.1
        );
    }

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_revert_transient();
    for key in ["V", "v"] {
        let rows = action_rows(&app);
        let row = rows.iter().find(|(k, ..)| *k == key).expect("row");
        assert!(
            row.2,
            "`V {key}` ({}) still dims with nothing at point",
            row.1
        );
    }
}

/// And pressing one opens the reader rather than doing nothing - holding
/// the last arm of magit's `or`, `(magit-get-previous-branch)`, since
/// there is nothing at point to take instead.
#[test]
fn pick_reads_a_commit_when_there_is_none_at_point() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('A'));

    assert_eq!(
        typed(&app).as_deref(),
        Some("topic"),
        "`@{{-1}}`, which is what magit offers when point holds nothing"
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        git(repo.path(), &["log", "--format=%s", "-1", "main"]),
        "cherry"
    );
}

/// **The regression this reader's DEF exists to prevent.** With point on
/// the newest commit of `main`, `Sequencing::target` names `main` - the one
/// answer `magit-read-other-branch-or-commit` excludes from its own
/// candidates. Offered and accepted, it cherry-picks HEAD onto itself and
/// leaves `CHERRY_PICK_HEAD` behind for the user to abort out of.
#[test]
fn pick_never_offers_the_branch_its_reader_excludes() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app, 0);

    app.open_cherry_pick_transient();
    driver.press(&mut app, key('A'));

    let offered = typed(&app).expect("reader open");
    assert_ne!(offered, "main", "EXCLUDE is bound to the current branch");
    assert_eq!(offered, "topic", "so the `or` falls through to `@{{-1}}`");

    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert!(
        !repo.path().join(".git/CHERRY_PICK_HEAD").exists(),
        "and the default keystrokes leave no half-finished cherry-pick"
    );
}

/// With a commit at point that is a branch's tip, the DEF is that branch's
/// name - `magit-read-other-branch-or-commit`'s DEF is
/// `magit-branch-or-commit-at-point`, whose `commit` arm is
/// `(or (magit-name-branch rev) rev)`.
#[test]
fn the_reader_defaults_to_what_is_at_point() {
    let repo = init_repo();
    std::fs::write(repo.path().join("more.txt"), "more\n").expect("write");
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    let older = git(repo.path(), &["rev-parse", "HEAD~1"]);

    // A commit no branch points at comes through as a revision.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    to_commit(&mut driver, &mut app, 1);
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('A'));
    let offered = typed(&app).expect("reader open");
    assert!(
        !offered.is_empty() && older.starts_with(&offered),
        "the commit under point: {offered:?} vs {older}"
    );
}

/// The two popups do not read with the same function.
/// `magit-read-other-branch-or-commit` binds EXCLUDE to the current
/// branch; `magit-read-branch-or-commit`, which revert uses, does not.
#[test]
fn revert_offers_the_current_branch_and_cherry_pick_does_not() {
    let repo = topic_ahead();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('A'));
    let picking = candidates(&app);
    assert!(
        !picking.iter().any(|c| c == "main"),
        "cherry-pick excludes the branch being picked onto: {picking:?}"
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_revert_transient();
    driver.press(&mut app, key('V'));
    let reverting = candidates(&app);
    assert!(
        reverting.iter().any(|c| c == "main"),
        "revert's reader takes no EXCLUDE - reverting a commit on the \
         current branch is the ordinary case: {reverting:?}"
    );
}

/// `V v` is `magit-revert-no-commit`: `(cons "--no-commit" args)` with no
/// removal, because the revert prefix has no `--ff` to remove.
#[test]
fn revert_changes_reads_and_leaves_the_result_staged() {
    let repo = init_repo();
    std::fs::write(repo.path().join("gone.txt"), "gone\n").expect("write");
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "adds gone.txt"]);
    let head = git(repo.path(), &["rev-parse", "HEAD"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_revert_transient();
    driver.press(&mut app, key('v'));
    answer(&mut driver, &mut app, &head);
    // Magit's revert prefix starts on `--edit`, so this row hands the
    // terminal over rather than going to a worker. `--no-commit` means git
    // has no commit to write a message for, so no editor actually opens -
    // but the routing is the same.
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "it took the terminal: {:?}",
        driver.runner().ran()
    );

    assert_eq!(
        git(repo.path(), &["rev-parse", "HEAD"]),
        head,
        "`--no-commit` records nothing"
    );
    assert_eq!(
        git(repo.path(), &["diff", "--cached", "--name-only"]),
        "gone.txt",
        "the reversal is staged"
    );
}

/// Every reader in this popup family has a DEF, and until now only `A`/`a`
/// and `V`/`v` used theirs. The cherry-move rows and `A m` opened empty.
#[test]
fn every_reading_row_opens_with_magits_default() {
    let repo = topic_ahead();

    // `A h` reads `magit-read-other-branch-or-commit "Harvest cherry"` -
    // same DEF as `A A`, so the previous branch with nothing at point.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('h'));
    assert_eq!(typed(&app).as_deref(), Some("topic"), "A h");

    // `A d`/`A n`/`A s` read `magit-read-branch-or-commit`, whose DEF
    // falls back to the *current* branch rather than the previous one.
    for row in ['d', 'n', 's'] {
        let mut app = new_app(repo.path());
        let mut driver = new_driver(repo.path());
        app.open_cherry_pick_transient();
        driver.press(&mut app, key(row));
        assert_eq!(typed(&app).as_deref(), Some("main"), "A {row}");
    }

    // `A m` is `magit-merge-squash`, read with
    // `magit-read-other-branch-or-commit "Squash"`.
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('m'));
    assert_eq!(typed(&app).as_deref(), Some("topic"), "A m");
}

/// Donate's *second* read is `magit-read-other-branch`, a different
/// function again: its DEF ends at `(magit-get-previous-branch)`.
#[test]
fn donates_destination_defaults_to_the_previous_branch() {
    let repo = topic_ahead();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_cherry_pick_transient();
    driver.press(&mut app, key('d'));
    driver.press(&mut app, Key::new(KeyCode::Enter)); // accept the cherry

    assert_eq!(
        typed(&app).as_deref(),
        Some("topic"),
        "`magit-read-other-branch`'s last arm"
    );
}

// ---- the region branch (#129) ----

/// The commands the process log recorded, so an assertion can be about
/// **order** - which is what this ticket turns on and what a resulting
/// tree cannot show: a correct set applied in the wrong order can land on
/// the same tree.
fn process_commands(repo: &std::path::Path) -> Vec<String> {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo).expect("open repo"));
    service
        .process_log()
        .into_iter()
        .map(|entry| entry.command)
        .collect()
}

/// Three commits on `main` itself, so the log buffer lists them and a
/// region can cover two and leave one out.
///
/// On `main` rather than a topic branch because the assertion is about the
/// **argv**, not the result: `open_log` shows `HEAD`'s history, so commits
/// on a branch that is not checked out have no rows to select. A
/// cherry-pick of a commit already reachable conflicts, and that is fine -
/// the process log records the command either way, which is precisely why
/// this ticket asks for the ordering to be read from there rather than
/// from the resulting tree.
fn main_with_three() -> tempfile::TempDir {
    let repo = init_repo();
    for name in ["one", "two", "three"] {
        std::fs::write(repo.path().join(format!("{name}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "."]);
        run(repo.path(), &["commit", "-q", "-m", name]);
    }
    repo
}

fn mark(app: &mut App, driver: &mut TestDriver) {
    driver.press(app, Key::ctrl(KeyCode::Char(' ')));
}

/// Put point on the log row whose subject is `subject`, and hand back the
/// sha that row carries - the exact string that reaches the argv, rather
/// than one re-derived from git at a possibly different abbreviation.
fn to_subject(app: &mut App, subject: &str) -> String {
    let index = (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::Commit { summary, .. } if summary == subject))
        .unwrap_or_else(|| panic!("no commit row for {subject}"));
    let Node::Commit { sha, .. } = &app.nodes()[index] else {
        unreachable!()
    };
    let sha = sha.clone();
    app.select(index);
    sha
}

/// **`A` over a region cherry-picks oldest first.**
///
/// `magit-cherry-pick-read-args` is
/// `(nreverse (magit-region-values 'commit))` (magit-sequence.el:176) -
/// the region is in row order, a log lists newest first, and a sequencer
/// must apply oldest first.
///
/// Asserted through the process log's argv, as this ticket requires: a
/// correct set applied backwards can reach the same tree, so the tree
/// cannot tell the two apart.
#[test]
fn a_region_cherry_picks_oldest_first() {
    let repo = main_with_three();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    // `two` is newer, so it is the earlier row - the region reads
    // newest-first and the argv must not.
    let two = to_subject(&mut app, "two");
    mark(&mut app, &mut driver);
    let one = to_subject(&mut app, "one");
    driver.press(&mut app, key('A'));
    driver.press(&mut app, key('A'));

    let picked = process_commands(repo.path())
        .into_iter()
        .find(|c| c.contains("cherry-pick"))
        .expect("a cherry-pick ran");
    let (pos_one, pos_two) = (
        picked.find(&one).expect("one is in the argv"),
        picked.find(&two).expect("two is in the argv"),
    );
    assert!(
        pos_one < pos_two,
        "oldest first: {picked:?} (one={one}, two={two})"
    );
}

/// **`V` over a region does *not* reverse**, and the asymmetry is the
/// behaviour rather than an oversight.
///
/// `magit-revert-read-args` (magit-sequence.el:394) is a bare
/// `(magit-region-values 'commit)` with **no `nreverse`**, where
/// cherry-pick's has one. It is the right way round: applying a range goes
/// oldest-first, undoing one goes newest-first.
///
/// #129 was filed quoting only the two cherry-pick sites and calling the
/// reversal "the behaviour, not a detail" - which it is, for one of the
/// two commands. Reversing here would be the wrong-order run that ticket
/// warns is the hardest kind of wrong to notice.
#[test]
fn a_region_reverts_newest_first_because_revert_does_not_reverse() {
    let repo = main_with_three();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    let two = to_subject(&mut app, "two");
    mark(&mut app, &mut driver);
    let one = to_subject(&mut app, "one");
    driver.press(&mut app, key('V'));
    driver.press(&mut app, key('V'));

    let reverted = process_commands(repo.path())
        .into_iter()
        .find(|c| c.contains("revert"))
        .expect("a revert ran");
    let (pos_one, pos_two) = (
        reverted.find(&one).expect("one is in the argv"),
        reverted.find(&two).expect("two is in the argv"),
    );
    assert!(
        pos_two < pos_one,
        "row order, newest first - no nreverse: {reverted:?}"
    );
}

/// **Criterion 3.** A one-row region behaves exactly as the row at point:
/// the prompt still opens, with that commit as its default.
///
/// `Outline::region` refuses a one-row region outright, which is magit's
/// MULTIPLE argument - and wagit's model has no column dimension, so a
/// mark and point on one row is an *empty* region, the case magit refuses
/// even with MULTIPLE nil (`(> rend rbeg)`). Cherry-pick passes no
/// MULTIPLE, so this is one place the two models reach the same answer by
/// different routes.
#[test]
fn a_one_row_region_still_opens_the_read() {
    let repo = main_with_three();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    let two = to_subject(&mut app, "two");
    mark(&mut app, &mut driver);
    driver.press(&mut app, key('A'));
    driver.press(&mut app, key('A'));

    assert!(app.view().modal.is_some(), "the read still opens");
    assert_eq!(
        typed(&app).as_deref(),
        Some(two.as_str()),
        "defaulted to the row at point, as with no mark at all"
    );
}

/// **Criterion 4.** `-m --mainline=` and `=s --strategy=` each reach the
/// argv **once**, ahead of every commit in the run - `magit--cherry-pick`
/// splices the args in before the commit list, so a set does not repeat
/// them. Both, because a review found `-m` covered only single-commit.
#[test]
fn the_switches_reach_the_argv_for_a_whole_region_run() {
    let repo = main_with_three();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    let two = to_subject(&mut app, "two");
    mark(&mut app, &mut driver);
    let one = to_subject(&mut app, "one");
    driver.press(&mut app, key('A'));
    // Both are value options: the chord, then the value, then enter.
    driver.press(&mut app, key('='));
    driver.press(&mut app, key('s'));
    answer(&mut driver, &mut app, "ours");
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('m'));
    answer(&mut driver, &mut app, "1");
    driver.press(&mut app, key('A'));

    let picked = process_commands(repo.path())
        .into_iter()
        .find(|c| c.contains("cherry-pick"))
        .expect("a cherry-pick ran");
    for arg in ["--strategy=ours", "--mainline=1"] {
        assert_eq!(
            picked.matches(arg).count(),
            1,
            "{arg} once for the run, not once per commit: {picked:?}"
        );
    }
    let strategy = picked.find("--strategy=ours").expect("the strategy");
    assert!(
        strategy < picked.find(&one).expect("one") && strategy < picked.find(&two).expect("two"),
        "args come before the commits: {picked:?}"
    );
}

/// A span across rows that are not siblings never becomes a region at
/// all, so nothing is applied and the read still opens.
///
/// **This does not reach `over_rows`' all-or-nothing rule**, though a
/// first version of this doc claimed it did - both review axes caught the
/// overclaim independently. `Outline::region` refuses non-siblings
/// (#125), so `region_commits` returns at its own `is_empty` guard and
/// `over_rows` is never entered. That guard is what this pins, and it is
/// worth pinning: it is the difference between "no region" and "a region
/// of nothing".
///
/// The all-or-nothing rule is exercised where it is reachable - a region
/// whose rows *are* siblings but do not all qualify - in
/// `app::context`'s own `a_region_where_one_row_does_not_qualify_answers_nothing`.
#[test]
fn a_span_that_is_not_a_region_applies_nothing() {
    let repo = main_with_three();
    std::fs::write(repo.path().join("dirty.txt"), "x\n").expect("write");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    // In the status buffer an untracked file row and a commit row are not
    // siblings, so this span is refused by the region model itself and
    // falls back to the row at point - which is the untracked file, not a
    // commit, so `A A` still has to read one.
    let _ = to_subject(&mut app, "initial commit");
    mark(&mut app, &mut driver);
    let file = (0..app.nodes().len())
        .find(|&i| matches!(&app.nodes()[i], Node::File { path, .. } if path == "dirty.txt"))
        .expect("the untracked row");
    app.select(file);
    driver.press(&mut app, key('A'));
    driver.press(&mut app, key('A'));

    assert!(
        app.view().modal.is_some(),
        "the prompt still opens - nothing was applied from a refused span"
    );
    assert!(
        !process_commands(repo.path())
            .iter()
            .any(|c| c.contains("cherry-pick")),
        "and no cherry-pick ran"
    );
}
