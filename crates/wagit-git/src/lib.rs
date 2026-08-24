mod combined;
pub mod commands;
pub mod conflict;
pub mod diff;
mod gitignore;
mod graph;
pub mod log;
mod refs;
mod revision;
mod service;
pub mod show_refs;
pub mod stash;
pub mod status;
pub mod worktree;

use std::path::{Path, PathBuf};

use wagit_domain::GitError;

/// An opened repository plus its resolved worktree root.
///
/// Every read in this crate takes one of these rather than a `&Path`, so a
/// snapshot refresh opens the repository once instead of once per call
/// (`status` + `recent_commits` + `list_stashes` used to be three separate
/// `gix::open`s, repeated after every stage/unstage/discard/commit).
///
/// `gix` types stay behind this handle: nothing above `wagit-git` names
/// them, which is what keeps gix out of every manifest but this one.
pub struct Repository {
    inner: gix::Repository,
    workdir: PathBuf,
}

impl Repository {
    /// Fails on a path that isn't a repository, and on a bare one - wagit
    /// is a working-tree UI, and `status`'s unstaged diffs read the "new"
    /// side straight off disk, so a repo with no worktree would render
    /// every tracked file as emptied rather than erroring.
    pub fn open(path: &Path) -> Result<Self, GitError> {
        let inner = gix::open(path).map_err(open_err)?;
        let workdir = inner
            .workdir()
            .ok_or_else(|| {
                GitError::Open(format!(
                    "{} is a bare repository (no worktree)",
                    path.display()
                ))
            })?
            .to_path_buf();
        Ok(Repository { inner, workdir })
    }

    /// The worktree root - what the `commands` shell-outs run in.
    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    pub(crate) fn gix(&self) -> &gix::Repository {
        &self.inner
    }

    /// Whether the index is in git's sparse-directory format, where a
    /// whole unchecked-out directory is one entry (`git ls-files --sparse`
    /// prints it as `b/`) instead of one entry per file.
    ///
    /// This is the exact question `gix-diff` asks before refusing
    /// (`lhs.is_sparse() || rhs.is_sparse()`, `gix-diff/src/index/
    /// function.rs:41` - the message itself lives one file up in
    /// `index/mod.rs`), asked of the same index. So it cannot drift from
    /// the condition it explains, the way matching on gix's error *text*
    /// would.
    ///
    /// `index_or_empty` and `index` behave identically here - a missing
    /// index file lands on `false` either way, as `Ok(empty)` or through
    /// `unwrap_or` - so this is a spelling choice, not a behavioural one.
    /// It reads as what is meant: no index is not a sparse index.
    pub(crate) fn index_is_sparse(&self) -> bool {
        self.inner
            .index_or_empty()
            .map(|index| index.is_sparse())
            .unwrap_or(false)
    }
}

/// Flattens any of gix's many small, per-operation error types into
/// [`GitError::Object`], so call sites can use `.map_err(wrap)?` instead of
/// naming each one. The payload is stringified because `wagit-domain` is
/// dependency-free and can't hold a gix-typed error - and nothing upstream
/// ever matched on one anyway.
pub fn wrap<E: std::error::Error + Send + Sync + 'static>(e: E) -> GitError {
    GitError::Object(e.to_string())
}

/// `gix::open`'s error, which the domain models separately from general
/// object-access failures. A named helper rather than a `From` impl: both
/// `GitError` and `gix::open::Error` are foreign to this crate, so an impl
/// here would violate the orphan rule - which is the only thing wagit-git's
/// own parallel `GitError` enum was ever buying.
fn open_err(e: gix::open::Error) -> GitError {
    GitError::Open(e.to_string())
}
