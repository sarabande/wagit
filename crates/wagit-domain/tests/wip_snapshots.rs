//! What `z r` (`magit-wip-commit`) *decides*: which parent each side
//! continues from, when the "start autosaving" commit is written, and
//! whether anything is committed at all.
//!
//! None of that is visible from the refs afterwards - a wip ref points at
//! one commit either way - so it is pinned here rather than through a real
//! repository, the same split `branch_decisions.rs` draws.
//!
//! The fake records its calls as *strings spelled the way git would* -
//! `commit-tree -p <parent> -m <msg> <tree>` - rather than through the
//! shared `Call` enum. What is being pinned here is an ordered sequence of
//! plumbing invocations whose arguments are the whole content; a variant
//! per command would be six variants used nowhere else.

use wagit_domain::GitError;
use wagit_domain::service::{RefsOps, WipOps};
use wagit_domain::types::{CherryCommit, CherryListing, RefArgs, RefCounts, RefListing};
use wagit_domain::wip::{MESSAGE, Side, commit, wip_ref};

const HEAD: &str = "refs/heads/main";
const TIP: &str = "aaaa1111";

/// Every plumbing call the use case made, in order and spelled the way
/// git would.
#[derive(Default)]
struct FakeService {
    calls: std::cell::RefCell<Vec<String>>,
    /// What `symbolic-ref HEAD` answers, `None` for an unborn one.
    head: Option<String>,
    /// Refs that resolve - the wip refs a previous snapshot left behind.
    existing: Vec<String>,
    /// Where `merge-base <wipref> <head>` lands, when it is asked.
    merge_base: String,
    /// Both reads `magit-wip-get-parent` compares failing at once - the
    /// case `.ok() == .ok()` used to read as agreement.
    refs_unreadable: bool,
    /// Trees this run reports as different from their parent's.
    differing: Vec<String>,
}

impl FakeService {
    fn on_main() -> Self {
        FakeService {
            head: Some(HEAD.to_string()),
            merge_base: TIP.to_string(),
            // Both sides' trees differ from their parent unless a test
            // says otherwise: the ordinary case is that there is
            // something to snapshot.
            differing: vec!["index-tree".to_string(), "worktree-tree".to_string()],
            ..Default::default()
        }
    }

    fn note(&self, call: String) {
        self.calls.borrow_mut().push(call);
    }

    fn calls(&self) -> Vec<String> {
        self.calls.borrow().clone()
    }
}

impl WipOps for FakeService {
    fn wip_head_ref(&self) -> Option<String> {
        self.head.clone()
    }
    fn index_tree(&self) -> Result<String, GitError> {
        self.note("write-tree".to_string());
        Ok("index-tree".to_string())
    }
    fn worktree_tree(&self, parent: &str) -> Result<String, GitError> {
        self.note(format!("write-tree (temp index off {parent})"));
        Ok("worktree-tree".to_string())
    }
    fn commit_tree(&self, message: &str, tree: &str, parents: &[&str]) -> Result<String, GitError> {
        self.note(format!(
            "commit-tree -p {} -m {message} {tree}",
            parents.join(" -p ")
        ));
        Ok(format!("commit({tree})"))
    }
    fn update_wip_ref(&self, refname: &str, rev: &str, message: &str) -> Result<(), GitError> {
        self.note(format!("update-ref -m {message} {refname} {rev}"));
        Ok(())
    }
    fn trees_differ(&self, _a: &str, b: &str) -> bool {
        self.differing.iter().any(|tree| tree == b)
    }
}

impl RefsOps for FakeService {
    fn rev_verify(&self, rev: &str) -> bool {
        self.existing.iter().any(|known| known == rev)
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
    fn rev_parse(&self, rev: &str) -> Result<String, GitError> {
        assert_eq!(rev, HEAD, "only the branch tip is resolved here");
        if self.refs_unreadable {
            return Err(GitError::Refused("unreadable".to_string()));
        }
        Ok(TIP.to_string())
    }
    fn merge_base(&self, _a: &str, _b: &str) -> Result<String, GitError> {
        if self.refs_unreadable {
            return Err(GitError::Refused("unreadable".to_string()));
        }
        Ok(self.merge_base.clone())
    }
    fn list_refnames(&self) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn remote_tracking_refs(&self, _remote: &str) -> Result<Vec<String>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn delete_ref(&self, _refname: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn update_ref(
        &self,
        _refname: &str,
        _new: &str,
        _reason: &str,
        _old: Option<&str>,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn head_pseudo_refs(&self) -> Vec<String> {
        unreachable!("not exercised by this test file")
    }
    fn abbrev_ref(&self, _rev: &str) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn ref_fullname(&self, _rev: &str) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rev_branch(&self, _rev: &str) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
    fn rev_equal(&self, _a: &str, _b: &str) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn merges_since(&self, _since: &str) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn is_ancestor(&self, _ancestor: &str, _descendant: &str) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn list_refs(
        &self,
        _focus: &str,
        _counts: RefCounts,
        _args: &RefArgs,
        _margin: bool,
    ) -> Result<RefListing, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn cherries(&self, _focus: &str, _reference: &str) -> Result<Vec<CherryCommit>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn cherry_listing(&self, _head: &str, _upstream: &str) -> Result<CherryListing, GitError> {
        unreachable!("not exercised by this test file")
    }
}

fn index_ref() -> String {
    wip_ref(Side::Index, HEAD)
}

fn wtree_ref() -> String {
    wip_ref(Side::Worktree, HEAD)
}

/// The first snapshot a repository ever takes: neither wip ref exists, so
/// each side starts from the branch tip with magit's "start autosaving"
/// commit before its own.
#[test]
fn the_first_snapshot_starts_each_wip_ref_at_the_branch_tip() {
    let service = FakeService::on_main();

    commit(&service, MESSAGE).expect("snapshotted");

    assert_eq!(
        service.calls(),
        vec![
            "write-tree".to_string(),
            format!("commit-tree -p {HEAD} -m start autosaving index {HEAD}^{{tree}}"),
            format!(
                "update-ref -m start autosaving index {} commit({HEAD}^{{tree}})",
                index_ref()
            ),
            format!("commit-tree -p {} -m {MESSAGE} index-tree", index_ref()),
            format!("update-ref -m {MESSAGE} {} commit(index-tree)", index_ref()),
            format!("write-tree (temp index off {HEAD})"),
            format!("commit-tree -p {HEAD} -m start autosaving worktree {HEAD}^{{tree}}"),
            format!(
                "update-ref -m start autosaving worktree {} commit({HEAD}^{{tree}})",
                wtree_ref()
            ),
            format!("commit-tree -p {} -m {MESSAGE} worktree-tree", wtree_ref()),
            format!(
                "update-ref -m {MESSAGE} {} commit(worktree-tree)",
                wtree_ref()
            ),
        ]
    );
}

/// `magit-wip-get-parent`: a wip ref the branch has not outrun is where
/// the next snapshot continues from, so no second "start autosaving"
/// commit is written.
#[test]
fn a_wip_ref_still_ahead_of_the_branch_is_continued_from() {
    let mut service = FakeService::on_main();
    service.existing = vec![index_ref(), wtree_ref()];

    commit(&service, MESSAGE).expect("snapshotted");

    assert!(
        !service
            .calls()
            .iter()
            .any(|call| call.contains("start autosaving")),
        "{:#?}",
        service.calls()
    );
    assert_eq!(
        service.calls()[1],
        format!("commit-tree -p {} -m {MESSAGE} index-tree", index_ref()),
        "the new commit hangs off the wip ref, not the branch"
    );
}

/// The other half of `magit-wip-get-parent`, and the reason wip refs stay
/// collectable: the branch has moved on, `merge-base` no longer lands on
/// its tip, so the snapshot restarts from the tip rather than merging.
#[test]
fn a_wip_ref_the_branch_has_outrun_is_restarted_from_the_tip() {
    let mut service = FakeService::on_main();
    service.existing = vec![index_ref(), wtree_ref()];
    service.merge_base = "an older commit".to_string();

    commit(&service, MESSAGE).expect("snapshotted");

    assert_eq!(
        service.calls()[1],
        format!("commit-tree -p {HEAD} -m start autosaving index {HEAD}^{{tree}}"),
        "back to the branch tip"
    );
}

/// `(when (magit-git-failure "diff-tree" --quiet ...))` - pressing `z r`
/// twice over with nothing touched in between records one snapshot, not
/// two.
#[test]
fn a_side_whose_tree_is_unchanged_writes_nothing() {
    let mut service = FakeService::on_main();
    service.existing = vec![index_ref(), wtree_ref()];
    service.differing = vec!["worktree-tree".to_string()];

    commit(&service, MESSAGE).expect("snapshotted");

    let committed: Vec<String> = service
        .calls()
        .into_iter()
        .filter(|call| call.starts_with("commit-tree"))
        .collect();
    assert_eq!(
        committed,
        vec![format!(
            "commit-tree -p {} -m {MESSAGE} worktree-tree",
            wtree_ref()
        )],
        "only the side that actually changed"
    );
}

/// `when-let`: magit's own guard, which makes an unborn HEAD a no-op
/// rather than a failure.
#[test]
fn an_unresolvable_head_snapshots_nothing_and_says_nothing() {
    let service = FakeService::default();

    commit(&service, MESSAGE).expect("no-op");

    assert!(service.calls().is_empty());
}

/// **Two failed reads are not an answer.** `magit-wip-get-parent` compares
/// `merge-base <wipref> <head>` against `magit-rev-verify <head>`, and this
/// compared `Result::ok()` against `Result::ok()` - so both failing read as
/// `None == None`, i.e. "the wip ref is still reachable from the branch",
/// and the snapshot would have been chained onto a ref nothing verified.
///
/// Magit cannot reach the case at all: `magit-wip-get-ref` has already
/// verified `ref` before this runs. Here the two reads go through the port
/// and can both fail, so the wrong answer has to be refused explicitly -
/// and the safe answer is the branch tip, which is what an unreachable wip
/// ref falls back to anyway.
#[test]
fn two_unreadable_refs_do_not_count_as_a_reachable_wip_ref() {
    let mut service = FakeService::on_main();
    service.existing = vec![index_ref(), wtree_ref()];
    service.refs_unreadable = true;

    commit(&service, MESSAGE).expect("snapshotted");

    assert_eq!(
        service.calls()[1],
        format!("commit-tree -p {HEAD} -m start autosaving index {HEAD}^{{tree}}"),
        "restarted from the branch tip, as an unreachable wip ref is"
    );
}
