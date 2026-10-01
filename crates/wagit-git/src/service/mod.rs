//! `Repository`'s implementation of the domain's `GitService` port, split
//! into one `impl XxxOps for Repository` block per resource-area port -
//! `GitService`'s own supertrait/blanket-impl shape means `Repository`
//! never writes `impl GitService for Repository` at all; it falls out
//! automatically once every port below is implemented.
//!
//! Kept in its own module rather than beside the reads it wraps: this is
//! the only subtree in the crate that knows the port exists, so what a
//! `GitService` requires stays separable from how git is actually driven.
//!
//! This used to be a crate of its own (`wagit-adapter`), holding a `Repo`
//! that wrapped a `Repository` and forwarded every call. Once the error
//! types were unified there was nothing left to translate, so the wrapper
//! was 121 lines of pure delegation and one more type for a reader to
//! follow.

mod bisect;
mod branch;
mod commit;
mod config;
mod diff;
mod file;
mod gitignore;
mod merge;
mod misc;
mod notes;
mod patch;
mod rebase;
mod refs;
mod remote;
mod repo_lifecycle;
mod sequencer;
mod sparse;
mod stash;
mod status;
mod submodule;
mod subtree;
mod sync;
mod tag;
mod wip;
mod worktree;
