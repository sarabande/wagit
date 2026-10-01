use wagit_app::focus::{ActionId, Focus};
use wagit_domain::types::ChangeKind;
use wagit_view::node::{LineKind, Node, SectionKind};

fn file() -> Node {
    Node::File {
        path: "foo.rs".into(),
        kind: ChangeKind::Modified,
        old_path: None,
        merge_status: None,
        foldable: true,
    }
}
fn hunk() -> Node {
    Node::Hunk {
        path: "foo.rs".into(),
        hunk_index: 0,
        ranges: wagit_domain::types::HunkRanges {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
        },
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
        signature: None,
        sha: "abc1234".into(),
        summary: "hi".into(),
        decoration: None,
        author: "Test".into(),
        date: 0,
        shortstat: None,
        graph: String::new().into(),
    }
}
fn stash() -> Node {
    Node::Stash {
        index: 0,
        message: "wip".into(),
        author: "Test".into(),
        date: 0,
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
        margin: None,
    }
}

fn submodule() -> Node {
    Node::Submodule {
        path: "mod".into(),
        branch: Some("main".into()),
        version: Some("v1.0".into()),
        unpulled_from_push_remote: None,
        unpulled_from_upstream: Some(0),
        unpushed_to_push_remote: None,
        unpushed_to_upstream: Some(0),
        stash_count: 0,
        branch_count: 1,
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
            // Which headers actually answer is `section_to_visit`'s call,
            // or `log_section_range`'s for the sections whose `RET` is
            // remapped to magit-diff-dwim. Untracked answers to neither:
            // it binds nothing in magit at all.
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
/// re-matching on `Node::Commit`, so the two must stay in lockstep: a
/// node kind that gains `VisitCommit` starts being answered for by that
/// resolver too.
///
/// **The name is older than the fact, and this test never enforced it.**
/// Four kinds offer `VisitCommit` - a commit row, a refs buffer's cherry,
/// a reflog row and (since #151) a revision buffer's `Parent:` line, each
/// of them a `commit` section in magit. What the list below actually
/// pins is that the kinds which must *not* be visitable are not, which is
/// the half that catches a careless addition to a shared arm.
///
/// A kind offering the id is not the same as every row of that kind
/// answering: `Node::RevisionField` offers it for its `Parent:` lines and
/// `current_commit` returns `None` for the rest, read off `section`.
/// `enter_on_a_ref_or_identity_header_line_does_nothing` in
/// `tests/revision.rs` is where that narrowing is pinned end to end.
#[test]
fn the_kinds_that_must_not_be_visitable_are_not() {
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

/// Same lockstep requirement as `the_kinds_that_must_not_be_visitable_are_not`, for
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

/// `RET` on a module row is `magit-repolist-status`, which re-points the
/// whole session rather than opening a buffer over this repository - so a
/// second row kind claiming it would silently make a *cross-repository*
/// jump reachable from somewhere magit never offers one, which is worse
/// than the ordinary `visit`-ambiguity the sibling tests guard against.
#[test]
fn only_a_submodule_node_is_module_visitable() {
    assert!(
        submodule()
            .available_actions()
            .contains(&ActionId::VisitModule)
    );
    for node in [
        file(),
        hunk(),
        diff_line(),
        section(),
        commit(),
        stash(),
        reference(),
        Node::Spacer,
    ] {
        assert!(
            !node.available_actions().contains(&ActionId::VisitModule),
            "{node:?} should not re-point the session"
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
        submodule(),
        Node::Spacer,
    ];
    for id in ActionId::ALL {
        assert!(
            all.iter().any(|n| n.available_actions().contains(id)),
            "{id:?} is not offered by any node"
        );
    }
}
