//! The numeric prefix argument (`C-u`) armed from *inside* an open popup -
//! issue #124, the half #123 deliberately left unclaimed.
//!
//! #123 armed the flag at the top level only (`App::handle_key` guards on
//! `self.modal.is_none()`), because Emacs' transient does its own
//! prefix-argument handling and guessing at it would have been the larger,
//! less statable divergence. #124's own question was whether `C-u` inside
//! an open menu arms the *next row* or is inert there.
//!
//! **Probed rather than read** (`execute-kbd-macro` against Doom's own
//! transient build, so the mechanism ran rather than being inferred from
//! `transient.el`), because this repo has recorded four wrong premises
//! from reading transient's source instead of running it. The three facts
//! those probes settled, each pinned by a test below:
//!
//! 1. `C-u` inside an open menu reaches the next suffix - the sequence is
//!    `d C-u w`, not `C-u d w`.
//! 2. A prefix pressed *before* opening the menu does **not** reach the
//!    suffix. Nothing exports an incoming `current-prefix-arg` from a
//!    prefix into its suffixes.
//! 3. It is spent by the very next command *of any kind*, **an infix
//!    toggle included** - `C-u -a t` reached the row as nil where
//!    `-a C-u t` reached it as `(4)`. That is Emacs' ordinary prefix
//!    lifetime, and the rule wagit already had at the top level.
//!
//! The row exercised here is `d w`, `magit-diff-working-tree`, whose
//! prefix branch reads a revision to diff the working tree against:
//!
//!     (interactive
//!       (cons (and current-prefix-arg
//!                  (magit-read-branch-or-commit "Diff working tree and commit"))
//!             (magit-diff-arguments)))
//!     (magit-diff-setup-buffer (or rev "HEAD") nil args files 'committed)
//!
//! `DiffQuery::Worktree`'s `rev` field already existed - #115 built it for
//! `d r` with a bare revision typed into it, which is the same read.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
}

fn key(c: char) -> Key {
    Key::char(c)
}

fn prefix() -> Key {
    Key::ctrl(KeyCode::Char('u'))
}

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

/// The prompt's wording, or `None` when no text-entry step is open.
fn prompt(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) => Some(prompt.to_string()),
        _ => None,
    }
}

/// The diff buffer's own header line, which names what it is diffing -
/// `Changes from <rev> to working tree`.
fn header(app: &App) -> Option<String> {
    match app.view().header {
        wagit_view::Header::Log { subject } => Some(subject.to_string()),
        _ => None,
    }
}

/// A repo whose HEAD differs from its parent *and* from the worktree, so
/// "diffed against HEAD" and "diffed against HEAD~" produce visibly
/// different answers. Without that a revision-reading `d w` and a plain
/// one are indistinguishable, which is the vacuity this file's own subject
/// is most exposed to.
fn repo_with_two_commits() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("second.txt"), "from the second commit\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second commit"]);
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    repo
}

/// **The headline: `C-u` inside an open popup arms the next row.**
///
/// `d` opens the diff popup, `C-u` arms, `w` runs
/// `magit-diff-working-tree`, whose prefix branch reads a revision instead
/// of defaulting to `HEAD`.
#[test]
fn the_prefix_argument_arms_inside_an_open_popup() {
    let repo = repo_with_two_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, prefix());
    driver.press(&mut app, key('w'));

    assert_eq!(
        prompt(&app).as_deref(),
        Some("Diff working tree and commit"),
        "`d C-u w` reads a revision rather than defaulting to HEAD"
    );
}

/// The control, and the half that must not regress: without the prefix,
/// `d w` still opens the worktree diff against `HEAD` with no question
/// asked. A test for the armed case alone passes just as well against a
/// row that *always* prompts.
#[test]
fn without_the_prefix_the_row_still_defaults_to_head() {
    let repo = repo_with_two_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    assert_eq!(prompt(&app), None, "no question is asked");
    assert_eq!(
        header(&app).as_deref(),
        Some("Changes from HEAD to working tree")
    );
}

/// **A prefix pressed before the popup does not reach the row.** Probed:
/// `C-u M-x probe/prefix RET t` reaches the suffix as nil, magit exporting
/// no incoming `current-prefix-arg` from a prefix into its suffixes.
///
/// In wagit it fails one step earlier and for a reason that is *also*
/// magit's - `d` is itself a command, and a command spends the flag - so
/// this passes for the right reason rather than by coincidence.
#[test]
fn a_prefix_armed_before_the_popup_does_not_reach_the_row() {
    let repo = repo_with_two_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, prefix());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('w'));

    assert_eq!(
        prompt(&app),
        None,
        "opening the popup spent it, as any command does"
    );
    assert_eq!(
        header(&app).as_deref(),
        Some("Changes from HEAD to working tree")
    );
}

/// **An intervening switch toggle spends it** - the probe's one genuinely
/// new finding, and the rule an implementation is most likely to get
/// wrong by holding the flag until a *row* consumes it.
///
/// Measured: `C-u -a t` reached the row as nil, `-a C-u t` as `(4)`. Both
/// directions are asserted here, because the first alone is satisfied by
/// an implementation that never arms inside a popup at all - which is
/// exactly the state this file is changing away from.
#[test]
fn a_switch_toggle_spends_the_prefix_argument() {
    let repo = repo_with_two_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, prefix());
    // `-w`, a plain toggle switch on this popup.
    type_text(&mut driver, &mut app, "-w");
    driver.press(&mut app, key('w'));

    assert_eq!(
        prompt(&app),
        None,
        "the switch spent the flag, so the row read no prefix"
    );
}

/// The other direction of the same rule: arming *after* the toggle works.
/// Without this, `a_switch_toggle_spends_the_prefix_argument` is satisfied
/// by never arming at all.
#[test]
fn arming_after_a_switch_toggle_still_reaches_the_row() {
    let repo = repo_with_two_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    type_text(&mut driver, &mut app, "-w");
    driver.press(&mut app, prefix());
    driver.press(&mut app, key('w'));

    assert_eq!(
        prompt(&app).as_deref(),
        Some("Diff working tree and commit"),
        "arming after the toggle reaches the row"
    );
}

/// The answer is actually used: the buffer diffs the working tree against
/// the revision given, not against `HEAD`.
///
/// The fixture's `second.txt` is the discriminator - it exists in `HEAD`
/// and not in `HEAD~1`, so it appears as a file row only when the base
/// really is the older commit. Asserting the header alone would pass
/// against a query that renders the revision in its title and then reads
/// `HEAD` anyway.
#[test]
fn the_revision_read_is_what_the_worktree_is_diffed_against() {
    let repo = repo_with_two_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, prefix());
    driver.press(&mut app, key('w'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        header(&app).as_deref(),
        Some("Changes from HEAD~1 to working tree")
    );
    let files: Vec<String> = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            wagit_view::Node::File { path, .. } => Some(path.clone()),
            _ => None,
        })
        .collect();
    assert!(
        files.iter().any(|path| path == "second.txt"),
        "a file added by HEAD is part of the diff when the base is HEAD~1, \
         proving the revision reached the read: {files:?}"
    );
}

/// A repo with an unstaged change, so the status buffer has an `Unstaged
/// changes` section with a file under it to fold away.
fn repo_with_unstaged_change() -> tempfile::TempDir {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "line1\nCHANGED\nline3\n").unwrap();
    repo
}

/// How many rows the buffer is showing - the observable that tells a
/// folded section from an expanded one.
fn row_count(app: &App) -> usize {
    app.nodes().len()
}

/// Puts point somewhere other than the section about to be jumped to, so
/// the jump has somewhere to travel from.
fn fold_unstaged(driver: &mut TestDriver, app: &mut App) {
    let index = app
        .nodes()
        .iter()
        .position(|node| {
            matches!(node, wagit_view::Node::SectionHeader { kind, .. }
                if *kind == wagit_view::SectionKind::Unstaged)
        })
        .expect("an Unstaged section");
    app.select(index);
    driver.press(app, Key::new(KeyCode::Tab));
}

/// **`j` under a prefix argument expands the section it lands on.**
///
/// `magit-define-section-jumper` (magit-section.el:919) expands to a
/// `transient-define-suffix` taking `(interactive "P")`:
///
///     (goto-char (oref section start))
///     (when expand
///       (with-local-quit (magit-section-show section))
///       (recenter 0))
///
/// So the jumper is `goto-char` and nothing else without the prefix - the
/// behaviour `Outline::jump_to_section`'s own doc already records - and
/// unfolds with it.
#[test]
fn a_jump_under_a_prefix_argument_expands_the_section() {
    let repo = repo_with_unstaged_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    fold_unstaged(&mut driver, &mut app);
    let folded = row_count(&app);

    driver.press(&mut app, key('j'));
    driver.press(&mut app, prefix());
    driver.press(&mut app, key('u'));

    assert!(
        row_count(&app) > folded,
        "the section it landed on was expanded"
    );
}

/// The control, and the one that must not regress: without the prefix a
/// jumper is `goto-char` alone, so a collapsed section stays collapsed
/// with point on its heading. A test for the expanding case alone passes
/// against a jumper that *always* expands.
#[test]
fn a_jump_without_a_prefix_argument_leaves_the_section_folded() {
    let repo = repo_with_unstaged_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    fold_unstaged(&mut driver, &mut app);
    let folded = row_count(&app);

    driver.press(&mut app, key('j'));
    driver.press(&mut app, key('u'));

    assert_eq!(
        row_count(&app),
        folded,
        "the collapsed section stayed collapsed"
    );
    assert!(
        matches!(
            app.nodes().get(app.selected().expect("a selection")),
            Some(wagit_view::Node::SectionHeader { kind, .. })
                if *kind == wagit_view::SectionKind::Unstaged
        ),
        "and point is on its heading"
    );
}

/// The jump still happens under the prefix - expanding is *additional* to
/// `goto-char`, not instead of it. Without this, the expanding test is
/// satisfied by a row that unfolds the section and never moves point.
///
/// **Point has to start somewhere that is not the destination**, which is
/// what a first cut got wrong: it started at row 0, and row 0 in this
/// fixture *is* the `Unstaged changes` heading - so deleting the
/// `self.selected = Some(index)` assignment outright left the test green.
/// It starts at the last row now, asserted to be a different one.
#[test]
fn a_jump_under_a_prefix_argument_still_moves_point() {
    let repo = repo_with_unstaged_change();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    fold_unstaged(&mut driver, &mut app);
    let destination = app.selected().expect("fold_unstaged selects the heading");
    let elsewhere = app.nodes().len() - 1;
    assert_ne!(
        elsewhere, destination,
        "the starting row must not already be the one being jumped to"
    );
    app.select(elsewhere);

    driver.press(&mut app, key('j'));
    driver.press(&mut app, prefix());
    driver.press(&mut app, key('u'));

    assert!(
        matches!(
            app.nodes().get(app.selected().expect("a selection")),
            Some(wagit_view::Node::SectionHeader { kind, .. })
                if *kind == wagit_view::SectionKind::Unstaged
        ),
        "point moved to the section's heading as well as expanding it"
    );
}

/// **`C-u` inside a popup's own text editor does not become literal
/// text.** The line editor refuses ctrl-modified characters outright
/// (`transient.rs`: "a **ctrl** chord is not the character it is written
/// with - `C-u` typed a literal `u` here"), and arming the prefix from
/// inside a popup must not have re-opened that.
///
/// **This asserts the typing half only, and deliberately not the arming
/// half.** Magit exempts a minibuffer read - a `C-u` there belongs to that
/// read's own command loop and never reaches the outer command. wagit was
/// written with the same exemption and then had it removed, because no
/// mutation could distinguish it from its absence: every reader of the
/// flag takes it at a transient row (`d w`, `j`) or at the moment a bare
/// row runs, before its prompt opens (`x`, `K`), so none is reached by a
/// submit. A test for it here passed with the exemption deleted, which is
/// the vacuity this repo keeps recording - a test's own name claiming a
/// property its assertions never exercise. `App::handle_key` carries the
/// reasoning and what to re-check before reintroducing it.
#[test]
fn a_prefix_key_inside_a_text_editor_is_not_typed_into_it() {
    let repo = repo_with_two_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('r'));
    type_text(&mut driver, &mut app, "HEAD");
    driver.press(&mut app, prefix());

    assert_eq!(
        app.view().modal.and_then(|m| match m {
            ModalView::Input { typed, .. } => Some(typed.to_string()),
            _ => None,
        }),
        Some("HEAD".to_string()),
        "the ctrl chord did not become a literal `u`"
    );
}
