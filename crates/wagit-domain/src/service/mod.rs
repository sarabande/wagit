//! A handle to a single repository's git operations, split into
//! resource-grouped ports rather than one flat trait - an architecture
//! review (2026-08-22) found the single-trait shape had grown to 127
//! methods, forcing the shared test fake (`wagit-domain/tests/fake/mod.rs`)
//! to implement all of them regardless of what any one test actually
//! exercises. Each port below owns one resource area; [`GitService`] is an
//! empty supertrait composing all of them plus a blanket `impl`, so every
//! existing consumer - `wagit-app`'s `Modal`/`Transient` machinery included -
//! keeps seeing one `dyn GitService` exactly as before. Calling a supertrait
//! method through `&dyn GitService`/`Box<dyn GitService>` has always worked
//! in Rust via the vtable; this needs none of Rust 1.86's trait-upcasting
//! coercion, since nothing here converts a `&dyn GitService` into a
//! narrower `&dyn XxxOps` value - see [`prelude`] for why call sites do
//! need one import changed, even so.
//!
//! Implementations are repo-scoped (constructed once with a path) rather
//! than taking one per call - mirrors how `App` is already scoped to one
//! `repo_path`, and lets every domain command function and every popup
//! action take `&dyn GitService` as their whole context instead of `&Path`
//! plus a stateless function.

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
mod stash;
mod status;
mod submodule;
mod subtree;
mod sync;
mod tag;
mod worktree;

pub use bisect::{BisectOps, BisectOptions, BisectStep};
pub use branch::BranchOps;
pub use commit::{CommitOps, CommitOptions};
pub use config::ConfigOps;
pub use diff::DiffOps;
pub use file::FileOps;
pub use gitignore::{GitignoreOps, IgnoreTarget};
pub use merge::{ConflictResolution, MergeOps, MergeOptions, ResetMode};
pub use misc::MiscOps;
pub use notes::NotesOps;
pub use patch::PatchOps;
pub use rebase::{RebaseOps, RebaseOptions};
pub use refs::RefsOps;
pub use remote::RemoteOps;
pub use repo_lifecycle::RepoLifecycleOps;
pub use sequencer::SequencerOps;
pub use stash::{StashOps, StashOptions};
pub use status::StatusOps;
pub use submodule::SubmoduleOps;
pub use subtree::SubtreeOps;
pub use sync::{
    FetchOptions, FetchTarget, PullOptions, PullTarget, PushOptions, PushTarget, SyncOps,
};
pub use tag::TagOps;
pub use worktree::WorktreeOps;

/// The complete port `wagit-app` programs against. Declares nothing itself -
/// every method is inherited from exactly one resource-area port above.
/// Don't `impl` this directly: implement the ports an adapter actually
/// needs and `GitService` comes free from the blanket `impl` below.
pub trait GitService:
    StatusOps
    + DiffOps
    + FileOps
    + CommitOps
    + StashOps
    + BranchOps
    + RemoteOps
    + SyncOps
    + WorktreeOps
    + MergeOps
    + RebaseOps
    + SequencerOps
    + PatchOps
    + SubmoduleOps
    + NotesOps
    + TagOps
    + ConfigOps
    + RepoLifecycleOps
    + RefsOps
    + BisectOps
    + SubtreeOps
    + GitignoreOps
    + MiscOps
{
}

impl<T> GitService for T where
    T: StatusOps
        + DiffOps
        + FileOps
        + CommitOps
        + StashOps
        + BranchOps
        + RemoteOps
        + SyncOps
        + WorktreeOps
        + MergeOps
        + RebaseOps
        + SequencerOps
        + PatchOps
        + SubmoduleOps
        + NotesOps
        + TagOps
        + ConfigOps
        + RepoLifecycleOps
        + RefsOps
        + BisectOps
        + SubtreeOps
        + GitignoreOps
        + MiscOps
        + ?Sized
{
}

/// One `use wagit_domain::service::prelude::*;` makes every port method
/// callable on `&dyn GitService` (or any narrower bound). Rust requires the
/// trait that *declares* a method to be in scope to call it - true even for
/// an inherited supertrait method on a trait object, the same rule that
/// makes `Display::fmt` need importing to call through `dyn Error` - so
/// splitting `GitService` into 22 ports would otherwise force every one of
/// wagit-app's ~30 consumer files to gain up to 22 individual `use` lines.
pub mod prelude {
    pub use super::{
        BisectOps, BranchOps, CommitOps, ConfigOps, DiffOps, FileOps, GitService, GitignoreOps,
        MergeOps, MiscOps, NotesOps, PatchOps, RebaseOps, RefsOps, RemoteOps, RepoLifecycleOps,
        SequencerOps, StashOps, StatusOps, SubmoduleOps, SubtreeOps, SyncOps, TagOps, WorktreeOps,
    };
}
