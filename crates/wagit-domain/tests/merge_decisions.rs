//! What the merge use cases decide. What git then does with a merge -
//! whether it conflicts, what abort restores - is in
//! `wagit-git/tests/merge_usecases.rs`.

mod fake;

use fake::{Call, Recorder};
use wagit_domain::merge;
use wagit_domain::service::{CommitOps, CommitOptions, ConflictResolution, MergeOps, MergeOptions};

#[derive(Default)]
struct FakeService(Recorder);

impl FakeService {
    fn calls(&self) -> Vec<Call> {
        self.0.calls()
    }
}

impl CommitOps for FakeService {
    fn commit(&self, o: &CommitOptions) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::Commit {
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

impl MergeOps for FakeService {
    fn merge(&self, o: &MergeOptions) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::Merge {
            ff_only: o.ff_only,
            no_ff: o.no_ff,
            no_commit: o.no_commit,
            squash: o.squash,
            target: o.target.to_string(),
        });
        Ok(())
    }

    fn merge_abort(&self) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::MergeAbort);
        Ok(())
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
        path: &str,
        how: ConflictResolution,
    ) -> Result<(), wagit_domain::GitError> {
        self.0.record(Call::ResolveConflict {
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
                target: "other".into()
            },
            Call::Merge {
                ff_only: false,
                no_ff: true,
                no_commit: true,
                squash: false,
                target: "other".into()
            },
            Call::Merge {
                ff_only: false,
                no_ff: true,
                no_commit: false,
                squash: true,
                target: "other".into()
            },
        ]
    );
}

/// As with pull, `--ff-only` and `--no-ff` contradict each other and magit
/// lets you toggle both. Passing both through keeps the complaint git's.
#[test]
fn contradictory_switches_are_passed_through_rather_than_resolved() {
    let service = FakeService::default();
    merge::merge(
        &service,
        "other",
        merge::Switches {
            ff_only: true,
            no_ff: true,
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
