//! What the one-sided stash rows *decide*: which halves each asks for,
//! and - the part that loses work when it is wrong - the order the calls
//! go out in.
//!
//! Whether git then produces the right stash is a separate question,
//! answered against a real repository in `wagit-git/tests/stash_sides.rs`.

mod fake;

use fake::{Call, FakeService};
use wagit_domain::stash::{self, Switches};

fn untracked_switches() -> Switches {
    Switches {
        include_untracked: true,
        all: false,
    }
}

/// The invariant the whole family rests on: **store before cleaning up**.
/// Reversed, the cleanup throws away the changes the stash commit has not
/// been written from yet, and the failure is silent - a stash that says it
/// worked and holds nothing.
#[test]
fn the_stash_is_stored_before_anything_is_thrown_away() {
    let service = FakeService::with_changes(&["staged.txt"], &[], &[]);

    stash::index(&service, "a message").expect("stash index");

    assert_eq!(
        service.calls(),
        vec![
            Call::StashCreate {
                message: "a message".to_string(),
                index: true,
                worktree: false,
                untracked: "None".to_string(),
            },
            Call::StashStore {
                message: "a message".to_string(),
                rev: "stashsha".to_string(),
            },
            Call::DiscardStagedChanges,
        ]
    );
}

/// `i` asks for the index half and nothing else, and cleans up by
/// reversing the staged diff out of *both* sides - which is what
/// `magit-stash-index`'s "applied in reverse to both the index and the
/// worktree" describes.
#[test]
fn stashing_the_index_reverses_the_staged_diff_out_of_both_sides() {
    let service = FakeService::with_changes(&["staged.txt"], &["dirty.txt"], &[]);

    stash::index(&service, "msg").expect("stash index");

    let calls = service.calls();
    assert!(
        matches!(
            &calls[0],
            Call::StashCreate {
                index: true,
                worktree: false,
                ..
            }
        ),
        "the index half alone: {calls:#?}"
    );
    assert_eq!(calls.last(), Some(&Call::DiscardStagedChanges));
}

/// `w` asks for the worktree half, and puts the worktree back from the
/// index afterwards - leaving what was staged staged.
#[test]
fn stashing_the_worktree_restores_it_from_the_index() {
    let service = FakeService::with_changes(&["staged.txt"], &["dirty.txt"], &[]);

    stash::worktree(&service, Switches::default(), "msg").expect("stash worktree");

    assert_eq!(
        service.calls(),
        vec![
            Call::StashCreate {
                message: "msg".to_string(),
                index: false,
                worktree: true,
                untracked: "None".to_string(),
            },
            Call::StashStore {
                message: "msg".to_string(),
                rev: "stashsha".to_string(),
            },
            Call::CheckoutWorktreeFromIndex,
        ]
    );
}

/// With `-u`, the untracked files go into the stash *and* are cleaned
/// away afterwards - magit's `git clean --force -d` beside its checkout.
/// `-a` adds the `-x` that takes ignored files too.
#[test]
fn stashing_untracked_files_cleans_them_up_as_well() {
    let service = FakeService::with_changes(&[], &["dirty.txt"], &["new.txt"]);

    stash::worktree(&service, untracked_switches(), "msg").expect("stash worktree");

    assert_eq!(
        service.calls().last(),
        Some(&Call::CleanUntracked { ignored: false })
    );

    let all = FakeService::with_changes(&[], &["dirty.txt"], &["new.txt"]);
    stash::worktree(
        &all,
        Switches {
            include_untracked: false,
            all: true,
        },
        "msg",
    )
    .expect("stash worktree");
    assert_eq!(
        all.calls().last(),
        Some(&Call::CleanUntracked { ignored: true })
    );
}

/// A snapshot stores the stash and stops. `magit-snapshot-save` passes
/// `keep` = `t`, and the whole point of the column is that the working
/// tree is left exactly as it was.
#[test]
fn a_snapshot_changes_nothing_after_storing() {
    let service = FakeService::with_changes(&["staged.txt"], &["dirty.txt"], &[]);

    stash::snapshot(&service, Switches::default(), "").expect("snapshot");

    assert_eq!(
        service.calls(),
        vec![
            Call::StashCreate {
                message: "WIP on main: abc1234 a commit".to_string(),
                index: true,
                worktree: true,
                untracked: "None".to_string(),
            },
            Call::StashStore {
                message: "WIP on main: abc1234 a commit".to_string(),
                rev: "stashsha".to_string(),
            },
        ],
        "no cleanup at all - and, in particular, no apply"
    );
}

/// The Snapshot column's own two one-sided rows, which read nothing from
/// the user: the message is magit's `WIP on <summary>` either way.
#[test]
fn the_one_sided_snapshots_ask_for_one_half_and_leave_it_alone() {
    let index = FakeService::with_changes(&["staged.txt"], &["dirty.txt"], &[]);
    stash::snapshot_index(&index).expect("snapshot index");
    assert_eq!(
        index.calls(),
        vec![
            Call::StashCreate {
                message: "WIP on main: abc1234 a commit".to_string(),
                index: true,
                worktree: false,
                untracked: "None".to_string(),
            },
            Call::StashStore {
                message: "WIP on main: abc1234 a commit".to_string(),
                rev: "stashsha".to_string(),
            },
        ]
    );

    let worktree = FakeService::with_changes(&["staged.txt"], &["dirty.txt"], &[]);
    stash::snapshot_worktree(&worktree, Switches::default()).expect("snapshot worktree");
    assert!(matches!(
        worktree.calls().first(),
        Some(Call::StashCreate {
            index: false,
            worktree: true,
            ..
        })
    ));
}

/// An empty answer takes magit's own default - `On <summary>`, which is
/// *not* the `WIP on ...` git would have written for itself.
#[test]
fn an_empty_message_becomes_magits_own_default() {
    let service = FakeService::with_changes(&["staged.txt"], &[], &[]);

    stash::index(&service, "").expect("stash index");

    assert!(matches!(
        service.calls().first(),
        Some(Call::StashCreate { message, .. }) if message == "On main: abc1234 a commit"
    ));
}

/// `magit-stash-save` refuses rather than storing an empty stash, and
/// names the side it was asked for.
#[test]
fn nothing_to_stash_on_the_asked_for_side_is_a_refusal() {
    let nothing_staged = FakeService::with_changes(&[], &["dirty.txt"], &[]);
    let refusal = stash::index(&nothing_staged, "msg").expect_err("nothing staged");
    assert!(
        format!("{refusal}").contains("No staged changes to save"),
        "{refusal}"
    );
    assert!(nothing_staged.calls().is_empty(), "and nothing ran");

    let nothing_unstaged = FakeService::with_changes(&["staged.txt"], &[], &[]);
    let refusal =
        stash::worktree(&nothing_unstaged, Switches::default(), "msg").expect_err("clean worktree");
    assert!(
        format!("{refusal}").contains("No unstaged changes to save"),
        "{refusal}"
    );

    let clean = FakeService::default();
    let refusal = stash::snapshot(&clean, Switches::default(), "").expect_err("clean repository");
    assert!(
        format!("{refusal}").contains("No local changes to save"),
        "both sides asked for, so magit names neither: {refusal}"
    );
}

/// Untracked files alone are enough to stash: the guard asks about each
/// requested side, and `-u` makes that one of them.
#[test]
fn untracked_files_alone_are_something_to_stash() {
    let service = FakeService::with_changes(&[], &[], &["new.txt"]);

    stash::worktree(&service, untracked_switches(), "msg").expect("stash worktree");

    assert!(matches!(
        service.calls().first(),
        Some(Call::StashCreate {
            untracked,
            ..
        }) if untracked == "Tracked"
    ));
}
