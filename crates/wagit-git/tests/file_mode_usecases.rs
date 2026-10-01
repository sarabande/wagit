//! Real-git tests for the file **mode** carried on a `FileEntry` and
//! written into a patch's `new file mode`/`deleted file mode` line.
//!
//! These live here rather than in `wagit-app/tests/apply.rs` on purpose.
//! The two tests there drive the whole `App` and reach the revision
//! buffer, which sources its modes from `tree_mode`; an arch-review
//! mutation-proved that `worktree_mode` and `index_mode` - the resolvers
//! the *status buffer* uses, i.e. the ones a user hits far more often -
//! could both be replaced with `EntryMode::Regular` and the entire
//! workspace stayed green. This file closes that where anything
//! depending on what git actually does belongs: against a real
//! repository, rather than against the domain's recording fake.

mod support;

use support::{init_repo, run};
use wagit_domain::service::prelude::*;
use wagit_domain::types::{ChangeKind, EntryMode};
use wagit_git::Repository;

fn git(repo: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(repo)
        .output()
        .expect("git");
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// `index_mode`: a *deleted* executable and symlink take their mode from
/// the index, the only side that still has the file. Discarding the
/// deletion has to restore each as what it was.
///
/// Without a real mode this is bug #3 verbatim on the status buffer's own
/// path - and it fails **silently**: `git apply --reverse` of a
/// `deleted file mode 100644` patch restores a plain, non-executable file
/// and a regular file where the symlink was, with no error at all.
#[test]
#[cfg(unix)]
fn discarding_a_deleted_executable_and_symlink_restores_their_modes() {
    use std::os::unix::fs::PermissionsExt;

    let repo = init_repo();
    let script = repo.path().join("run.sh");
    std::fs::write(&script, "echo hi\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("committed.txt", repo.path().join("link")).unwrap();
    run(repo.path(), &["add", "run.sh", "link"]);
    run(repo.path(), &["commit", "-q", "-m", "add both"]);

    // Delete both in the worktree only - they stay in the index, which is
    // what makes this the `index_mode` path.
    std::fs::remove_file(&script).unwrap();
    std::fs::remove_file(repo.path().join("link")).unwrap();

    let service = Repository::open(repo.path()).expect("open repo");
    let (_, _, unstaged, _) = service.status().expect("status");

    let entry = |path: &str| {
        unstaged
            .iter()
            .find(|e| e.path == path)
            .unwrap_or_else(|| panic!("no unstaged entry for {path}"))
    };

    // The classification itself, before any patch is built.
    assert_eq!(entry("run.sh").kind, ChangeKind::Deleted);
    assert_eq!(
        entry("run.sh").mode,
        EntryMode::Executable,
        "a deleted executable's mode comes from the index"
    );
    assert_eq!(
        entry("link").mode,
        EntryMode::Symlink,
        "a deleted symlink's mode comes from the index"
    );

    // And end to end: discarding the deletion restores both as themselves.
    let script_entry = entry("run.sh").clone();
    service
        .discard_hunk(
            "run.sh",
            script_entry.kind,
            script_entry.mode,
            &script_entry.hunks[0],
        )
        .expect("discard the deletion");

    let mode = std::fs::symlink_metadata(&script)
        .unwrap()
        .permissions()
        .mode();
    assert!(
        mode & 0o111 != 0,
        "the restored file is executable again (mode {mode:o})"
    );
}

/// `worktree_mode`: `d w` (HEAD-against-worktree) classifies a file that
/// exists only in the worktree from the **filesystem**, since there is no
/// index or tree entry to ask. That is the resolver's own path, and it is
/// a real patch path too - a `DiffQuery::Worktree` buffer allows `a`.
///
/// The first version of this test staged the file first, which quietly
/// routed it through `index_mode` instead and left `worktree_mode`
/// uncovered - caught by re-running the arch-review's own mutation
/// (`worktree_mode` -> always `Regular`) and watching it still pass.
#[test]
#[cfg(unix)]
fn a_worktree_only_executable_is_classified_from_the_filesystem() {
    use std::os::unix::fs::PermissionsExt;

    let repo = init_repo();
    let script = repo.path().join("fresh.sh");
    std::fs::write(&script, "echo hi\n").unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("committed.txt", repo.path().join("fresh_link")).unwrap();
    // Staged so `diff_worktree` picks the paths up at all (it sources them
    // from status), but HEAD still has no entry for either - so both come
    // out `Added`, and the mode has to come from the filesystem.
    run(repo.path(), &["add", "fresh.sh", "fresh_link"]);

    let service = Repository::open(repo.path()).expect("open repo");
    let entries = service
        .diff_worktree(None, &Default::default())
        .expect("diff_worktree");

    let entry = |path: &str| {
        entries
            .iter()
            .find(|e| e.path == path)
            .unwrap_or_else(|| panic!("no worktree entry for {path}"))
    };

    assert_eq!(entry("fresh.sh").kind, ChangeKind::Added);
    assert_eq!(
        entry("fresh.sh").mode,
        EntryMode::Executable,
        "a worktree-only executable is stat'd, not assumed regular"
    );
    assert_eq!(
        entry("fresh_link").mode,
        EntryMode::Symlink,
        "and a worktree-only symlink is a symlink"
    );

    // The content half, on the same read. This is `worktree_text`'s own
    // path - the *staged* side goes through `blob_text` instead and so
    // cannot see this, which is how the dereference regression slipped
    // past a first version of these tests (mutation-proved: reverting
    // `worktree_text` to a plain `read_to_string` left them all green).
    //
    // A dereferencing read would put `committed.txt`'s three lines here
    // while the mode says `120000`, and `a` on that row builds a patch
    // that creates a dangling link named after the first of them.
    let added: Vec<String> = entry("fresh_link").hunks[0]
        .lines
        .iter()
        .filter_map(|line| match line {
            wagit_domain::types::DiffLine::Add { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        added,
        vec!["committed.txt".to_string()],
        "the link's target path, not the contents of the file it points at"
    );
}

/// `worktree_text` and `worktree_mode` have to agree about what a worktree
/// entry *is*. git stores a symlink's blob as its **target path**, so a
/// symlink's diff must be that path - not the bytes of whatever it points
/// at, which is what a plain `read_to_string` returns.
///
/// This pairing is load-bearing rather than cosmetic: while the mode was
/// hardcoded `100644` the mismatch produced a wrong-but-ordinary file, and
/// correcting the mode alone turned it into a patch that creates a
/// *dangling* symlink named after the target's first line. An arch-review
/// caught exactly that regression.
#[test]
#[cfg(unix)]
fn a_symlinks_diff_is_its_target_path_not_the_files_it_points_at() {
    let repo = init_repo();
    std::fs::write(repo.path().join("target.txt"), "line1\nline2\nline3\n").unwrap();
    run(repo.path(), &["add", "target.txt"]);
    run(repo.path(), &["commit", "-q", "-m", "add target"]);

    std::os::unix::fs::symlink("target.txt", repo.path().join("newlink")).unwrap();
    run(repo.path(), &["add", "newlink"]);

    let service = Repository::open(repo.path()).expect("open repo");
    let (_, _, _, staged) = service.status().expect("status");
    let entry = staged
        .iter()
        .find(|e| e.path == "newlink")
        .expect("staged entry");

    assert_eq!(entry.mode, EntryMode::Symlink);

    let added: Vec<String> = entry.hunks[0]
        .lines
        .iter()
        .filter_map(|line| match line {
            wagit_domain::types::DiffLine::Add { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        added,
        vec!["target.txt".to_string()],
        "the link's own target, not the three lines of the file it points at"
    );
    // What git itself records for that blob, for the same entry.
    assert_eq!(
        git(repo.path(), &["cat-file", "-p", ":newlink"]),
        "target.txt"
    );
}
