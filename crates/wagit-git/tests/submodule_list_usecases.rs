//! `o l`'s own reads (#102): the modules-list buffer's branch/version
//! columns, each scoped to the module's own directory - `git -C <module>
//! ...`, the same pattern `submodule_is_dirty`/`submodule_stash` already
//! use, not a second `Repository`. Real git behaviour, so these run
//! against a real repository rather than the fake.

mod support;

use support::{init_repo, run};

use wagit_domain::service::prelude::*;
use wagit_git::Repository;

/// A superproject with one populated module, plus the module's own temp
/// dir kept alive (`git submodule add` clones from it; some fixtures push
/// further commits to that clone and then re-fetch).
fn super_project_with_module() -> (tempfile::TempDir, tempfile::TempDir) {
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

#[test]
fn an_entry_reports_the_modules_own_branch_not_the_superprojects() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["checkout", "-q", "-b", "module-branch"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].path, "mod");
    assert_eq!(entries[0].branch.as_deref(), Some("module-branch"));
}

#[test]
fn a_detached_module_reports_no_branch() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["checkout", "-q", "--detach", "HEAD"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries[0].branch, None);
}

#[test]
fn a_tagged_module_reports_describes_output() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["tag", "v1.0"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    // Starts with 'v', not a digit, so no leading space - the digit test
    // below is what actually exercises that rule.
    assert_eq!(entries[0].version.as_deref(), Some("v1.0"));
}

/// The leading-space rule is about the first *character*, not "is this the
/// fallback form" - a real tag that happens to start with a digit (a common
/// convention with no `v` prefix) gets the space too.
#[test]
fn a_tag_starting_with_a_digit_gets_a_leading_space() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["tag", "1.0"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries[0].version.as_deref(), Some(" 1.0"));
}

#[test]
fn an_untagged_module_falls_back_to_the_date_and_hash_form() {
    let (sup, _module) = super_project_with_module();

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    let version = entries[0].version.as_deref().expect("a fallback version");
    // ` YYYYMMDD.HHMM-g<hash>` - magit's `%cd-g%h --date=format:%Y%m%d.%H%M`,
    // space-prefixed because it starts with a digit.
    assert!(
        version.starts_with(' ')
            && version[1..].split_once("-g").is_some_and(|(date, hash)| {
                date.len() == 13
                    && date.chars().enumerate().all(|(i, c)| match i {
                        8 => c == '.',
                        _ => c.is_ascii_digit(),
                    })
                    && !hash.is_empty()
                    && hash.chars().all(|c| c.is_ascii_hexdigit())
            }),
        "unexpected version format: {version:?}"
    );
}

#[test]
fn a_dirty_module_reports_gits_own_dirty_suffix() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["tag", "v1.0"]);
    // `--dirty` follows `git diff-index --quiet HEAD` - tracked changes
    // only - so an untracked file wouldn't trip it; modify the file
    // `init_repo` already committed.
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries[0].version.as_deref(), Some("v1.0-dirty"));
}

#[test]
fn unpopulated_modules_are_excluded() {
    let (sup, _module) = super_project_with_module();
    run(sup.path(), &["submodule", "deinit", "-f", "mod"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert!(entries.is_empty());
}

/// The branch read runs `git symbolic-ref` once per populated module on
/// every list open/refresh - an arch-review catch: it wasn't in
/// `READ_ONLY`, so it was pushing real `$`-buffer history out of the
/// shared, capacity-bounded process log every time. `wagit_git::commands`
/// is private, so this goes through the real service call and checks the
/// module's own cwd never accumulates an entry - the same shape
/// `stash_show_never_reaches_the_process_log` (`commands.rs`'s own unit
/// tests) already uses for `git stash show`.
#[test]
fn the_branch_read_never_reaches_the_process_log() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");

    let repo = Repository::open(sup.path()).expect("open repo");
    repo.submodule_list_entries().expect("read entries");

    assert!(wagit_git::commands::process_log(&mod_path).is_empty());
}

/// `git submodule add` clones the module the way a plain `git clone`
/// does, which auto-sets an upstream tracking the remote's default
/// branch - the exact scenario confirmed against a live
/// `magit-list-submodules` dump during #99/#100's research: B<U/B>U read
/// `0` (in sync), B<P/B>P read blank (no `pushRemote`/`pushDefault`
/// configured).
#[test]
fn a_freshly_added_module_has_an_auto_set_upstream_and_no_push_remote() {
    let (sup, _module) = super_project_with_module();

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");
    let entry = &entries[0];

    assert_eq!(entry.unpushed_to_upstream, Some(0));
    assert_eq!(entry.unpulled_from_upstream, Some(0));
    assert_eq!(entry.unpushed_to_push_remote, None);
    assert_eq!(entry.unpulled_from_push_remote, None);
}

#[test]
fn ahead_and_behind_are_counted_against_the_modules_own_upstream() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    // A local commit not on `origin/main` - one ahead, zero behind.
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["commit", "-q", "-am", "local change"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries[0].unpushed_to_upstream, Some(1));
    assert_eq!(entries[0].unpulled_from_upstream, Some(0));
}

/// `branch.<name>.pushRemote` gets its own, independent count - magit's
/// own algorithm (`magit-get-push-branch`), deliberately not `@{push}`,
/// which would fall back to the fetch upstream and duplicate it rather
/// than reporting blank when nothing is configured.
#[test]
fn a_configured_push_remote_gets_its_own_counts() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["config", "branch.main.pushRemote", "origin"]);
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["commit", "-q", "-am", "local change"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries[0].unpushed_to_push_remote, Some(1));
    assert_eq!(entries[0].unpulled_from_push_remote, Some(0));
    // The plain upstream count is independent of the push-remote one.
    assert_eq!(entries[0].unpushed_to_upstream, Some(1));
}

#[test]
fn a_module_with_no_upstream_at_all_reports_blank_not_zero() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["checkout", "-q", "-b", "untracked-branch"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries[0].unpushed_to_upstream, None);
    assert_eq!(entries[0].unpulled_from_upstream, None);
    assert_eq!(entries[0].unpushed_to_push_remote, None);
    assert_eq!(entries[0].unpulled_from_push_remote, None);
}

#[test]
fn stash_and_branch_counts_are_read_per_module() {
    let (sup, _module) = super_project_with_module();
    let mod_path = sup.path().join("mod");
    run(&mod_path, &["checkout", "-q", "-b", "second-branch"]);
    run(&mod_path, &["checkout", "-q", "main"]);
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["stash", "-q"]);

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    assert_eq!(entries[0].stash_count, 1);
    assert_eq!(entries[0].branch_count, 2);
}

#[test]
fn a_module_with_no_stashes_or_extra_branches_reports_zero_not_blank() {
    let (sup, _module) = super_project_with_module();

    let repo = Repository::open(sup.path()).expect("open repo");
    let entries = repo.submodule_list_entries().expect("read entries");

    // Unlike the ahead/behind columns, stash and branch counts are
    // unconditional in magit - zero is a real, valid count.
    assert_eq!(entries[0].stash_count, 0);
    assert_eq!(entries[0].branch_count, 1);
}
