//! The push/stash/branch use cases' decisions, with no git involved. What
//! git does with the resulting invocation is covered against a real
//! repository in `wagit-git/tests/`.

mod fake;

use fake::{Call, Recorder};
use wagit_domain::branch::{checkout_candidates, do_checkout, do_create_and_checkout};
use wagit_domain::push::{Switches, push, push_to, set_upstream};
use wagit_domain::service::{
    BranchOps, MergeOps, MergeOptions, PushOptions, PushTarget, StashOps, StashOptions, SyncOps,
    TagOps,
};
use wagit_domain::stash::{self, Switches as StashSwitches};

/// Everything here except the one trait-object smoke test below, which
/// needs a type satisfying the *whole* `GitService` supertrait - `fake`'s
/// own full `FakeService` is kept around for exactly that, see its doc
/// comment.
#[derive(Default)]
struct FakeService(Recorder);

impl FakeService {
    fn calls(&self) -> Vec<Call> {
        self.0.calls()
    }

    fn only_call(&self) -> Call {
        self.0.only_call()
    }
}

impl SyncOps for FakeService {
    fn push(&self, o: &PushOptions) -> Result<(), wagit_domain::GitError> {
        let target = match o.target {
            PushTarget::Configured => "configured".to_string(),
            PushTarget::SetUpstream => "set-upstream".to_string(),
            PushTarget::Explicit(t) => format!("explicit:{t}"),
            PushTarget::Tag { tag, remote } => format!("tag:{tag}->{remote}"),
        };
        self.0.record(Call::Push {
            force_with_lease: o.force_with_lease,
            no_verify: o.no_verify,
            target,
        });
        Ok(())
    }

    fn fetch(
        &self,
        _o: &wagit_domain::service::FetchOptions,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }

    fn pull(&self, _o: &wagit_domain::service::PullOptions) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl BranchOps for FakeService {
    fn checkout(&self, target: &str) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::Checkout(target.to_string()));
        Ok(())
    }
    fn checkout_file(&self, _rev: &str, _file: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn revision_files(&self, _rev: &str) -> Result<Vec<String>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn create_branch_and_checkout(
        &self,
        name: &str,
        start_point: Option<&str>,
    ) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::CreateBranch {
            name: name.to_string(),
            start_point: start_point.map(str::to_string),
        });
        Ok(())
    }
    fn list_branches_by_recency(&self) -> Result<Vec<String>, wagit_domain::GitError> {
        Ok(vec!["main".to_string(), "feature".to_string()])
    }
    fn list_local_branches(&self) -> Result<Vec<String>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_branch(&self, _name: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rename_branch(&self, _from: &str, _to: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn set_branch_ref(&self, branch: &str, to: &str) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::SetBranchRef {
            branch: branch.to_string(),
            to: to.to_string(),
        });
        Ok(())
    }
    fn set_upstream(
        &self,
        _branch: &str,
        _upstream: Option<&str>,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn current_branch(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
}

impl StashOps for FakeService {
    fn list_stashes(&self) -> Result<Vec<wagit_domain::types::Stash>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn stash_diff(
        &self,
        _index: u32,
        _args: &wagit_domain::types::DiffArgs,
    ) -> Result<wagit_domain::types::StashDiff, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn stash_push(&self, o: &StashOptions) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::StashPush {
            message: o.message.map(str::to_string),
            include_untracked: o.include_untracked,
            all: o.all,
            keep_index: o.keep_index,
        });
        Ok(())
    }
    fn stash_apply(&self, index: u32) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::StashApply(index));
        Ok(())
    }
    fn stash_pop(&self, index: u32) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::StashPop(index));
        Ok(())
    }
    fn stash_drop(&self, index: u32) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::StashDrop(index));
        Ok(())
    }
    fn stash_branch(&self, _index: u32, _name: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn stash_patch_filename(&self, _index: u32) -> Result<String, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl TagOps for FakeService {
    fn list_tags(&self) -> Result<Vec<String>, wagit_domain::GitError> {
        Ok(vec!["v2.0".into(), "v1.0".into()])
    }
    fn create_tag(
        &self,
        _name: &str,
        _rev: &str,
        _force: bool,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_tag(&self, _name: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl MergeOps for FakeService {
    fn merge(&self, _o: &MergeOptions) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn merge_abort(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn reset(
        &self,
        mode: wagit_domain::service::ResetMode,
        target: &str,
    ) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::Reset {
            mode: format!("{mode:?}"),
            target: target.to_string(),
        });
        Ok(())
    }
    fn resolve_conflict(
        &self,
        _path: &str,
        _how: wagit_domain::service::ConflictResolution,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn keep_conflict_side(
        &self,
        _path: &str,
        _line: u32,
        _keep: wagit_domain::merge::Keep,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn merge_in_progress(&self) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn merge_state(
        &self,
    ) -> Result<Option<wagit_domain::types::MergeState>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
}

#[test]
fn plain_push_asks_for_the_configured_target() {
    let service = FakeService::default();
    push(&service, Switches::default()).expect("push");
    assert_eq!(
        service.only_call(),
        Call::Push {
            force_with_lease: false,
            no_verify: false,
            target: "configured".to_string()
        }
    );
}

/// The domain names *intent* (`SetUpstream`), never argv - turning that
/// into `-u origin HEAD` is wagit-git's job. A regression here would
/// show up as the domain reaching into CLI syntax.
#[test]
fn set_upstream_is_expressed_as_intent_not_as_flags() {
    let service = FakeService::default();
    set_upstream(&service, Switches::default()).expect("set_upstream");
    let Call::Push { target, .. } = service.only_call() else {
        panic!("expected a push call")
    };
    assert_eq!(target, "set-upstream");
}

#[test]
fn push_to_carries_the_typed_text_through_untouched() {
    let service = FakeService::default();
    push_to(&service, "origin my-branch", Switches::default()).expect("push_to");
    let Call::Push { target, .. } = service.only_call() else {
        panic!("expected a push call")
    };
    assert_eq!(
        target, "explicit:origin my-branch",
        "splitting into remote/refspec is infra's job, not the domain's"
    );
}

#[test]
fn push_switches_are_forwarded() {
    let service = FakeService::default();
    push(
        &service,
        Switches {
            force_with_lease: true,
            no_verify: true,
            ..Default::default()
        },
    )
    .expect("push");
    let Call::Push {
        force_with_lease,
        no_verify,
        ..
    } = service.only_call()
    else {
        panic!("expected a push call")
    };
    assert!(force_with_lease && no_verify);
}

#[test]
fn checkout_passes_the_target_through() {
    let service = FakeService::default();
    do_checkout(&service, "feature").expect("checkout");
    assert_eq!(service.only_call(), Call::Checkout("feature".to_string()));
}

#[test]
fn creating_a_branch_starts_from_head() {
    let service = FakeService::default();
    do_create_and_checkout(&service, "new-thing").expect("create");
    assert_eq!(
        service.only_call(),
        Call::CreateBranch {
            name: "new-thing".to_string(),
            start_point: None
        },
        "wagit always branches from HEAD; an explicit start point is not exposed yet"
    );
}

#[test]
fn checkout_candidates_come_from_the_service() {
    let service = FakeService::default();
    assert_eq!(
        checkout_candidates(&service),
        vec!["main".to_string(), "feature".to_string()]
    );
}

#[test]
fn the_stash_actions_pass_their_index_straight_through() {
    let service = FakeService::default();
    stash::apply(&service, 2).expect("apply");
    assert_eq!(service.only_call(), Call::StashApply(2));

    let service = FakeService::default();
    stash::pop(&service, 0).expect("pop");
    assert_eq!(service.only_call(), Call::StashPop(0));

    let service = FakeService::default();
    stash::drop(&service, 1).expect("drop");
    assert_eq!(service.only_call(), Call::StashDrop(1));
}

/// The port is object-safe and usable behind a `Box`, which is how the
/// composition root hands the real adapter to `App`.
#[test]
fn the_port_works_through_a_trait_object() {
    // The narrow `FakeService` above only satisfies the five ports this
    // file's other tests need - proving the *whole* port is still one
    // object-safe `dyn GitService` needs `fake`'s own full implementation.
    let service: Box<dyn wagit_domain::service::GitService> =
        Box::new(fake::FakeService::default());
    wagit_domain::stash::apply(service.as_ref(), 0).expect("apply through a trait object");
}

#[test]
fn stashing_sends_the_message_and_leaves_the_index_alone() {
    let service = FakeService::default();
    stash::push(&service, StashSwitches::default(), "wip").expect("stash");
    assert_eq!(
        service.only_call(),
        Call::StashPush {
            message: Some("wip".into()),
            include_untracked: false,
            all: false,
            keep_index: false
        }
    );
}

#[test]
fn stash_switches_are_forwarded() {
    let service = FakeService::default();
    stash::push(
        &service,
        StashSwitches {
            include_untracked: true,
            all: true,
        },
        "wip",
    )
    .expect("stash");
    let Call::StashPush {
        include_untracked,
        all,
        ..
    } = service.only_call()
    else {
        panic!("expected a stash push")
    };
    assert!(include_untracked && all);
}

#[test]
fn keeping_the_index_is_a_flag_on_the_same_operation() {
    let service = FakeService::default();
    stash::push_keeping_index(&service, StashSwitches::default(), "wip").expect("stash");
    let Call::StashPush { keep_index, .. } = service.only_call() else {
        panic!("expected a stash push")
    };
    assert!(keep_index, "`x` stashes but leaves staged content staged");
}

/// Magit's Snapshot column records a stash *without* disturbing the working
/// tree, which is a stash immediately followed by re-applying it. The order
/// matters: applying before stashing would be a no-op, and the apply has to
/// target the stash just created.
#[test]
fn a_snapshot_stashes_then_puts_everything_back() {
    let service = FakeService::default();
    stash::snapshot(&service, StashSwitches::default(), "snap").expect("snapshot");

    let calls = service.calls();
    assert_eq!(calls.len(), 2, "snapshot is stash-then-restore: {calls:#?}");
    assert!(
        matches!(&calls[0], Call::StashPush { message, .. } if message.as_deref() == Some("snap"))
    );
    assert_eq!(
        calls[1],
        Call::StashApply(0),
        "restores the stash it just created, which is always stash@{{0}}"
    );
}

/// Magit's `magit-push-tag` reads a tag and then a remote, and the domain
/// keeps them as two named things rather than pre-joining them into argv.
#[test]
fn pushing_one_tag_names_the_tag_and_the_remote_separately() {
    let service = FakeService::default();
    wagit_domain::push::push_tag(&service, "v1.0", "origin", Switches::default())
        .expect("push_tag");
    let Call::Push { target, .. } = service.only_call() else {
        panic!("expected a push call")
    };
    assert_eq!(target, "tag:v1.0->origin");
}

/// `magit-branch-reset` on the branch you are standing on cannot just move
/// the ref - the index and worktree would still hold the old commit - so
/// magit resets hard instead.
#[test]
fn resetting_the_checked_out_branch_resets_hard() {
    let service = FakeService::default();
    wagit_domain::branch::reset(&service, "main", "origin/main", "main").expect("reset");
    assert_eq!(
        service.only_call(),
        Call::Reset {
            mode: "Hard".to_string(),
            target: "origin/main".to_string()
        }
    );
}

/// Any other branch is only a ref to move, and the worktree is left alone.
#[test]
fn resetting_another_branch_moves_its_ref() {
    let service = FakeService::default();
    wagit_domain::branch::reset(&service, "feature", "origin/main", "main").expect("reset");
    assert_eq!(
        service.only_call(),
        Call::SetBranchRef {
            branch: "feature".to_string(),
            to: "origin/main".to_string()
        }
    );
}

#[test]
fn tag_candidates_come_from_the_service() {
    let service = FakeService::default();
    assert_eq!(
        wagit_domain::push::tag_candidates(&service),
        vec!["v2.0".to_string(), "v1.0".to_string()]
    );
}
