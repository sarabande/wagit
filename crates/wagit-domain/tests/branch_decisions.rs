//! The two use cases that move or walk a branch and had no test of their
//! own: `cherry::cherry_move` and `branch::previous_branch`.
//!
//! Both were exercised only through `wagit-app` against real git, where
//! their decisions are invisible - the order the calls go out in, the
//! compare-and-swap on the ref move, and that the replay rebase takes none
//! of the popup's arguments all leave the same repository behind whichever
//! way they go. This is `merge_decisions.rs`'s job for the cherry rows.

mod fake;

use std::cell::RefCell;

use fake::{Call, RecordedRebase, Recorder};
use wagit_domain::GitError;
use wagit_domain::branch::previous_branch_within;
use wagit_domain::cherry::{Move, cherry_move};
use wagit_domain::service::{
    BranchOps, CherryPickOptions, RebaseOps, RebaseOptions, RefsOps, RevertOptions, SequencerOps,
};
use wagit_domain::types::{CherryCommit, CherryListing, RefArgs, RefCounts, RefListing};

#[derive(Default)]
struct FakeService {
    recorder: Recorder,
    /// `magit-get-current-branch`.
    current: Option<String>,
    /// What each revision resolves to, `rev_parse`'s whole answer. A
    /// revision that is absent fails, which is how a `@{-N}` past the end
    /// of the reflog behaves.
    revs: Vec<(String, String)>,
    /// `magit-rev-branch`: the local branch a *commit* is the tip of.
    branch_of: Vec<(String, String)>,
    /// `magit-list-local-branches`, which decides whether the destination
    /// has to be created.
    local: Vec<String>,
    /// `magit-ref-fullname`. `None` for anything absent, which is what a
    /// bare sha answers.
    fullnames: Vec<(String, String)>,
    /// Which revisions are ancestors of which - only `cherry_move`'s
    /// callers into `rev_equal` need more than this.
    ancestors: Vec<(String, String)>,
    /// How many times the walk's deadline has been consulted, so a test
    /// can expire it after a known number of steps.
    checks: RefCell<usize>,
}

fn lookup<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn pairs(entries: &[(&str, &str)]) -> Vec<(String, String)> {
    entries
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

impl BranchOps for FakeService {
    fn edit_branch_description(&self, _branch: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn current_branch(&self) -> Option<String> {
        self.current.clone()
    }
    fn list_local_branches(&self) -> Result<Vec<String>, GitError> {
        Ok(self.local.clone())
    }
    fn create_branch(&self, name: &str, start_point: &str) -> Result<(), GitError> {
        self.recorder.record(Call::CreateBranch {
            name: name.to_string(),
            start_point: Some(start_point.to_string()),
        });
        Ok(())
    }
    fn checkout(&self, target: &str) -> Result<(), GitError> {
        self.recorder.record(Call::Checkout(target.to_string()));
        Ok(())
    }
    fn checkout_file(&self, _rev: &str, _file: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn revision_files(&self, _rev: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn create_branch_and_checkout(
        &self,
        _name: &str,
        _start_point: Option<&str>,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn list_branches_by_recency(&self) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn containing_branches(&self, _rev: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn list_remote_branches(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_branches(&self, _names: &[&str], _force: bool) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rename_branch(&self, _from: &str, _to: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn set_branch_ref(&self, _branch: &str, _to: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn set_upstream(&self, _branch: &str, _upstream: Option<&str>) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn branch_upstreams(&self) -> Result<Vec<(String, Option<String>)>, GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl RefsOps for FakeService {
    fn rev_parse(&self, rev: &str) -> Result<String, GitError> {
        lookup(&self.revs, rev)
            .map(str::to_string)
            .ok_or_else(|| GitError::Command(format!("ambiguous argument '{rev}'")))
    }
    fn rev_branch(&self, rev: &str) -> Option<String> {
        lookup(&self.branch_of, rev).map(str::to_string)
    }
    fn ref_fullname(&self, rev: &str) -> Option<String> {
        lookup(&self.fullnames, rev).map(str::to_string)
    }
    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> bool {
        self.ancestors
            .iter()
            .any(|(a, d)| a == ancestor && d == descendant)
    }
    fn update_ref(
        &self,
        refname: &str,
        new: &str,
        reason: &str,
        old: Option<&str>,
    ) -> Result<(), GitError> {
        self.recorder.record(Call::UpdateRef {
            refname: refname.to_string(),
            new: new.to_string(),
            reason: reason.to_string(),
            old: old.map(str::to_string),
        });
        Ok(())
    }
    fn list_refnames(&self) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn remote_tracking_refs(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_ref(&self, _refname: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn head_pseudo_refs(&self) -> Vec<String> {
        unreachable!("not exercised by this test file")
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
        unreachable!("not exercised by this test file")
    }
    fn abbrev_ref(&self, _rev: &str) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rev_equal(&self, _a: &str, _b: &str) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn merges_since(&self, _since: &str) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn merge_base(&self, _a: &str, _b: &str) -> Result<String, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn list_refs(
        &self,
        _focus: &str,
        _counts: RefCounts,
        _args: &RefArgs,
        _margin: bool,
    ) -> Result<RefListing, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn cherries(&self, _focus: &str, _reference: &str) -> Result<Vec<CherryCommit>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn cherry_listing(&self, _head: &str, _upstream: &str) -> Result<CherryListing, GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl SequencerOps for FakeService {
    fn cherry_pick(&self, options: &CherryPickOptions) -> Result<(), GitError> {
        self.recorder.record(Call::CherryPick {
            commits: options.commits.iter().map(|c| (*c).to_string()).collect(),
            ff: options.ff,
            reference: options.reference,
            no_commit: options.no_commit,
        });
        Ok(())
    }
    fn sequencer_in_progress(&self) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn revert(&self, _options: &RevertOptions) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn sequencer_continue(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn sequencer_skip(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn sequencer_abort(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl RebaseOps for FakeService {
    fn rebase_subset(
        &self,
        newbase: &str,
        start: &str,
        options: &RebaseOptions,
    ) -> Result<(), GitError> {
        self.recorder.record(Call::RebaseSubset {
            newbase: newbase.to_string(),
            start: start.to_string(),
            options: RecordedRebase::of(options),
        });
        Ok(())
    }
    fn rebase_autosquash(&self, _target: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_in_progress(&self) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn rebase(&self, _options: &RebaseOptions) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_continue(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_merge_orig_head(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_head_name(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_skip(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_abort(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_interactive(
        &self,
        _base: &wagit_domain::rebase::Base,
        _options: &RebaseOptions,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_todo(
        &self,
        _base: &wagit_domain::rebase::Base,
        _action: wagit_domain::rebase::TodoAction,
        _commit: &str,
        _options: &RebaseOptions,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_edit_todo(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl FakeService {
    /// A repository standing on `main`, with the reflog and the branches a
    /// test names.
    fn on_main() -> Self {
        FakeService {
            current: Some("main".to_string()),
            ..Default::default()
        }
    }

    fn with_reflog(mut self, entries: &[(&str, &str)]) -> Self {
        self.revs = pairs(entries);
        self
    }

    fn with_branch_tips(mut self, entries: &[(&str, &str)]) -> Self {
        self.branch_of = pairs(entries);
        self
    }

    /// A deadline that expires after `steps` consultations - the walk's
    /// wall clock made countable.
    fn expires_after(&self, steps: usize) -> impl FnMut() -> bool + '_ {
        move || {
            let mut checks = self.checks.borrow_mut();
            *checks += 1;
            *checks > steps
        }
    }

    fn never_expires(&self) -> impl FnMut() -> bool {
        || false
    }
}

// -- `magit-get-previous-branch` ------------------------------------------

#[test]
fn the_walk_stops_at_the_first_reflog_entry_naming_another_branch() {
    let service = FakeService::on_main()
        .with_reflog(&[("@{-1}", "c1"), ("@{-2}", "c2")])
        .with_branch_tips(&[("c1", "topic"), ("c2", "older")]);

    let previous = previous_branch_within(&service, service.never_expires());

    assert_eq!(previous.as_deref(), Some("topic"));
}

/// `magit-rev-branch` is applied to the resolved *commit*, so an entry can
/// resolve and still contribute nothing when no branch is at that commit.
#[test]
fn a_commit_that_is_no_branchs_tip_is_walked_past() {
    let service = FakeService::on_main()
        .with_reflog(&[("@{-1}", "c1"), ("@{-2}", "c2")])
        .with_branch_tips(&[("c2", "topic")]);

    let previous = previous_branch_within(&service, service.never_expires());

    assert_eq!(previous.as_deref(), Some("topic"));
}

/// magit's `(equal prev current)` arm: checking a branch out twice in a row
/// leaves it in the reflog twice, and it is never its own previous branch.
#[test]
fn the_branch_already_checked_out_is_walked_past() {
    let service = FakeService::on_main()
        .with_reflog(&[("@{-1}", "c1"), ("@{-2}", "c2")])
        .with_branch_tips(&[("c1", "main"), ("c2", "topic")]);

    let previous = previous_branch_within(&service, service.never_expires());

    assert_eq!(previous.as_deref(), Some("topic"));
}

/// **The reading that looks natural and is wrong.** Once the branch an
/// entry names is gone, `@{-N}` does not resolve at all, magit's `cond`
/// falls through and the `while` exits - so the walk *ends* there rather
/// than skipping to `@{-2}`. Nothing further back is ever reached, which is
/// what the `older` branch here would prove if it were.
#[test]
fn a_deleted_previous_branch_ends_the_walk_rather_than_being_skipped() {
    let service = FakeService::on_main()
        .with_reflog(&[("@{-2}", "c2")])
        .with_branch_tips(&[("c2", "older")]);

    let previous = previous_branch_within(&service, service.never_expires());

    assert_eq!(previous, None);
}

/// `magit-get-previous-branch-timeout`. The reflog here *does* hold an
/// answer, four steps back - a walk that ran to the end would find
/// `topic`, and the deadline is the only thing that stops it.
#[test]
fn the_deadline_ends_the_walk_with_nothing_to_show() {
    let service = FakeService::on_main()
        .with_reflog(&[
            ("@{-1}", "c1"),
            ("@{-2}", "c2"),
            ("@{-3}", "c3"),
            ("@{-4}", "c4"),
        ])
        .with_branch_tips(&[("c4", "topic")]);

    let expired = previous_branch_within(&service, service.expires_after(2));
    let complete = previous_branch_within(&service, service.never_expires());

    assert_eq!(expired, None);
    assert_eq!(complete.as_deref(), Some("topic"));
}

// -- `magit--cherry-move` -------------------------------------------------

impl FakeService {
    fn with_local_branches(mut self, names: &[&str]) -> Self {
        self.local = names.iter().map(|n| n.to_string()).collect();
        self
    }

    fn with_fullnames(mut self, entries: &[(&str, &str)]) -> Self {
        self.fullnames = pairs(entries);
        self
    }
}

/// `A A`'s own arguments, so a test can tell the pick apart from the moves
/// around it.
fn picking<'a>(commits: &'a [&'a str]) -> CherryPickOptions<'a> {
    CherryPickOptions {
        commits,
        ff: true,
        reference: false,
        no_commit: false,
        edit: false,
        mainline: None,
        strategy: None,
    }
}

fn picked(commit: &str) -> Call {
    Call::CherryPick {
        commits: vec![commit.to_string()],
        ff: true,
        reference: false,
        no_commit: false,
    }
}

/// **The order, and the compare-and-swap.** Magit creates the destination,
/// checks it out, picks, and only then walks the source back - and it
/// passes the old tip to `update-ref` because it is moving a branch it is
/// no longer standing on, after a command that may have taken time. Both
/// are invisible from a repository afterwards: the same commits end up in
/// the same places whichever order they went in, and a `update-ref` with
/// no `old` succeeds just as well when nothing raced it.
#[test]
fn a_move_to_a_new_branch_creates_checks_out_picks_and_then_walks_the_source_back() {
    let service = FakeService::on_main()
        .with_reflog(&[("c9", "s9"), ("main", "s9")])
        .with_fullnames(&[("main", "refs/heads/main")]);
    let mv = Move {
        src: Some("main"),
        dst: "topic",
        start_point: None,
        checkout_dst: false,
    };

    cherry_move(&service, &mv, &picking(&["c9"])).expect("moved");

    assert_eq!(
        service.recorder.calls(),
        vec![
            Call::CreateBranch {
                name: "topic".to_string(),
                start_point: Some("HEAD".to_string()),
            },
            Call::Checkout("topic".to_string()),
            picked("c9"),
            Call::UpdateRef {
                refname: "refs/heads/main".to_string(),
                new: "c9^".to_string(),
                reason: "reset: moving to c9^".to_string(),
                old: Some("c9".to_string()),
            },
            Call::Checkout("main".to_string()),
        ]
    );
}

/// A destination that is already a branch is checked out, not created.
#[test]
fn an_existing_destination_is_not_created() {
    let service = FakeService::on_main()
        .with_local_branches(&["topic"])
        .with_reflog(&[("c9", "s9"), ("main", "s9")])
        .with_fullnames(&[("main", "refs/heads/main")]);
    let mv = Move {
        src: Some("main"),
        dst: "topic",
        start_point: None,
        checkout_dst: true,
    };

    cherry_move(&service, &mv, &picking(&["c9"])).expect("moved");

    assert!(
        !service
            .recorder
            .calls()
            .iter()
            .any(|call| matches!(call, Call::CreateBranch { .. })),
        "{:#?}",
        service.recorder.calls()
    );
}

/// **The replay takes none of the popup's arguments**, because
/// `(magit-run-git-sequencer "rebase" "-i" keep)` passes `args` nowhere.
/// Every field of `cherry::REPLAY` was free to change unnoticed until the
/// fake could see them: a repository ends up the same shape whether or not
/// the replay carried `--autostash`.
#[test]
fn a_commit_below_the_source_tip_is_replayed_over_with_no_arguments_at_all() {
    let service = FakeService::on_main()
        .with_local_branches(&["topic"])
        .with_reflog(&[("c9", "s9"), ("main", "sA")])
        .with_fullnames(&[("main", "refs/heads/main")]);
    let mv = Move {
        src: Some("main"),
        dst: "topic",
        start_point: None,
        checkout_dst: true,
    };

    cherry_move(&service, &mv, &picking(&["c9"])).expect("moved");

    assert_eq!(
        service.recorder.calls(),
        vec![
            Call::Checkout("topic".to_string()),
            picked("c9"),
            Call::Checkout("main".to_string()),
            Call::RebaseSubset {
                newbase: "c9^".to_string(),
                start: "c9".to_string(),
                options: RecordedRebase::default(),
            },
            Call::Checkout("topic".to_string()),
        ]
    );
}

/// Donate takes ALLOW-DETACHED, so its `src` can be a bare sha that names
/// no ref. Magit hands the resulting nil to `update-ref` and issues a
/// malformed command; there is nothing to move anyway, since checking the
/// destination out already ended the detached HEAD. So the removal is
/// skipped rather than reproduced.
#[test]
fn a_source_that_names_no_ref_is_left_where_it_is() {
    let service = FakeService::on_main()
        .with_local_branches(&["topic"])
        .with_reflog(&[("c9", "s9"), ("s9", "s9")]);
    let mv = Move {
        src: Some("s9"),
        dst: "topic",
        start_point: None,
        checkout_dst: true,
    };

    cherry_move(&service, &mv, &picking(&["c9"])).expect("moved");

    assert_eq!(
        service.recorder.calls(),
        vec![Call::Checkout("topic".to_string()), picked("c9")]
    );
}
