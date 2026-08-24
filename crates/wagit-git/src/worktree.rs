//! `git worktree list --porcelain`, parsed.
//!
//! Shells out rather than going through gix: gix has no worktree listing,
//! and the porcelain format is a stable, documented contract that already
//! answers every question magit's worktree transient asks. The read is a
//! probe, so `READ_ONLY_FORMS` keeps it out of the `$` process buffer -
//! otherwise it would appear after every refresh and bury what you came to
//! read.

use std::path::Path;

use wagit_domain::GitError;
use wagit_domain::types::Worktree;

/// Records are separated by blank lines; the first is always the main
/// worktree - the one holding the shared `.git` directory, which is what
/// magit refuses to move or delete.
///
/// Each record is `worktree <path>`, then optionally `HEAD <sha>` and one
/// of `branch refs/heads/<name>` / `detached` / `bare`. A key with no value
/// (`bare`, `detached`) is a bare line, which is why this splits on the
/// first space rather than expecting a pair.
pub fn parse_porcelain(text: &str) -> Vec<Worktree> {
    let mut out = Vec::new();
    let mut current: Option<Worktree> = None;

    for line in text.lines() {
        if line.is_empty() {
            out.extend(current.take());
            continue;
        }
        let (key, value) = match line.split_once(' ') {
            Some((k, v)) => (k, Some(v)),
            None => (line, None),
        };
        match key {
            "worktree" => {
                out.extend(current.take());
                current = Some(Worktree {
                    path: value.unwrap_or_default().to_string(),
                    head: None,
                    branch: None,
                    bare: false,
                    // Both corrected below: the first record out of git is
                    // the main worktree, and "current" needs a path to
                    // compare against that the porcelain format never
                    // states.
                    is_main: false,
                    is_current: false,
                });
            }
            "HEAD" => {
                if let Some(wt) = current.as_mut() {
                    wt.head = value.map(str::to_string);
                }
            }
            "branch" => {
                if let Some(wt) = current.as_mut() {
                    wt.branch =
                        value.map(|r| r.strip_prefix("refs/heads/").unwrap_or(r).to_string());
                }
            }
            "bare" => {
                if let Some(wt) = current.as_mut() {
                    wt.bare = true;
                }
            }
            // `detached`, `locked`, `prunable` and their reasons: nothing
            // the transient asks about, so they are skipped rather than
            // modelled speculatively.
            _ => {}
        }
    }
    out.extend(current);

    if let Some(first) = out.first_mut() {
        first.is_main = true;
    }
    out
}

pub fn list_worktrees(repository: &crate::Repository) -> Result<Vec<Worktree>, GitError> {
    let text = crate::commands::worktree_list(repository.workdir())?;
    let mut all = parse_porcelain(&text);
    // git never says which entry is the one we ran from, so it is resolved
    // here - the only layer that knows a path. Canonicalised on both sides
    // because the porcelain output is absolute while `workdir()` may not
    // be, and a symlinked checkout would otherwise never match.
    let here = repository.workdir().canonicalize().ok();
    for wt in &mut all {
        wt.is_current = match (&here, std::path::Path::new(&wt.path).canonicalize().ok()) {
            (Some(a), Some(b)) => a == &b,
            _ => false,
        };
    }
    Ok(all)
}

/// Whether the worktree at `path` has anything uncommitted - modifications
/// or untracked files.
///
/// magit's `k` asks this before confirming, and escalates the prompt to
/// "... despite uncommitted changes" when true. It checks
/// `magit-anything-modified-p` *or* `magit-untracked-files`, so untracked
/// alone is enough. Opens a `Repository` at the target rather than asking
/// the current one, because the question is about the *other* worktree.
pub fn worktree_is_dirty(path: &Path) -> Result<bool, GitError> {
    let repo = crate::Repository::open(path)?;
    let (_, untracked, unstaged, staged) = crate::status::status(&repo)?;
    Ok(!untracked.is_empty() || !unstaged.is_empty() || !staged.is_empty())
}

/// `git worktree add <dir> <commit>` - magit's `b`
/// (`magit-worktree-checkout`). COMMIT may but need not be a branch.
pub fn add(cwd: &Path, dir: &str, commit: &str) -> Result<(), GitError> {
    crate::commands::worktree_add(cwd, dir, commit)
}

/// `git worktree add -b <branch> <dir> <start>` - magit's `c`
/// (`magit-worktree-branch`), which creates the branch and checks it out
/// in one invocation rather than branching first.
pub fn add_branch(cwd: &Path, dir: &str, branch: &str, start: &str) -> Result<(), GitError> {
    crate::commands::worktree_add_branch(cwd, dir, branch, start)
}

/// `git worktree move <from> <to>` - magit's `m`. The caller is
/// responsible for refusing the main worktree; magit raises a `user-error`
/// before ever reaching git.
pub fn move_worktree(cwd: &Path, from: &str, to: &str) -> Result<(), GitError> {
    crate::commands::worktree_move(cwd, from, to)
}

/// `git worktree remove --force <path>` - magit's `k`, which passes
/// `--force` because it has already confirmed with the user (escalating
/// the wording when the worktree is dirty).
pub fn remove(cwd: &Path, path: &str) -> Result<(), GitError> {
    crate::commands::worktree_remove(cwd, path)
}

/// `git worktree prune`, which magit runs as a separate invocation after
/// removing - `remove` alone can leave administrative files behind.
pub fn prune(cwd: &Path) -> Result<(), GitError> {
    crate::commands::worktree_prune(cwd)
}

#[cfg(test)]
mod tests {
    use super::parse_porcelain;

    /// A detached worktree has `detached` where a branch line would be, and
    /// a bare one has `bare` and no HEAD at all. Both are awkward to stage
    /// in an integration test and trivial to state here.
    #[test]
    fn detached_and_bare_records_parse_without_a_branch() {
        let text = "\
worktree /repo
HEAD 1111111111111111111111111111111111111111
branch refs/heads/main

worktree /repo/detached
HEAD 2222222222222222222222222222222222222222
detached

worktree /repo/bare
bare
";
        let all = parse_porcelain(text);
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].branch.as_deref(), Some("main"));
        assert!(all[0].is_main, "only the first record is the main worktree");

        assert_eq!(all[1].branch, None, "detached carries no branch");
        assert!(!all[1].is_main);

        assert!(all[2].bare);
        assert_eq!(all[2].head, None);
        assert!(!all[2].is_main);
    }

    /// git ends the output with a trailing blank line; a record must not be
    /// emitted twice because of it.
    #[test]
    fn a_trailing_blank_line_does_not_duplicate_the_last_record() {
        let text = "worktree /repo\nHEAD 1111111111111111111111111111111111111111\nbranch refs/heads/main\n\n";
        assert_eq!(parse_porcelain(text).len(), 1);
    }

    #[test]
    fn empty_output_is_no_worktrees_rather_than_a_panic() {
        assert!(parse_porcelain("").is_empty());
    }
}
