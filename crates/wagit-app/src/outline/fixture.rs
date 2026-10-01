//! Hand-built `RepoSnapshot`s for tests that need rows but not a repository.
//! Everything the outline does - building rows, moving the cursor, folding -
//! is a pure function of a snapshot, so none of it needs git.

use wagit_domain::types::{Branch, ChangeKind, Commit, DiffLine, FileEntry, Hunk, RepoSnapshot};

pub fn branch() -> Branch {
    Branch {
        name: "main".into(),
        unborn: false,
        upstream: None,
        ahead: 0,
        behind: 0,
        head_summary: None,
        upstream_summary: None,
        upstream_rebase: false,
        push_remote: None,
        push_summary: None,
        tag: None,
        next_tag: None,
    }
}

pub fn hunk(old_start: u32) -> Hunk {
    Hunk {
        old_start,
        old_count: 1,
        new_start: old_start,
        new_count: 1,
        lines: vec![DiffLine::Add {
            text: "added".into(),
            new_lineno: old_start,
        }],
    }
}

pub fn file_with_hunks(path: &str, hunks: usize) -> FileEntry {
    FileEntry {
        path: path.into(),
        mode: wagit_domain::types::EntryMode::Regular,
        old_path: None,
        kind: ChangeKind::Modified,
        hunks: (0..hunks).map(|i| hunk(i as u32 + 1)).collect(),
    }
}

/// A snapshot holding exactly the given untracked, unstaged and staged
/// files, for tests that need a row to *vanish* between two rebuilds - the
/// shape the related-row fallback exists for.
///
/// The untracked list is there to be varied between the two snapshots. A
/// section heading otherwise sits at the same index before and after, so a
/// clamp lands on the right row by accident and the test passes without
/// the fallback existing - which the first cut of every one of those tests
/// did.
pub fn snapshot_of(
    untracked: Vec<FileEntry>,
    unstaged: Vec<FileEntry>,
    staged: Vec<FileEntry>,
) -> RepoSnapshot {
    RepoSnapshot {
        untracked,
        unstaged,
        staged,
        ..snapshot()
    }
}

/// An untracked row: a file with no hunks, which is what git's status read
/// produces for one.
pub fn untracked(path: &str) -> FileEntry {
    FileEntry {
        path: path.into(),
        mode: wagit_domain::types::EntryMode::Regular,
        old_path: None,
        kind: ChangeKind::Untracked,
        hunks: Vec::new(),
    }
}

/// Two unstaged files with two hunks each, plus a commit - enough shape for
/// every navigation case (file-to-file, hunk-to-hunk, section boundaries).
pub fn snapshot() -> RepoSnapshot {
    RepoSnapshot {
        branch: branch(),
        merging: None,
        untracked: Vec::new(),
        unstaged: vec![file_with_hunks("a.txt", 2), file_with_hunks("b.txt", 2)],
        staged: Vec::new(),
        recent_commits: vec![Commit {
            signature: None,
            sha: "abc1234".into(),
            summary: "a commit".into(),
            decoration: None,
            author: "Test".into(),
            shortstat: None,
            date: 0,
        }],
        stashes: Vec::new(),
        recent_commits_heading: "Recent commits".into(),
        unpushed_to_push_remote: Vec::new(),
        unpulled_from_push_remote: Vec::new(),
        unpulled_from_upstream: Vec::new(),
    }
}
