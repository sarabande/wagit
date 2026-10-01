//! Shared ref-resolution helpers used by both `log` (unpushed commits) and
//! `status` (upstream name + ahead/behind counts) - kept internal since
//! neither module's public surface needs to expose gix's ref types.

use std::collections::{HashMap, HashSet};

use gix::bstr::ByteSlice;

use crate::wrap;
use wagit_domain::GitError;

fn tracking_ref(
    repo: &gix::Repository,
    direction: gix::remote::Direction,
) -> Option<(gix::refs::FullName, gix::ObjectId)> {
    let head_name = repo.head_name().ok().flatten()?;
    let tracking_ref = repo
        .branch_remote_tracking_ref_name(head_name.as_ref(), direction)?
        .ok()?;
    let full_name = tracking_ref.as_ref().to_owned();
    let mut reference = repo.find_reference(tracking_ref.as_ref()).ok()?;
    let id = reference.peel_to_id().ok()?.detach();
    Some((full_name, id))
}

pub(crate) fn upstream_ref(repo: &gix::Repository) -> Option<(gix::refs::FullName, gix::ObjectId)> {
    tracking_ref(repo, gix::remote::Direction::Fetch)
}

/// The commit `HEAD` resolves to, or `None` when the branch is **unborn** -
/// `git init` done, nothing committed yet, so `refs/heads/<name>` does not
/// exist even though `HEAD` names it.
///
/// `try_peel_to_id`, whose whole contract is "`Ok(None)` if the head is
/// unborn", rather than `head_id().ok()`: an unborn branch is an ordinary
/// state every repository passes through, while a `HEAD` that cannot be
/// read *at all* is a real failure, and `.ok()` would quietly turn the
/// second into the first. Magit draws the same line with
/// `magit-rev-verify "HEAD"`, which is what makes its status buffer render
/// for a repository with no commits instead of erroring.
pub(crate) fn head_commit_id(repo: &gix::Repository) -> Result<Option<gix::ObjectId>, GitError> {
    let mut head = repo.head().map_err(wrap)?;
    Ok(head.try_peel_to_id().map_err(wrap)?.map(|id| id.detach()))
}

/// Whether pulling this branch rebases rather than merges - Magit's own
/// `magit-insert-upstream-branch-header` logic: `branch.<name>.rebase`
/// wins if it's explicitly `true` or `false`; any other value (typically
/// unset) falls back to the global `pull.rebase`.
pub(crate) fn upstream_uses_rebase(repo: &gix::Repository) -> bool {
    let Some(head_name) = repo.head_name().ok().flatten() else {
        return false;
    };
    let Some(branch) = head_name
        .as_bstr()
        .strip_prefix(b"refs/heads/")
        .and_then(|b| b.to_str().ok())
    else {
        return false;
    };
    let config = repo.config_snapshot();
    match config
        .string(&format!("branch.{branch}.rebase"))
        .as_ref()
        .and_then(|v| v.to_str().ok())
    {
        Some("true") => true,
        Some("false") => false,
        _ => config.boolean("pull.rebase").unwrap_or(false),
    }
}

/// The branch's *explicitly configured* push target, if any - deliberately
/// narrower than git's own `@{push}` resolution (which `tracking_ref`'s
/// `Direction::Push` uses), and matching Magit's `magit-get-push-branch`
/// instead: that only consults `branch.<name>.pushRemote` and
/// `remote.pushDefault`, so it stays `None` (and the `Push:` header line
/// stays hidden) whenever push and fetch would resolve to the same
/// upstream - which is the common case under git's default
/// `push.default = simple`, where `@{push}` silently falls back to the
/// fetch upstream and would otherwise make every status buffer show a
/// `Push:` line that's just a duplicate of `Merge:`/`Rebase:`.
/// `branch.<branch>.remote` - the remote the current branch tracks, which
/// is the first thing `magit-get-current-remote` tries.
pub(crate) fn upstream_remote_name(repo: &gix::Repository) -> Option<String> {
    let head_name = repo.head_name().ok().flatten()?;
    let branch = head_name
        .as_bstr()
        .strip_prefix(b"refs/heads/")?
        .to_str()
        .ok()?;
    repo.config_snapshot()
        .string(&format!("branch.{branch}.remote"))
        .map(|value| value.to_string())
}

/// The remote name `magit-fetch-from-pushremote` would use:
/// `branch.<name>.pushRemote`, else `remote.pushDefault`. `None` when
/// neither is configured, in which case fetching falls back to plain
/// `git fetch` - the same target the upstream row would have used, which
/// is what git itself does when no push remote is set.
pub(crate) fn push_remote_name(repo: &gix::Repository) -> Option<String> {
    let head_name = repo.head_name().ok().flatten()?;
    let branch = head_name
        .as_bstr()
        .strip_prefix(b"refs/heads/")?
        .to_str()
        .ok()?;
    let config = repo.config_snapshot();
    config
        .string(&format!("branch.{branch}.pushRemote"))
        .or_else(|| config.string("remote.pushDefault"))
        .map(|value| value.to_string())
}

pub(crate) fn push_ref(repo: &gix::Repository) -> Option<(gix::refs::FullName, gix::ObjectId)> {
    let head_name = repo.head_name().ok().flatten()?;
    let branch = head_name
        .as_bstr()
        .strip_prefix(b"refs/heads/")?
        .to_str()
        .ok()?;

    let config = repo.config_snapshot();
    let remote = config
        .string(&format!("branch.{branch}.pushRemote"))
        .or_else(|| config.string("remote.pushDefault"))?;

    let target = format!("refs/remotes/{remote}/{branch}");
    let mut reference = repo.find_reference(target.as_str()).ok()?;
    let full_name = reference.name().to_owned();
    let id = reference.peel_to_id().ok()?.detach();
    Some((full_name, id))
}

/// Every ref pointing at each commit it resolves to, as display labels -
/// Magit's `%d` log decoration (`ca64ba6 main second commit not pushed`).
/// Built once and looked up per commit rather than queried per commit,
/// since it's the same handful of refs regardless of which commit asks.
/// Local branches sort before remote-tracking branches before tags simply
/// because `refs/heads/` < `refs/remotes/` < `refs/tags/` lexically, which
/// happens to match git's own decoration order.
///
/// Deliberately *not* `git log --decorate`'s literal text: Magit's own
/// `magit-format-ref-labels` immediately strips both `"tag: "` and
/// `"HEAD -> "` back out again, since it marks the checked-out branch (and
/// tags) with a distinct face instead of a text prefix. A detached HEAD
/// gets Magit's own stand-in for that face, a bare `"@"`, rather than the
/// word "HEAD".
pub(crate) fn decorations(repo: &gix::Repository) -> HashMap<gix::ObjectId, Vec<String>> {
    let mut map: HashMap<gix::ObjectId, Vec<String>> = HashMap::new();
    let current_branch = repo.head_name().ok().flatten();

    let Ok(platform) = repo.references() else {
        return map;
    };
    let Ok(refs) = platform.all() else { return map };
    for reference in refs.flatten() {
        let mut reference = reference;
        let full = reference.name().as_bstr().to_owned();
        let label = if let Some(short) = full.strip_prefix(b"refs/heads/") {
            short.to_str_lossy().into_owned()
        } else if let Some(short) = full.strip_prefix(b"refs/remotes/") {
            let label = short.to_str_lossy().into_owned();
            // A remote's symbolic HEAD is dropped, not shown beside the
            // branch it points at: `magit-format-ref-labels` filters every
            // remote ref whose branch part is `HEAD`
            // (`(and (not (equal b "HEAD")) ...)`). `git log --decorate`
            // does list it, so this is Magit diverging from git, and wagit
            // followed git - a clone's `origin/HEAD` printed beside
            // `origin/main` on every commit they share.
            if label.rsplit_once('/').map(|(_, b)| b) == Some("HEAD") {
                continue;
            }
            label
        } else if let Some(short) = full.strip_prefix(b"refs/tags/") {
            short.to_str_lossy().into_owned()
        } else {
            continue;
        };
        if let Ok(id) = reference.peel_to_id() {
            map.entry(id.detach()).or_default().push(label);
        }
    }
    if current_branch.is_none() {
        if let Ok(head_id) = repo.head_id() {
            map.entry(head_id.detach())
                .or_default()
                .insert(0, "@".to_string());
        }
    }
    map
}

/// A commit's subject line (`git log --format=%s` equivalent) - shared by
/// `status`'s Head:/Merge:/Push: header summaries and `log`'s commit list.
pub(crate) fn commit_summary(
    repo: &gix::Repository,
    id: gix::ObjectId,
) -> Result<String, GitError> {
    let commit = repo.find_commit(id).map_err(wrap)?;
    Ok(commit
        .message()
        .map_err(wrap)?
        .title
        .to_str_lossy()
        .trim_end()
        .to_string())
}

/// A blob's content as text - shared by `status` (index/HEAD blobs) and
/// `log::commit_diff` (parent/commit tree blobs).
pub(crate) fn blob_text(repo: &gix::Repository, id: gix::ObjectId) -> Result<String, GitError> {
    Ok(String::from_utf8_lossy(&repo.find_blob(id).map_err(wrap)?.data).into_owned())
}

/// How far `head` is ahead of and behind `upstream`, as a true set
/// difference over reachability. Shared by `status` (the header's one
/// branch) and `show_refs` (every local branch against its own upstream) -
/// one implementation, so the refs buffer and the header cannot disagree
/// about the same pair.
pub(crate) fn ahead_behind(
    repo: &gix::Repository,
    head: gix::ObjectId,
    upstream: gix::ObjectId,
) -> Result<(u32, u32), GitError> {
    let head_ids = reachable_ids(repo, head)?;
    let upstream_ids = reachable_ids(repo, upstream)?;
    let ahead = head_ids
        .iter()
        .filter(|id| !upstream_ids.contains(*id))
        .count() as u32;
    let behind = upstream_ids
        .iter()
        .filter(|id| !head_ids.contains(*id))
        .count() as u32;
    Ok((ahead, behind))
}

/// Every commit reachable from `tip`, as a set - the basis for computing
/// ahead/behind counts and unpushed commits as a true set difference.
///
/// Deliberately not `with_pruned()`: that's a commit-*time* cutoff
/// heuristic, not exact ancestor exclusion - it misses an ancestor that
/// happens to share the same (second-granularity) commit time as the
/// pruned tip, which real commits can (two commits made within the same
/// second - common in fast test setups, and possible for real history via
/// rebase/cherry-pick preserving original timestamps).
pub(crate) fn reachable_ids(
    repo: &gix::Repository,
    tip: gix::ObjectId,
) -> Result<HashSet<gix::ObjectId>, GitError> {
    repo.rev_walk([tip])
        .all()
        .map_err(wrap)?
        .map(|info| Ok(info.map_err(wrap)?.id))
        .collect()
}

/// The tree of a named revision, **peeled**.
///
/// `rev_parse_single` rather than a reference lookup, so the revision can
/// be anything git accepts - `HEAD~1`, a tag, a bare sha - which is what
/// the `d r` prompt lets through.
///
/// **The peel is the whole point.** An *annotated* tag names a tag object,
/// and `find_commit` on one fails outright with "was supposed to be of
/// kind commit, but was kind tag" - so `d r v1.0` and `d r v1.0..HEAD`
/// both errored instead of diffing, while a *lightweight* tag worked.
/// Whether the row worked depended on how the tag had been made.
///
/// **One helper for two callers, because the bug was what a second copy
/// cost.** `status::diff_worktree`'s base and `log::diff_range`'s two
/// sides ask the identical question; they were four duplicated lines, the
/// first was fixed for a bare revision, and the range kept the fault.
///
/// A tag row's own sha is peeled where it is built (`show_refs.rs`, "a
/// tag row visits the commit"), so the rows that pass a resolved sha
/// never see a tag object. What passes *typed* revisions is a different
/// set - see [`rev_commit`], which they go through.
pub(crate) fn rev_tree<'repo>(
    repo: &'repo gix::Repository,
    rev: &str,
) -> Result<gix::Tree<'repo>, GitError> {
    rev_commit(repo, rev)?.tree().map_err(wrap)
}

/// The commit a revision names, **peeled** - see [`rev_tree`], which is
/// this plus `.tree()`.
///
/// Every read that takes a *typed* revision belongs here. #118 fixed the
/// two diff reads and recorded, in a doc comment, that the remaining
/// `rev_parse_single` + `find_commit` pairs were "fed an already-resolved
/// sha rather than user text". **Two of the three were not**, and a review
/// caught the claim: `d c`'s own step and `X f`'s file picker are both
/// `Match::NonEmpty`, so a release tag is an ordinary thing to type at
/// either. `revision_files` was the worse of the two, since its caller
/// `unwrap_or_default()`s the result - an annotated tag gave an *empty
/// file picker* rather than an error.
///
/// The lesson is the one this repo keeps recording: a reason asserted in
/// a doc comment is not a verified reason. `log::commit_diff` really is
/// sha-fed, and is left alone on that basis - checked, this time.
pub(crate) fn rev_commit<'repo>(
    repo: &'repo gix::Repository,
    rev: &str,
) -> Result<gix::Commit<'repo>, GitError> {
    Ok(repo
        .rev_parse_single(rev)
        .map_err(wrap)?
        .object()
        .map_err(wrap)?
        .peel_to_kind(gix::object::Kind::Commit)
        .map_err(wrap)?
        .into_commit())
}
