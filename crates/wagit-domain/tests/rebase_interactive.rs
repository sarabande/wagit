//! What `r i`/`r m`/`r w`/`r k` *decide* before git is involved:
//! magit-rebase-interactive-1's `cond`, and which of the two invocations
//! the row asked for.
//!
//! Whether git then does the right thing is a separate question, answered
//! against a real repository in `wagit-git/tests/rebase_todo.rs`.

mod fake;

use std::cell::RefCell;

use fake::{Call, Recorder};
use wagit_domain::GitError;
use wagit_domain::rebase::{
    Base, ContinueChecks, PUBLISHED_BRANCHES, Questions, TodoAction, continue_checks, interactive,
    questions,
};
use wagit_domain::service::{RebaseOps, RebaseOptions, RefsOps, StatusOps};
use wagit_domain::types::{
    Branch, ChangeKind, CherryCommit, CherryListing, Commit, EntryMode, FileEntry, LogArgs,
    LogEntry, RefArgs, RefCounts, RefListing, ReflogEntry, StatusRead,
};

/// A commit that is an ancestor of HEAD and has a parent - the ordinary
/// case, which every test varies from rather than restates.
const COMMIT: &str = "deadbeef";

#[derive(Default)]
struct FakeService {
    recorder: Recorder,
    /// `magit-rev-ancestor-p commit "HEAD"`.
    ancestor_of_head: bool,
    /// Revisions `rev_verify` resolves. The preamble asks it about
    /// `<commit>^`, which is how "has parents" is answered.
    resolves: RefCell<Vec<String>>,
    /// The published branches the commit has already reached -
    /// `magit-list-publishing-branches`, which is `is_ancestor` against
    /// each name in `magit-published-branches`.
    reached: Vec<String>,
    /// Which of those have nothing on top of the commit -
    /// `magit-rev-equal`, a *tree* comparison.
    level_with_commit: Vec<String>,
    /// `rev-list --merges <since>..HEAD` finding something, keyed by the
    /// `since` it was asked about, so a test can prove which end of the
    /// range the row used.
    merges_after: Option<String>,
    /// `.git/rebase-merge/orig-head`, and `None` for the two cases magit's
    /// `file-exists-p` guard covers: no rebase, or a `rebase-apply` one.
    orig_head: Option<String>,
    /// What `status()` reports on each side. `continue_checks` reads only
    /// whether they are empty.
    staged: Vec<String>,
    unstaged: Vec<String>,
}

impl FakeService {
    fn ordinary() -> Self {
        FakeService {
            ancestor_of_head: true,
            resolves: RefCell::new(vec![format!("{COMMIT}^")]),
            ..Default::default()
        }
    }

    /// A repository's very first commit: reachable, but with no parent for
    /// the rebase to start from.
    fn root_commit() -> Self {
        FakeService {
            ancestor_of_head: true,
            ..Default::default()
        }
    }

    fn on_another_branch() -> Self {
        FakeService::default()
    }
}

impl RefsOps for FakeService {
    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> bool {
        if descendant == "HEAD" {
            return self.ancestor_of_head;
        }
        // `magit-list-publishing-branches` asks the other way round: is
        // the commit already on this published branch. The four rows ask
        // about the selected commit; `r r`'s own assert asks about the
        // rebase's orig-head, which is the point of naming both here.
        assert!(
            ancestor == COMMIT || Some(ancestor) == self.orig_head.as_deref(),
            "publishing branches are asked about the commit or the orig-head, not {ancestor}"
        );
        self.reached.iter().any(|name| name == descendant)
    }
    fn rev_verify(&self, rev: &str) -> bool {
        self.resolves.borrow().iter().any(|known| known == rev)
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
    fn special_refnames(&self) -> Vec<String> {
        Vec::new()
    }
    fn rev_subject(&self, _rev: &str) -> Option<String> {
        None
    }
    fn rev_abbrev(&self, _rev: &str) -> Option<String> {
        None
    }
    fn rev_parse(&self, _rev: &str) -> Result<String, GitError> {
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
    fn rev_equal(&self, a: &str, b: &str) -> bool {
        assert_eq!(b, COMMIT, "the commit is the right-hand side");
        self.level_with_commit.iter().any(|name| name == a)
    }
    fn merges_since(&self, since: &str) -> bool {
        self.merges_after.as_deref() == Some(since)
    }
    fn merge_base(&self, _a: &str, _b: &str) -> Result<String, GitError> {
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

impl RebaseOps for FakeService {
    fn rebase_interactive(&self, base: &Base, _o: &RebaseOptions) -> Result<(), GitError> {
        self.recorder
            .record(Call::RebaseInteractive { base: base.clone() });
        Ok(())
    }
    fn rebase_todo(
        &self,
        base: &Base,
        action: TodoAction,
        commit: &str,
        _o: &RebaseOptions,
    ) -> Result<(), GitError> {
        self.recorder.record(Call::RebaseTodo {
            base: base.clone(),
            action,
            commit: commit.to_string(),
        });
        Ok(())
    }
    fn rebase_autosquash(&self, _target: &str) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_in_progress(&self) -> bool {
        unreachable!("not exercised by this test file")
    }
    fn rebase(&self, _o: &RebaseOptions) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_subset(
        &self,
        _newbase: &str,
        _start: &str,
        _o: &RebaseOptions,
    ) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_continue(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_skip(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_abort(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_edit_todo(&self) -> Result<(), GitError> {
        unreachable!("not exercised by this test file")
    }
    fn rebase_merge_orig_head(&self) -> Option<String> {
        self.orig_head.clone()
    }
    fn rebase_head_name(&self) -> Option<String> {
        unreachable!("not exercised by this test file")
    }
}

/// One entry, since `continue_checks` only asks whether the lists are
/// empty - which side a path is on is the whole of what it reads.
fn entry(path: &str) -> FileEntry {
    FileEntry {
        path: path.to_string(),
        old_path: None,
        kind: ChangeKind::Modified,
        mode: EntryMode::Regular,
        hunks: Vec::new(),
    }
}

impl StatusOps for FakeService {
    fn status(&self) -> Result<StatusRead, GitError> {
        Ok((
            // `continue_checks` reads neither the branch nor the untracked
            // list; only the two sides below decide anything.
            Branch {
                name: "main".to_string(),
                unborn: false,
                upstream: None,
                ahead: 0,
                behind: 0,
                head_summary: None,
                upstream_summary: None,
                upstream_rebase: false,
                push_remote: None,
                push_summary: None,
                tag: None,
                next_tag: None,
            },
            Vec::new(),
            self.unstaged.iter().map(|p| entry(p)).collect(),
            self.staged.iter().map(|p| entry(p)).collect(),
        ))
    }
    fn recent_commits(&self, _limit: usize) -> Result<Vec<Commit>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn log_entries(&self, _args: &LogArgs, _shortstat: bool) -> Result<Vec<LogEntry>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn commit_shortstats(
        &self,
        _revs: &[String],
    ) -> Result<Vec<Option<wagit_domain::types::ShortStat>>, GitError> {
        { unreachable!("not exercised by this test file") }
    }
    fn reflog_entries(
        &self,
        _refname: &str,
        _limit: Option<usize>,
    ) -> Result<Vec<ReflogEntry>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpushed_commits(&self) -> Result<Vec<Commit>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpulled_commits(&self) -> Result<Vec<Commit>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpushed_to_push_remote(&self) -> Result<Vec<Commit>, GitError> {
        unreachable!("not exercised by this test file")
    }
    fn unpulled_from_push_remote(&self) -> Result<Vec<Commit>, GitError> {
        unreachable!("not exercised by this test file")
    }
}

fn switches() -> RebaseOptions<'static> {
    RebaseOptions {
        keep_empty: false,
        update_refs: false,
        committer_date_is_author_date: false,
        ignore_date: false,
        autosquash: false,
        autostash: false,
        no_verify: false,
        interactive: false,
        rebase_merges: None,
        onto: "",
    }
}

/// `r i`, whose EDITOR argument is nil: no rewriting, and the rebase
/// starts one commit *before* the one point was on, so that commit is the
/// todo's first line.
#[test]
fn an_interactive_rebase_starts_from_the_commits_parent() {
    let service = FakeService::ordinary();

    interactive(&service, COMMIT, None, &switches()).expect("started");

    assert_eq!(
        service.recorder.only_call(),
        Call::RebaseInteractive {
            base: Base::Since(format!("{COMMIT}^")),
        }
    );
}

/// The first commit in a repository has no parent to name, so magit
/// prepends `--root` instead of appending `^`.
#[test]
fn a_commit_with_no_parent_starts_from_the_root() {
    let service = FakeService::root_commit();

    interactive(&service, COMMIT, None, &switches()).expect("started");

    assert_eq!(
        service.recorder.only_call(),
        Call::RebaseInteractive { base: Base::Root }
    );
}

/// `user-error "%s isn't an ancestor of HEAD"`, raised before git is run
/// at all - which is the half worth pinning, since a rebase that started
/// and then failed would leave state behind.
#[test]
fn a_commit_that_is_not_an_ancestor_of_head_never_reaches_git() {
    let service = FakeService::on_another_branch();

    let error = interactive(&service, COMMIT, None, &switches()).expect_err("refused");

    assert_eq!(error.to_string(), "deadbeef isn't an ancestor of HEAD");
    assert!(
        service.recorder.calls().is_empty(),
        "nothing should have run"
    );
}

/// `r m`/`r w`/`r k`: the same preamble, and the commit carried through to
/// the rewriter - which needs it by name, not merely as the base.
#[test]
fn a_rewriting_row_names_both_its_action_and_its_commit() {
    for action in [TodoAction::Edit, TodoAction::Reword, TodoAction::Remove] {
        let service = FakeService::ordinary();

        interactive(&service, COMMIT, Some(action), &switches()).expect("started");

        assert_eq!(
            service.recorder.only_call(),
            Call::RebaseTodo {
                base: Base::Since(format!("{COMMIT}^")),
                action,
                commit: COMMIT.to_string(),
            }
        );
    }
}

// -- `magit-rebase-interactive-assert` ------------------------------------

impl FakeService {
    fn published_on(mut self, branches: &[&str]) -> Self {
        self.reached = branches.iter().map(|b| b.to_string()).collect();
        self
    }

    fn level_with_the_commit(mut self, branches: &[&str]) -> Self {
        self.level_with_commit = branches.iter().map(|b| b.to_string()).collect();
        self
    }

    fn merge_after(mut self, since: &str) -> Self {
        self.merges_after = Some(since.to_string());
        self
    }
}

const SINCE: &str = "deadbeef^";

fn parent() -> Base {
    Base::Since(SINCE.to_string())
}

/// The ordinary case: nothing published, no merges, nothing to ask.
#[test]
fn a_commit_nobody_has_seen_is_rebased_without_a_question() {
    let service = FakeService::ordinary();

    let asked = questions(
        &service,
        COMMIT,
        &parent(),
        PUBLISHED_BRANCHES,
        false,
        false,
    );

    assert_eq!(asked, Questions::default());
}

/// `magit-list-publishing-branches` filters `magit-published-branches` -
/// whose default is the single name `origin/master` - by whether the
/// commit has already reached it.
#[test]
fn a_commit_that_reached_a_published_branch_is_confirmed() {
    let service = FakeService::ordinary().published_on(&["origin/master"]);

    let asked = questions(
        &service,
        COMMIT,
        &parent(),
        PUBLISHED_BRANCHES,
        false,
        false,
    );

    assert_eq!(asked.published, vec!["origin/master".to_string()]);
}

/// The `delay-edit-confirm` argument, which `i` and `m` pass and `w` and
/// `k` do not. Magit's own comment: the user may have stopped at a
/// published commit merely to add new commits *after* it, so where every
/// publishing branch is level with the commit there is nothing being
/// modified yet.
#[test]
fn a_delayed_confirmation_is_skipped_while_the_published_branch_is_level_with_the_commit() {
    let service = FakeService::ordinary()
        .published_on(&["origin/master"])
        .level_with_the_commit(&["origin/master"]);

    let delayed = questions(&service, COMMIT, &parent(), PUBLISHED_BRANCHES, true, false);
    let immediate = questions(
        &service,
        COMMIT,
        &parent(),
        PUBLISHED_BRANCHES,
        false,
        false,
    );

    assert!(
        delayed.published.is_empty(),
        "nothing published is at risk yet"
    );
    assert_eq!(
        immediate.published,
        vec!["origin/master".to_string()],
        "`w` and `k` ask anyway - they rewrite the commit itself"
    );
}

/// `(not (all (##magit-rev-equal % commit) branches))` - *every* one of
/// them has to be level for the delay to apply, so one branch carrying
/// commits past it brings the question back.
#[test]
fn a_published_branch_ahead_of_the_commit_asks_even_when_delayed() {
    let service = FakeService::ordinary()
        .published_on(&["origin/master", "origin/next"])
        .level_with_the_commit(&["origin/master"]);

    let asked = questions(
        &service,
        COMMIT,
        &parent(),
        &["origin/master", "origin/next"],
        true,
        false,
    );

    assert_eq!(
        asked.published,
        vec!["origin/master".to_string(), "origin/next".to_string()]
    );
}

/// The second question: `rev-list --merges SINCE..HEAD`, where SINCE is
/// where the rebase starts - the commit's parent.
#[test]
fn a_merge_inside_the_rebase_range_is_asked_about() {
    let service = FakeService::ordinary().merge_after(SINCE);

    let asked = questions(
        &service,
        COMMIT,
        &parent(),
        PUBLISHED_BRANCHES,
        false,
        false,
    );

    assert!(asked.merge_in_range);
}

/// With `--root` there is no parent to name, so the range starts at the
/// commit itself - and a row that asked about `<commit>^` there would be
/// asking about a revision that does not resolve.
#[test]
fn the_range_starts_at_the_commit_itself_when_there_is_no_parent() {
    let service = FakeService::ordinary().merge_after(COMMIT);

    let asked = questions(
        &service,
        COMMIT,
        &Base::Root,
        PUBLISHED_BRANCHES,
        false,
        false,
    );

    assert!(asked.merge_in_range);
}

/// `(and ... (not rebase-merges))` - a rebase told to keep the merges has
/// no reason to warn about them.
#[test]
fn rebase_merges_silences_the_merge_question() {
    let service = FakeService::ordinary().merge_after(SINCE);

    let asked = questions(&service, COMMIT, &parent(), PUBLISHED_BRANCHES, false, true);

    assert!(!asked.merge_in_range);
}

// ── `r r`, `magit-rebase-continue`'s preamble ──────────────────────────
//
// A different assert from the four rows' above: singular wording, asked
// about `.git/rebase-merge/orig-head` rather than the selected commit, and
// tagged `amend-published` rather than `rebase-published`.

/// The rebase whose orig-head these tests ask about. Deliberately not
/// [`COMMIT`]: the fake's `is_ancestor` accepts either and names which it
/// got, so a `continue_checks` that asked about the wrong one would trip
/// its assertion rather than quietly agree.
const ORIG_HEAD: &str = "0rig4ead";

fn mid_rebase() -> FakeService {
    FakeService {
        orig_head: Some(ORIG_HEAD.to_string()),
        staged: vec!["a.txt".to_string()],
        ..Default::default()
    }
}

/// `((magit-anything-unstaged-p t) (user-error ...))` is an arm of the
/// `cond`, so it wins outright - the assert below it never runs, and a
/// question is never asked on the way to the refusal.
#[test]
fn unstaged_changes_refuse_and_stop_the_preamble_there() {
    let service = FakeService {
        unstaged: vec!["b.txt".to_string()],
        reached: vec!["origin/master".to_string()],
        ..mid_rebase()
    };

    let checks = continue_checks(&service, PUBLISHED_BRANCHES, false).expect("checks");

    assert_eq!(
        checks,
        ContinueChecks {
            unstaged: true,
            amend_published: Vec::new(),
        },
        "the refusal arm is reached first, so nothing is asked"
    );
}

/// The whole `when`: something staged, a `rebase-merge` under way, the
/// memo silent, and the orig-head already on a published branch.
#[test]
fn a_staged_change_over_a_published_commit_asks() {
    let service = FakeService {
        reached: vec!["origin/master".to_string()],
        ..mid_rebase()
    };

    let checks = continue_checks(&service, PUBLISHED_BRANCHES, false).expect("checks");

    assert_eq!(checks.amend_published, vec!["origin/master".to_string()]);
    assert!(!checks.unstaged);
}

/// `(magit-anything-staged-p)` - with nothing staged there is nothing to
/// fold into the published commit, so magit asks nothing even though the
/// commit is published.
#[test]
fn nothing_staged_asks_nothing() {
    let service = FakeService {
        staged: Vec::new(),
        reached: vec!["origin/master".to_string()],
        ..mid_rebase()
    };

    let checks = continue_checks(&service, PUBLISHED_BRANCHES, false).expect("checks");

    assert!(checks.amend_published.is_empty());
}

/// `(file-exists-p (expand-file-name "rebase-merge" dir))` - magit's guard
/// names `rebase-merge`, so an `am`-style `rebase-apply` reaches no assert
/// at all. `None` from the port is that file not being there.
#[test]
fn a_rebase_apply_rebase_asks_nothing() {
    let service = FakeService {
        orig_head: None,
        reached: vec!["origin/master".to_string()],
        ..mid_rebase()
    };

    let checks = continue_checks(&service, PUBLISHED_BRANCHES, false).expect("checks");

    assert!(checks.amend_published.is_empty());
}

/// `(not (member (magit-toplevel) magit--rebase-public-edit-confirmed))` -
/// the rebase that is running already asked the `rebase-published`
/// question and got an answer, so `r r` does not ask again.
#[test]
fn the_memo_suppresses_the_question_it_was_set_for() {
    let service = FakeService {
        reached: vec!["origin/master".to_string()],
        ..mid_rebase()
    };

    let asked = continue_checks(&service, PUBLISHED_BRANCHES, false).expect("checks");
    let suppressed = continue_checks(&service, PUBLISHED_BRANCHES, true).expect("checks");

    assert_eq!(asked.amend_published, vec!["origin/master".to_string()]);
    assert!(
        suppressed.amend_published.is_empty(),
        "the same repository, answered once already"
    );
}

/// An unpublished orig-head: every guard passes and the question is still
/// not asked, because `magit-commit-amend-assert`'s own `when-let` finds
/// no branches.
#[test]
fn an_unpublished_commit_asks_nothing() {
    let service = mid_rebase();

    let checks = continue_checks(&service, PUBLISHED_BRANCHES, false).expect("checks");

    assert!(checks.amend_published.is_empty());
}
