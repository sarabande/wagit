use wagit_app::focus::{ActionId, Focus};
use wagit_domain::types::ChangeKind;
use wagit_view::node::{LineKind, Node, SectionKind};

fn file() -> Node {
    Node::File {
        path: "foo.rs".into(),
        kind: ChangeKind::Modified,
        old_path: None,
    }
}
fn hunk() -> Node {
    Node::Hunk {
        path: "foo.rs".into(),
        hunk_index: 0,
        header: "@@ -1,1 +1,1 @@".into(),
    }
}
fn diff_line() -> Node {
    Node::DiffLine {
        path: "foo.rs".into(),
        hunk_index: 0,
        kind: LineKind::Add,
        text: "x".into(),
        old_lineno: None,
        new_lineno: Some(1),
    }
}
fn section() -> Node {
    Node::SectionHeader {
        title: "Unstaged".into(),
        kind: SectionKind::Unstaged,
    }
}
fn commit() -> Node {
    Node::Commit {
        sha: "abc1234".into(),
        summary: "hi".into(),
        decoration: None,
        author: "Test".into(),
        date: 0,
        graph: String::new(),
    }
}
fn stash() -> Node {
    Node::Stash {
        index: 0,
        message: "wip".into(),
    }
}
fn reference() -> Node {
    Node::Ref {
        kind: wagit_domain::types::RefKind::Local,
        name: "main".into(),
        id: "refs/heads/main".into(),
        focus: wagit_view::node::RefFocus::Marked { head: true },
        focus_width: 1,
        ahead: 0,
        behind: 0,
        upstream: None,
        upstream_gone: false,
        summary: "a commit".into(),
        sha: "abc1234".into(),
        pad: 12,
    }
}

#[test]
fn a_file_node_allows_staging_but_not_visiting() {
    assert!(file().available_actions().contains(&ActionId::StageFile));
    assert!(!file().available_actions().contains(&ActionId::VisitCommit));
}

/// A section header folds *and* acts on its contents, matching Magit's `s`
/// on "Unstaged changes" staging the whole section. Which sections accept
/// which verb is `ContextProvider`'s call - `Stashes` and `RecentCommits`
/// headers resolve to no target.
#[test]
fn a_section_header_folds_and_acts_on_its_section() {
    assert_eq!(
        section().available_actions(),
        &[
            ActionId::Fold,
            // `RET` on Unstaged/Staged is magit-diff-unstaged/-staged.
            // Which headers actually answer is `section_to_visit`'s call:
            // Untracked binds nothing in magit, and the log section's
            // magit-diff-dwim has no exact specification.
            ActionId::VisitSection,
            ActionId::StageSection,
            ActionId::UnstageSection
        ]
    );
}

/// Section-level staging is a distinct capability from file-level: a file
/// row must not claim it, or "stage the section" would fire from a row
/// inside the section.
#[test]
fn only_a_section_header_claims_section_level_staging() {
    assert!(
        section()
            .available_actions()
            .contains(&ActionId::StageSection)
    );
    for node in [file(), hunk(), diff_line(), commit(), stash(), Node::Spacer] {
        assert!(
            !node.available_actions().contains(&ActionId::StageSection),
            "{node:?} is not a section"
        );
    }
}

/// `ContextProvider::current_commit` gates on `VisitCommit` instead of
/// re-matching on `Node::Commit`, so the two must stay in lockstep: if
/// another node kind ever gains `VisitCommit`, that resolver starts
/// answering for it too, and this test is what forces the decision to be
/// deliberate rather than silent.
#[test]
fn only_a_commit_node_is_visitable() {
    assert!(
        commit()
            .available_actions()
            .contains(&ActionId::VisitCommit)
    );
    for node in [
        file(),
        hunk(),
        diff_line(),
        section(),
        stash(),
        Node::Spacer,
    ] {
        assert!(
            !node.available_actions().contains(&ActionId::VisitCommit),
            "{node:?} should not be visitable"
        );
    }
}

/// Same lockstep requirement as `only_a_commit_node_is_visitable`, for
/// `ContextProvider::current_stash`.
#[test]
fn only_a_stash_node_supports_stash_actions() {
    assert!(stash().available_actions().contains(&ActionId::ApplyStash));
    for node in [
        file(),
        hunk(),
        diff_line(),
        section(),
        commit(),
        Node::Spacer,
    ] {
        assert!(
            !node.available_actions().contains(&ActionId::ApplyStash),
            "{node:?} should not support stash actions"
        );
    }
}

/// Same lockstep requirement again, for `ContextProvider::stash_to_visit`.
/// `RET` on a stash is magit's `magit-stash-show`; no other row kind
/// answers it, and a second one appearing would silently make `visit`
/// ambiguous, since it tries the resolvers in order.
#[test]
fn only_a_stash_node_is_show_able() {
    assert!(stash().available_actions().contains(&ActionId::VisitStash));
    for node in [
        file(),
        hunk(),
        diff_line(),
        section(),
        commit(),
        Node::Spacer,
    ] {
        assert!(
            !node.available_actions().contains(&ActionId::VisitStash),
            "{node:?} should not be show-able"
        );
    }
}

/// Every `ActionId` must be reachable from some node - an id no node ever
/// offers is dead weight that reads as supported capability.
#[test]
fn every_action_id_is_produced_by_some_node() {
    let all = [
        file(),
        hunk(),
        diff_line(),
        section(),
        commit(),
        stash(),
        reference(),
        Node::Spacer,
    ];
    for id in ActionId::ALL {
        assert!(
            all.iter().any(|n| n.available_actions().contains(id)),
            "{id:?} is not offered by any node"
        );
    }
}
