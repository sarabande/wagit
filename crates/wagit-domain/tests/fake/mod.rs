// Each test binary compiles this module separately and uses a subset of
// it, so unused-item warnings here are noise rather than signal.
#![allow(dead_code)]

//! A recording `GitService` double.
//!
//! This is what the `GitService` port is *for*: wagit-domain's use cases
//! take `&dyn GitService`, so their decision-making can be exercised with
//! no repository, no `git` binary, and no I/O.
//!
//! It deliberately does not try to simulate git. Anything that depends on
//! what git actually *does* - whether `rebase --autosquash` folds a commit,
//! what a merge leaves in the worktree - is verified against a real
//! repository in `wagit-git/tests/*_usecases.rs`. What lives here is
//! the half real git can't isolate: which options a use case builds, and in
//! what order it issues multi-step operations.
//!
//! Shared plumbing for the four per-test-file fakes: the `Call` enum every
//! domain use case's decision is recorded as, and `Recorder`, the
//! interior-mutable call log each one wraps. Also keeps one `FakeService`
//! implementing every port, unlike the narrow ones each test file now
//! defines locally - `push_and_branch_sequencing.rs`'s own trait-object
//! test needs a type that satisfies the *whole* `GitService` supertrait,
//! which a narrow fake by definition can't, so this one stays.

use std::cell::RefCell;

use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::service::{
    CommitOptions, ConflictResolution, FetchOptions, FetchTarget, MergeOptions, PullOptions,
    PullTarget, PushOptions, PushTarget,
};
use wagit_domain::types::{Branch, Commit, DiffArgs, FileEntry, Hunk, LogArgs, LogEntry, Stash};

/// One recorded call, reduced to the fields the use cases actually set.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Commit {
        message: Option<String>,
        amend: bool,
        no_edit: bool,
        only: bool,
        all: bool,
        allow_empty: bool,
        reset_author: bool,
        no_verify: bool,
        fixup: Option<String>,
        squash: Option<String>,
    },
    RebaseAutosquash(String),
    StashPush {
        message: Option<String>,
        include_untracked: bool,
        all: bool,
        keep_index: bool,
    },
    Push {
        force_with_lease: bool,
        no_verify: bool,
        target: String,
    },
    Fetch {
        prune: bool,
        tags: bool,
        force: bool,
        target: String,
    },
    Pull {
        ff_only: bool,
        rebase: bool,
        force: bool,
        target: String,
    },
    Merge {
        ff_only: bool,
        no_ff: bool,
        no_commit: bool,
        squash: bool,
        target: String,
    },
    MergeAbort,
    Reset {
        mode: String,
        target: String,
    },
    ResolveConflict {
        path: String,
        how: String,
    },
    KeepConflictSide {
        path: String,
        line: u32,
        keep: String,
    },
    Checkout(String),
    CheckoutFile {
        rev: String,
        file: String,
    },
    CreateBranch {
        name: String,
        start_point: Option<String>,
    },
    DeleteBranch(String),
    CreateTag {
        name: String,
        rev: String,
        force: bool,
    },
    DeleteTag(String),
    AddRemote {
        name: String,
        url: String,
        fetch: bool,
    },
    RenameRemote {
        from: String,
        to: String,
    },
    RemoveRemote(String),
    CherryPick {
        commit: String,
        ff: bool,
        reference: bool,
        no_commit: bool,
    },
    Revert {
        commit: String,
        no_commit: bool,
    },
    Rebase {
        onto: String,
        autosquash: bool,
        autostash: bool,
    },
    RebaseSubset {
        newbase: String,
        start: String,
    },
    RunGitCommand(String),
    RebaseContinue,
    RebaseSkip,
    RebaseAbort,
    SequencerContinue,
    SequencerSkip,
    SequencerAbort,
    PruneRemote(String),
    RenameBranch {
        from: String,
        to: String,
    },
    SetBranchRef {
        branch: String,
        to: String,
    },
    SetUpstream {
        branch: String,
        upstream: Option<String>,
    },
    StashApply(u32),
    StashPop(u32),
    StashDrop(u32),
    StashBranch {
        index: u32,
        name: String,
    },
    WorktreeAdd {
        dir: String,
        commit: String,
        /// `Some` for `Z c`, which creates the branch as it adds.
        branch: Option<String>,
    },
    WorktreeMove {
        from: String,
        to: String,
    },
    WorktreeRemove(String),
    WorktreePrune,
    InitRepository(String),
    ConfigSet {
        key: String,
        value: Option<String>,
        global: bool,
    },
    Clone {
        repository: String,
        directory: String,
    },
}

/// The shared call log every fake below (this file's own `FakeService`,
/// and each test file's narrower local one) records into.
#[derive(Default)]
pub struct Recorder(RefCell<Vec<Call>>);

impl Recorder {
    pub fn calls(&self) -> Vec<Call> {
        self.0.borrow().clone()
    }

    /// The single call recorded, panicking if there wasn't exactly one -
    /// most use cases are one git invocation, and asserting that directly
    /// keeps those tests to one line.
    pub fn only_call(&self) -> Call {
        let calls = self.calls();
        assert_eq!(calls.len(), 1, "expected exactly one call, got {calls:#?}");
        calls.into_iter().next().expect("checked above")
    }

    pub fn record(&self, call: Call) {
        self.0.borrow_mut().push(call);
    }
}

#[derive(Default)]
pub struct FakeService {
    recorder: Recorder,
}

impl FakeService {
    pub fn calls(&self) -> Vec<Call> {
        self.recorder.calls()
    }

    pub fn only_call(&self) -> Call {
        self.recorder.only_call()
    }

    fn record(&self, call: Call) {
        self.recorder.record(call);
    }
}

// Not exercised by this struct's one remaining use (the trait-object test
// in push_and_branch_sequencing.rs, which only calls `stash::apply`) -
// `commit_sequencing.rs`'s own narrow fake is what actually implements
// `recent_commits` for real, since it's the only file that needs it.
impl StatusOps for FakeService {
    fn status(&self) -> Result<(Branch, Vec<FileEntry>, Vec<FileEntry>, Vec<FileEntry>), GitError> {
        unimplemented!("no wagit-domain use case reads status")
    }
    fn recent_commits(&self, _limit: usize) -> Result<Vec<Commit>, GitError> {
        unimplemented!("not exercised by the trait-object test")
    }
    /// No use case reads the log buffer's rows - it is a view, and the
    /// graph is git's own output rather than a decision worth recording.
    fn log_entries(&self, _args: &LogArgs) -> Result<Vec<LogEntry>, GitError> {
        Ok(Vec::new())
    }
    fn unpushed_commits(&self) -> Result<Vec<Commit>, GitError> {
        Ok(vec![])
    }
    fn unpulled_commits(&self) -> Result<Vec<Commit>, GitError> {
        Ok(vec![])
    }
    fn unpushed_to_push_remote(&self) -> Result<Vec<Commit>, GitError> {
        Ok(vec![])
    }
    fn unpulled_from_push_remote(&self) -> Result<Vec<Commit>, GitError> {
        Ok(vec![])
    }
}

impl DiffOps for FakeService {
    fn commit_diff(&self, _sha: &str, _args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        Ok(vec![])
    }
    fn diff_range(
        &self,
        _from: &str,
        _to: &str,
        _args: &DiffArgs,
    ) -> Result<Vec<FileEntry>, GitError> {
        unimplemented!("diffs are an app-layer read, not a domain use case")
    }
    fn diff_worktree(&self, _args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        unimplemented!("diffs are an app-layer read, not a domain use case")
    }
    fn diff_unstaged(&self, _args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        unimplemented!("diffing is an app-layer read, not a domain use case")
    }
    fn diff_staged(&self, _args: &DiffArgs) -> Result<Vec<FileEntry>, GitError> {
        unimplemented!("diffing is an app-layer read, not a domain use case")
    }
    fn commit_detail(
        &self,
        _sha: &str,
        _args: &DiffArgs,
    ) -> Result<wagit_domain::types::CommitDetail, GitError> {
        unimplemented!("the revision buffer is an app-layer read, not a domain use case")
    }
}

impl FileOps for FakeService {
    fn stage_file(&self, _path: &str) -> Result<(), GitError> {
        unimplemented!("staging is an app-layer action, not a domain use case")
    }
    fn stage_files(&self, _paths: &[&str]) -> Result<(), GitError> {
        unimplemented!("staging is an app-layer action, not a domain use case")
    }
    fn unstage_files(&self, _paths: &[&str]) -> Result<(), GitError> {
        unimplemented!()
    }
    fn unstage_file(&self, _path: &str) -> Result<(), GitError> {
        unimplemented!()
    }
    fn discard_file(&self, _path: &str, _untracked: bool) -> Result<(), GitError> {
        unimplemented!()
    }
    fn untrack_file(&self, _path: &str) -> Result<(), GitError> {
        unimplemented!()
    }
    fn rename_file(&self, _from: &str, _to: &str) -> Result<(), GitError> {
        unimplemented!()
    }
    fn stage_hunk(
        &self,
        _path: &str,
        _kind: wagit_domain::types::ChangeKind,
        _mode: wagit_domain::types::EntryMode,
        _hunk: &Hunk,
    ) -> Result<(), GitError> {
        unimplemented!()
    }
    fn unstage_hunk(
        &self,
        _path: &str,
        _kind: wagit_domain::types::ChangeKind,
        _mode: wagit_domain::types::EntryMode,
        _hunk: &Hunk,
    ) -> Result<(), GitError> {
        unimplemented!()
    }
    fn discard_hunk(
        &self,
        _path: &str,
        _kind: wagit_domain::types::ChangeKind,
        _mode: wagit_domain::types::EntryMode,
        _hunk: &Hunk,
    ) -> Result<(), GitError> {
        unimplemented!()
    }
    fn apply_hunk(
        &self,
        _path: &str,
        _kind: wagit_domain::types::ChangeKind,
        _mode: wagit_domain::types::EntryMode,
        _hunk: &Hunk,
    ) -> Result<(), GitError> {
        unimplemented!()
    }
    fn apply_file(
        &self,
        _path: &str,
        _kind: wagit_domain::types::ChangeKind,
        _mode: wagit_domain::types::EntryMode,
        _hunks: &[Hunk],
    ) -> Result<(), GitError> {
        unimplemented!()
    }
    fn reverse_hunk(
        &self,
        _path: &str,
        _kind: wagit_domain::types::ChangeKind,
        _mode: wagit_domain::types::EntryMode,
        _hunk: &Hunk,
    ) -> Result<(), GitError> {
        unimplemented!()
    }
    fn reverse_file(
        &self,
        _path: &str,
        _kind: wagit_domain::types::ChangeKind,
        _mode: wagit_domain::types::EntryMode,
        _hunks: &[Hunk],
    ) -> Result<(), GitError> {
        unimplemented!()
    }
}

impl CommitOps for FakeService {
    fn commit(&self, o: &CommitOptions) -> Result<(), GitError> {
        self.record(Call::Commit {
            message: o.message.map(str::to_string),
            amend: o.amend,
            no_edit: o.no_edit,
            only: o.only,
            all: o.all,
            allow_empty: o.allow_empty,
            reset_author: o.reset_author,
            no_verify: o.no_verify,
            fixup: o.fixup.map(str::to_string),
            squash: o.squash.map(str::to_string),
        });
        Ok(())
    }
}

impl StashOps for FakeService {
    fn list_stashes(&self) -> Result<Vec<Stash>, GitError> {
        Ok(vec![])
    }
    fn stash_diff(
        &self,
        _index: u32,
        _args: &DiffArgs,
    ) -> Result<wagit_domain::types::StashDiff, GitError> {
        unimplemented!("showing a stash is an app-layer read, not a domain use case")
    }
    fn stash_push(&self, o: &wagit_domain::service::StashOptions) -> Result<(), GitError> {
        self.record(Call::StashPush {
            message: o.message.map(str::to_string),
            include_untracked: o.include_untracked,
            all: o.all,
            keep_index: o.keep_index,
        });
        Ok(())
    }
    fn stash_apply(&self, index: u32) -> Result<(), GitError> {
        self.record(Call::StashApply(index));
        Ok(())
    }
    fn stash_pop(&self, index: u32) -> Result<(), GitError> {
        self.record(Call::StashPop(index));
        Ok(())
    }
    fn stash_drop(&self, index: u32) -> Result<(), GitError> {
        self.record(Call::StashDrop(index));
        Ok(())
    }
    fn stash_branch(&self, index: u32, name: &str) -> Result<(), GitError> {
        self.record(Call::StashBranch {
            index,
            name: name.to_string(),
        });
        Ok(())
    }
    fn stash_patch_filename(&self, index: u32) -> Result<String, GitError> {
        Ok(format!("0001-stash-{index}.patch"))
    }
}

impl BranchOps for FakeService {
    fn checkout(&self, target: &str) -> Result<(), GitError> {
        self.record(Call::Checkout(target.to_string()));
        Ok(())
    }
    fn checkout_file(&self, rev: &str, file: &str) -> Result<(), GitError> {
        self.record(Call::CheckoutFile {
            rev: rev.to_string(),
            file: file.to_string(),
        });
        Ok(())
    }
    fn revision_files(&self, _rev: &str) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn create_branch_and_checkout(
        &self,
        name: &str,
        start_point: Option<&str>,
    ) -> Result<(), GitError> {
        self.record(Call::CreateBranch {
            name: name.to_string(),
            start_point: start_point.map(str::to_string),
        });
        Ok(())
    }
    fn list_branches_by_recency(&self) -> Result<Vec<String>, GitError> {
        Ok(vec!["main".to_string(), "feature".to_string()])
    }
    fn list_local_branches(&self) -> Result<Vec<String>, GitError> {
        Ok(vec!["main".to_string(), "feature".to_string()])
    }
    fn delete_branch(&self, name: &str) -> Result<(), GitError> {
        self.record(Call::DeleteBranch(name.to_string()));
        Ok(())
    }
    fn rename_branch(&self, from: &str, to: &str) -> Result<(), GitError> {
        self.record(Call::RenameBranch {
            from: from.to_string(),
            to: to.to_string(),
        });
        Ok(())
    }
    fn set_branch_ref(&self, branch: &str, to: &str) -> Result<(), GitError> {
        self.record(Call::SetBranchRef {
            branch: branch.to_string(),
            to: to.to_string(),
        });
        Ok(())
    }
    fn set_upstream(&self, branch: &str, upstream: Option<&str>) -> Result<(), GitError> {
        self.record(Call::SetUpstream {
            branch: branch.to_string(),
            upstream: upstream.map(str::to_string),
        });
        Ok(())
    }
    fn current_branch(&self) -> Option<String> {
        Some("main".to_string())
    }
}

impl RemoteOps for FakeService {
    fn list_remotes(&self) -> Result<Vec<String>, GitError> {
        Ok(vec!["origin".into(), "github".into()])
    }
    fn remote_refs(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn current_remote(&self) -> Option<String> {
        Some("origin".to_string())
    }
    fn add_remote(&self, name: &str, url: &str, fetch: bool) -> Result<(), GitError> {
        self.record(Call::AddRemote {
            name: name.to_string(),
            url: url.to_string(),
            fetch,
        });
        Ok(())
    }
    fn rename_remote(&self, from: &str, to: &str) -> Result<(), GitError> {
        self.record(Call::RenameRemote {
            from: from.to_string(),
            to: to.to_string(),
        });
        Ok(())
    }
    fn remove_remote(&self, name: &str) -> Result<(), GitError> {
        self.record(Call::RemoveRemote(name.to_string()));
        Ok(())
    }
    fn prune_remote(&self, name: &str) -> Result<(), GitError> {
        self.record(Call::PruneRemote(name.to_string()));
        Ok(())
    }
}

impl SyncOps for FakeService {
    fn push(&self, o: &PushOptions) -> Result<(), GitError> {
        let target = match o.target {
            PushTarget::Configured => "configured".to_string(),
            PushTarget::SetUpstream => "set-upstream".to_string(),
            PushTarget::Explicit(t) => format!("explicit:{t}"),
            PushTarget::Tag { tag, remote } => format!("tag:{tag}->{remote}"),
        };
        self.record(Call::Push {
            force_with_lease: o.force_with_lease,
            no_verify: o.no_verify,
            target,
        });
        Ok(())
    }

    fn fetch(&self, o: &FetchOptions) -> Result<(), GitError> {
        let target = match o.target {
            FetchTarget::PushRemote => "push-remote".to_string(),
            FetchTarget::Upstream => "upstream".to_string(),
            FetchTarget::Explicit(t) => format!("explicit:{t}"),
            FetchTarget::AllRemotes => "all".to_string(),
        };
        self.record(Call::Fetch {
            prune: o.prune,
            tags: o.tags,
            force: o.force,
            target,
        });
        Ok(())
    }

    fn pull(&self, o: &PullOptions) -> Result<(), GitError> {
        let target = match o.target {
            PullTarget::PushRemote => "push-remote".to_string(),
            PullTarget::Upstream => "upstream".to_string(),
            PullTarget::Explicit(t) => format!("explicit:{t}"),
        };
        self.record(Call::Pull {
            ff_only: o.ff_only,
            rebase: o.rebase,
            force: o.force,
            target,
        });
        Ok(())
    }
}

impl WorktreeOps for FakeService {
    fn list_worktrees(&self) -> Result<Vec<wagit_domain::types::Worktree>, GitError> {
        Ok(vec![])
    }
    fn worktree_is_dirty(&self, _path: &str) -> Result<bool, GitError> {
        Ok(false)
    }
    fn worktree_add(&self, dir: &str, commit: &str) -> Result<(), GitError> {
        self.record(Call::WorktreeAdd {
            dir: dir.to_string(),
            commit: commit.to_string(),
            branch: None,
        });
        Ok(())
    }
    fn worktree_add_branch(&self, dir: &str, branch: &str, start: &str) -> Result<(), GitError> {
        self.record(Call::WorktreeAdd {
            dir: dir.to_string(),
            commit: start.to_string(),
            branch: Some(branch.to_string()),
        });
        Ok(())
    }
    fn worktree_move(&self, from: &str, to: &str) -> Result<(), GitError> {
        self.record(Call::WorktreeMove {
            from: from.to_string(),
            to: to.to_string(),
        });
        Ok(())
    }
    fn worktree_remove(&self, path: &str) -> Result<(), GitError> {
        self.record(Call::WorktreeRemove(path.to_string()));
        Ok(())
    }
    fn worktree_prune(&self) -> Result<(), GitError> {
        self.record(Call::WorktreePrune);
        Ok(())
    }
}

impl MergeOps for FakeService {
    fn merge(&self, o: &MergeOptions) -> Result<(), GitError> {
        self.record(Call::Merge {
            ff_only: o.ff_only,
            no_ff: o.no_ff,
            no_commit: o.no_commit,
            squash: o.squash,
            target: o.target.to_string(),
        });
        Ok(())
    }

    fn merge_abort(&self) -> Result<(), GitError> {
        self.record(Call::MergeAbort);
        Ok(())
    }

    fn reset(&self, mode: wagit_domain::service::ResetMode, target: &str) -> Result<(), GitError> {
        self.record(Call::Reset {
            mode: format!("{mode:?}"),
            target: target.to_string(),
        });
        Ok(())
    }

    fn resolve_conflict(&self, path: &str, how: ConflictResolution) -> Result<(), GitError> {
        self.record(Call::ResolveConflict {
            path: path.to_string(),
            how: format!("{how:?}"),
        });
        Ok(())
    }

    fn keep_conflict_side(
        &self,
        path: &str,
        line: u32,
        keep: wagit_domain::merge::Keep,
    ) -> Result<(), GitError> {
        self.record(Call::KeepConflictSide {
            path: path.to_string(),
            line,
            keep: format!("{keep:?}"),
        });
        Ok(())
    }

    fn merge_in_progress(&self) -> bool {
        false
    }

    fn merge_state(&self) -> Result<Option<wagit_domain::types::MergeState>, GitError> {
        Ok(None)
    }
}

impl RebaseOps for FakeService {
    fn rebase_autosquash(&self, target: &str) -> Result<(), GitError> {
        self.record(Call::RebaseAutosquash(target.to_string()));
        Ok(())
    }
    fn rebase_in_progress(&self) -> bool {
        false
    }
    fn rebase(&self, o: &wagit_domain::service::RebaseOptions) -> Result<(), GitError> {
        self.record(Call::Rebase {
            onto: o.onto.to_string(),
            autosquash: o.autosquash,
            autostash: o.autostash,
        });
        Ok(())
    }
    fn rebase_subset(
        &self,
        newbase: &str,
        start: &str,
        _o: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        self.record(Call::RebaseSubset {
            newbase: newbase.to_string(),
            start: start.to_string(),
        });
        Ok(())
    }
    fn rebase_continue(&self) -> Result<(), GitError> {
        self.record(Call::RebaseContinue);
        Ok(())
    }
    fn rebase_skip(&self) -> Result<(), GitError> {
        self.record(Call::RebaseSkip);
        Ok(())
    }
    fn rebase_abort(&self) -> Result<(), GitError> {
        self.record(Call::RebaseAbort);
        Ok(())
    }
}

impl SequencerOps for FakeService {
    fn sequencer_in_progress(&self) -> bool {
        false
    }
    fn cherry_pick(
        &self,
        commit: &str,
        ff: bool,
        reference: bool,
        no_commit: bool,
    ) -> Result<(), GitError> {
        self.record(Call::CherryPick {
            commit: commit.to_string(),
            ff,
            reference,
            no_commit,
        });
        Ok(())
    }
    fn revert(&self, commit: &str, no_commit: bool) -> Result<(), GitError> {
        self.record(Call::Revert {
            commit: commit.to_string(),
            no_commit,
        });
        Ok(())
    }
    fn sequencer_continue(&self) -> Result<(), GitError> {
        self.record(Call::SequencerContinue);
        Ok(())
    }
    fn sequencer_skip(&self) -> Result<(), GitError> {
        self.record(Call::SequencerSkip);
        Ok(())
    }
    fn sequencer_abort(&self) -> Result<(), GitError> {
        self.record(Call::SequencerAbort);
        Ok(())
    }
}

impl PatchOps for FakeService {
    fn format_patch(
        &self,
        _range: &str,
        _args: &wagit_domain::types::PatchCreateArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn write_patch(
        &self,
        _source: &wagit_domain::types::PatchSource,
        _context: u32,
        _file: &str,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn am_in_progress(&self) -> bool {
        false
    }
    fn am_apply(
        &self,
        _args: &wagit_domain::types::AmArgs,
        _separator: bool,
        _paths: &[&str],
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn am_step(&self, _flag: &str) -> Result<(), GitError> {
        Ok(())
    }
    fn anything_unstaged(&self) -> Result<bool, GitError> {
        Ok(false)
    }
    fn apply_patch(
        &self,
        _args: &wagit_domain::types::ApplyArgs,
        _file: &str,
    ) -> Result<(), GitError> {
        Ok(())
    }
}

impl SubmoduleOps for FakeService {
    fn list_submodules(&self) -> Result<Vec<wagit_domain::types::Submodule>, GitError> {
        Ok(Vec::new())
    }
    fn submodule_add(
        &self,
        _url: &str,
        _path: &str,
        _name: Option<&str>,
        _args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn submodule_register(&self, _module: &str) -> Result<(), GitError> {
        Ok(())
    }
    fn submodule_populate(
        &self,
        _module: &str,
        _args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn submodule_update(
        &self,
        _module: &str,
        _args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn submodule_synchronize(
        &self,
        _module: &str,
        _args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn submodule_unpopulate(
        &self,
        _module: &str,
        _args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn submodule_is_dirty(&self, _module: &str) -> bool {
        false
    }
    fn submodule_stash(&self, _module: &str) -> Result<(), GitError> {
        Ok(())
    }
    fn submodule_remove(
        &self,
        _module: &str,
        _args: &wagit_domain::types::SubmoduleArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn fetch_modules(&self) -> Result<(), GitError> {
        Ok(())
    }
}

impl NotesOps for FakeService {
    fn notes_merging(&self) -> bool {
        false
    }
    fn notes_remove(
        &self,
        _commit: &str,
        _args: &wagit_domain::types::NotesArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn notes_merge(
        &self,
        _reference: &str,
        _args: &wagit_domain::types::NotesArgs,
    ) -> Result<(), GitError> {
        Ok(())
    }
    fn notes_prune(&self, _args: &wagit_domain::types::NotesArgs) -> Result<(), GitError> {
        Ok(())
    }
    fn notes_merge_finish(&self, _abort: bool) -> Result<(), GitError> {
        Ok(())
    }
}

impl TagOps for FakeService {
    fn list_tags(&self) -> Result<Vec<String>, GitError> {
        Ok(vec!["v2.0".into(), "v1.0".into()])
    }
    fn create_tag(&self, name: &str, rev: &str, force: bool) -> Result<(), GitError> {
        self.record(Call::CreateTag {
            name: name.to_string(),
            rev: rev.to_string(),
            force,
        });
        Ok(())
    }
    fn delete_tag(&self, name: &str) -> Result<(), GitError> {
        self.record(Call::DeleteTag(name.to_string()));
        Ok(())
    }
}

impl ConfigOps for FakeService {
    fn config_string(&self, _key: &str) -> Option<String> {
        None
    }
    fn config_set(&self, key: &str, value: Option<&str>, global: bool) -> Result<(), GitError> {
        self.record(Call::ConfigSet {
            key: key.to_string(),
            value: value.map(str::to_string),
            global,
        });
        Ok(())
    }
    fn config_global(&self, _key: &str) -> Option<String> {
        None
    }
}

impl RepoLifecycleOps for FakeService {
    fn clone(
        &self,
        repository: &str,
        directory: &str,
        _args: &wagit_domain::types::CloneArgs,
    ) -> Result<(), GitError> {
        self.record(Call::Clone {
            repository: repository.to_string(),
            directory: directory.to_string(),
        });
        Ok(())
    }
    fn init_repository(&self, directory: &str) -> Result<(), GitError> {
        self.record(Call::InitRepository(directory.to_string()));
        Ok(())
    }
    fn toplevel_of(&self, _directory: &str) -> Option<String> {
        None
    }
}

impl RefsOps for FakeService {
    fn list_refs(
        &self,
        _focus: &str,
        _counts: wagit_domain::types::RefCounts,
        _args: &wagit_domain::types::RefArgs,
    ) -> Result<wagit_domain::types::RefListing, GitError> {
        Ok(wagit_domain::types::RefListing::default())
    }
    fn cherries(
        &self,
        _focus: &str,
        _reference: &str,
    ) -> Result<Vec<wagit_domain::types::CherryCommit>, GitError> {
        Ok(Vec::new())
    }
    fn cherry_listing(
        &self,
        _head: &str,
        _upstream: &str,
    ) -> Result<wagit_domain::types::CherryListing, GitError> {
        Ok(wagit_domain::types::CherryListing::default())
    }
}

impl BisectOps for FakeService {
    /// Bisecting is an app-layer flow: the popup calls the port directly,
    /// there being no decision for a use case to make beyond which
    /// subcommand the row names.
    fn bisect_in_progress(&self) -> bool {
        false
    }
    fn bisect_start(
        &self,
        _bad: &str,
        _good: &str,
        _options: &wagit_domain::service::BisectOptions,
    ) -> Result<(), GitError> {
        unimplemented!("bisecting is an app-layer write, not a domain use case")
    }
    fn bisect_step(&self, _step: wagit_domain::service::BisectStep) -> Result<(), GitError> {
        unimplemented!("bisecting is an app-layer write, not a domain use case")
    }
}

impl SubtreeOps for FakeService {
    fn subtree(
        &self,
        _subcommand: &str,
        _prefix: &str,
        _args: &wagit_domain::types::SubtreeArgs,
        _trailing: &[&str],
    ) -> Result<(), GitError> {
        Ok(())
    }
}

impl GitignoreOps for FakeService {
    /// No use case writes an ignore file - `i` is an app-layer row that
    /// calls the port directly, like the diffs above it.
    fn add_ignore_rule(
        &self,
        _rule: &str,
        _target: wagit_domain::service::IgnoreTarget,
    ) -> Result<(), GitError> {
        unimplemented!("ignoring is an app-layer write, not a domain use case")
    }
}

impl MiscOps for FakeService {
    fn describe_tags(&self) -> Option<String> {
        None
    }
    fn process_log(&self) -> Vec<wagit_domain::types::ProcessEntry> {
        Vec::new()
    }
    fn run_git_command(&self, line: &str) -> Result<(), GitError> {
        self.record(Call::RunGitCommand(line.to_string()));
        Ok(())
    }
}
