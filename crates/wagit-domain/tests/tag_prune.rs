//! What `t p` (`magit-tag-prune`) *decides*: which tags each side is
//! missing, and the two calls it then issues in magit's own order.
//!
//! Whether git then deletes them is a separate question, answered against
//! a real repository in `wagit-app/tests/tag_prune.rs`.

mod fake;

use fake::{Call, FakeService};
use wagit_domain::tag::{Prune, prune, prune_plan};

fn tags(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

/// The two `cl-set-difference` calls, which are not each other's mirror:
/// one names what only this repository has, the other what only the
/// remote does.
#[test]
fn the_plan_is_what_each_side_is_missing() {
    let plan = prune_plan(
        &tags(&["v1.0", "v1.1", "local-only"]),
        &tags(&["v1.0", "v1.1", "remote-only"]),
    );

    assert_eq!(
        plan,
        Prune {
            local_only: tags(&["local-only"]),
            remote_only: tags(&["remote-only"]),
        }
    );
}

#[test]
fn matching_tag_lists_leave_nothing_to_do() {
    let plan = prune_plan(&tags(&["v1.0"]), &tags(&["v1.0"]));

    assert!(plan.is_empty(), "magit says so and asks nothing: {plan:?}");
}

/// Magit deletes locally with `magit-call-git` and *then* pushes the empty
/// refspecs with `magit-run-git-async`. One `git tag -d` for the whole
/// list, not one per tag.
#[test]
fn pruning_deletes_locally_and_then_pushes_empty_refspecs() {
    let service = FakeService::default();

    prune(
        &service,
        "origin",
        &Prune {
            local_only: tags(&["gone-from-remote", "also-gone"]),
            remote_only: tags(&["only-there"]),
        },
    )
    .expect("prune");

    let calls = service.calls();
    assert_eq!(
        calls,
        vec![
            Call::DeleteTags(tags(&["gone-from-remote", "also-gone"])),
            Call::Push {
                force_with_lease: false,
                no_verify: false,
                target: "refspecs:origin::only-there".to_string(),
            },
        ]
    );
}

/// Each half is skipped when its list is empty - which is also what
/// declining its question leaves behind, since magit clears the list
/// rather than branching. A `git tag -d` with no arguments would be an
/// error rather than a no-op.
#[test]
fn an_empty_half_issues_no_call_at_all() {
    let service = FakeService::default();

    prune(
        &service,
        "origin",
        &Prune {
            local_only: Vec::new(),
            remote_only: tags(&["only-there"]),
        },
    )
    .expect("prune");

    assert_eq!(
        service.calls(),
        vec![Call::Push {
            force_with_lease: false,
            no_verify: false,
            target: "refspecs:origin::only-there".to_string(),
        }]
    );

    let nothing = FakeService::default();
    prune(&nothing, "origin", &Prune::default()).expect("prune");
    assert!(nothing.calls().is_empty(), "both halves declined");
}
