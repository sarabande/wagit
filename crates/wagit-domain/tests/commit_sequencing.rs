//! What the commit use cases *decide*, with no git involved: which options
//! each builds, and the order multi-step ones issue their calls in.
//!
//! Whether git then does the right thing is a separate question, answered
//! against a real repository in `wagit-git/tests/commit_usecases.rs`.

mod fake;

/// `-n` alone, for the tests that only care about that one switch.
fn no_verify() -> Switches<'static> {
    Switches {
        no_verify: true,
        ..Switches::default()
    }
}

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

impl StatusOps for FakeService {
    fn reflog_entries(
        &self,
        _refname: &str,
        _limit: Option<usize>,
    ) -> Result<Vec<wagit_domain::types::ReflogEntry>, wagit_domain::GitError> {
        Ok(Vec::new())
    }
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
            signature: None,
            sha: "fake0000".into(),
            summary: self.head_summary.clone(),
            decoration: None,
            author: "Fake Author".into(),
            date: 0,
            shortstat: None,
        }])
    }
    fn log_entries(
        &self,
        _args: &LogArgs,
        _shortstat: bool,
    ) -> Result<Vec<LogEntry>, wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn commit_shortstats(
        &self,
        _revs: &[String],
    ) -> Result<Vec<Option<wagit_domain::types::ShortStat>>, wagit_domain::GitError> {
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
    fn rebase_edit_todo(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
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
    fn rebase_merge_orig_head(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_head_name(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_skip(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_abort(&self) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_interactive(
        &self,
        _base: &wagit_domain::rebase::Base,
        _o: &RebaseOptions,
    ) -> Result<(), wagit_domain::GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_todo(
        &self,
        _base: &wagit_domain::rebase::Base,
        _action: wagit_domain::rebase::TodoAction,
        _commit: &str,
        _o: &RebaseOptions,
    ) -> Result<(), wagit_domain::GitError> {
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
        author: None,
        reuse_message: None,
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
        ..Default::default()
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
    reword(&service, Switches::default(), "new message").expect("reword");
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
    amend(&service, Switches::default(), "new message").expect("amend");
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
    fixup(&service, "abc123", Switches::default()).expect("fixup");
    let Call::Commit { fixup, no_edit, .. } = service.only_call() else {
        panic!("expected a commit call")
    };
    assert_eq!(fixup.as_deref(), Some("abc123"));
    assert!(no_edit);

    let service = FakeService::default();
    squash(&service, "abc123", Switches::default()).expect("squash");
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
    alter(&service, "abc123", Switches::default(), "the real message").expect("alter");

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
    revise(&service, "abc123", Switches::default(), "the real message").expect("revise");
    let Call::Commit { fixup, .. } = &service.calls()[0] else {
        panic!("expected a commit call")
    };
    assert_eq!(fixup.as_deref(), Some("reword:abc123"));
}

#[test]
fn augment_marks_the_target_for_a_squash() {
    let service = FakeService::with_head_summary("squash! target subject");
    augment(&service, "abc123", Switches::default(), "the real message").expect("augment");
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
    alter(
        &service,
        "abc123",
        Switches::default(),
        "my replacement message",
    )
    .expect("alter");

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
    instant_fixup(&service, "abc123", Switches::default()).expect("instant_fixup");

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
    instant_squash(&service, "abc123", Switches::default(), "the real message")
        .expect("instant_squash");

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
    alter(&service, "abc123", no_verify(), "m").expect("alter");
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

/// Magit hands `magit-commit-arguments` - the **whole** switch set - to
/// every row of the commit popup, and `magit-commit-assert` validates
/// rather than filters: it returns `args` untouched (or `("--")` when
/// empty) and never removes a switch. So a row that quietly narrows the
/// set is a row that shows a switch as on and commits without it.
///
/// One test over every row rather than one per row, for the reason
/// `no_dispatch_row_is_dimmed_…` is: the interesting property is a class
/// property, and a per-row test proves nothing about the row added next.
#[test]
fn every_row_forwards_every_switch_it_can_carry() {
    // `-C` is deliberately absent here: git refuses `-C` beside `--fixup`
    // or a message of our own, so the rows that pass one drop it by rule
    // rather than by omission - which `reuse_message_displaces_…` covers.
    let switches = Switches {
        all: true,
        allow_empty: true,
        no_verify: true,
        // `-R` and `-A` together are a pair git refuses outright
        // (`--reset-author` and `--author` "does not make sense"). Set
        // together here on purpose: the fake validates nothing, and the
        // question this test asks is whether each *reaches* the command,
        // not whether the pair is legal - which is magit's position too,
        // its prefix declaring no `:incompatible`.
        reset_author: true,
        author: Some("A U Thor <a@example.com>"),
        reuse_message: None,
    };

    type Row<'a> = (&'a str, Box<dyn Fn(&FakeService)>);
    let rows: Vec<Row> = vec![
        (
            "c commit",
            Box::new(move |s: &FakeService| {
                commit(s, switches, "m").expect("commit");
            }),
        ),
        (
            "e extend",
            Box::new(move |s: &FakeService| {
                extend(s, switches).expect("extend");
            }),
        ),
        (
            "a amend",
            Box::new(move |s: &FakeService| {
                amend(s, switches, "m").expect("amend");
            }),
        ),
        (
            "w reword",
            Box::new(move |s: &FakeService| {
                reword(s, switches, "m").expect("reword");
            }),
        ),
        (
            "f fixup",
            Box::new(move |s: &FakeService| {
                fixup(s, "abc123", switches).expect("fixup");
            }),
        ),
        (
            "s squash",
            Box::new(move |s: &FakeService| {
                squash(s, "abc123", switches).expect("squash");
            }),
        ),
        (
            "A alter",
            Box::new(move |s: &FakeService| {
                alter(s, "abc123", switches, "m").expect("alter");
            }),
        ),
        (
            "n augment",
            Box::new(move |s: &FakeService| {
                augment(s, "abc123", switches, "m").expect("augment");
            }),
        ),
        (
            "W revise",
            Box::new(move |s: &FakeService| {
                revise(s, "abc123", switches, "m").expect("revise");
            }),
        ),
        (
            "F instant fixup",
            Box::new(move |s: &FakeService| {
                instant_fixup(s, "abc123", switches).expect("instant fixup");
            }),
        ),
        (
            "S instant squash",
            Box::new(move |s: &FakeService| {
                instant_squash(s, "abc123", switches, "m").expect("instant squash");
            }),
        ),
    ];

    for (row, run) in rows {
        let service = FakeService::with_head_summary("amend! s");
        run(&service);
        // The *first* commit is the one corresponding to magit's single
        // invocation. Later calls are wagit's own editor-less machinery
        // (`amend_preserving_autosquash_prefix`), which magit has no
        // equivalent of and which must not re-apply `--all` or authorship.
        let first = service
            .calls()
            .into_iter()
            .find(|c| matches!(c, Call::Commit { .. }))
            .unwrap_or_else(|| panic!("{row} issued no commit"));
        let Call::Commit {
            all,
            allow_empty,
            no_verify,
            reset_author,
            author,
            only,
            ..
        } = first
        else {
            unreachable!()
        };
        assert!(no_verify, "{row} dropped -n");
        assert!(reset_author, "{row} dropped -R");
        assert_eq!(
            author.as_deref(),
            Some("A U Thor <a@example.com>"),
            "{row} dropped -A"
        );
        assert!(allow_empty, "{row} dropped -e");
        // `--only` and `--all` are refused *by git* when both are given,
        // and `reword` sets `--only` itself - so magit's own invocation
        // there carries a pair git rejects. That stays git's complaint to
        // make, as it is for magit; it is not wagit's to resolve.
        assert!(all, "{row} dropped -a (only={only})");

        // ...and the *later* calls must NOT carry them. Those are wagit's
        // own editor-less machinery, which magit has no equivalent of: its
        // alter/augment/revise are one invocation whose editor authors the
        // message. Re-applying `--all` there would stage whatever appeared
        // since, and `--author`/`--reset-author` would re-attribute a
        // commit the first call already attributed.
        for later in service
            .calls()
            .into_iter()
            .filter(|c| matches!(c, Call::Commit { .. }))
            .skip(1)
        {
            let Call::Commit {
                all,
                author,
                reset_author,
                reuse_message,
                no_verify,
                ..
            } = later
            else {
                unreachable!()
            };
            assert!(!all, "{row}'s follow-up amend re-staged with -a");
            assert!(author.is_none(), "{row}'s follow-up amend re-attributed");
            assert!(!reset_author, "{row}'s follow-up amend reset the author");
            // `-C` is not merely unwanted here, it is *refused*: this call
            // passes a message of ours, which git will not take beside it.
            assert!(reuse_message.is_none(), "{row}'s follow-up amend sent -C");
            assert!(no_verify, "{row}'s follow-up amend ran hooks");
        }
    }
}

/// `-C --reuse-message=` carries a message of its own, and git refuses one
/// of ours beside it (measured: `-m` and `-F` both). This conflict is
/// **wagit's, not magit's** - magit's rows open an editor that `-C` merely
/// pre-fills, and you accept what it holds. Deferring to `-C` is what
/// accepting that pre-filled editor amounts to.
#[test]
fn reuse_message_displaces_the_message_wagit_would_have_passed() {
    let reusing = Switches {
        reuse_message: Some("abc123"),
        ..Default::default()
    };

    for (row, run) in [
        (
            "c commit",
            Box::new(|s: &FakeService, w: Switches| commit(s, w, "mine").map(|_| ()))
                as Box<dyn Fn(&FakeService, Switches) -> Result<(), wagit_domain::GitError>>,
        ),
        (
            "a amend",
            Box::new(|s: &FakeService, w: Switches| amend(s, w, "mine")),
        ),
        (
            "w reword",
            Box::new(|s: &FakeService, w: Switches| reword(s, w, "mine")),
        ),
    ] {
        let service = FakeService::default();
        run(&service, reusing).expect(row);
        let Call::Commit {
            message,
            reuse_message,
            ..
        } = service.only_call()
        else {
            panic!("{row}: expected a commit call")
        };
        assert_eq!(message, None, "{row} must not pass a message beside -C");
        assert_eq!(
            reuse_message.as_deref(),
            Some("abc123"),
            "{row} must still pass -C"
        );
    }

    // Without `-C`, the row's own message is what goes.
    let service = FakeService::default();
    amend(&service, Switches::default(), "mine").expect("amend");
    let Call::Commit { message, .. } = service.only_call() else {
        panic!("expected a commit call")
    };
    assert_eq!(message.as_deref(), Some("mine"));
}
