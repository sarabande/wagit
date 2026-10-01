//! The push/stash/branch use cases' decisions, with no git involved. What
//! git does with the resulting invocation is covered against a real
//! repository in `wagit-git/tests/`.

mod fake;

use fake::{Call, Recorder};
use wagit_domain::branch::{checkout_candidates, create_and_checkout, do_checkout};
use wagit_domain::push::{Switches, push, push_matching, push_refspecs, push_to, set_upstream};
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
            PushTarget::Matching { remote } => format!("matching:{remote}"),
            PushTarget::Refspecs { remote, refspecs } => {
                format!("refspecs:{remote}:{}", refspecs.join(","))
            }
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
    fn edit_branch_description(&self, _branch: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn containing_branches(&self, _rev: &str) -> Result<Vec<String>, wagit_domain::GitError> {
        Ok(Vec::new())
    }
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
    fn create_branch(&self, _name: &str, _start_point: &str) -> Result<(), wagit_domain::GitError> {
        Ok(())
    }
    fn list_remote_branches(&self, _remote: &str) -> Result<Vec<String>, wagit_domain::GitError> {
        Ok(Vec::new())
    }
    fn list_local_branches(&self) -> Result<Vec<String>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_branches(&self, _names: &[&str], _force: bool) -> Result<(), wagit_domain::GitError> {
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
    fn branch_upstreams(&self) -> Result<Vec<(String, Option<String>)>, wagit_domain::GitError> {
        Ok(Vec::new())
    }
    fn current_branch(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
}

impl StashOps for FakeService {
    fn stash_create(
        &self,
        _message: &str,
        _index: bool,
        _worktree: bool,
        _untracked: wagit_domain::service::Untracked,
    ) -> Result<String, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn stash_store(&self, _message: &str, _rev: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn stash_summary(&self) -> Result<String, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn checkout_worktree_from_index(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn clean_untracked(&self, _ignored: bool) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn discard_staged_changes(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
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
    fn stash_branch(&self, index: u32, name: &str) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::StashBranch {
            index,
            name: name.to_string(),
        });
        Ok(())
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
        _options: &wagit_domain::service::TagOptions<'_>,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_tags(&self, _names: &[String]) -> Result<(), wagit_domain::GitError> {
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
    fn merge_preview(
        &self,
        _head: &str,
        _rev: &str,
    ) -> Result<Vec<wagit_domain::types::MergePreviewFile>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn reset_worktree(&self, _target: &str) -> Result<(), wagit_domain::GitError> {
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

/// `-F`/`-n` are plain flags: the popup's switch state reaches the argv,
/// and neither is the same thing as `-f` `--force-with-lease` beside it.
#[test]
fn force_and_dry_run_ride_along_as_their_own_flags() {
    let service = FakeService::default();

    push(
        &service,
        Switches {
            force: true,
            dry_run: true,
            ..Default::default()
        },
    )
    .unwrap();

    assert_eq!(
        service.calls(),
        vec![Call::Push {
            force_with_lease: false,
            no_verify: false,
            target: "configured".into(),
        }],
        "force-with-lease stays off - `-F` is not `-f`"
    );
}

/// `m` pushes the bare `:` refspec to one remote; `r` pushes the refspecs
/// as read, already split on `crm-separator`.
#[test]
fn matching_and_refspec_pushes_name_their_targets() {
    let service = FakeService::default();

    push_matching(&service, "origin", Switches::default()).unwrap();
    push_refspecs(
        &service,
        "origin",
        &["HEAD:main".to_string(), "side".to_string()],
        Switches::default(),
    )
    .unwrap();

    let targets: Vec<String> = service
        .calls()
        .into_iter()
        .map(|c| match c {
            Call::Push { target, .. } => target,
            other => panic!("expected pushes, got {other:?}"),
        })
        .collect();
    assert_eq!(
        targets,
        vec!["matching:origin", "refspecs:origin:HEAD:main,side"]
    );
}

/// `magit-branch-and-checkout` routes a `stash@{N}` starting point through
/// `git stash branch`, matched against `"^stash@{[0-9]+}$"` - **anchored at
/// both ends**, so a branch merely named like a stash is not mistaken for
/// one. Everything else is an ordinary `checkout -b`.
#[test]
fn only_an_exactly_shaped_stash_ref_routes_to_git_stash_branch() {
    let stash_like = ["stash@{0}", "stash@{12}"];
    for start in stash_like {
        let service = FakeService::default();
        create_and_checkout(&service, "resumed", start).unwrap();
        let index: u32 = start
            .trim_start_matches("stash@{")
            .trim_end_matches('}')
            .parse()
            .unwrap();
        assert_eq!(
            service.calls(),
            vec![Call::StashBranch {
                index,
                name: "resumed".into()
            }],
            "{start} is a stash"
        );
    }

    // Each of these fails the pattern somewhere magit's anchors also
    // reject: no index, a non-numeric one, trailing or leading text.
    let not_stashes = [
        "stash",
        "stash@{}",
        "stash@{x}",
        "stash@{0}x",
        "xstash@{0}",
        "stash@{-1}",
        // The one that separates a real anchor from a trailing trim: the
        // regex ends at a single `}`, so a second one is no longer a match.
        "stash@{0}}",
    ];
    for start in not_stashes {
        let service = FakeService::default();
        create_and_checkout(&service, "resumed", start).unwrap();
        assert_eq!(
            service.calls(),
            vec![Call::CreateBranch {
                name: "resumed".into(),
                start_point: Some(start.into()),
            }],
            "{start} is an ordinary starting point"
        );
    }
}
