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

/// `-i --ignore-submodules=` (#71): a commit that bumps a submodule's
/// pointer produces a gitlink `FileEntry`, and only `All` drops it - see
/// `IgnoreSubmodules`'s own doc comment for why `Untracked`/`Dirty` have
/// nothing left to filter given what wagit's diff machinery actually
/// produces. Exercised through `commit_diff` against a real repository
/// rather than the pure `DiffArgs::limit` unit tests alone, so the
/// gitlink `FileEntry` this filters is one wagit's own gix-backed
/// tree-diff genuinely produced, not a hand-built fixture.
///
/// **Also pins the real hunk content** (an arch-review catch): a first
/// cut of this fix produced a gitlink entry with *no* hunks at all,
/// wrongly reasoning that a gitlink has no text to diff. Checked against
/// real `git diff`/a live Doom Magit revision buffer: both print a
/// literal `Subproject commit <sha>` line on each side and diff it like
/// any other file. Asserting only `mode == Gitlink` (as the first cut of
/// this test did) would not have caught the empty-hunks bug, since an
/// empty-hunks entry still has that mode - the diff-line text itself has
/// to be checked.
#[test]
fn ignore_submodules_all_drops_a_bumped_pointer_from_a_commits_diff() {
    use wagit_domain::types::{DiffArgs, DiffLine, EntryMode, IgnoreSubmodules};

    let (sup, _module) = super_project();
    let mod_path = sup.path().join("mod");
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["commit", "-q", "-am", "module moves on"]);
    let old_sha = std::process::Command::new("git")
        .args(["rev-parse", "HEAD^"])
        .current_dir(&mod_path)
        .output()
        .expect("rev-parse");
    let old_sha = String::from_utf8_lossy(&old_sha.stdout).trim().to_string();
    let new_sha = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(&mod_path)
        .output()
        .expect("rev-parse");
    let new_sha = String::from_utf8_lossy(&new_sha.stdout).trim().to_string();
    run(sup.path(), &["add", "mod"]);
    run(sup.path(), &["commit", "-q", "-m", "bump module pointer"]);
    let repo = handle(sup.path());
    let sha = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(sup.path())
        .output()
        .expect("rev-parse");
    let sha = String::from_utf8_lossy(&sha.stdout).trim().to_string();

    let unfiltered = repo
        .commit_diff(&sha, &DiffArgs::default())
        .expect("commit_diff");
    let entry = unfiltered
        .iter()
        .find(|e| e.path == "mod")
        .expect("the bumped pointer shows up as a gitlink entry");
    assert_eq!(entry.mode, EntryMode::Gitlink);
    let lines: Vec<&DiffLine> = entry.hunks.iter().flat_map(|h| h.lines.iter()).collect();
    assert!(
        lines
            .iter()
            .any(|l| matches!(l, DiffLine::Del { text, .. } if text == &format!("Subproject commit {old_sha}"))),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| matches!(l, DiffLine::Add { text, .. } if text == &format!("Subproject commit {new_sha}"))),
        "{lines:?}"
    );

    for ignore in [IgnoreSubmodules::Untracked, IgnoreSubmodules::Dirty] {
        let args = DiffArgs {
            ignore_submodules: Some(ignore),
            ..DiffArgs::default()
        };
        let entries = repo.commit_diff(&sha, &args).expect("commit_diff");
        assert!(
            entries.iter().any(|e| e.path == "mod"),
            "{ignore:?} still shows a changed pointer: {entries:?}"
        );
    }

    let args = DiffArgs {
        ignore_submodules: Some(IgnoreSubmodules::All),
        ..DiffArgs::default()
    };
    let entries = repo.commit_diff(&sha, &args).expect("commit_diff");
    assert!(
        !entries.iter().any(|e| e.path == "mod"),
        "All drops it: {entries:?}"
    );
}

/// **A real, pre-existing crash this ticket's own investigation exposed
/// but did not originally fix** (an arch-review catch): `status.rs`'s
/// `tree_index_entry` - the staged, index-vs-HEAD side of a diff - had
/// the identical `blob_text`-on-a-commit-object bug `log.rs`'s
/// tree-vs-tree side did, with no guard at all. Staging a submodule
/// pointer bump (`git add <submodule>`, nothing committed yet) used to
/// make `status()` fail outright - which `App::new` calls
/// unconditionally, so opening wagit at all against such a repository
/// refused to start.
#[test]
fn staging_a_bumped_submodule_pointer_does_not_crash_status() {
    use wagit_domain::types::{DiffArgs, DiffLine, EntryMode};

    let (sup, _module) = super_project();
    let mod_path = sup.path().join("mod");
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["commit", "-q", "-am", "module moves on"]);
    run(sup.path(), &["add", "mod"]);
    let repo = handle(sup.path());

    let (_branch, _untracked, _unstaged, staged) = repo.status().expect("status must not crash");
    let staged = staged
        .iter()
        .find(|e| e.path == "mod")
        .expect("the staged pointer bump is listed");
    assert_eq!(staged.mode, EntryMode::Gitlink);

    let entries = repo
        .diff_staged(&DiffArgs::default())
        .expect("diff_staged must not crash");
    let entry = entries.iter().find(|e| e.path == "mod").expect("listed");
    assert!(
        entry.hunks.iter().flat_map(|h| h.lines.iter()).any(
            |l| matches!(l, DiffLine::Add { text, .. } if text.starts_with("Subproject commit "))
        ),
        "{entries:?}"
    );
}

/// **`-dirty` never reaches a staged (index-vs-HEAD) read**, confirmed
/// against real git rather than assumed - it is git's own worktree-vs-
/// index/HEAD presentation, and `--cached` never looks at the worktree
/// at all. This is the empirical basis for `IgnoreSubmodules`'s own claim
/// that `Untracked`/`Dirty` have nothing to filter on the staged side
/// either, beyond the changed-pointer case `All` already governs.
#[test]
fn a_staged_pointer_bump_shows_no_dirty_suffix_even_with_further_worktree_dirt() {
    use wagit_domain::types::DiffArgs;

    let (sup, _module) = super_project();
    let mod_path = sup.path().join("mod");
    std::fs::write(mod_path.join("committed.txt"), "changed\n").expect("write");
    run(&mod_path, &["commit", "-q", "-am", "module moves on"]);
    run(sup.path(), &["add", "mod"]);
    // Dirty the module's worktree further, on top of the already-staged
    // bump - `--cached` must not see this at all.
    std::fs::write(mod_path.join("loose.txt"), "untracked\n").expect("write");

    let repo = handle(sup.path());
    let entries = repo.diff_staged(&DiffArgs::default()).expect("diff_staged");
    let entry = entries.iter().find(|e| e.path == "mod").expect("listed");
    assert!(
        entry
            .hunks
            .iter()
            .flat_map(|h| h.lines.iter())
            .all(|l| match l {
                wagit_domain::types::DiffLine::Add { text, .. } => !text.ends_with("-dirty"),
                _ => true,
            }),
        "{entries:?}"
    );
}
