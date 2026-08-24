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
            sha: "abc1234".into(),
            summary: "a commit".into(),
            decoration: None,
            author: "Test".into(),
            date: 0,
        }],
        stashes: Vec::new(),
        recent_commits_heading: "Recent commits".into(),
        unpushed_to_push_remote: Vec::new(),
        unpulled_from_push_remote: Vec::new(),
        unpulled_from_upstream: Vec::new(),
    }
}
