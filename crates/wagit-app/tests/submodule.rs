//! `o`, magit's `magit-submodule`.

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

fn candidates(app: &App) -> Vec<String> {
    match app.view().modal {
        Some(ModalView::Input { candidates, .. }) => candidates
            .map(|c| c.matches.iter().map(|m| m.to_string()).collect())
            .unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn typed(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Input { typed, .. }) => Some(typed.to_string()),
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

/// A superproject with one module recorded but *not* populated - which is
/// what a fresh clone of a repository with submodules looks like.
fn super_project() -> (tempfile::TempDir, tempfile::TempDir) {
    let module = init_repo();
    let sup = init_repo();
    run(
        sup.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "--",
            module.path().to_str().expect("utf-8 path"),
            "mod",
        ],
    );
    run(sup.path(), &["commit", "-q", "-m", "add module"]);
    (sup, module)
}

/// Magit's seven switches and nine rows, and no dim rows left - `l` was
/// the last one, un-dimmed by #101.
#[test]
fn the_submodule_popup_lists_magits_rows_with_none_dim() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('o'));

    let Some(ModalView::Transient {
        switches, groups, ..
    }) = app.view().modal
    else {
        panic!("o opens the submodule popup");
    };
    assert_eq!(
        switches.iter().map(|s| s.chord).collect::<Vec<_>>(),
        vec!["-f", "-r", "-N", "-C", "-R", "-M", "-U"]
    );
    assert!(switches.iter().all(|s| s.supported));

    let rows: Vec<(String, &str, bool)> = groups
        .into_iter()
        .flat_map(|(group, rows)| {
            rows.into_iter()
                .map(move |(key, _, enabled)| (group.clone(), key, enabled))
        })
        .collect();
    assert_eq!(
        rows.iter().map(|(_, key, _)| *key).collect::<Vec<_>>(),
        vec!["a", "r", "p", "u", "s", "d", "k", "l", "f"]
    );
    assert!(rows.iter().all(|(_, _, enabled)| *enabled));
    assert_eq!(
        rows.last().map(|(group, ..)| group.as_str()),
        Some("Populated modules actions")
    );
}

/// Which modules a row offers is magit's own predicate: Register and
/// Populate want modules with no working directory, Update and
/// Synchronize ones that have one, and Unpopulate takes either.
#[test]
fn each_row_offers_the_modules_magits_predicate_allows() {
    let (sup, _module) = super_project();
    // A fresh clone records the module but does not populate it.
    let clone = tempfile::TempDir::new().expect("temp dir");
    let into = clone.path().join("copy");
    run(
        sup.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "clone",
            "-q",
            sup.path().to_str().expect("utf-8 path"),
            into.to_str().expect("utf-8 path"),
        ],
    );

    let mut app = new_app(&into);

    let mut driver = new_driver(&into);
    let mut offered = |app: &mut App, row: char| {
        driver.press(app, key('o'));
        driver.press(app, key(row));
        let out = candidates(app);
        driver.press(app, Key::new(KeyCode::Esc));
        out
    };

    assert_eq!(offered(&mut app, 'r'), vec!["mod".to_string()], "register");
    assert_eq!(offered(&mut app, 'p'), vec!["mod".to_string()], "populate");
    assert!(offered(&mut app, 'u').is_empty(), "update wants a worktree");
    assert!(offered(&mut app, 's').is_empty(), "so does synchronize");
    assert_eq!(
        offered(&mut app, 'd'),
        vec!["mod".to_string()],
        "unpopulate takes either - deinit also drops a registered url"
    );

    // Populate it, and the predicates swap over.
    run(
        &into,
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "update",
            "--init",
        ],
    );
    let mut app = new_app(&into);
    let mut driver = new_driver(&into);
    assert!(offered(&mut app, 'r').is_empty());
    assert_eq!(offered(&mut app, 'u'), vec!["mod".to_string()]);
}

/// Each row passes only the switches magit's `magit-submodule-arguments`
/// filter lets through: Populate sees `--recursive` and not `--force`,
/// even with both toggled.
#[test]
fn a_row_passes_only_the_switches_magit_gives_it() {
    let (sup, _module) = super_project();
    // `submodule add` leaves the module populated, and Populate's picker
    // offers only modules without a worktree - magit's own predicate
    // (`magit-module-no-worktree-p`, passed to `magit-read-module-path`,
    // which requires a match). Deinit first, or the row has nothing it
    // could legitimately be answered with.
    run(sup.path(), &["submodule", "deinit", "-f", "mod"]);
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    for chord in ['f', 'r', 'N', 'U'] {
        driver.press(&mut app, key('-'));
        driver.press(&mut app, key(chord));
    }
    driver.press(&mut app, key('p'));
    type_text(&mut driver, &mut app, "mod");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let commands = ran(&mut driver, &mut app, "git submodule update --init");
    assert_eq!(commands.len(), 1, "{commands:?}");
    assert!(commands[0].contains("--recursive"), "{}", commands[0]);
    assert!(
        !commands[0].contains("--force") && !commands[0].contains("--remote"),
        "populate takes neither: {}",
        commands[0]
    );
    assert!(
        commands[0].ends_with("-- mod"),
        "the module is separated: {}",
        commands[0]
    );
}

/// `a` reads a url, a path prefilled from it, and a name prefilled from
/// the path - magit's three questions.
#[test]
fn add_prefills_the_path_from_the_url_and_the_name_from_the_path() {
    let repo = init_repo();
    let mut app = new_app(repo.path());
    let mut driver = new_driver(repo.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('a'));

    type_text(
        &mut driver,
        &mut app,
        "https://example.com/owner/widgets.git",
    );
    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(typed(&app).as_deref(), Some("widgets"));

    driver.press(&mut app, Key::new(KeyCode::Enter));
    assert_eq!(typed(&app).as_deref(), Some("widgets"), "the name follows");
}

/// `k` refuses a module with uncommitted changes outright, and only
/// `--force` offers to stash and remove it anyway. Magit's own wording
/// both times.
#[test]
fn remove_refuses_a_dirty_module_unless_forced() {
    let (sup, _module) = super_project();
    std::fs::write(sup.path().join("mod").join("dirty.txt"), "x\n").expect("write");

    let mut app = new_app(sup.path());

    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('k'));
    type_text(&mut driver, &mut app, "mod");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(app.view().modal.is_none(), "no question, just a refusal");
    assert!(sup.path().join("mod").is_dir(), "and nothing removed");

    // With `--force` it asks instead.
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('f'));
    driver.press(&mut app, key('k'));
    type_text(&mut driver, &mut app, "mod");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        match app.view().modal {
            Some(ModalView::Confirm { prompt }) => Some(prompt.to_string()),
            _ => None,
        },
        Some("Remove dirty module mod? (y or n)".to_string())
    );

    driver.press(&mut app, key('y'));
    assert!(!sup.path().join("mod").exists(), "removed after all");
    // The backup magit takes first runs *inside* the module, so its cwd is
    // not this repository's and the `$` buffer does not show it - see
    // `wagit-git/tests/submodule.rs`, where it is observable.
}

/// A clean module is removed with magit's three commands, in its order.
#[test]
fn remove_runs_magits_three_commands_in_order() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('k'));
    type_text(&mut driver, &mut app, "mod");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert!(!sup.path().join("mod").exists());
    let commands = ran(&mut driver, &mut app, "git ");
    let submodule: Vec<&String> = commands
        .iter()
        .filter(|c| c.starts_with("git submodule") || c.starts_with("git rm"))
        .collect();
    assert_eq!(
        submodule
            .iter()
            .map(|c| c.split_whitespace().nth(2).unwrap_or(""))
            .collect::<Vec<_>>(),
        vec!["absorbgitdirs", "deinit", "--"],
        "absorbgitdirs, deinit, rm: {submodule:?}"
    );
}

/// `f` is `magit-fetch-modules` invoked without a prefix argument, whose
/// prefix carries `("--verbose" "--jobs=4")`.
#[test]
fn fetch_modules_runs_magits_own_argv() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('f'));

    assert_eq!(
        ran(&mut driver, &mut app, "git fetch"),
        vec!["git fetch --recurse-submodules --verbose --jobs=4".to_string()]
    );
}

/// `d`'s `-i --ignore-submodules=all` hides a bumped module pointer from
/// the revision buffer's own file list (#71) - exercised end to end
/// through the popup (`D` reopens it over a showing revision buffer,
/// `-i` opens its own value picker, typing "all" and refreshing with `g`)
/// rather than only through `DiffArgs::limit`'s unit tests.
#[test]
fn ignore_submodules_all_hides_a_bumped_pointer_in_the_diff_popup() {
    let (sup, _module) = super_project();
    let mod_path = sup.path().join("mod");
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["commit", "-q", "-am", "module moves on"]);
    run(sup.path(), &["add", "mod"]);
    run(sup.path(), &["commit", "-q", "-m", "bump module pointer"]);

    let mut app = new_app(sup.path());

    let mut driver = new_driver(sup.path());
    let commit_row = app
        .nodes()
        .iter()
        .position(|n| matches!(n, wagit_view::node::Node::Commit { .. }))
        .expect("a commit row");
    app.select(commit_row);
    driver.press(&mut app, Key::new(KeyCode::Enter));

    let shows_the_module = |app: &App| {
        app.nodes()
            .iter()
            .any(|n| matches!(n, wagit_view::node::Node::File { path, .. } if path == "mod"))
    };
    assert!(shows_the_module(&app), "the bumped pointer shows first");

    driver.press(&mut app, key('D'));
    driver.press(&mut app, key('-'));
    driver.press(&mut app, key('i'));
    type_text(&mut driver, &mut app, "all");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('g'));

    assert!(!shows_the_module(&app), "All hides it");
}

/// A superproject with two populated modules, added out of alphabetical
/// order, and a third registered but deinit'd - i.e. not populated.
fn modules_list_fixture() -> tempfile::TempDir {
    let sup = init_repo();
    for (name, populate) in [("zed", true), ("alpha", true), ("middle", false)] {
        let module = init_repo();
        run(
            sup.path(),
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "--",
                module.path().to_str().expect("utf-8 path"),
                name,
            ],
        );
        if !populate {
            run(sup.path(), &["submodule", "deinit", "-f", name]);
        }
        // Keep each module fixture alive for the superproject's lifetime -
        // `git submodule add` clones it, so the temp dir isn't needed
        // again, but dropping it early would be surprising to a reader.
        std::mem::forget(module);
    }
    run(sup.path(), &["commit", "-q", "-m", "add three modules"]);
    sup
}

/// #101: the buffer skeleton - path only, populated modules only, sorted
/// ascending by path (`magit-submodule-list-sort-key`'s own default).
#[test]
fn l_opens_the_modules_list_buffer_with_populated_modules_sorted_by_path() {
    let sup = modules_list_fixture();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));

    assert!(
        app.view().modal.is_none(),
        "the popup closes - a read hands back a buffer, not a modal"
    );
    match app.view().header {
        wagit_view::Header::Log { subject } => assert_eq!(subject, "Modules"),
        _ => panic!("expected the modules-list buffer's header"),
    }
    let paths: Vec<&str> = app
        .nodes()
        .iter()
        .map(|n| match n {
            wagit_view::node::Node::Submodule { path, .. } => path.as_str(),
            other => panic!("expected only Node::Submodule rows, got {other:?}"),
        })
        .collect();
    assert_eq!(paths, vec!["alpha", "zed"], "sorted, middle excluded");
}

#[test]
fn q_in_the_modules_list_buffer_returns_to_status() {
    let sup = modules_list_fixture();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));

    driver.press(&mut app, key('q'));

    assert!(matches!(app.view().header, wagit_view::Header::Status(_)));
}

#[test]
fn n_and_p_move_the_cursor_between_module_rows() {
    let sup = modules_list_fixture();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));
    assert_eq!(app.selected(), Some(0));

    driver.press(&mut app, key('n'));
    assert_eq!(app.selected(), Some(1));

    driver.press(&mut app, key('p'));
    assert_eq!(app.selected(), Some(0));
}

#[test]
fn g_in_the_modules_list_buffer_re_reads_the_module_list() {
    let sup = modules_list_fixture();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));
    assert_eq!(app.nodes().len(), 2, "alpha and zed, before the new module");

    let extra = init_repo();
    run(
        sup.path(),
        &[
            "-c",
            "protocol.file.allow=always",
            "submodule",
            "add",
            "--",
            extra.path().to_str().expect("utf-8 path"),
            "beta",
        ],
    );

    driver.press(&mut app, key('g'));

    let paths: Vec<&str> = app
        .nodes()
        .iter()
        .map(|n| match n {
            wagit_view::node::Node::Submodule { path, .. } => path.as_str(),
            other => panic!("expected only Node::Submodule rows, got {other:?}"),
        })
        .collect();
    assert_eq!(paths, vec!["alpha", "beta", "zed"]);
}

/// #102: each row shows the *module's own* branch and version - a read
/// scoped per module (`git -C <module> ...`), not the superproject's own
/// branch. The superproject stays on `main` throughout, so a row showing
/// anything else can only have come from inside the module.
#[test]
fn l_shows_each_modules_own_branch_and_version() {
    let (sup, _module) = super_project();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["checkout", "-q", "-b", "module-branch"]);
    run(&mod_path, &["tag", "v1.0"]);

    let mut app = new_app(sup.path());

    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));

    let rows: Vec<(String, Option<String>, Option<String>)> = app
        .nodes()
        .iter()
        .map(|n| match n {
            wagit_view::node::Node::Submodule {
                path,
                branch,
                version,
                ..
            } => (path.clone(), branch.clone(), version.clone()),
            other => panic!("expected only Node::Submodule rows, got {other:?}"),
        })
        .collect();
    assert_eq!(
        rows,
        vec![(
            "mod".to_string(),
            Some("module-branch".to_string()),
            Some("v1.0".to_string()),
        )]
    );
}

/// `g` re-reads branch/version along with the path list (#101 already
/// pins that `g` re-reads the path list at all).
#[test]
fn g_in_the_modules_list_buffer_re_reads_branch_and_version() {
    let (sup, _module) = super_project();
    let mod_path = sup.path().join("mod");

    let mut app = new_app(sup.path());

    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));
    let before = app.nodes().iter().find_map(|n| match n {
        wagit_view::node::Node::Submodule { branch, .. } => Some(branch.clone()),
        _ => None,
    });
    assert_eq!(before, Some(Some("main".to_string())));

    run(&mod_path, &["checkout", "-q", "-b", "module-branch"]);
    driver.press(&mut app, key('g'));

    let after = app.nodes().iter().find_map(|n| match n {
        wagit_view::node::Node::Submodule { branch, .. } => Some(branch.clone()),
        _ => None,
    });
    assert_eq!(after, Some(Some("module-branch".to_string())));
}

/// #103: full column parity, including the blank-vs-zero rule. The
/// fixture module has an auto-set upstream (from `git submodule add`'s
/// own clone) but no configured push-remote - so the upstream pair reads
/// real counts and the push-remote pair reads blank, matching the exact
/// scenario a live `magit-list-submodules` dump confirmed during #100's
/// research.
#[test]
fn l_shows_full_column_parity_with_blank_not_zero_for_an_unresolved_push_remote() {
    let (sup, _module) = super_project();
    let mod_path = sup.path().join("mod");
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["commit", "-q", "-am", "local change"]);
    run(&mod_path, &["checkout", "-q", "-b", "second-branch"]);
    run(&mod_path, &["checkout", "-q", "main"]);
    std::fs::write(mod_path.join("committed.txt"), "changed again\n").expect("write");
    run(&mod_path, &["stash", "-q"]);

    let mut app = new_app(sup.path());

    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));

    let wagit_view::node::Node::Submodule {
        unpulled_from_push_remote,
        unpulled_from_upstream,
        unpushed_to_push_remote,
        unpushed_to_upstream,
        stash_count,
        branch_count,
        ..
    } = &app.nodes()[0]
    else {
        panic!("expected a Node::Submodule");
    };
    assert_eq!(*unpushed_to_upstream, Some(1), "one local commit ahead");
    assert_eq!(*unpulled_from_upstream, Some(0));
    assert_eq!(
        *unpulled_from_push_remote, None,
        "no push-remote configured"
    );
    assert_eq!(*unpushed_to_push_remote, None, "no push-remote configured");
    assert_eq!(*stash_count, 1);
    assert_eq!(*branch_count, 2);
}

/// #104: `RET` on a module row is `magit-repolist-status` - a real
/// cross-repository visit, re-pointing the whole session at that module's
/// own repository through the same `take_reopen` mechanism the worktree
/// and clone visits already use.
#[test]
fn ret_on_a_module_row_repoints_the_session_at_that_module() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));

    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        driver.last_reopen(),
        Some(sup.path().join("mod").as_path()),
        "the module's own worktree, absolute - `take_reopen`'s consumer \
         opens it directly and has no superproject root to resolve \
         against"
    );
}

/// Three populated modules so the cursor can rest on an **interior** row.
/// Two would not do: with the cursor one `n` from the top it is also on
/// the last row, so "take the last row" passes as readily as "take the row
/// under the cursor" - confirmed by an arch-review, which mutated
/// `module_to_visit` to `nodes.last()` and watched the whole suite stay
/// green.
fn three_populated_modules() -> tempfile::TempDir {
    let sup = init_repo();
    for name in ["a-first", "b-middle", "c-last"] {
        let module = init_repo();
        run(
            sup.path(),
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "--",
                module.path().to_str().expect("utf-8 path"),
                name,
            ],
        );
        std::mem::forget(module);
    }
    run(sup.path(), &["commit", "-q", "-m", "add three modules"]);
    sup
}

/// The row resolves positionally, like every other row question here.
/// Landing on the *middle* row is what makes this a real positional
/// assertion: neither "take the first" nor "take the last" can pass it.
#[test]
fn ret_visits_the_module_the_cursor_is_actually_on() {
    let sup = three_populated_modules();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());
    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));
    // Sorted ascending, so: a-first, b-middle, c-last.
    driver.press(&mut app, key('n'));

    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(
        driver.last_reopen(),
        Some(sup.path().join("b-middle").as_path())
    );
}

/// **A region of module rows changes nothing, and that is the answer
/// rather than the gap (#132).**
///
/// Five of the popup's rows share `magit-module-confirm`, whose first move
/// is `(magit-region-values 'module)`, and `k`'s own reader is
/// `(magit-region-values 'magit-module-section t)` - so each has a region
/// branch on paper. Neither can fire under this configuration: a `module`
/// section comes only from `magit-insert-modules`, which its own docstring
/// says "isn't part of `magit-status-sections-hook`'s default value", and
/// the modules-list buffer is `magit-submodule-list-mode`, deriving from
/// `tabulated-list-mode` - no sections at all.
///
/// wagit draws that listing as an outline for want of a table widget, so
/// the region *is* selectable here. This pins that it stays inert: acting
/// on it would put behaviour in wagit that no magit key can reach.
#[test]
fn a_region_of_module_rows_leaves_each_rows_read_to_open() {
    let sup = modules_list_fixture();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('l'));
    let rows: Vec<usize> = (0..app.nodes().len()).collect();
    assert!(rows.len() >= 2, "two module rows to span");
    app.select(rows[0]);
    driver.press(&mut app, Key::ctrl(KeyCode::Char(' ')));
    app.select(rows[1]);

    // Every row that has a magit region branch, and Add, which has none.
    for row in ['r', 'p', 'u', 's', 'd', 'k'] {
        driver.press(&mut app, key('o'));
        driver.press(&mut app, key(row));
        assert!(
            matches!(app.view().modal, Some(ModalView::Input { .. })),
            "`{row}` still opens its own read"
        );
        while app.view().modal.is_some() {
            driver.press(&mut app, Key::new(KeyCode::Esc));
        }
    }
}

/// The confirmation showing, if any.
fn confirm_prompt(app: &App) -> Option<String> {
    match app.view().modal {
        Some(ModalView::Confirm { prompt }) => Some(prompt.to_string()),
        _ => None,
    }
}

/// Where a module's own repository lives inside the superproject once
/// `absorbgitdirs` has moved it there.
fn module_gitdir(sup: &std::path::Path, name: &str) -> std::path::PathBuf {
    sup.join(".git").join("modules").join(name)
}

/// **`o k` under a prefix argument offers to delete the gitdir too**
/// (#155). `magit-submodule-remove`'s interactive spec takes
/// `trash-gitdirs` straight from `current-prefix-arg`
/// (magit-submodule.el:384), and the removal then asks before doing it.
///
/// Without the prefix the gitdir survives on purpose - magit's own
/// docstring: *"For safety reasons, do not remove the gitdirs"*. That is
/// what `absorbgitdirs` is for, and it is why the ordinary path leaves
/// something recoverable behind.
#[test]
fn a_prefix_argument_offers_to_delete_the_modules_gitdir() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('k'));
    type_text(&mut driver, &mut app, "mod");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    // The module is gone by now - magit asks *after* removing it.
    assert!(
        !sup.path().join("mod").exists(),
        "the module's working directory was removed first"
    );
    assert_eq!(
        confirm_prompt(&app).as_deref(),
        Some("Trash gitdir of module mod? (y or n)"),
        "and only then is the gitdir asked about"
    );
    assert!(
        module_gitdir(sup.path(), "mod").exists(),
        "which is still there while the question stands"
    );

    driver.press(&mut app, key('y'));

    assert!(
        !module_gitdir(sup.path(), "mod").exists(),
        "answering yes deletes it"
    );
}

/// The control, and the half that must not regress: without the prefix
/// nothing is asked and the gitdir survives, which is magit's stated
/// safety default.
#[test]
fn without_a_prefix_the_gitdir_survives_the_removal() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    driver.press(&mut app, key('k'));
    type_text(&mut driver, &mut app, "mod");
    driver.press(&mut app, Key::new(KeyCode::Enter));

    assert_eq!(confirm_prompt(&app), None, "nothing is asked");
    assert!(
        !sup.path().join("mod").exists(),
        "the module is still removed"
    );
    assert!(
        module_gitdir(sup.path(), "mod").exists(),
        "but its gitdir is left behind, as magit leaves it"
    );
}

/// Declining leaves the gitdir alone - the question is a real guard, not
/// a formality. `magit-confirm` aborts the whole command on `n`.
#[test]
fn declining_the_question_leaves_the_gitdir_alone() {
    let (sup, _module) = super_project();
    let mut app = new_app(sup.path());
    let mut driver = new_driver(sup.path());

    driver.press(&mut app, key('o'));
    driver.press(&mut app, Key::ctrl(KeyCode::Char('u')));
    driver.press(&mut app, key('k'));
    type_text(&mut driver, &mut app, "mod");
    driver.press(&mut app, Key::new(KeyCode::Enter));
    driver.press(&mut app, key('n'));

    assert!(
        module_gitdir(sup.path(), "mod").exists(),
        "declining left it where it was"
    );
}
