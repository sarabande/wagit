//! What the commit use cases *decide*, with no git involved: which options
//! each builds, and the order multi-step ones issue their calls in.
//!
//! Whether git then does the right thing is a separate question, answered
//! against a real repository in `wagit-git/tests/commit_usecases.rs`.

mod fake;

use fake::{Call, Recorder};
use wagit_domain::commit::{
    Switches, alter, amend, augment, commit, extend, fixup, instant_fixup, instant_squash, revise,
    reword, squash,
};
use wagit_domain::service::{CommitOps, CommitOptions, RebaseOps, RebaseOptions, StatusOps};
use wagit_domain::types::{Branch, Commit, FileEntry, LogArgs, LogEntry};

#[derive(Default)]
struct FakeService {
    recorder: Recorder,
    /// What `recent_commits(1)` reports as HEAD's summary - the input to
    /// `amend_preserving_autosquash_prefix`.
    head_summary: String,
}

impl FakeService {
    fn with_head_summary(summary: &str) -> Self {
        FakeService {
            head_summary: summary.to_string(),
            ..Default::default()
        }
    }

    fn calls(&self) -> Vec<Call> {
        self.recorder.calls()
    }

    fn only_call(&self) -> Call {
        self.recorder.only_call()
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
            fixup: o.fixup.map(str::to_string),
            squash: o.squash.map(str::to_string),
        });
        Ok(())
    }
}

impl StatusOps for FakeService {
    fn status(
        &self,
    ) -> Result<(Branch, Vec<FileEntry>, Vec<FileEntry>, Vec<FileEntry>), wagit_domain::GitError>
    {
        unreachable!("not exercised by this test file")
    }
    /// The one read a use case makes: `amend_preserving_autosquash_prefix`
    /// asks for HEAD's summary so it can keep git's generated
    /// `amend!`/`squash!` first line intact.
    fn recent_commits(&self, _limit: usize) -> Result<Vec<Commit>, wagit_domain::GitError> {
        Ok(vec![Commit {
            sha: "fake0000".into(),
            summary: self.head_summary.clone(),
            decoration: None,
            author: "Fake Author".into(),
            date: 0,
        }])
    }
    fn log_entries(&self, _args: &LogArgs) -> Result<Vec<LogEntry>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpushed_commits(&self) -> Result<Vec<Commit>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpulled_commits(&self) -> Result<Vec<Commit>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpushed_to_push_remote(&self) -> Result<Vec<Commit>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpulled_from_push_remote(&self) -> Result<Vec<Commit>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
}

impl RebaseOps for FakeService {
    fn rebase_autosquash(&self, target: &str) -> Result<(), wagit_domain::GitError> {
        self.recorder
            .record(Call::RebaseAutosquash(target.to_string()));
        Ok(())
    }
    fn rebase_in_progress(&self) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn rebase(&self, _o: &RebaseOptions) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_subset(
        &self,
        _newbase: &str,
        _start: &str,
        _o: &RebaseOptions,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_continue(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_skip(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_abort(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
}

fn commit_call(message: Option<&str>) -> Call {
    Call::Commit {
        message: message.map(str::to_string),
        amend: false,
        no_edit: false,
        only: false,
        all: false,
        allow_empty: false,
        reset_author: false,
        no_verify: false,
        fixup: None,
        squash: None,
    }
}

#[test]
fn commit_passes_the_message_and_nothing_else_by_default() {
    let service = FakeService::default();
    commit(&service, Switches::default(), "hello").expect("commit");
    assert_eq!(service.only_call(), commit_call(Some("hello")));
}

#[test]
fn commit_forwards_every_switch() {
    let service = FakeService::default();
    let switches = Switches {
        all: true,
        allow_empty: true,
        no_verify: true,
        reset_author: true,
    };
    commit(&service, switches, "hello").expect("commit");
    let Call::Commit {
        all,
        allow_empty,
        no_verify,
        reset_author,
        ..
    } = service.only_call()
    else {
        panic!("expected a commit call")
    };
    assert!(all && allow_empty && no_verify && reset_author);
}

#[test]
fn extend_amends_without_reopening_the_message() {
    let service = FakeService::default();
    extend(&service, Switches::default()).expect("extend");
    let Call::Commit {
        amend,
        no_edit,
        message,
        ..
    } = service.only_call()
    else {
        panic!("expected a commit call")
    };
    assert!(amend, "extend amends HEAD");
    assert!(no_edit, "extend keeps HEAD's message");
    assert_eq!(message, None);
}

/// `reword` changes only the message, so it must send `--only` (don't pick
/// up staged content) and `--allow-empty` (the resulting commit carries no
/// diff of its own). Dropping either silently turns a reword into an
/// extend, which real-git tests catch only indirectly.
#[test]
fn reword_is_message_only_and_tolerates_an_empty_diff() {
    let service = FakeService::default();
    reword(&service, false, "new message").expect("reword");
    let Call::Commit {
        amend,
        only,
        allow_empty,
        message,
        ..
    } = service.only_call()
    else {
        panic!("expected a commit call")
    };
    assert!(amend && only && allow_empty);
    assert_eq!(message.as_deref(), Some("new message"));
}

#[test]
fn amend_replaces_the_message_without_only() {
    let service = FakeService::default();
    amend(&service, false, "new message").expect("amend");
    let Call::Commit {
        amend,
        only,
        message,
        ..
    } = service.only_call()
    else {
        panic!("expected a commit call")
    };
    assert!(amend);
    assert!(!only, "amend keeps staged content, unlike reword");
    assert_eq!(message.as_deref(), Some("new message"));
}

#[test]
fn fixup_and_squash_target_the_named_commit_without_editing() {
    let service = FakeService::default();
    fixup(&service, "abc123", false, false).expect("fixup");
    let Call::Commit { fixup, no_edit, .. } = service.only_call() else {
        panic!("expected a commit call")
    };
    assert_eq!(fixup.as_deref(), Some("abc123"));
    assert!(no_edit);

    let service = FakeService::default();
    squash(&service, "abc123", false, false).expect("squash");
    let Call::Commit { squash, .. } = service.only_call() else {
        panic!("expected a commit call")
    };
    assert_eq!(squash.as_deref(), Some("abc123"));
}

/// The three "edit a commit's message via autosquash" actions each issue a
/// *pair* of calls: create the marker commit, then amend it to carry the
/// real message. Getting the pair backwards, or dropping the second call,
/// produces a repo that looks fine until the eventual rebase.
#[test]
fn alter_creates_an_amend_marker_then_amends_it() {
    let service = FakeService::with_head_summary("amend! target subject");
    alter(&service, "abc123", false, "the real message").expect("alter");

    let calls = service.calls();
    assert_eq!(calls.len(), 2, "alter is a two-step operation: {calls:#?}");
    let Call::Commit { fixup, .. } = &calls[0] else {
        panic!("expected a commit call")
    };
    assert_eq!(
        fixup.as_deref(),
        Some("amend:abc123"),
        "first call marks the target for amending"
    );
    let Call::Commit { amend, .. } = &calls[1] else {
        panic!("expected a commit call")
    };
    assert!(*amend, "second call rewrites the marker's own message");
}

#[test]
fn revise_marks_the_target_for_a_reword() {
    let service = FakeService::with_head_summary("amend! target subject");
    revise(&service, "abc123", false, "the real message").expect("revise");
    let Call::Commit { fixup, .. } = &service.calls()[0] else {
        panic!("expected a commit call")
    };
    assert_eq!(fixup.as_deref(), Some("reword:abc123"));
}

#[test]
fn augment_marks_the_target_for_a_squash() {
    let service = FakeService::with_head_summary("squash! target subject");
    augment(&service, "abc123", false, "the real message").expect("augment");
    let Call::Commit { squash, .. } = &service.calls()[0] else {
        panic!("expected a commit call")
    };
    assert_eq!(squash.as_deref(), Some("abc123"));
}

/// The subtle one. `--fixup=amend:`/`--squash=` make git generate an
/// `amend! <subject>` / `squash! <subject>` first line that
/// `rebase --autosquash` matches *verbatim* to find its target. Amending
/// the message wholesale destroys that line and the commit silently never
/// folds. The real message therefore has to go *after* the preserved
/// subject, separated by a blank line.
#[test]
fn the_autosquash_marker_line_survives_the_amend() {
    let service = FakeService::with_head_summary("amend! the original subject");
    alter(&service, "abc123", false, "my replacement message").expect("alter");

    let Call::Commit {
        message,
        allow_empty,
        ..
    } = &service.calls()[1]
    else {
        panic!("expected a commit call")
    };
    assert_eq!(
        message.as_deref(),
        Some("amend! the original subject\n\nmy replacement message"),
        "git's generated marker line must remain the first line"
    );
    assert!(
        *allow_empty,
        "a reword-only marker commit carries no diff of its own"
    );
}

#[test]
fn instant_fixup_rebases_onto_the_same_commit_it_fixed_up() {
    let service = FakeService::default();
    instant_fixup(&service, "abc123", false).expect("instant_fixup");

    let calls = service.calls();
    assert_eq!(calls.len(), 2);
    let Call::Commit { fixup, .. } = &calls[0] else {
        panic!("expected a commit call")
    };
    assert_eq!(fixup.as_deref(), Some("abc123"));
    assert_eq!(
        calls[1],
        Call::RebaseAutosquash("abc123".to_string()),
        "rebase must target the commit just fixed up"
    );
}

#[test]
fn instant_squash_commits_amends_then_rebases_in_that_order() {
    let service = FakeService::with_head_summary("squash! target subject");
    instant_squash(&service, "abc123", false, "the real message").expect("instant_squash");

    let calls = service.calls();
    assert_eq!(
        calls.len(),
        3,
        "squash marker, message amend, then rebase: {calls:#?}"
    );
    assert!(
        matches!(&calls[0], Call::Commit { squash, .. } if squash.as_deref() == Some("abc123"))
    );
    assert!(matches!(&calls[1], Call::Commit { amend, .. } if *amend));
    assert_eq!(calls[2], Call::RebaseAutosquash("abc123".to_string()));
}

#[test]
fn no_verify_reaches_every_action_that_takes_it() {
    let service = FakeService::with_head_summary("amend! s");
    alter(&service, "abc123", true, "m").expect("alter");
    for call in service.calls() {
        let Call::Commit { no_verify, .. } = call else {
            panic!("expected a commit call")
        };
        assert!(
            no_verify,
            "every step of a --no-verify action must skip hooks"
        );
    }
}
