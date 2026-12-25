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
    CherryPickOptions, CommitOptions, ConflictResolution, FetchOptions, FetchTarget, MergeOptions,
    PullOptions, PullTarget, PushOptions, PushTarget, RevertOptions,
};
use wagit_domain::types::{Branch, Commit, DiffArgs, FileEntry, Hunk, LogArgs, LogEntry, Stash};

/// Every field of a `RebaseOptions` a recorded call was handed, in an
/// owned form the `Call` enum can hold. Every one of them, not the two or
/// three a given test cares about: a switch the fake cannot see is a
/// switch no test can prove reached the command.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RecordedRebase {
    pub keep_empty: bool,
    pub update_refs: bool,
    pub committer_date_is_author_date: bool,
    pub ignore_date: bool,
    pub autosquash: bool,
    pub autostash: bool,
    pub no_verify: bool,
    pub interactive: bool,
    pub onto: String,
}

impl RecordedRebase {
    pub fn of(options: &wagit_domain::service::RebaseOptions) -> Self {
        RecordedRebase {
            keep_empty: options.keep_empty,
            update_refs: options.update_refs,
            committer_date_is_author_date: options.committer_date_is_author_date,
            ignore_date: options.ignore_date,
            autosquash: options.autosquash,
            autostash: options.autostash,
            no_verify: options.no_verify,
            interactive: options.interactive,
            onto: options.onto.to_string(),
        }
    }
}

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
        /// `-A --author=` and `-C --reuse-message=`. Recorded like the
        /// rest: a switch the fake cannot see is a switch a test cannot
        /// prove reached the command, which is how issue #36's whole class
        /// of dropped arguments stayed invisible.
        author: Option<String>,
        reuse_message: Option<String>,
        fixup: Option<String>,
        squash: Option<String>,
    },
    RebaseAutosquash(String),
    RebaseInteractive {
        base: wagit_domain::rebase::Base,
    },
    RebaseTodo {
        base: wagit_domain::rebase::Base,
        action: wagit_domain::rebase::TodoAction,
        commit: String,
    },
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
        strategy: Option<String>,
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
    DeleteBranches {
        names: Vec<String>,
        force: bool,
    },
    CreateTag {
        name: String,
        rev: String,
        force: bool,
    },
    DeleteTags(Vec<String>),
    ResetWorktree(String),
    ConfigUnsetValue {
        key: String,
        value: String,
    },
    ConfigSetAll {
        key: String,
        values: Vec<String>,
    },
    DeleteRef(String),
    UpdateRef {
        refname: String,
        new: String,
        reason: String,
        /// git's compare-and-swap. Recorded because a call that dropped it
        /// would move the ref regardless of where it points now, and
        /// nothing but the fake can see the difference - the same reason
        /// `Commit` records every switch it is handed.
        old: Option<String>,
    },
    StashCreate {
        message: String,
        index: bool,
        worktree: bool,
        untracked: String,
    },
    StashStore {
        message: String,
        rev: String,
    },
    CheckoutWorktreeFromIndex,
    CleanUntracked {
        ignored: bool,
    },
    DiscardStagedChanges,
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
        /// The **whole** run, in the order git receives it - a set is one
        /// invocation, and the order is the behaviour (#129). Recording
        /// only the first would make a wrong-order run invisible here.
        commits: Vec<String>,
        ff: bool,
        reference: bool,
        no_commit: bool,
    },
    Revert {
        /// See [`Call::CherryPick::commits`].
        commits: Vec<String>,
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
        /// The options, for the same reason `UpdateRef` records `old`:
        /// `cherry::REPLAY` is all-defaults on purpose (magit passes the
        /// popup's arguments nowhere here) and a fake that could not see
        /// them left every field free to change unnoticed.
        options: RecordedRebase,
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
    /// What `status()` reports, for the use cases that ask before acting -
    /// `magit-stash-save` refuses when the side it was asked to stash is
    /// empty, so an empty default is a *meaningful* answer here rather
    /// than a stub.
    staged: Vec<String>,
    unstaged: Vec<String>,
    untracked: Vec<String>,
}

impl FakeService {
    /// A repository with something on each of the three sides.
    pub fn with_changes(staged: &[&str], unstaged: &[&str], untracked: &[&str]) -> Self {
        let owned = |paths: &[&str]| paths.iter().map(|path| path.to_string()).collect();
        FakeService {
            staged: owned(staged),
            unstaged: owned(unstaged),
            untracked: owned(untracked),
            ..Default::default()
        }
    }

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

impl StatusOps for FakeService {
    /// The three file lists, as `(branch, untracked, unstaged, staged)` -
    /// only the paths matter to the use cases that read this, so every
    /// entry is a plain modification.
    fn status(&self) -> Result<(Branch, Vec<FileEntry>, Vec<FileEntry>, Vec<FileEntry>), GitError> {
        let entries = |paths: &[String]| {
            paths
                .iter()
                .map(|path| FileEntry {
                    path: path.clone(),
                    old_path: None,
                    kind: wagit_domain::types::ChangeKind::Modified,
                    mode: wagit_domain::types::EntryMode::Regular,
                    hunks: Vec::new(),
                })
                .collect()
        };
        Ok((
            Branch {
                name: "main".to_string(),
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
            },
            entries(&self.untracked),
            entries(&self.unstaged),
            entries(&self.staged),
        ))
    }
    fn recent_commits(&self, _limit: usize) -> Result<Vec<Commit>, GitError> {
        unimplemented!("not exercised by the trait-object test")
    }
    /// No use case reads the log buffer's rows - it is a view, and the
    /// graph is git's own output rather than a decision worth recording.
    fn log_entries(&self, _args: &LogArgs, _shortstat: bool) -> Result<Vec<LogEntry>, GitError> {
        Ok(Vec::new())
    }
    fn commit_shortstats(
        &self,
        _revs: &[String],
    ) -> Result<Vec<Option<wagit_domain::types::ShortStat>>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn reflog_entries(
        &self,
        _refname: &str,
        _limit: Option<usize>,
    ) -> Result<Vec<wagit_domain::types::ReflogEntry>, GitError> {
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
    fn diff_no_index(&self, _a: &str, _b: &str) -> Result<Vec<FileEntry>, GitError> {
        unreachable!("`d p` is an app-layer read, not a domain use case")
    }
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
    fn diff_worktree(
        &self,
        _rev: Option<&str>,
        _args: &DiffArgs,
    ) -> Result<Vec<FileEntry>, GitError> {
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
    fn untrack_files(&self, _paths: &[&str], _force: bool) -> Result<(), GitError> {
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
            author: o.author.map(str::to_string),
            reuse_message: o.reuse_message.map(str::to_string),
            fixup: o.fixup.map(str::to_string),
            squash: o.squash.map(str::to_string),
        });
        Ok(())
    }
    fn commit_authors(&self) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
}

impl StashOps for FakeService {
    fn stash_create(
        &self,
        message: &str,
        index: bool,
        worktree: bool,
        untracked: wagit_domain::service::Untracked,
    ) -> Result<String, GitError> {
        self.record(Call::StashCreate {
            message: message.to_string(),
            index,
            worktree,
            untracked: format!("{untracked:?}"),
        });
        Ok("stashsha".to_string())
    }
    fn stash_store(&self, message: &str, rev: &str) -> Result<(), GitError> {
        self.record(Call::StashStore {
            message: message.to_string(),
            rev: rev.to_string(),
        });
        Ok(())
    }
    fn stash_summary(&self) -> Result<String, GitError> {
        Ok("main: abc1234 a commit".to_string())
    }
    fn checkout_worktree_from_index(&self) -> Result<(), GitError> {
        self.record(Call::CheckoutWorktreeFromIndex);
        Ok(())
    }
    fn clean_untracked(&self, ignored: bool) -> Result<(), GitError> {
        self.record(Call::CleanUntracked { ignored });
        Ok(())
    }
    fn discard_staged_changes(&self) -> Result<(), GitError> {
        self.record(Call::DiscardStagedChanges);
        Ok(())
    }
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
    fn edit_branch_description(&self, _branch: &str) -> Result<(), GitError> {
        unreachable!("bisecting aside, this fake does not describe branches")
    }
    fn containing_branches(&self, _rev: &str) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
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
    fn create_branch(&self, _name: &str, _start_point: &str) -> Result<(), GitError> {
        Ok(())
    }
    fn list_remote_branches(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn list_local_branches(&self) -> Result<Vec<String>, GitError> {
        Ok(vec!["main".to_string(), "feature".to_string()])
    }
    fn delete_branches(&self, names: &[&str], force: bool) -> Result<(), GitError> {
        self.record(Call::DeleteBranches {
            names: names.iter().map(|n| n.to_string()).collect(),
            force,
        });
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
    fn branch_upstreams(&self) -> Result<Vec<(String, Option<String>)>, GitError> {
        Ok(Vec::new())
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
    fn remote_tags(&self, _remote: &str) -> Result<Vec<String>, GitError> {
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
    fn remote_head(&self, _remote: &str) -> Option<String> {
        None
    }
    fn set_remote_head_auto(&self, _remote: &str) -> Result<(), GitError> {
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
            PushTarget::Matching { remote } => format!("matching:{remote}"),
            PushTarget::Refspecs { remote, refspecs } => {
                format!("refspecs:{remote}:{}", refspecs.join(","))
            }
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
            FetchTarget::Ref { remote, refspec } => format!("ref:{remote} {refspec}"),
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
            strategy: o.strategy.map(str::to_string),
            target: o.target.to_string(),
        });
        Ok(())
    }

    fn merge_abort(&self) -> Result<(), GitError> {
        self.record(Call::MergeAbort);
        Ok(())
    }

    fn merge_preview(
        &self,
        _head: &str,
        _rev: &str,
    ) -> Result<Vec<wagit_domain::types::MergePreviewFile>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn reset_worktree(&self, target: &str) -> Result<(), GitError> {
        self.record(Call::ResetWorktree(target.to_string()));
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
    fn rebase_edit_todo(&self) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn rebase_interactive(
        &self,
        _base: &wagit_domain::rebase::Base,
        _o: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn rebase_todo(
        &self,
        _base: &wagit_domain::rebase::Base,
        _action: wagit_domain::rebase::TodoAction,
        _commit: &str,
        _o: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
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
        options: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        self.record(Call::RebaseSubset {
            newbase: newbase.to_string(),
            start: start.to_string(),
            options: RecordedRebase::of(options),
        });
        Ok(())
    }
    fn rebase_continue(&self) -> Result<(), GitError> {
        self.record(Call::RebaseContinue);
        Ok(())
    }
    fn rebase_merge_orig_head(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_head_name(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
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
    fn cherry_pick(&self, options: &CherryPickOptions) -> Result<(), GitError> {
        self.record(Call::CherryPick {
            commits: options.commits.iter().map(|c| (*c).to_string()).collect(),
            ff: options.ff,
            reference: options.reference,
            no_commit: options.no_commit,
        });
        Ok(())
    }
    fn revert(&self, options: &RevertOptions) -> Result<(), GitError> {
        self.record(Call::Revert {
            commits: options.commits.iter().map(|c| (*c).to_string()).collect(),
            no_commit: options.no_commit,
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
    fn module_gitdir_name(&self, _module: &str) -> Result<Option<String>, GitError> {
        Ok(None)
    }
    fn trash_module_gitdir(&self, _name: &str) -> Result<(), GitError> {
        Ok(())
    }
    fn list_submodules(&self) -> Result<Vec<wagit_domain::types::Submodule>, GitError> {
        Ok(Vec::new())
    }
    fn submodule_list_entries(
        &self,
    ) -> Result<Vec<wagit_domain::types::SubmoduleListEntry>, GitError> {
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
    fn notes_edit(&self, _commit: &str, _notes_ref: Option<&str>) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn notes_merging(&self) -> bool {
        false
    }
    fn notes_remove(&self, _commit: &str, _notes_ref: Option<&str>) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn notes_merge(&self, _reference: &str) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn notes_prune(&self, _dry_run: bool) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn notes_merge_finish(&self, _abort: bool) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
}

impl TagOps for FakeService {
    fn list_tags(&self) -> Result<Vec<String>, GitError> {
        Ok(vec!["v2.0".into(), "v1.0".into()])
    }
    fn create_tag(&self, options: &wagit_domain::service::TagOptions<'_>) -> Result<(), GitError> {
        self.record(Call::CreateTag {
            name: options.name.to_string(),
            rev: options.rev.to_string(),
            force: options.force,
        });
        Ok(())
    }
    fn delete_tags(&self, names: &[String]) -> Result<(), GitError> {
        self.record(Call::DeleteTags(names.to_vec()));
        Ok(())
    }
}

impl ConfigOps for FakeService {
    fn config_bool_global(&self, _key: &str) -> Option<String> {
        None
    }
    fn config_get_all(&self, _key: &str) -> Vec<String> {
        Vec::new()
    }
    fn config_unset_value(&self, key: &str, value: &str) -> Result<(), GitError> {
        self.record(Call::ConfigUnsetValue {
            key: key.to_string(),
            value: value.to_string(),
        });
        Ok(())
    }
    fn config_set_all(&self, key: &str, values: &[String]) -> Result<(), GitError> {
        self.record(Call::ConfigSetAll {
            key: key.to_string(),
            values: values.to_vec(),
        });
        Ok(())
    }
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
    fn config_bool(&self, _key: &str) -> bool {
        false
    }
    fn fetch_refspecs(&self) -> Vec<(String, String, String)> {
        Vec::new()
    }
}

/// `>`'s rows are app-layer writes reached straight through the port; the
/// one thing with a decision in it - `magit-sparse-checkout--auto-enable` -
/// is exercised against a real repo in `wagit-git`, since whether a
/// checkout is sparse is a fact about git rather than a branch of an `if`.
impl SparseCheckoutOps for FakeService {
    fn sparse_checkout_init(&self) -> Result<(), GitError> {
        unimplemented!("sparse checkout is exercised against a real repository")
    }
    fn sparse_checkout_set(&self, _directories: &[String]) -> Result<(), GitError> {
        unimplemented!("sparse checkout is exercised against a real repository")
    }
    fn sparse_checkout_add(&self, _directories: &[String]) -> Result<(), GitError> {
        unimplemented!("sparse checkout is exercised against a real repository")
    }
    fn sparse_checkout_reapply(&self) -> Result<(), GitError> {
        unimplemented!("sparse checkout is exercised against a real repository")
    }
    fn sparse_checkout_disable(&self) -> Result<(), GitError> {
        unimplemented!("sparse checkout is exercised against a real repository")
    }
}

impl RepoLifecycleOps for FakeService {
    fn worktree_root(&self) -> String {
        "/fake/worktree".to_string()
    }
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
    fn rev_branch(&self, _rev: &str) -> Option<String> {
        None
    }
    fn remote_tracking_refs(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn delete_ref(&self, refname: &str) -> Result<(), GitError> {
        self.record(Call::DeleteRef(refname.to_string()));
        Ok(())
    }
    fn update_ref(
        &self,
        refname: &str,
        new: &str,
        reason: &str,
        old: Option<&str>,
    ) -> Result<(), GitError> {
        self.record(Call::UpdateRef {
            refname: refname.to_string(),
            new: new.to_string(),
            reason: reason.to_string(),
            old: old.map(str::to_string),
        });
        Ok(())
    }
    fn rev_equal(&self, _a: &str, _b: &str) -> bool {
        unreachable!("not exercised by the domain tests")
    }
    fn merges_since(&self, _since: &str) -> bool {
        unreachable!("not exercised by the domain tests")
    }
    fn merge_base(&self, _a: &str, _b: &str) -> Result<String, GitError> {
        unimplemented!("merge-base is exercised against a real repository")
    }
    fn list_refnames(&self) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn head_pseudo_refs(&self) -> Vec<String> {
        Vec::new()
    }
    fn special_refnames(&self) -> Vec<String> {
        Vec::new()
    }
    fn rev_subject(&self, _rev: &str) -> Option<String> {
        None
    }
    fn rev_abbrev(&self, _rev: &str) -> Option<String> {
        None
    }
    fn rev_verify(&self, _rev: &str) -> bool {
        false
    }
    fn abbrev_ref(&self, _rev: &str) -> Option<String> {
        None
    }
    fn ref_fullname(&self, _rev: &str) -> Option<String> {
        None
    }
    fn is_ancestor(&self, _ancestor: &str, _descendant: &str) -> bool {
        false
    }
    fn rev_parse(&self, _rev: &str) -> Result<String, GitError> {
        Ok("0000000".to_string())
    }
    fn list_refs(
        &self,
        _focus: &str,
        _counts: wagit_domain::types::RefCounts,
        _args: &wagit_domain::types::RefArgs,
        _margin: bool,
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
        unimplemented!("this fake does not drive bisect; see bisect_sequencing.rs")
    }
    fn bisect_run(&self, _cmdline: &str) -> Result<(), GitError> {
        unimplemented!("this fake does not drive bisect; see bisect_sequencing.rs")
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
    fn untracked_files(&self, _directory: &str) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn untracked_directories(&self, _directory: &str) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn list_directories(&self) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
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
    fn mergetool_tools(&self) -> Result<Vec<String>, GitError> {
        Ok(Vec::new())
    }
    fn shortlog(
        &self,
        _args: &wagit_domain::types::ShortlogArgs,
        _range: &str,
    ) -> Result<String, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unmerged_files(&self) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn mergetool(&self, _file: &str, _tool: Option<&str>) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn open_in_editor(&self, _path: &str, _line: Option<u32>) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn launch_detached(&self, _program: &str, _args: &[&str]) -> Result<(), GitError> {
        unreachable!("`!`'s Launch rows are an app-layer spawn, not a domain use case")
    }
    fn current_tag(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn process_log(&self) -> Vec<wagit_domain::types::ProcessEntry> {
        Vec::new()
    }
    fn run_git_command(&self, line: &str) -> Result<(), GitError> {
        self.record(Call::RunGitCommand(line.to_string()));
        Ok(())
    }
    fn run_shell_command(&self, _line: &str) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
}

impl wagit_domain::service::WipOps for FakeService {
    fn wip_head_ref(&self) -> Option<String> {
        unreachable!("not exercised by the domain tests")
    }
    fn index_tree(&self) -> Result<String, GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn worktree_tree(&self, _parent: &str) -> Result<String, GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn commit_tree(
        &self,
        _message: &str,
        _tree: &str,
        _parents: &[&str],
    ) -> Result<String, GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn update_wip_ref(&self, _refname: &str, _rev: &str, _message: &str) -> Result<(), GitError> {
        unreachable!("not exercised by the domain tests")
    }
    fn trees_differ(&self, _a: &str, _b: &str) -> bool {
        unreachable!("not exercised by the domain tests")
    }
}
