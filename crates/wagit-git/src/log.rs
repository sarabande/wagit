//! Recent-commit and unpushed-commit listings via gix's revwalk.

use std::collections::HashMap;

use gix::object::tree::diff::{Action, Change};
use gix::revision::walk::{Info, Sorting};
use gix::traverse::commit::simple::CommitTimeOrder;

use crate::wrap;
use wagit_domain::GitError;
use wagit_domain::types::{ChangeKind, Commit, DiffArgs, FileEntry, LogArgs, LogEntry};

fn to_commit(
    repo: &gix::Repository,
    info: Info<'_>,
    decorations: &HashMap<gix::ObjectId, Vec<String>>,
) -> Result<Commit, GitError> {
    let sha = info.id().shorten_or_id().to_string();
    let summary = crate::refs::commit_summary(repo, info.id)?;
    let decoration = decorations.get(&info.id).map(|labels| labels.join(", "));
    // The margin's two fields. Both come off the author signature, which is
    // what magit's margin reads by default.
    let (author, date) = match info.object() {
        Ok(commit) => match commit.author() {
            Ok(sig) => (
                sig.name.to_string(),
                sig.time().map(|t| t.seconds).unwrap_or_default(),
            ),
            Err(_) => (String::new(), 0),
        },
        Err(_) => (String::new(), 0),
    };
    Ok(Commit {
        sha,
        summary,
        decoration,
        author,
        date,
    })
}

/// A commit's author name and author date, by any revision spelling -
/// the two fields magit's margin reads, resolved the same way `commit_row`
/// resolves them for a log row.
pub fn author_of(repository: &crate::Repository, rev: &str) -> Option<(String, i64)> {
    let repo = repository.gix();
    let id = repo.rev_parse_single(rev).ok()?;
    let commit = repo.find_commit(id.detach()).ok()?;
    let sig = commit.author().ok()?;
    Some((
        sig.name.to_string(),
        sig.time().map(|t| t.seconds).unwrap_or_default(),
    ))
}

pub fn recent_commits(
    repository: &crate::Repository,
    limit: usize,
) -> Result<Vec<Commit>, GitError> {
    let repo = repository.gix();
    // An unborn branch has no commits to list, which is a state to render
    // rather than a failure - this `?` used to propagate all the way out
    // of `build_snapshot`, so `git init` followed by `wagit` exited before
    // drawing anything at all.
    let Some(head_id) = crate::refs::head_commit_id(repo)? else {
        return Ok(Vec::new());
    };
    let decorations = crate::refs::decorations(repo);

    repo.rev_walk([head_id])
        .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
        .all()
        .map_err(wrap)?
        .take(limit)
        .map(|info| to_commit(repo, info.map_err(wrap)?, &decorations))
        .collect()
}

/// The log buffer's own read: `git log --graph`, one entry per *line*.
///
/// Separate from [`recent_commits`] rather than replacing it because only
/// the log buffer draws a graph - magit passes `--graph` in
/// `magit-log-mode`'s default arguments and passes it to none of the four
/// status commit sections, which keep their gix walks.
pub fn entries(repository: &crate::Repository, args: &LogArgs) -> Result<Vec<LogEntry>, GitError> {
    let text = crate::commands::log_graph(repository.workdir(), args)?;
    let repo = repository.gix();
    // `--decorate` off means not looking ref labels up at all, rather than
    // dropping a flag: wagit reads them from gix keyed by `%H`, not `%D`.
    let decorations = if args.decorate {
        crate::refs::decorations(repo)
    } else {
        Default::default()
    };
    Ok(crate::graph::parse(&text, |full| {
        gix::ObjectId::from_hex(full.as_bytes())
            .ok()
            .and_then(|id| decorations.get(&id))
            .map(|labels| labels.join(", "))
    }))
}

/// `git log <exclude>..<tip>`: commits reachable from `tip` but not from
/// `exclude`, newest first.
///
/// All four of magit's unpushed/unpulled status sections are this same
/// question asked with the two ends swapped - `@{upstream}..` and
/// `..@{upstream}`, `@{push}..` and `..@{push}` - so they share one walk
/// rather than four near-copies.
///
/// `exclude` is optional because one end can be missing where the other is
/// not: on an unborn branch there is no HEAD to subtract, and everything
/// the upstream has is unpulled.
fn commits_excluding(
    repo: &gix::Repository,
    tip: gix::ObjectId,
    exclude: Option<gix::ObjectId>,
) -> Result<Vec<Commit>, GitError> {
    let excluded = match exclude {
        Some(id) => crate::refs::reachable_ids(repo, id)?,
        None => Default::default(),
    };
    let decorations = crate::refs::decorations(repo);

    repo.rev_walk([tip])
        .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
        .all()
        .map_err(wrap)?
        .filter_map(|info| match info {
            Ok(info) if excluded.contains(&info.id) => None,
            Ok(info) => Some(to_commit(repo, info, &decorations)),
            Err(e) => Some(Err(wrap(e))),
        })
        .collect()
}

/// Commits reachable from HEAD but not from the upstream tracking branch.
/// Returns an empty list (rather than every commit ever made) when no
/// upstream is configured - "unpushed relative to nothing" isn't a
/// meaningful answer, and callers already gate on `Branch.upstream` before
/// asking (see `snapshot::shows_unpushed`).
pub fn unpushed_commits(repository: &crate::Repository) -> Result<Vec<Commit>, GitError> {
    let repo = repository.gix();
    let Some((_, upstream)) = crate::refs::upstream_ref(repo) else {
        return Ok(Vec::new());
    };
    // Nothing can be unpushed before the first commit, even with an
    // upstream configured - which is reachable, since `branch.<n>.merge`
    // is only config.
    let Some(head_id) = crate::refs::head_commit_id(repo)? else {
        return Ok(Vec::new());
    };
    commits_excluding(repo, head_id, Some(upstream))
}

/// Magit's `Unpulled from <upstream>`: `..@{upstream}` - what the upstream
/// has that HEAD does not.
pub fn unpulled_commits(repository: &crate::Repository) -> Result<Vec<Commit>, GitError> {
    let repo = repository.gix();
    let Some((_, upstream)) = crate::refs::upstream_ref(repo) else {
        return Ok(Vec::new());
    };
    // Not `head_id().ok()`: on an unborn branch that yields `None`, which
    // `commits_excluding` reads as "exclude nothing" and so returns the
    // upstream's *entire* history as unpulled. Magit shows no such
    // section - its `..@{upstream}` revision is `fatal: no such branch:
    // '..'` before the first commit, so the section comes back empty.
    let Some(head_id) = crate::refs::head_commit_id(repo)? else {
        return Ok(Vec::new());
    };
    commits_excluding(repo, upstream, Some(head_id))
}

/// Magit's `Unpushed to <push-remote>`: `@{push}..`. Empty when no push
/// remote resolves - `refs::push_ref` already answers that.
pub fn unpushed_to_push_remote(repository: &crate::Repository) -> Result<Vec<Commit>, GitError> {
    let repo = repository.gix();
    let Some((_, push)) = crate::refs::push_ref(repo) else {
        return Ok(Vec::new());
    };
    let Some(head_id) = crate::refs::head_commit_id(repo)? else {
        return Ok(Vec::new());
    };
    commits_excluding(repo, head_id, Some(push))
}

/// Magit's `Unpulled from <push-remote>`: `..@{push}`.
pub fn unpulled_from_push_remote(repository: &crate::Repository) -> Result<Vec<Commit>, GitError> {
    let repo = repository.gix();
    let Some((_, push)) = crate::refs::push_ref(repo) else {
        return Ok(Vec::new());
    };
    let Some(head_id) = crate::refs::head_commit_id(repo)? else {
        return Ok(Vec::new());
    };
    commits_excluding(repo, push, Some(head_id))
}

/// gix's tree-to-tree diff emits a change for a whole added/deleted/renamed
/// directory itself (`entry_mode` pointing at a tree object), in addition to
/// separately recursing into it and emitting one change per blob inside -
/// so every arm here has to ignore tree-mode changes rather than assume
/// `id`/`previous_id`/`source_id` always name a blob.
fn entry_from_tree_change(
    args: &DiffArgs,
    repo: &gix::Repository,
    change: Change<'_, '_, '_>,
) -> Result<Option<FileEntry>, GitError> {
    match change {
        Change::Addition {
            entry_mode,
            location,
            id,
            ..
        } => {
            if entry_mode.is_tree() {
                return Ok(None);
            }
            let new = crate::refs::blob_text(repo, id.detach())?;
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: None,
                kind: ChangeKind::Added,
                mode: crate::status::tree_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts("", &new, args),
            }))
        }
        Change::Deletion {
            entry_mode,
            location,
            id,
            ..
        } => {
            if entry_mode.is_tree() {
                return Ok(None);
            }
            let old = crate::refs::blob_text(repo, id.detach())?;
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: None,
                kind: ChangeKind::Deleted,
                mode: crate::status::tree_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts(&old, "", args),
            }))
        }
        Change::Modification {
            entry_mode,
            location,
            previous_id,
            id,
            ..
        } => {
            if entry_mode.is_tree() {
                return Ok(None);
            }
            let old = crate::refs::blob_text(repo, previous_id.detach())?;
            let new = crate::refs::blob_text(repo, id.detach())?;
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: None,
                kind: ChangeKind::Modified,
                mode: crate::status::tree_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts(&old, &new, args),
            }))
        }
        Change::Rewrite {
            entry_mode,
            source_location,
            source_id,
            location,
            id,
            copy,
            ..
        } => {
            if entry_mode.is_tree() {
                return Ok(None);
            }
            let old = crate::refs::blob_text(repo, source_id.detach())?;
            let new = crate::refs::blob_text(repo, id.detach())?;
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: Some(source_location.to_string()),
                kind: if copy {
                    ChangeKind::Copied
                } else {
                    ChangeKind::Renamed
                },
                mode: crate::status::tree_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts(&old, &new, args),
            }))
        }
    }
}

/// A single commit's file-level diff against its first parent (or the
/// empty tree, for a root commit) - matches Python's `fetch_commit_diff`
/// (`git show`) + `parse_diff`, but via gix's tree-to-tree diff instead of
/// parsing `git show`'s unified-diff text.
pub fn commit_diff(
    repository: &crate::Repository,
    sha: &str,
    args: &DiffArgs,
) -> Result<Vec<FileEntry>, GitError> {
    let repo = repository.gix();
    let commit_id = repo.rev_parse_single(sha).map_err(wrap)?.detach();
    let commit = repo.find_commit(commit_id).map_err(wrap)?;
    let commit_tree = commit.tree().map_err(wrap)?;
    let parent_tree = match commit.parent_ids().next() {
        Some(parent_id) => repo
            .find_commit(parent_id.detach())
            .map_err(wrap)?
            .tree()
            .map_err(wrap)?,
        None => repo.empty_tree(),
    };

    tree_diff(args, repo, &parent_tree, &commit_tree)
}

/// What changed between two trees, as `FileEntry`s. Shared by
/// `commit_diff` (a commit against its parent) and `diff_range` (any two
/// revisions) - the direction is `from` -> `to`, as `git diff a b` reads.
pub(crate) fn tree_diff(
    args: &DiffArgs,
    repo: &gix::Repository,
    from: &gix::Tree<'_>,
    to: &gix::Tree<'_>,
) -> Result<Vec<FileEntry>, GitError> {
    let mut entries = Vec::new();
    from.changes()
        .map_err(wrap)?
        .for_each_to_obtain_tree(to, |change| {
            if let Some(entry) = entry_from_tree_change(args, repo, change)? {
                entries.push(entry);
            }
            Ok::<_, GitError>(Action::Continue(()))
        })
        .map_err(wrap)?;
    // Sorted by path, because git sorts its diff output by path and gix's
    // tree walk does not - it yields entries in whatever order rewrite
    // tracking produced them, which changes with `diff.renames`. wagit was
    // therefore listing a commit's files in an order that depended on the
    // reader's own git config, and differed from `git show --stat` on a
    // default one. The status sections already sort for the same reason.
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// `d r`: any two revisions, in that direction.
pub fn diff_range(
    repository: &crate::Repository,
    from: &str,
    to: &str,
    args: &DiffArgs,
) -> Result<Vec<FileEntry>, GitError> {
    let repo = repository.gix();
    let tree = |rev: &str| -> Result<gix::Tree<'_>, GitError> {
        let id = repo.rev_parse_single(rev).map_err(wrap)?.detach();
        repo.find_commit(id).map_err(wrap)?.tree().map_err(wrap)
    };
    let (from_tree, to_tree) = (tree(from)?, tree(to)?);
    tree_diff(args, repo, &from_tree, &to_tree)
}

/// The heads being merged and the commits they bring, or `None` when no
/// merge is underway.
///
/// Magit's `magit--merge-range` is `merge-base --octopus HEAD <head>..<head>`;
/// for the commits that lists, "reachable from the head but not from HEAD"
/// is the same set, and it is what `unpushed_commits` already does against
/// the upstream - so this reuses that shape rather than shelling out for a
/// merge base.
///
/// The head's *name* comes from the decoration map rather than from
/// `git name-rev`: a branch pointing at that commit is exactly what
/// `magit-get-shortname` renders, and the map is already built.
pub fn merge_state(
    repository: &crate::Repository,
) -> Result<Option<wagit_domain::types::MergeState>, GitError> {
    let merge_head = repository.gix().path().join("MERGE_HEAD");
    let Ok(text) = std::fs::read_to_string(&merge_head) else {
        return Ok(None);
    };

    let repo = repository.gix();
    let decorations = crate::refs::decorations(repo);
    let head_id = repo.head_id().map_err(wrap)?.detach();
    let ours = crate::refs::reachable_ids(repo, head_id)?;

    let mut heads = Vec::new();
    let mut commits = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let id = gix::ObjectId::from_hex(line.trim().as_bytes()).map_err(wrap)?;
        heads.push(
            match decorations.get(&id).and_then(|labels| labels.first()) {
                Some(label) => label.clone(),
                None => id.to_hex_with_len(12).to_string(),
            },
        );
        for info in repo
            .rev_walk([id])
            .sorting(Sorting::ByCommitTime(CommitTimeOrder::NewestFirst))
            .all()
            .map_err(wrap)?
        {
            let info = info.map_err(wrap)?;
            if ours.contains(&info.id) {
                continue;
            }
            commits.push(to_commit(repo, info, &decorations)?);
        }
    }
    Ok(Some(wagit_domain::types::MergeState { heads, commits }))
}
