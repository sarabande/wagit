//! What the merge use cases decide. What git then does with a merge -
//! whether it conflicts, what abort restores - is in
//! `wagit-git/tests/merge_usecases.rs`.

mod fake;

use fake::{Call, Recorder};
use wagit_domain::GitError;
use wagit_domain::merge;
use wagit_domain::service::{
    BranchOps, CommitOps, CommitOptions, ConfigOps, ConflictResolution, MergeOps, MergeOptions,
    PushOptions, PushTarget, RefsOps, RemoteOps, SyncOps,
};

/// This file's own narrow fake, per the convention that `fake::FakeService`
/// - the full 129-method port - is reserved for the object-safety proof in
///   `push_and_branch_sequencing.rs`. Absorb needs five traits rather than
///   two, so the stubs below are the price of keeping that line.
///
/// `push_remote` is the one knob: `magit-get-push-branch` resolves a remote
/// from config and then *verifies* the tracking ref, and absorb's whole
/// first step turns on whether that succeeds - so both answers have to be
/// reachable here.
#[derive(Default)]
struct FakeService {
    recorder: Recorder,
    push_remote: Option<&'static str>,
    /// `remote.pushDefault` - `magit-get-push-remote`'s *fallback*, kept
    /// apart from the branch's own variable so that the fallback can be
    /// exercised on its own. Answering both from one field made dropping
    /// the `or_else` arm undetectable.
    push_default: Option<&'static str>,
    /// Whether `<remote>/<branch>` resolves. **Deliberately independent of
    /// `push_remote`**: `magit-get-push-branch`'s two halves are a config
    /// read and a `magit-rev-verify`, and they disagree in an ordinary
    /// case - a branch with `pushRemote` set that has never been pushed.
    /// Tying them together made the verify gate unfalsifiable.
    tracking_ref_exists: bool,
    /// `init.defaultBranch`, which `magit-main-branch` consults ahead of
    /// its own name list.
    default_branch: Option<&'static str>,
    local_branches: Option<&'static [&'static str]>,
}

impl FakeService {
    /// A push-remote whose tracking ref exists - absorb's pushing arm.
    fn with_push_remote(remote: &'static str) -> Self {
        FakeService {
            push_remote: Some(remote),
            tracking_ref_exists: true,
            ..FakeService::default()
        }
    }

    /// A push-remote configured for a branch that was never pushed, so the
    /// tracking ref does not resolve - `magit-get-push-branch` with VERIFY
    /// returns nil and absorb goes straight to the merge.
    fn with_unpushed_push_remote(remote: &'static str) -> Self {
        FakeService {
            push_remote: Some(remote),
            tracking_ref_exists: false,
            ..FakeService::default()
        }
    }

    /// Only `remote.pushDefault` set, with no branch-level variable -
    /// `magit-get-push-remote`'s second arm.
    fn with_push_default(remote: &'static str) -> Self {
        FakeService {
            push_default: Some(remote),
            tracking_ref_exists: true,
            ..FakeService::default()
        }
    }

    fn with_branches(default_branch: Option<&'static str>, local: &'static [&'static str]) -> Self {
        FakeService {
            default_branch,
            local_branches: Some(local),
            ..FakeService::default()
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.recorder.calls()
    }
}

/// The three traits absorb needs beyond merge, stubbed to the minimum each
/// use case actually reads.
impl ConfigOps for FakeService {
    fn config_bool_global(&self, _key: &str) -> Option<String> {
        None
    }
    fn config_get_all(&self, _key: &str) -> Vec<String> {
        unreachable!("not exercised by this test file")
    }
    fn config_unset_value(&self, _key: &str, _value: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn config_set_all(&self, _key: &str, _values: &[String]) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn config_string(&self, key: &str) -> Option<String> {
        match key {
            "init.defaultBranch" => self.default_branch.map(str::to_string),
            // `magit-get-push-remote` reads the branch's own variable and
            // falls back to `remote.pushDefault`; both answer the same
            // here, which is enough for absorb's arms.
            "remote.pushDefault" => self.push_default.map(str::to_string),
            k if k.starts_with("branch.") => self.push_remote.map(str::to_string),
            _ => None,
        }
    }
    fn config_set(&self, key: &str, value: Option<&str>, global: bool) -> Result<(), GitError> {
        self.recorder.record(Call::ConfigSet {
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
    /// The refspec an ordinary clone writes, for whichever remote is
    /// configured - what makes `magit-get-tracked` answer at all.
    fn fetch_refspecs(&self) -> Vec<(String, String, String)> {
        self.push_remote
            .into_iter()
            .chain(self.push_default)
            .map(|remote| {
                (
                    remote.to_string(),
                    "refs/heads/*".to_string(),
                    format!("refs/remotes/{remote}/*"),
                )
            })
            .collect()
    }
}

impl SyncOps for FakeService {
    fn push(&self, o: &PushOptions) -> Result<(), GitError> {
        let PushTarget::Refspecs { remote, refspecs } = o.target else {
            panic!("absorb pushes refspecs, nothing else");
        };
        self.recorder.record(Call::Push {
            force_with_lease: o.force_with_lease,
            no_verify: o.no_verify,
            target: format!("refspecs:{remote}:{}", refspecs.join(",")),
        });
        Ok(())
    }
    fn fetch(&self, _o: &wagit_domain::service::FetchOptions) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn pull(&self, _o: &wagit_domain::service::PullOptions) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl RefsOps for FakeService {
    fn rev_equal(&self, _a: &str, _b: &str) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn merges_since(&self, _since: &str) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn rev_branch(&self, _rev: &str) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn remote_tracking_refs(&self, _remote: &str) -> Result<Vec<String>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn update_ref(
        &self,
        _refname: &str,
        _new: &str,
        _reason: &str,
        _old: Option<&str>,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_ref(&self, _refname: &str) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    /// `magit-get-push-branch`'s VERIFY half, on its own knob.
    fn rev_verify(&self, _rev: &str) -> bool {
        self.tracking_ref_exists
    }
    fn abbrev_ref(&self, _rev: &str) -> Option<String> {
        None
    }
    /// A remote-looking name resolves to its `refs/remotes/` form only
    /// when the tracking ref exists - which is the same knob `rev_verify`
    /// reads, since both questions are about that ref being there.
    fn ref_fullname(&self, rev: &str) -> Option<String> {
        if rev.contains('/') {
            return self
                .tracking_ref_exists
                .then(|| format!("refs/remotes/{rev}"));
        }
        Some(format!("refs/heads/{rev}"))
    }
    fn is_ancestor(&self, _ancestor: &str, _descendant: &str) -> bool {
        false
    }
    fn rev_parse(&self, _rev: &str) -> Result<String, GitError> {
        Ok("cafebabe".to_string())
    }
    fn list_refnames(&self) -> Result<Vec<String>, GitError> {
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
    fn merge_base(&self, _a: &str, _b: &str) -> Result<String, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn list_refs(
        &self,
        _focus: &str,
        _counts: wagit_domain::types::RefCounts,
        _args: &wagit_domain::types::RefArgs,
        _margin: bool,
    ) -> Result<wagit_domain::types::RefListing, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn cherries(
        &self,
        _upstream: &str,
        _head: &str,
    ) -> Result<Vec<wagit_domain::types::CherryCommit>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn cherry_listing(
        &self,
        _upstream: &str,
        _head: &str,
    ) -> Result<wagit_domain::types::CherryListing, GitError> {
        unreachable!("not exercised by this test file")
    }
}

/// Only `list_remotes` is reached: `magit-split-branch-name` resolves the
/// target's remote against the configured list, which absorb's refspec now
/// goes through.
impl RemoteOps for FakeService {
    fn list_remotes(&self) -> Result<Vec<String>, GitError> {
        Ok(self
            .push_remote
            .into_iter()
            .chain(self.push_default)
            .map(str::to_string)
            .collect())
    }
    fn remote_refs(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn remote_tags(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn current_remote(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn add_remote(&self, _name: &str, _url: &str, _fetch: bool) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rename_remote(&self, _from: &str, _to: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn remove_remote(&self, _name: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn remote_head(&self, _remote: &str) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn set_remote_head_auto(&self, _remote: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn prune_remote(&self, _name: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl BranchOps for FakeService {
    fn edit_branch_description(&self, _branch: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn containing_branches(&self, _rev: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn checkout(&self, target: &str) -> Result<(), GitError> {
        self.recorder.record(Call::Checkout(target.to_string()));
        Ok(())
    }
    fn delete_branches(&self, names: &[&str], force: bool) -> Result<(), GitError> {
        self.recorder.record(Call::DeleteBranches {
            names: names.iter().map(|n| n.to_string()).collect(),
            force,
        });
        Ok(())
    }
    fn current_branch(&self) -> Option<String> {
        Some("main".to_string())
    }
    fn list_local_branches(&self) -> Result<Vec<String>, GitError> {
        Ok(self
            .local_branches
            .unwrap_or(&["main", "feature"])
            .iter()
            .map(|b| b.to_string())
            .collect())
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
        _start: Option<&str>,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn create_branch(&self, _name: &str, _start: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn list_branches_by_recency(&self) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn list_remote_branches(&self, _remote: &str) -> Result<Vec<String>, GitError> {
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

impl CommitOps for FakeService {
    fn commit(&self, o: &CommitOptions) -> Result<(), wagit_domain::GitError> {
        self.recorder.record(Call::Commit {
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
    fn commit_authors(&self) -> Result<Vec<String>, wagit_domain::GitError> {
        Ok(Vec::new())
    }
}

impl MergeOps for FakeService {
    fn merge(&self, o: &MergeOptions) -> Result<(), wagit_domain::GitError> {
        self.recorder.record(Call::Merge {
            ff_only: o.ff_only,
            no_ff: o.no_ff,
            no_commit: o.no_commit,
            squash: o.squash,
            strategy: o.strategy.map(str::to_string),
            target: o.target.to_string(),
        });
        Ok(())
    }

    fn merge_abort(&self) -> Result<(), wagit_domain::GitError> {
        self.recorder.record(Call::MergeAbort);
        Ok(())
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
        self.recorder.record(Call::Reset {
            mode: format!("{mode:?}"),
            target: target.to_string(),
        });
        Ok(())
    }

    fn resolve_conflict(
        &self,
        path: &str,
        how: ConflictResolution,
    ) -> Result<(), wagit_domain::GitError> {
        self.recorder.record(Call::ResolveConflict {
            path: path.to_string(),
            how: format!("{how:?}"),
        });
        Ok(())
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
fn each_merge_row_sets_its_own_flag_and_shares_the_switches() {
    let service = FakeService::default();
    let switches = merge::Switches {
        ff_only: false,
        no_ff: true,
        strategy: Some("ours"),
    };

    merge::merge(&service, "other", switches).unwrap();
    merge::merge_nocommit(&service, "other", switches).unwrap();
    merge::merge_squash(&service, "other", switches).unwrap();

    assert_eq!(
        service.calls(),
        vec![
            Call::Merge {
                ff_only: false,
                no_ff: true,
                no_commit: false,
                squash: false,
                strategy: Some("ours".into()),
                target: "other".into()
            },
            Call::Merge {
                ff_only: false,
                no_ff: true,
                no_commit: true,
                squash: false,
                strategy: Some("ours".into()),
                target: "other".into()
            },
            Call::Merge {
                ff_only: false,
                no_ff: true,
                no_commit: false,
                squash: true,
                strategy: Some("ours".into()),
                target: "other".into()
            },
        ]
    );
}

/// `--ff-only` and `--no-ff` contradict each other, and this layer resolves
/// nothing: handed both, it passes both, and the complaint stays git's.
/// That is `magit-merge-plain`'s own behaviour too. The popup is what makes
/// the pair unreachable (`:incompatible`, pinned in `wagit-app`) - so this
/// test asserts the domain's indifference, not that the pair is legal.
#[test]
fn contradictory_switches_are_passed_through_rather_than_resolved() {
    let service = FakeService::default();
    merge::merge(
        &service,
        "other",
        merge::Switches {
            ff_only: true,
            no_ff: true,
            strategy: None,
        },
    )
    .unwrap();

    assert_eq!(
        service.calls(),
        vec![Call::Merge {
            ff_only: true,
            no_ff: true,
            no_commit: false,
            squash: false,
            strategy: None,
            target: "other".into()
        }]
    );
}

#[test]
fn aborting_is_its_own_operation_carrying_nothing() {
    let service = FakeService::default();
    merge::abort(&service).unwrap();
    assert_eq!(service.calls(), vec![Call::MergeAbort]);
}

/// "Commit merge" is a commit with no message of its own: git already
/// wrote one to MERGE_MSG when the merge started, and `--no-edit` takes it.
#[test]
fn committing_a_merge_reuses_the_message_git_already_wrote() {
    let service = FakeService::default();
    merge::commit_merge(&service).unwrap();

    match service.calls().as_slice() {
        [
            Call::Commit {
                message,
                no_edit,
                amend,
                ..
            },
        ] => {
            assert_eq!(*message, None, "no message of wagit's own");
            assert!(*no_edit, "so MERGE_MSG is taken as-is");
            assert!(!*amend);
        }
        other => panic!("expected a single commit, got {other:?}"),
    }
}

/// Picking a side is a checkout - unless that side hasn't got the file,
/// in which case resolving in its favour is a removal. Magit spells these
/// out as status-code pairs; as conflict reasons they say one thing.
#[test]
fn choosing_a_side_that_deleted_the_file_removes_it_instead_of_checking_it_out() {
    use wagit_domain::types::ConflictReason;

    let cases = [
        (ConflictReason::BothModified, merge::Side::Ours, "Ours"),
        (ConflictReason::BothModified, merge::Side::Theirs, "Theirs"),
        // our side deleted it, so "keep ours" means it is gone
        (ConflictReason::DeletedByUs, merge::Side::Ours, "Remove"),
        (ConflictReason::DeletedByUs, merge::Side::Theirs, "Theirs"),
        // their side deleted it
        (ConflictReason::DeletedByThem, merge::Side::Theirs, "Remove"),
        (ConflictReason::DeletedByThem, merge::Side::Ours, "Ours"),
        // only they added it, so "keep ours" is a removal
        (ConflictReason::AddedByThem, merge::Side::Ours, "Remove"),
        (ConflictReason::AddedByUs, merge::Side::Theirs, "Remove"),
        // neither side has it
        (ConflictReason::BothDeleted, merge::Side::Ours, "Remove"),
        (ConflictReason::BothDeleted, merge::Side::Theirs, "Remove"),
        // restoring the markers never depends on the reason
        (
            ConflictReason::BothDeleted,
            merge::Side::Conflict,
            "RestoreConflict",
        ),
    ];

    for (reason, side, expected) in cases {
        let service = FakeService::default();
        merge::resolve(&service, "f.txt", reason, side).unwrap();
        match service.calls().as_slice() {
            [Call::ResolveConflict { how, .. }] => {
                assert_eq!(how, expected, "{reason:?} + {side:?}");
            }
            other => panic!("expected one resolution, got {other:?}"),
        }
    }
}

/// `a` Absorb's order with no push-remote, which is `magit--merge-absorb`'s
/// `and-let*` failing at its first binding: merge the branch, clear its
/// push-remote, delete it. Each step is conditional on the last, so the
/// sequence *is* the behaviour - deleting a branch whose merge failed
/// would lose the work outright.
#[test]
fn absorb_without_a_push_remote_merges_then_clears_then_deletes() {
    let service = FakeService::default();

    merge::absorb(&service, "feature", merge::Switches::default()).unwrap();

    assert_eq!(
        service.calls(),
        vec![
            Call::Merge {
                ff_only: false,
                no_ff: false,
                no_commit: false,
                squash: false,
                strategy: None,
                target: "feature".into(),
            },
            Call::ConfigSet {
                key: "branch.feature.pushRemote".into(),
                value: None,
                global: false,
            },
            Call::DeleteBranches {
                names: vec!["feature".into()],
                force: true,
            },
        ],
    );
}

/// With a push-remote that verifies, the force-push goes **first** - magit
/// chains it ahead of the merge through a process sentinel so a pull
/// request tracking the branch is never left on commits about to be
/// deleted. This pins both the position and the options it is built with.
#[test]
fn absorb_with_a_push_remote_force_pushes_before_it_merges() {
    let service = FakeService::with_push_remote("origin");

    merge::absorb(&service, "feature", merge::Switches::default()).unwrap();

    assert_eq!(
        service.calls(),
        vec![
            Call::Push {
                force_with_lease: true,
                no_verify: false,
                // The remote branch already exists - that is what verified -
                // so the destination is unqualified, per `magit-git-push`.
                target: "refspecs:origin:feature:feature".into(),
            },
            Call::Merge {
                ff_only: false,
                no_ff: false,
                no_commit: false,
                squash: false,
                strategy: None,
                target: "feature".into(),
            },
            Call::ConfigSet {
                key: "branch.feature.pushRemote".into(),
                value: None,
                global: false,
            },
            Call::DeleteBranches {
                names: vec!["feature".into()],
                force: true,
            },
        ],
        "push first, and `--force-with-lease` rather than `--force`",
    );
}

/// `d` Dissolve's first half: capture HEAD, check the target out, and
/// report what is left to do. Magit only goes on `when (zerop (magit-call-git
/// "checkout" branch))`, and what it goes on to is an absorb of the branch
/// you *were* on - not the one just checked out.
#[test]
fn dissolve_checks_out_and_then_absorbs_the_branch_you_were_on() {
    let service = FakeService::default();

    let next = merge::dissolve_checkout(&service, "other").unwrap();

    assert_eq!(service.calls(), vec![Call::Checkout("other".into())]);
    match next {
        merge::Dissolving::Absorb(branch) => assert_eq!(branch, "main"),
        merge::Dissolving::MergeDetached(_) => panic!("we were on a branch"),
    }
}

/// `magit-get-push-branch`'s VERIFY half, which the config read alone does
/// not cover: a branch can carry `branch.<n>.pushRemote` and never have
/// been pushed, in which case `<remote>/<branch>` does not resolve and
/// magit's `and-let*` fails at its last binding. Absorb then goes straight
/// to the merge rather than pushing to a ref that is not there.
#[test]
fn a_configured_push_remote_that_was_never_pushed_does_not_push() {
    let service = FakeService::with_unpushed_push_remote("origin");

    merge::absorb(&service, "feature", merge::Switches::default()).unwrap();

    assert!(
        !service
            .calls()
            .iter()
            .any(|call| matches!(call, Call::Push { .. })),
        "nothing to force-push over: {:?}",
        service.calls()
    );
}

/// `magit-main-branch`: `init.defaultBranch` first, then `main`, `master`,
/// `trunk`, `development` - and each only if a local branch by that name
/// actually exists. It decides whether absorb asks its question at all.
#[test]
fn the_main_branch_is_the_configured_default_then_magits_own_list() {
    let cases: [(Option<&'static str>, &'static [&'static str], Option<&str>); 6] = [
        // the configured default wins when it exists locally
        (Some("trunk"), &["main", "trunk"], Some("trunk")),
        // ...and is skipped entirely when it does not
        (Some("nosuch"), &["main", "master"], Some("main")),
        // the list is tried in magit's own order
        (None, &["master", "main"], Some("main")),
        (None, &["development", "master"], Some("master")),
        (None, &["development"], Some("development")),
        // a repository with none of them has no main branch
        (None, &["topic", "wip"], None),
    ];

    for (default_branch, local, expected) in cases {
        let service = FakeService::with_branches(default_branch, local);
        assert_eq!(
            merge::main_branch(&service).as_deref(),
            expected,
            "init.defaultBranch={default_branch:?} local={local:?}"
        );
    }
}

/// The question absorb asks is keyed off that answer, so it fires for the
/// main branch and for nothing else.
#[test]
fn only_absorbing_the_main_branch_needs_confirming() {
    let service = FakeService::with_branches(None, &["main", "feature"]);

    assert!(merge::absorb_needs_confirmation(&service, "main"));
    assert!(!merge::absorb_needs_confirmation(&service, "feature"));
}

/// `magit-get-push-remote` reads the branch's own `pushRemote` **or** falls
/// back to `remote.pushDefault`. With only the fallback set, absorb still
/// pushes - dropping that arm would silently skip the force-push for every
/// repository that configures the default rather than per branch.
#[test]
fn a_repository_wide_push_default_is_enough_to_push() {
    let service = FakeService::with_push_default("upstream");

    merge::absorb(&service, "feature", merge::Switches::default()).unwrap();

    assert!(
        service.calls().iter().any(|call| matches!(
            call,
            Call::Push { target, .. } if target == "refspecs:upstream:feature:feature"
        )),
        "the fallback resolved the remote: {:?}",
        service.calls()
    );
}
