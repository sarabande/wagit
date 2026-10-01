//! `i s` and `i g` - the gitignore popup's other two rows.
//!
//! Both were dimmed as decisions rather than as missing work, and #33
//! asked for those decisions. Reading the suffixes settled one of them
//! outright:
//!
//! ```elisp
//! (transient-define-suffix magit-gitignore-on-system (rule)
//!   :inapt-if-not (##magit-get "core.excludesfile")
//!   :description (##format "privately for all repositories (%s)"
//!                          (or (magit-get "core.excludesfile")
//!                              "core.excludesfile is not set"))
//!   ...)
//! ```
//!
//! Magit **gates `g` itself**, and labels the row with the path. So the
//! "writes outside the repository, affects every clone on the machine"
//! worry is answered by magit's own design: the row is dim until the user
//! has pointed git at such a file. wagit's blanket refusal was stricter
//! than the thing it was copying.
//!
//! `s` reads a directory with `read-directory-name`, which browses
//! anywhere - but the rule lands in `<dir>/.gitignore` and is then
//! *staged*, so a directory outside the worktree is not a different answer,
//! it is a broken one. The candidates are the repository's own
//! directories.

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

fn rows(app: &App) -> Vec<(&'static str, String, bool)> {
    let Some(ModalView::Transient { groups, .. }) = app.view().modal else {
        panic!("not a transient")
    };
    groups
        .into_iter()
        .flat_map(|(_, rows)| rows)
        .map(|(k, help, on)| (k, help.to_string(), on))
        .collect()
}

fn row(app: &App, key: &str) -> (String, bool) {
    let found = rows(app)
        .into_iter()
        .find(|(k, ..)| *k == key)
        .unwrap_or_else(|| panic!("no `{key}` row"));
    (found.1, found.2)
}

fn staged(repo: &std::path::Path) -> String {
    let out = std::process::Command::new("git")
        .args(["diff", "--cached", "--name-only"])
        .current_dir(repo)
        .output()
        .expect("git diff --cached");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `:inapt-if-not (##magit-get "core.excludesfile")` - dim until the user
/// has set it, and the description says which it is rather than naming the
/// variable.
#[test]
fn the_system_row_is_dim_until_core_excludesfile_is_set() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    app.open_gitignore_transient();

    let (help, enabled) = row(&app, "g");
    assert!(!enabled, "nothing to write to yet");
    assert_eq!(
        help, "privately for all repositories (core.excludesfile is not set)",
        "magit's own fallback wording, lower-case `f` and all"
    );
}

#[test]
fn the_system_row_names_the_file_once_it_is_set_and_writes_to_it() {
    let repo = init_repo();
    let excludes = repo.path().join("my-excludes");
    run(
        repo.path(),
        &["config", "core.excludesFile", &excludes.to_string_lossy()],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_gitignore_transient();
    let (help, enabled) = row(&app, "g");
    assert!(enabled, "the user has pointed git at a file");
    assert_eq!(
        help,
        format!(
            "privately for all repositories ({})",
            excludes.to_string_lossy()
        )
    );

    driver.press(&mut app, key('g'));
    answer(&mut driver, &mut app, "*.bak");

    assert_eq!(
        std::fs::read_to_string(&excludes).expect("the file it names"),
        "*.bak\n"
    );
    assert_eq!(
        staged(repo.path()),
        "",
        "nothing to stage - it is not in any repo"
    );
}

/// `s` reads the directory first, then the pattern - the order magit's
/// `interactive` binds them in, since the pattern's own default is
/// computed relative to the directory.
#[test]
fn the_subdir_row_writes_and_stages_a_gitignore_in_the_chosen_directory() {
    let repo = init_repo();
    std::fs::create_dir_all(repo.path().join("src/deep")).unwrap();
    std::fs::write(repo.path().join("src/deep/keep.txt"), "keep\n").unwrap();
    run(repo.path(), &["add", "src/deep/keep.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add src"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_gitignore_transient();
    driver.press(&mut app, key('s'));
    answer(&mut driver, &mut app, "src/deep");
    answer(&mut driver, &mut app, "*.o");

    assert_eq!(
        std::fs::read_to_string(repo.path().join("src/deep/.gitignore")).unwrap(),
        "*.o\n"
    );
    assert_eq!(
        staged(repo.path()),
        "src/deep/.gitignore",
        "tracked like the top-level one, so magit's `t` stages it too"
    );
}

/// The candidates are the repository's own directories - the answers that
/// can actually work, since the rule is written into one and then staged.
#[test]
fn the_subdir_row_offers_the_repositorys_directories() {
    let repo = init_repo();
    std::fs::create_dir_all(repo.path().join("src/deep")).unwrap();
    std::fs::write(repo.path().join("src/deep/keep.txt"), "keep\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "add src"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_gitignore_transient();
    driver.press(&mut app, key('s'));

    let offered = candidates(&app);
    assert!(offered.iter().any(|d| d == "src"), "{offered:?}");
    assert!(offered.iter().any(|d| d == "src/deep"), "{offered:?}");
    assert!(
        !offered.iter().any(|d| d.starts_with(".git")),
        "the git directory is not somewhere a rule goes: {offered:?}"
    );
}

/// `magit-gitignore-read-pattern` strips the chosen directory off the
/// at-point path before prefixing `/`, so the pattern is relative to the
/// file it is going into rather than to the worktree root.
#[test]
fn the_subdir_patterns_default_is_relative_to_the_directory_chosen() {
    let repo = init_repo();
    std::fs::create_dir_all(repo.path().join("src")).unwrap();
    // A tracked file first: git reports a wholly-untracked directory as
    // `src/` rather than listing what is in it, so the row under point
    // would be the directory and not the file.
    std::fs::write(repo.path().join("src/tracked.txt"), "tracked\n").unwrap();
    run(repo.path(), &["add", "."]);
    run(repo.path(), &["commit", "-q", "-m", "add src"]);
    std::fs::write(repo.path().join("src/junk.log"), "noise\n").unwrap();

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    // Point onto the untracked file, which is what magit reads.
    for _ in 0..40 {
        if matches!(
            app.focused_node(),
            Some(wagit_view::node::Node::File { path, .. }) if path == "src/junk.log"
        ) {
            break;
        }
        driver.press(&mut app, key('n'));
    }

    app.open_gitignore_transient();
    driver.press(&mut app, key('s'));
    assert_eq!(
        typed(&app).as_deref(),
        Some("src"),
        "the directory defaults to the one holding the file at point"
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        typed(&app).as_deref(),
        Some("/junk.log"),
        "and the pattern is relative to it, not to the worktree root"
    );
}

/// `core.excludesFile` is a path git expands itself, and it expands more
/// than `~/`. A value git accepts and wagit does not stays *relative*, so
/// `fs::write` created it in whatever directory the session was launched
/// from - a `~user` tree in the process working directory - rather than
/// where the user pointed git.
///
/// Asserted by absence rather than by reading the expanded target: the
/// expansion lands in a real home directory, which a test has no business
/// writing to. `git config --path` is what does the expanding now, so
/// there is nothing left here to reimplement or to get wrong.
#[test]
fn the_system_row_leaves_no_relative_tilde_artefact() {
    let repo = init_repo();
    let user = std::env::var("USER").unwrap_or_else(|_| "root".into());
    let name = format!("~{user}");
    run(
        repo.path(),
        &[
            "config",
            "core.excludesFile",
            &format!("{name}/.wagit-should-not-exist/rules"),
        ],
    );

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_gitignore_transient();
    driver.press(&mut app, key('g'));
    answer(&mut driver, &mut app, "*.bak");

    assert!(
        !repo.path().join(&name).exists(),
        "no literal `{name}` in the worktree"
    );
    assert!(
        !std::path::Path::new(&name).exists(),
        "and none in the process working directory, which is where the \
         unexpanded value used to land"
    );
    // Whatever git expanded to is under a real home; remove only the
    // directory this test caused to be made.
    if let Ok(home) = std::env::var("HOME") {
        let _ =
            std::fs::remove_dir_all(std::path::Path::new(&home).join(".wagit-should-not-exist"));
    }
}

/// **`i s` must not enumerate the worktree.** The first version walked
/// every directory on disk, which on this repository is ~6350 of them -
/// 6300 under `target/` - and did it synchronously on the key handler, so
/// pressing `s` froze the loop for about two seconds and filled the picker
/// with build output.
///
/// Git already knows which directories matter and excludes the ignored
/// ones by construction: those holding tracked files, plus those holding
/// only untracked ones (which is where you would be adding a rule).
#[test]
fn the_subdir_row_offers_neither_ignored_nor_absent_directories() {
    let repo = init_repo();
    for dir in ["tracked_dir", "untracked_dir", "ignored_dir"] {
        std::fs::create_dir_all(repo.path().join(dir)).unwrap();
        std::fs::write(repo.path().join(dir).join("f.txt"), "x\n").unwrap();
    }
    std::fs::write(repo.path().join(".gitignore"), "/ignored_dir/\n").unwrap();
    run(repo.path(), &["add", ".gitignore", "tracked_dir/f.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "one tracked dir"]);

    let mut app = new_app(repo.path());

    let mut driver = new_driver(repo.path());
    app.open_gitignore_transient();
    driver.press(&mut app, key('s'));
    let offered = candidates(&app);

    assert!(
        offered.iter().any(|d| d == "tracked_dir"),
        "holds a tracked file: {offered:?}"
    );
    assert!(
        offered.iter().any(|d| d.starts_with("untracked_dir")),
        "holds only untracked files, which is where a rule would go: {offered:?}"
    );
    assert!(
        !offered.iter().any(|d| d.starts_with("ignored_dir")),
        "already ignored, so there is nothing there to add a rule for: {offered:?}"
    );
}
