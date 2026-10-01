mod combined;
pub mod commands;
pub mod conflict;
pub mod diff;
mod gitignore;
mod graph;
pub mod log;
mod log_diff;
pub mod merge_preview;
mod refs;
mod revision;
mod service;
pub mod shortstat;
pub mod show_refs;
mod signature;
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
    /// Fails on a path that isn't inside a repository, and on a bare one -
    /// wagit is a working-tree UI, and `status`'s unstaged diffs read the
    /// "new" side straight off disk, so a repo with no worktree would
    /// render every tracked file as emptied rather than erroring.
    ///
    /// `gix::discover` rather than `gix::open`: the latter requires `path`
    /// to be the worktree root exactly (per its own doc, "possibly
    /// expanding path to path/.git if path is a work tree dir" - no
    /// upward search), where every real `git` subcommand resolves the
    /// toplevel from wherever it's run. `path` is only ever the starting
    /// point for the search - `workdir` below, resolved from what gix
    /// actually found, is what every read in this crate keys off.
    ///
    /// `discover` also applies gix's default trust/ownership checks
    /// (`safe.directory`'s equivalent) that `open` skips - a real
    /// behavioral difference, in the direction real `git` already
    /// behaves, so a repository owned by another user that `open` used to
    /// accept can now be refused. Worth knowing before chasing a report of
    /// wagit newly declining a repository it used to open.
    pub fn open(path: &Path) -> Result<Self, GitError> {
        let inner = gix::discover(path).map_err(discover_err)?;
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

/// `gix::discover`'s error, which the domain models separately from
/// general object-access failures. A named helper rather than a `From`
/// impl: both `GitError` and `gix::discover::Error` are foreign to this
/// crate, so an impl here would violate the orphan rule - which is the
/// only thing wagit-git's own parallel `GitError` enum was ever buying.
fn discover_err(e: gix::discover::Error) -> GitError {
    GitError::Open(e.to_string())
}
