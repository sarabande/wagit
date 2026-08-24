//! The submodule reads and writes behind magit's `o` popup - the parts
//! that depend on what git actually does rather than on which row ran.

mod support;

use support::{init_repo, run};

use wagit_domain::service::prelude::*;
use wagit_domain::types::SubmoduleArgs;

/// A superproject with one module, populated.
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

fn handle(path: &std::path::Path) -> wagit_git::Repository {
    wagit_git::Repository::open(path).expect("open repository")
}

/// `magit-list-module-paths` is `git ls-files --stage` filtered to mode
/// `160000` - the gitlinks, not the files. Whether each is *populated* is
/// simply a `.git` inside it, which is magit's `magit-module-worktree-p`.
#[test]
fn modules_are_the_gitlinks_in_the_index_with_their_worktree_state() {
    let (sup, _module) = super_project();
    let repo = handle(sup.path());

    let modules = repo.list_submodules().expect("list");
    assert_eq!(modules.len(), 1, "{modules:?}");
    assert_eq!(modules[0].path, "mod");
    assert!(modules[0].populated, "it was just added, so it has one");

    // Ordinary files are not modules, however many there are.
    std::fs::write(sup.path().join("plain.txt"), "x\n").expect("write");
    run(sup.path(), &["add", "-A"]);
    assert_eq!(repo.list_submodules().expect("list").len(), 1);

    // Deinit leaves the gitlink recorded but takes the worktree away.
    run(sup.path(), &["submodule", "deinit", "--force", "--", "mod"]);
    let modules = repo.list_submodules().expect("list");
    assert_eq!(modules.len(), 1);
    assert!(!modules[0].populated);
}

/// `magit-anything-modified-p` inside the module, which is what
/// `magit-submodule-remove` checks before removing one.
#[test]
fn a_module_is_dirty_when_its_own_worktree_is() {
    let (sup, _module) = super_project();
    let repo = handle(sup.path());
    assert!(!repo.submodule_is_dirty("mod"));

    std::fs::write(sup.path().join("mod").join("committed.txt"), "changed\n").expect("write");
    assert!(repo.submodule_is_dirty("mod"));
}

/// Magit stashes a dirty module before removing it, *inside* the module,
/// so the work is recoverable - `"backup before removal of this module"`
/// is its own message.
#[test]
fn the_backup_before_removal_is_stashed_inside_the_module() {
    let (sup, _module) = super_project();
    std::fs::write(sup.path().join("mod").join("committed.txt"), "changed\n").expect("write");

    handle(sup.path()).submodule_stash("mod").expect("stash");

    let out = std::process::Command::new("git")
        .args(["stash", "list"])
        .current_dir(sup.path().join("mod"))
        .output()
        .expect("git stash list");
    let listed = String::from_utf8_lossy(&out.stdout);
    assert!(
        listed.contains("backup before removal of this module"),
        "{listed}"
    );
    assert!(
        !handle(sup.path()).submodule_is_dirty("mod"),
        "and the module is clean again"
    );
    // The superproject's own stash is untouched: the backup belongs to the
    // module.
    let out = std::process::Command::new("git")
        .args(["stash", "list"])
        .current_dir(sup.path())
        .output()
        .expect("git stash list");
    assert!(String::from_utf8_lossy(&out.stdout).trim().is_empty());
}

/// Removal is magit's three commands: absorb the module's gitdir into the
/// superproject, deinit, then `git rm`.
#[test]
fn removal_absorbs_deinits_and_removes() {
    let (sup, _module) = super_project();
    let repo = handle(sup.path());

    repo.submodule_remove("mod", &SubmoduleArgs::default())
        .expect("remove");

    assert!(!sup.path().join("mod").exists(), "the worktree is gone");
    assert!(
        repo.list_submodules().expect("list").is_empty(),
        "and the gitlink with it"
    );
    // `absorbgitdirs` ran first, so the module's gitdir survives in the
    // superproject rather than being deleted with the worktree - magit
    // does not trash gitdirs without a prefix argument.
    assert!(
        sup.path().join(".git").join("modules").join("mod").is_dir(),
        "the gitdir is kept"
    );
}
