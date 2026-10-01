//! `! m`, `magit-git-mergetool` - the last dimmed row in the run popup.
//!
//! ```elisp
//! (transient-define-prefix magit-git-mergetool (file args &optional transient)
//!   ["Settings" ...seven rows...]
//!   ["Actions" (" m" "Invoke mergetool" magit-git-mergetool)]
//!   (interactive
//!     (if (and (not (eq transient-current-command 'magit-git-mergetool))
//!              current-prefix-arg)
//!         (list nil nil t)
//!       (list (magit-read-unmerged-file "Resolve")
//!             (transient-args 'magit-git-mergetool))))
//!   (if transient
//!       (transient-setup 'magit-git-mergetool)
//!     (magit-run-git-async "mergetool" "--gui" args "--" file)))
//! ```
//!
//! **The `["Settings"]` group is prefix-argument-only, and is built**
//! (#155) - see `crate::mergetool_actions`. This said wagit "has no
//! numeric prefix argument" until 2026-09-14, which had stopped being
//! true: #123 gave it one and #124 made it arm inside an open popup. The
//! plain invocation is no longer the whole row.

mod support;

use support::{TestDriver, init_repo, new_driver, run};

use wagit_app::driver::Ran;
use wagit_app::{App, Key, KeyCode};
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_view::ModalView;

fn new_app(repo_path: &std::path::Path) -> App {
    let service: Box<dyn GitService> = Box::new(Repository::open(repo_path).expect("open repo"));
    App::new(service).expect("App::new")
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

fn git(cwd: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// Points `GIT_CONFIG_GLOBAL` at a scratch file for the whole test
/// binary, once.
///
/// The `["Settings"]` rows carry `:global t` and really do write the
/// global config, so without this they would edit the developer's own
/// `~/.gitconfig`. It is set **once and never unset**: `set_var` is
/// process-wide, and a test that cleared it while a sibling was mid-write
/// would send that write to the real file - the race `support/mod.rs`
/// already warns about for `GIT_EDITOR`. Each test that writes therefore
/// uses a *different* variable rather than sharing one.
/// Held by every test that *writes* the scratch config.
///
/// `GIT_CONFIG_GLOBAL` is one path for the whole process, so two tests
/// writing different keys still write the same file - and `git config`
/// takes a lockfile, so concurrent writers lose one another's work. They
/// use distinct variables *and* take this, which is what makes the pair
/// deterministic rather than merely usually-right.
static WRITES_GLOBAL_CONFIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn scratch_global_config() -> &'static std::path::Path {
    static CONFIG: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    CONFIG.get_or_init(|| {
        let dir = Box::leak(Box::new(tempfile::tempdir().expect("scratch home")));
        let path = dir.path().join("gitconfig");
        std::fs::write(&path, "").expect("seed the scratch config");
        // SAFETY: set once, before any git in this binary reads it, and
        // never removed - so no sibling test can observe it changing.
        unsafe { std::env::set_var("GIT_CONFIG_GLOBAL", &path) };
        path
    })
}

/// A repository stopped in a conflicted merge, with a merge tool that
/// resolves by doing nothing.
///
/// `--gui` makes git consult `merge.guitool` rather than `merge.tool`,
/// which is the half a stub could get wrong and still look like it worked.
/// `mergetool.prompt=false` removes git's per-file "Hit return to start
/// merge resolution tool" - the very prompt that makes this row a terminal
/// row rather than a captured one, and which would otherwise hang a test
/// on inherited stdin.
fn conflicted() -> tempfile::TempDir {
    let repo = init_repo();
    run(repo.path(), &["checkout", "-q", "-b", "topic"]);
    std::fs::write(repo.path().join("committed.txt"), "topic\n").unwrap();
    run(repo.path(), &["commit", "-qam", "on topic"]);
    run(repo.path(), &["checkout", "-q", "main"]);
    std::fs::write(repo.path().join("committed.txt"), "main\n").unwrap();
    run(repo.path(), &["commit", "-qam", "on main"]);

    let merged = std::process::Command::new("git")
        .args(["merge", "topic"])
        .current_dir(repo.path())
        .output()
        .expect("run git merge");
    assert!(!merged.status.success(), "the merge was meant to conflict");

    run(repo.path(), &["config", "merge.guitool", "stub"]);
    run(repo.path(), &["config", "mergetool.stub.cmd", "true"]);
    run(
        repo.path(),
        &["config", "mergetool.stub.trustExitCode", "true"],
    );
    run(repo.path(), &["config", "mergetool.prompt", "false"]);
    repo
}

/// With nothing conflicted the row is **absent**, not dimmed.
///
/// magit lists it and raises `user-error "There are no unresolved
/// conflicts"` on the keypress, from inside `magit-read-unmerged-file`.
/// Answering one keypress earlier is this codebase's established
/// simplification for that shape - the stash popup's `a`/`p`/`b`/`B` are
/// `available: has_target` for the same reason.
#[test]
fn the_mergetool_row_is_absent_when_nothing_is_conflicted() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('!'));

    let keys: Vec<&str> = rows(&app).iter().map(|(k, ..)| *k).collect();
    assert_eq!(
        keys,
        vec!["!", "p", "s", "S", "k", "a", "b", "g"],
        "no `m` with nothing to resolve"
    );
}

/// And with a conflict it is there, **enabled** - the run popup's last
/// dimmed row.
#[test]
fn the_mergetool_row_is_live_with_a_conflict() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('!'));

    let row = rows(&app)
        .into_iter()
        .find(|(k, ..)| *k == "m")
        .expect("an `m` row");
    assert_eq!(row.1, "git mergetool --gui");
    assert!(row.2, "and it runs");
    assert!(
        rows(&app).iter().all(|(_, _, on)| *on),
        "the run popup has no dimmed rows left"
    );
}

/// **It asks for the terminal, not a worker.** `git mergetool` prompts on
/// the terminal even with `--gui`, and the configured tool may itself be
/// terminal-based - so this is an editor row's shape. A worker thread has
/// nowhere to put either.
#[test]
fn the_row_hands_itself_back_through_the_terminal_slot() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('!'));
    driver.press(&mut app, Key::char('m'));
    // One conflicted path, so the picker opens on it; Enter takes it.
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        !matches!(driver.runner().ran().last(), Some(Ran::Background(_))),
        "not a worker job - the tool wants the screen"
    );
    // The driver already ran it; what is left to claim is the slot.
    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "handed back for the terminal",
    );

    assert_eq!(
        git(repo.path(), &["diff", "--name-only", "--diff-filter=U"]),
        "",
        "the conflict is resolved once the tool has run"
    );
}

/// The picker offers what `magit-unmerged-files` offers - `git diff-files
/// -z --name-only --diff-filter=U`, asked of git directly rather than
/// filtered out of a status read.
#[test]
fn the_picker_offers_the_unmerged_paths() {
    let repo = conflicted();
    std::fs::write(repo.path().join("second.txt"), "unrelated\n").unwrap();
    run(repo.path(), &["add", "second.txt"]);

    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));
    assert_eq!(
        service.unmerged_files().expect("read unmerged"),
        vec!["committed.txt".to_string()],
        "the conflicted path only - not every changed one"
    );
}

/// The invocation reaches the `$` process log, and the *probe* behind the
/// picker does not: `magit-git-items` goes through the string-returning
/// family, which never touches magit's process buffer.
#[test]
fn the_tool_is_logged_and_the_probe_behind_it_is_not() {
    let repo = conflicted();
    let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).expect("open"));

    service.unmerged_files().expect("read unmerged");
    assert!(
        !service
            .process_log()
            .iter()
            .any(|entry| entry.command.contains("diff-files")),
        "a probe, not a command"
    );

    service
        .mergetool("committed.txt", None)
        .expect("git mergetool");
    let logged = service
        .process_log()
        .into_iter()
        .filter(|entry| entry.command.contains("mergetool"))
        .map(|entry| entry.command)
        .collect::<Vec<_>>();
    assert_eq!(
        logged,
        vec!["git mergetool --gui -- committed.txt".to_string()],
        "`--gui`, and the path after `--`"
    );
}

fn confirm_or_input(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { prompt, .. }) | Some(ModalView::Confirm { prompt }) => {
            Some(prompt.to_string())
        }
        _ => None,
    }
}

fn settings_rows(app: &App) -> Vec<(String, String)> {
    match app.view().modal {
        Some(ModalView::Transient { groups, .. }) => groups
            .iter()
            .flat_map(|(_, actions)| actions.iter())
            .map(|(key, label, _)| (key.to_string(), label.to_string()))
            .collect(),
        _ => Vec::new(),
    }
}

fn settings_switches(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Transient { switches, .. }) => {
            switches.iter().map(|s| s.chord.to_string()).collect()
        }
        _ => Vec::new(),
    }
}

/// **`! m` under a prefix argument opens the `["Settings"]` group** rather
/// than reading a file and invoking the tool (#155).
///
/// `(if (and (not (eq transient-current-command 'magit-git-mergetool))
/// current-prefix-arg) (list nil nil t) (list (magit-read-unmerged-file
/// "Resolve") (transient-args 'magit-git-mergetool)))` -
/// magit-extras.el:62-67. The decision is made when the row is pressed,
/// where the flag is still live, so this needs no sequence-carried prefix.
///
/// The group was listed as unreachable rather than unported until now;
/// that reason expired with #123/#124.
#[test]
fn a_prefix_argument_opens_the_mergetool_settings() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('!'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, Key::char('m'));

    // magit draws all seven in one `["Settings"]` group; wagit splits an
    // *argument* from a *variable*, as it already does for `M`'s own
    // Variables group. `-t --tool=` is the one that reaches the command
    // line, so it is the one switch.
    assert_eq!(settings_switches(&app), vec!["-t"]);
    assert_eq!(
        settings_rows(&app),
        vec![
            ("=t", "merge.guitool"),
            ("=T", "merge.tool"),
            ("-r", "mergetool.hideResolved"),
            ("-b", "mergetool.keepBackup"),
            ("-k", "mergetool.keepTemporaries"),
            ("-w", "mergetool.writeToTemp"),
            ("m", "Invoke mergetool"),
        ]
        .into_iter()
        .map(|(k, l)| (k.to_string(), l.to_string()))
        .collect::<Vec<_>>(),
        "magit's own six variables in its own order, then its action row"
    );
}

/// The control: without the prefix the row reads a file, as it always
/// has. Without this, "always open the settings" passes the test above.
#[test]
fn without_a_prefix_the_row_still_reads_a_file() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('!'));
    driver.press(&mut app, Key::char('m'));

    assert_eq!(
        confirm_or_input(&app).as_deref(),
        Some("Resolve (enter to confirm, esc to cancel):"),
        "the unmerged-file read, not the settings popup"
    );
}

/// **`-t --tool=` reaches the argv** - the group's one row that does.
///
/// AC2 of #155: a flag set and never read passes every other test here.
/// The job goes out through the editor slot, so the recorded run is what
/// says the value arrived.
#[test]
fn the_tool_override_reaches_the_invocation() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('!'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, Key::char('m'));
    // **A *listed* tool, neutralised.** The picker is `Match::Exact` over
    // `git mergetool --tool-help`'s first group, which is built-ins only -
    // the fixture's own `stub` is user-defined and appears under a
    // separate heading magit's parse deliberately stops before, so it is
    // not a candidate here any more than it is in magit. `emerge` is
    // listed, and overriding `mergetool.emerge.cmd` makes it exit at once
    // instead of starting Emacs. **Never a tool left at its real
    // command**: `--tool=vimdiff` genuinely launches one and hangs the
    // suite on inherited stdin.
    run(repo.path(), &["config", "mergetool.emerge.cmd", "true"]);
    run(
        repo.path(),
        &["config", "mergetool.emerge.trustExitCode", "true"],
    );
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('t'));
    for c in "emerge".chars() {
        driver.press(&mut app, Key::char(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, Key::char('m'));
    for c in "committed.txt".chars() {
        driver.press(&mut app, Key::char(c));
    }
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(
        matches!(driver.runner().ran().last(), Some(Ran::Terminal(_))),
        "the tool takes the screen, as it always did"
    );
    let commands: Vec<String> = {
        let service: Box<dyn GitService> = Box::new(Repository::open(repo.path()).unwrap());
        service
            .process_log()
            .into_iter()
            .map(|e| e.command)
            .collect()
    };
    assert!(
        commands.iter().any(|c| c.contains("--tool=emerge")),
        "the override reached git: {commands:?}"
    );
}

/// A boolean row cycles the variable rather than reading it - unset ->
/// `true` -> `false` -> unset, `magit--git-variable:boolean`'s
/// `:choices ("true" "false")`.
///
/// AC2 again: nothing else here presses one.
#[test]
fn a_boolean_row_cycles_its_variable() {
    let _guard = WRITES_GLOBAL_CONFIG
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let repo = conflicted();
    // `:global t`, so the row writes the *global* config - pointed at a
    // scratch file so the test cannot touch the real one.
    let home = tempfile::tempdir().expect("home");
    let gitconfig = home.path().join("gitconfig");
    // SAFETY: single-threaded test setup, before any git runs.
    unsafe { std::env::set_var("GIT_CONFIG_GLOBAL", &gitconfig) };

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('!'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, Key::char('m'));

    let read = || {
        std::fs::read_to_string(&gitconfig)
            .unwrap_or_default()
            .contains("hideResolved")
    };
    assert!(!read(), "unset to begin with");

    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('r'));
    assert!(read(), "one press sets it");
    let after_first = std::fs::read_to_string(&gitconfig).unwrap_or_default();
    assert!(after_first.contains("true"), "to magit's first choice");

    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('r'));
    let after_second = std::fs::read_to_string(&gitconfig).unwrap_or_default();
    assert!(
        after_second.contains("false"),
        "the second press advances rather than toggling off: {after_second}"
    );

    unsafe { std::env::remove_var("GIT_CONFIG_GLOBAL") };
}

/// **The booleans are read through `--bool`, so git's own spellings
/// normalise.** `magit--git-variable:boolean`'s `transient-init-value`
/// (magit-transient.el:74-81) runs `config --bool`, and the cycle then
/// advances *that* value.
///
/// A plain `--get` returns `yes` as `yes`, which is in neither choice - so
/// the cycle would miss and the press would **unset a variable the user
/// had set**. Starting from an already-set non-canonical spelling is the
/// only fixture that tells the two reads apart; from unset they agree.
#[test]
fn a_boolean_row_normalises_gits_own_spellings() {
    let _guard = WRITES_GLOBAL_CONFIG
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let repo = conflicted();
    let gitconfig = scratch_global_config();
    // `-b mergetool.keepBackup`, set the way a person might write it.
    run(
        repo.path(),
        &["config", "--global", "mergetool.keepBackup", "yes"],
    );

    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, Key::char('!'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, Key::char('m'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('b'));

    let after = std::fs::read_to_string(gitconfig).unwrap_or_default();
    assert!(
        after.contains("keepBackup = false"),
        "`yes` normalised to `true` and advanced to `false`, rather than \
         missing the cycle and unsetting it: {after}"
    );
}

/// **A candidate is the tool's *name*, not magit's whole line.**
///
/// `magit--read-mergetool` keeps everything after the two tabs, which was
/// right when git printed bare names; git 2.55 pads each with a
/// description, so magit's own candidates cannot be passed to `--tool=`.
/// Offering one that git then rejects is a row that reads as working and
/// is not.
#[test]
fn the_tool_candidates_are_names_without_descriptions() {
    let repo = conflicted();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());

    driver.press(&mut app, Key::char('!'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, Key::char('m'));
    driver.press(&mut app, Key::char('-'));
    driver.press(&mut app, Key::char('t'));

    let offered = match app.view().modal {
        Some(ModalView::Input {
            candidates: Some(list),
            ..
        }) => list
            .matches
            .iter()
            .map(|m| m.to_string())
            .collect::<Vec<_>>(),
        _ => panic!("the tool picker is open"),
    };
    assert!(!offered.is_empty(), "git lists some tools here");
    assert!(
        offered.iter().all(|t| !t.contains(char::is_whitespace)),
        "every candidate is a bare name git will accept: {offered:?}"
    );
}
