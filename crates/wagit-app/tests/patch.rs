//! `W`, magit's `magit-patch` - the last of its dispatch popups - and
//! `magit-patch-create`, where the `C-m` chords live.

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

fn type_text(driver: &mut TestDriver, app: &mut App, text: &str) {
    for c in text.chars() {
        driver.press(app, key(c));
    }
}

fn rows(app: &App) -> Vec<(&'static str, bool)> {
    match app.view().modal {
        Some(ModalView::Transient { groups, .. }) => groups
            .into_iter()
            .flat_map(|(_, rows)| rows)
            .map(|(key, _, enabled)| (key, enabled))
            .collect(),
        _ => Vec::new(),
    }
}

fn switch_value(app: &App, chord: &str) -> Option<Option<String>> {
    match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => switches
            .iter()
            .find(|s| s.chord == chord)
            .map(|s| s.value.clone().or(s.on.then(String::new))),
        _ => None,
    }
}

fn title(app: &App) -> Option<&'static str> {
    match app.view().modal {
        Some(ModalView::Transient { title, .. }) => Some(title),
        _ => None,
    }
}

fn ran(driver: &mut TestDriver, app: &mut App, prefix: &str) -> Vec<String> {
    driver.press(app, key('$'));
    let out = app
        .nodes()
        .iter()
        .filter_map(|node| match node {
            wagit_view::node::Node::Process { command, .. } if command.starts_with(prefix) => {
                Some(command.clone())
            }
            _ => None,
        })
        .collect();
    driver.press(app, key('q'));
    out
}

/// Magit's five rows. `s` is dim outside a diff buffer - its own
/// `user-error` - and `r` is dim everywhere, `magit-request-pull` ending
/// in a mail draft.
#[test]
fn the_patch_popup_lists_magits_five_rows() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('W'));

    assert_eq!(
        rows(&app),
        vec![
            ("c", true),
            ("w", true),
            ("a", true),
            ("s", false),
            ("r", false)
        ]
    );
}

/// `W w` and `W a` reach the popups `w` and `w a` already open.
#[test]
fn w_and_a_open_the_apply_popups() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('w'));
    assert_eq!(title(&app), Some("Apply patches"));

    while app.view().modal.is_some() {
        driver.press(&mut app, Key::new(KeyCode::Esc));
    }
    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('a'));
    assert_eq!(title(&app), Some("Apply plain patch"));
}

/// **`magit-patch-create` binds seven arguments behind `RET`**, which
/// magit writes `C-m` - and `C-m d r` differs from `C-m r` only in a
/// middle keystroke, so they must stay different arguments.
#[test]
fn the_ret_chords_are_distinct_arguments() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));

    // `C-m r` is a plain toggle.
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('r'));
    assert_eq!(switch_value(&app, "C-m r"), Some(Some(String::new())));
    assert_eq!(switch_value(&app, "C-m d r"), Some(None), "untouched");

    // `C-m d r` reads a value, and `C-m d` alone resolves nothing.
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('d'));
    assert!(
        matches!(app.view().modal, Some(ModalView::Transient { .. })),
        "a half-typed chord is still the popup"
    );
    driver.press(&mut app, key('r'));
    type_text(&mut driver, &mut app, "v1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(switch_value(&app, "C-m d r"), Some(Some("v1".to_string())));
    assert_eq!(
        switch_value(&app, "C-m r"),
        Some(Some(String::new())),
        "and the shorter chord is still on"
    );
}

/// `--subject-prefix=` and `--rfc` are magit's one incompatible pair here:
/// `--rfc` *is* a subject prefix.
#[test]
fn the_subject_prefix_and_rfc_exclude_each_other() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));

    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, "PATCH v2");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(
        switch_value(&app, "C-m p"),
        Some(Some("PATCH v2".to_string()))
    );

    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('r'));
    assert_eq!(switch_value(&app, "C-m p"), Some(None), "cleared by --rfc");
}

/// `W c c` runs `git format-patch`, with the arguments the popup holds -
/// including the Diff group's, which this popup passes straight to git
/// even though the `d` popup leaves them dim.
#[test]
fn create_runs_format_patch_with_its_arguments() {
    let repo = init_repo();
    std::fs::write(repo.path().join("second.txt"), "s\n").expect("write");
    run(repo.path(), &["add", "-A"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    let out = tempfile::TempDir::new().expect("temp dir");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));
    // Output directory, and a Diff-group argument.
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('o'));
    type_text(
        &mut driver,
        &mut app,
        out.path().to_str().expect("utf-8 path"),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('M'));
    type_text(&mut driver, &mut app, "50");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    driver.press(&mut app, key('c'));
    type_text(&mut driver, &mut app, "HEAD~1..HEAD");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let commands = ran(&mut driver, &mut app, "git format-patch");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(commands[0].contains("HEAD~1..HEAD"), "{}", commands[0]);
    assert!(commands[0].contains("-M50"), "{}", commands[0]);
    assert!(
        std::fs::read_dir(out.path())
            .expect("read dir")
            .filter_map(Result::ok)
            .any(|e| e.path().extension().is_some_and(|x| x == "patch")),
        "a patch file is written"
    );
}

/// `W s` saves the *showing diff buffer's* own diff - magit writes
/// `git diff`'s text, so it re-runs the query rather than dumping the
/// rows. Outside a diff buffer the row is dim, which is magit's
/// `user-error`.
#[test]
fn save_writes_the_showing_diffs_own_patch() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    // `d u` opens the unstaged diff.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('u'));

    driver.press(&mut app, key('W'));
    assert_eq!(
        rows(&app).into_iter().find(|(key, _)| *key == "s"),
        Some(("s", true)),
        "live in a diff buffer"
    );

    let out = tempfile::TempDir::new().expect("temp dir");
    let file = out.path().join("saved.patch");
    driver.press(&mut app, key('s'));
    type_text(&mut driver, &mut app, file.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let text = std::fs::read_to_string(&file).expect("the patch is written");
    assert!(text.contains("committed.txt"), "{text}");
    assert!(text.contains("+changed"), "{text}");
}

/// A *relative* filename resolves against the repository's own toplevel,
/// not wherever the wagit process itself happens to have been started
/// from - matching real Magit, whose `with-temp-file` always resolves
/// against `default-directory`, a magit buffer's being the repository
/// root unconditionally. The test above only ever typed an absolute path,
/// so it never exercised this; a real (if latent) bug until fixed.
#[test]
fn save_with_a_relative_filename_resolves_against_the_repository_root() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('u'));
    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('s'));
    type_text(&mut driver, &mut app, "relative.patch");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let text = std::fs::read_to_string(repo.path().join("relative.patch"))
        .expect("written under the repository root, not the process's own cwd");
    assert!(text.contains("+changed"), "{text}");
}

/// `W s` from a `d t` buffer writes the **stash's** patch, and that is
/// the difference between a patch you can apply and one you cannot.
///
/// `patch_source` maps each `DiffQuery` onto the invocation that produced
/// it. `d t` used to build `DiffQuery::CommitFiles`, so this route ran
/// `PatchSource::Commit` - `git show` of the stash commit. A stash *is a
/// merge*, so git answers that with a **combined** diff, which is not an
/// applicable patch:
///
/// ```text
/// diff --cc committed.txt
/// index 83db48f,83db48f,0000000..5ea2ed4
/// @@@@ -1,3 -1,3 -1,0 +1,1 @@@@
/// -- line1
/// +++changed
/// ```
///
/// It builds `DiffQuery::Stash` now (#108), so it runs
/// `PatchSource::Stash` - `git stash show -p`, magit's own read - which
/// is an ordinary unified diff.
///
/// Nothing asserted on this arm before: mutating it to
/// `PatchSource::Worktree` left the whole workspace green, and #108 put a
/// third entry point on it while changing what one of them produces.
///
/// Note neither route carries a `-u` stash's untracked files: `git stash
/// show -p` omits them without `-u`, and magit does not pass it. That is
/// magit's behaviour, not a gap this closes.
#[test]
fn save_from_a_show_stash_buffer_writes_the_stashs_own_patch() {
    let repo = init_repo();
    std::fs::write(repo.path().join("committed.txt"), "changed\n").expect("write");
    std::fs::write(repo.path().join("new.txt"), "brand new\n").expect("write");
    run(repo.path(), &["stash", "push", "-u", "-q", "-m", "work"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    // `d t`, then the only stash on offer.
    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('t'));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let out = tempfile::TempDir::new().expect("temp dir");
    let file = out.path().join("stash.patch");
    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('s'));
    type_text(&mut driver, &mut app, file.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let text = std::fs::read_to_string(&file).expect("the patch is written");
    assert!(text.contains("committed.txt"), "{text}");
    assert!(
        text.contains("diff --git"),
        "an ordinary unified diff, as `git stash show -p` writes: {text}"
    );
    assert!(
        !text.contains("diff --cc"),
        "not `git show`'s combined diff of the stash merge, which no one \
         can apply: {text}"
    );
}

/// `W s` on a buffer opened by `d r` with a **bare revision** re-runs that
/// buffer's own query, which is `git diff <rev>` - not `git diff HEAD`.
///
/// A bare revision builds `DiffQuery::Worktree { rev: Some(..) }` (magit's
/// `magit-diff-working-tree` shape, see `range_query`), and `patch_source`
/// has to carry the revision through it. Mapping it onto a bare
/// `PatchSource::Worktree` writes a patch of something the buffer is not
/// showing - the sibling `Stash` arm survived exactly that mutation once.
///
/// **Both files are needed, and the second is the one that bites.**
/// `moved.txt` changed in the second commit and is clean on disk, so it
/// separates `git diff HEAD~1` from `git diff HEAD`. It does *not*
/// separate it from `git diff HEAD~1 HEAD` - the pre-fix behaviour, which
/// carries `moved.txt` too - so on its own this test passes against the
/// bug it exists to catch. `committed.txt` is dirty only in the working
/// tree and identical in both commits, which no tree-to-tree diff reports.
#[test]
fn save_from_a_bare_revision_buffer_writes_that_revisions_diff() {
    let repo = init_repo();
    std::fs::write(repo.path().join("moved.txt"), "one\n").expect("write");
    run(repo.path(), &["add", "moved.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "second"]);
    // Dirty only on disk, and untouched by either commit.
    std::fs::write(repo.path().join("committed.txt"), "worktree only\n").expect("write");

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('d'));
    driver.press(&mut app, key('r'));
    type_text(&mut driver, &mut app, "HEAD~1");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let out = tempfile::TempDir::new().expect("temp dir");
    let file = out.path().join("saved.patch");
    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('s'));
    type_text(&mut driver, &mut app, file.to_str().expect("utf-8 path"));
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let text = std::fs::read_to_string(&file).expect("the patch is written");
    assert!(
        text.contains("moved.txt"),
        "`git diff HEAD` would not carry it, `git diff HEAD~1` does: {text}"
    );
    assert!(
        text.contains("+worktree only"),
        "no tree-to-tree diff carries a worktree-only change, so this is \
         what separates the read from the pre-fix `<rev>..HEAD`: {text}"
    );
}

// ---- `W c` over a region (#130) ----

/// Three commits on `main`, so a region can cover two and leave one out -
/// which is what tells "the region's endpoints" apart from "the whole
/// listing".
fn three_commits() -> tempfile::TempDir {
    let repo = init_repo();
    for name in ["one", "two", "three"] {
        std::fs::write(repo.path().join(format!("{name}.txt")), "x\n").expect("write");
        run(repo.path(), &["add", "."]);
        run(repo.path(), &["commit", "-q", "-m", name]);
    }
    repo
}

fn mark(driver: &mut TestDriver, app: &mut App) {
    driver.press(app, Key::ctrl(KeyCode::Char(' ')));
}

/// Put point on the commit row whose subject is `subject`, and hand back
/// the sha that row carries - the exact string that reaches the argv,
/// rather than one re-derived from git at a possibly different
/// abbreviation.
fn to_commit_row(app: &mut App, subject: &str) -> String {
    use wagit_view::node::Node;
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

/// **`W c` over a region formats patches for the range the region spans,
/// and asks nothing.**
///
/// `magit-patch-create`'s own reader (magit-patch.el:104) is
///
/// ```elisp
/// (if-let ((revs (magit-region-values 'commit t)))
///     (concat (car (last revs)) "^.." (car revs))
///   ...)
/// ```
///
/// so the region *replaces* the read - `Step::answered_by_ctx`, the same
/// engine hook `A`/`V` use (#129) - and the `^` is what makes the oldest
/// selected commit part of the output rather than its excluded base.
#[test]
fn create_over_a_region_formats_the_range_its_endpoints_span() {
    let repo = three_commits();
    let out = tempfile::TempDir::new().expect("temp dir");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    // `three` is the newest and so the *top* row; the region reads
    // top-to-bottom and the range must come out oldest-first.
    let three = to_commit_row(&mut app, "three");
    mark(&mut driver, &mut app);
    let two = to_commit_row(&mut app, "two");

    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));
    // `--output-directory=` is a `C-m` chord, so the Enter is part of the
    // key rather than a submission.
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('o'));
    type_text(
        &mut driver,
        &mut app,
        out.path().to_str().expect("utf-8 path"),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('c'));

    assert!(
        app.view().modal.is_none(),
        "the region answered the read, so no prompt opened"
    );
    let commands = ran(&mut driver, &mut app, "git format-patch");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(
        commands[0].contains(&format!("{two}^..{three}")),
        "expected {two}^..{three}: {}",
        commands[0]
    );
    // The `^` is load-bearing: without it the older endpoint is excluded,
    // so the run produces one patch instead of two.
    let patches: Vec<String> = std::fs::read_dir(out.path())
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(
        patches.len(),
        2,
        "both endpoints are in the range: {patches:?}"
    );
}

/// The popup's switches still reach the argv on the region path - the
/// region answers the *range* question and nothing else.
#[test]
fn the_switches_reach_the_argv_for_a_region_run() {
    let repo = three_commits();
    let out = tempfile::TempDir::new().expect("temp dir");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    to_commit_row(&mut app, "three");
    mark(&mut driver, &mut app);
    to_commit_row(&mut app, "two");

    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));
    // `--output-directory=` is a `C-m` chord, so the Enter is part of the
    // key rather than a submission.
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('o'));
    type_text(
        &mut driver,
        &mut app,
        out.path().to_str().expect("utf-8 path"),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('M'));
    type_text(&mut driver, &mut app, "50");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('c'));

    let commands = ran(&mut driver, &mut app, "git format-patch");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(commands[0].contains("-M50"), "{}", commands[0]);
}

/// **Criterion 5.** A one-row region is not a region at all - magit's
/// MULTIPLE argument, which `'commit t` passes - so the prompt opens
/// exactly as it does with no mark.
#[test]
fn create_over_a_one_row_region_still_opens_the_read() {
    let repo = three_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");

    to_commit_row(&mut app, "three");
    mark(&mut driver, &mut app);

    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));
    driver.press(&mut app, key('c'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "the read magit falls back to"
    );
}

/// A region of *branch* rows leaves the read to open, unlike `d d`'s.
///
/// The two readers are one letter apart in the source and are not the
/// same: `magit-patch-create` passes `'commit` where `magit-diff--dwim`
/// passes `'(commit branch)`. A branch row therefore matches nothing here,
/// and `magit-region-values`' own all-or-nothing rule makes the whole
/// region answer nil.
#[test]
fn create_over_a_region_of_branch_rows_still_opens_the_read() {
    let repo = init_repo();
    run(repo.path(), &["branch", "alpha"]);
    run(repo.path(), &["branch", "zulu"]);
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('y'));
    driver.press(&mut app, key('y'));

    let rows: Vec<usize> = app
        .nodes()
        .iter()
        .enumerate()
        .filter_map(|(i, node)| {
            matches!(
                node,
                wagit_view::node::Node::Ref {
                    kind: wagit_view::node::RefKind::Local,
                    ..
                }
            )
            .then_some(i)
        })
        .collect();
    let pair = rows
        .windows(2)
        .find(|w| w[1] == w[0] + 1)
        .expect("two adjacent local branch rows");
    app.select(pair[0]);
    mark(&mut driver, &mut app);
    app.select(pair[1]);

    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));
    driver.press(&mut app, key('c'));

    assert!(
        matches!(app.view().modal, Some(ModalView::Input { .. })),
        "`'commit` does not match a branch row"
    );
}

/// **A bare commit is not a range, and magit turns it into one.**
///
/// The `if-let`'s else arm is `(if (string-search ".." range) range (format
/// "%s~..%s" range range))` - so answering the prompt with one revision
/// formats *that commit*, where `git format-patch <rev>` on its own means
/// `<rev>..HEAD`. wagit passed the answer through verbatim, which is a
/// different set of patches whenever the answer is not HEAD's parent.
/// Fixed here rather than filed, this being the other arm of the very
/// `if-let` the region branch adds.
#[test]
fn create_turns_a_bare_commit_into_the_range_that_formats_it() {
    let repo = three_commits();
    let out = tempfile::TempDir::new().expect("temp dir");
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_log().expect("open_log");
    let two = to_commit_row(&mut app, "two");

    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));
    // `--output-directory=` is a `C-m` chord, so the Enter is part of the
    // key rather than a submission.
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('o'));
    type_text(
        &mut driver,
        &mut app,
        out.path().to_str().expect("utf-8 path"),
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('c'));
    type_text(&mut driver, &mut app, &two);
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let commands = ran(&mut driver, &mut app, "git format-patch");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(
        commands[0].contains(&format!("{two}~..{two}")),
        "expected {two}~..{two}: {}",
        commands[0]
    );
    // One patch, and it is `two`'s own - where the bare revision would
    // have formatted everything after it instead.
    let patches: Vec<String> = std::fs::read_dir(out.path())
        .expect("read dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();
    assert_eq!(patches.len(), 1, "{patches:?}");
    assert!(patches[0].contains("two"), "{patches:?}");
}

/// A range typed at the prompt is passed through untouched, which is the
/// control that keeps the rewrite above from applying to everything.
#[test]
fn create_leaves_a_typed_range_alone() {
    let repo = three_commits();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, key('W'));
    driver.press(&mut app, key('c'));
    driver.press(&mut app, key('c'));
    type_text(&mut driver, &mut app, "HEAD~2..HEAD");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let commands = ran(&mut driver, &mut app, "git format-patch");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(
        commands[0].contains(" HEAD~2..HEAD"),
        "the answer reaches the argv verbatim: {}",
        commands[0]
    );
    assert!(
        !commands[0].contains("HEAD~2..HEAD~"),
        "and the bare-commit rewrite did not also fire: {}",
        commands[0]
    );
}
