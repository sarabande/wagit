//! Recent-commit and unpushed-commit listings via gix's revwalk.

use std::collections::HashMap;

use gix::object::tree::diff::{Action, Change};
use gix::revision::walk::{Info, Sorting};
use gix::traverse::commit::simple::CommitTimeOrder;

use crate::wrap;
use wagit_domain::GitError;
use wagit_domain::types::{
    ChangeKind, Commit, DiffArgs, EntryMode, FileEntry, Hunk, LogArgs, LogEntry,
};

/// How much of each change a tree walk needs (#120).
///
/// `diff_worktree` asks a named base which paths differ and then re-reads
/// every one of them against the *working tree*, so the hunks the walk
/// computes against `HEAD` are discarded entry for entry - about half of
/// that read's cost, measured. **The figures live in #120 and nowhere
/// else**, deliberately: an earlier draft of this comment carried a range
/// of its own and it had already drifted ~30 points from the A/B table by
/// the time a review read the two together.
///
/// **This is a parameter to the existing walk rather than a second walk**,
/// which is the correction #120's first attempt needed. That one collected
/// `change.location()` and lost two things it had not accounted for: the
/// `is_tree()` guards, so a directory removed between the base and `HEAD`
/// reached the per-path loop and `blob_text` failed on a tree; and
/// `restore_copy_sources`, so under `-C` the copy's source silently
/// vanished. Both live above the blob read, so keeping the walk itself
/// identical and skipping only the read is what makes those regressions
/// structurally unable to recur.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Detail {
    /// Every hunk - what a diff buffer renders.
    Hunks,
    /// Which paths differ, plus the `kind`/`old_path` bookkeeping
    /// `restore_copy_sources` reads. No blob is fetched and no hunk built.
    PathsOnly,
}

/// The blob reads and the diff itself - the only part [`Detail::PathsOnly`]
/// skips. A missing side is the empty text, which is how the addition and
/// deletion arms already spelled it.
fn hunks_between(
    args: &DiffArgs,
    repo: &gix::Repository,
    detail: Detail,
    old: Option<gix::ObjectId>,
    new: Option<gix::ObjectId>,
) -> Result<Vec<Hunk>, GitError> {
    if detail == Detail::PathsOnly {
        return Ok(Vec::new());
    }
    let text = |id: Option<gix::ObjectId>| -> Result<String, GitError> {
        match id {
            Some(id) => crate::refs::blob_text(repo, id),
            None => Ok(String::new()),
        }
    };
    Ok(crate::diff::hunks_from_texts(
        &text(old)?,
        &text(new)?,
        args,
    ))
}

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
        // Not a `%G?` read - only the log's `=S` asks for one.
        signature: None,
        sha,
        summary,
        decoration,
        author,
        date,
        // Only the log buffer's own read asks for one - see
        // `Commit::shortstat`.
        shortstat: None,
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
///
/// `shortstat` is the log buffer's own `magit-log-margin-show-shortstat`
/// (`L x`), and it reaches a *read* rather than the renderer because magit
/// resolves the margin during `magit-log-wash-rev` - once per buffer,
/// where wagit rebuilds every row every frame. See [`shortstat_entries`].
pub fn entries(
    repository: &crate::Repository,
    args: &LogArgs,
    shortstat: bool,
) -> Result<Vec<LogEntry>, GitError> {
    let text = crate::commands::log_graph(repository.workdir(), args)?;
    let repo = repository.gix();
    // `--decorate` off means not looking ref labels up at all, rather than
    // dropping a flag: wagit reads them from gix keyed by `%H`, not `%D`.
    let decorations = if args.decorate {
        crate::refs::decorations(repo)
    } else {
        Default::default()
    };
    // The same decision `log_graph` made when it built the format, asked
    // of the same function rather than restated - see `signatures_survive`.
    let signed = crate::commands::signatures_survive(args);
    let entries = crate::graph::parse(&text, signed, |full: &str| {
        gix::ObjectId::from_hex(full.as_bytes())
            .ok()
            .and_then(|id| decorations.get(&id))
            .map(|labels| labels.join(", "))
    });
    // `--graph` on keeps #87's flat rendering (`graph::parse`'s own
    // `Header` entries, unwashed): the graph prefix pushes those lines
    // off column 0, which is what stops magit's own washer from firing
    // there too (see `log_diff`'s module comment). Off, and with `-p`
    // and/or `-s` on, the same text washes into real file/hunk and
    // diffstat sections instead - #88, #89.
    //
    // **`graph_survives` rather than `args.graph`**, and the difference is
    // load-bearing rather than tidiness: several switches make git drop
    // the graph while the popup's own `-g` stays on (`-r`, `-G`, `-S`,
    // `--follow`, and `-L` since #78). Asking the field sees "graph on"
    // for output that has none, and leaves the diff unwashed.
    //
    // The second half is `emits_a_diff` rather than `patch || stat`, for
    // the matching reason on the other side: `-L` makes git print a diff
    // per commit without `-p` being set at all.
    let entries = if !crate::commands::graph_survives(args) && emits_a_diff(args) {
        crate::log_diff::structure(entries)
    } else {
        entries
    };
    Ok(if shortstat {
        shortstat_entries(repository, entries)?
    } else {
        entries
    })
}

/// Fills every commit row's [`Commit::shortstat`], which is what the log
/// margin draws once `L x` is on.
///
/// A post-pass rather than part of `graph::parse`, matching
/// `log_diff::structure` beside it: that parser is per-line and holds no
/// repository, and this needs one `git show` per commit.
///
/// The sha it asks about is `%h`, git's own abbreviation, which is a
/// revision spelling `git show` resolves - the same one every other row
/// resolver here passes around.
fn shortstat_entries(
    repository: &crate::Repository,
    entries: Vec<LogEntry>,
) -> Result<Vec<LogEntry>, GitError> {
    entries
        .into_iter()
        .map(|entry| match entry {
            LogEntry::Commit {
                mut commit,
                graph,
                diff,
                diffstat,
            } => {
                commit.shortstat = Some(crate::commands::commit_shortstat(
                    repository.workdir(),
                    &commit.sha,
                )?);
                Ok(LogEntry::Commit {
                    commit,
                    graph,
                    diff,
                    diffstat,
                })
            }
            other => Ok(other),
        })
        .collect()
}

/// Whether git's log output carries a per-commit diff block for the
/// washer to structure.
///
/// **Not the same question as "is `-p` on"**, which is what this was until
/// `-L` landed (#78): `-L<range>:<file>` prints that range's diff under
/// every commit it lists, with no `--patch` anywhere in the argv. A gate
/// asking only about `-p`/`-s` leaves a line-traced log's diffs as flat
/// `Header` body text - they still render, in the wrong shape, which is
/// the failure mode that makes this worth naming rather than inlining.
fn emits_a_diff(args: &LogArgs) -> bool {
    args.patch || args.stat || args.line_trace.is_some()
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
    detail: Detail,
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
            if entry_mode.is_commit() {
                return Ok(Some(gitlink_entry(
                    args,
                    ChangeKind::Added,
                    &location,
                    None,
                    None,
                    Some(&id.to_string()),
                )));
            }
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: None,
                kind: ChangeKind::Added,
                mode: crate::status::tree_mode(entry_mode),
                hunks: hunks_between(args, repo, detail, None, Some(id.detach()))?,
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
            if entry_mode.is_commit() {
                return Ok(Some(gitlink_entry(
                    args,
                    ChangeKind::Deleted,
                    &location,
                    None,
                    Some(&id.to_string()),
                    None,
                )));
            }
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: None,
                kind: ChangeKind::Deleted,
                mode: crate::status::tree_mode(entry_mode),
                hunks: hunks_between(args, repo, detail, Some(id.detach()), None)?,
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
            // **A real, pre-existing bug this exposed**: `blob_text` reads
            // `id`/`previous_id` as a blob, and a submodule's recorded
            // pointer is a *commit* object - reading it as one made any
            // diff spanning a bumped submodule pointer fail outright
            // (`gix`'s tree-diff wraps the read error as "the
            // user-provided callback failed"), before `-i`'s own filter
            // ever got a `FileEntry` to filter. `is_commit()` is checked
            // for exactly the same reason `is_tree()` already is - but
            // unlike a tree, a gitlink *does* have text to diff: git
            // prints a bare `Subproject commit <sha>` as each side's
            // whole "content", and `id`/`previous_id` *are* that sha
            // already (a gitlink's tree entry stores the submodule
            // commit's oid directly - there is no blob to read at all,
            // which is the actual reason `blob_text` was the wrong call,
            // not "there's no text").
            if entry_mode.is_commit() {
                return Ok(Some(gitlink_entry(
                    args,
                    ChangeKind::Modified,
                    &location,
                    None,
                    Some(&previous_id.to_string()),
                    Some(&id.to_string()),
                )));
            }
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: None,
                kind: ChangeKind::Modified,
                mode: crate::status::tree_mode(entry_mode),
                hunks: hunks_between(
                    args,
                    repo,
                    detail,
                    Some(previous_id.detach()),
                    Some(id.detach()),
                )?,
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
            // Not known to be reachable - gix's rewrite detection pairs
            // entries by *content* similarity, which has no meaning for a
            // gitlink's bare commit sha - but guarded for the same reason
            // the three arms above are, rather than trusting that gix
            // never tries.
            if entry_mode.is_commit() {
                let kind = if copy {
                    ChangeKind::Copied
                } else {
                    ChangeKind::Renamed
                };
                return Ok(Some(gitlink_entry(
                    args,
                    kind,
                    &location,
                    Some(&source_location),
                    Some(&source_id.to_string()),
                    Some(&id.to_string()),
                )));
            }
            Ok(Some(FileEntry {
                path: location.to_string(),
                old_path: Some(source_location.to_string()),
                kind: if copy {
                    ChangeKind::Copied
                } else {
                    ChangeKind::Renamed
                },
                mode: crate::status::tree_mode(entry_mode),
                hunks: hunks_between(
                    args,
                    repo,
                    detail,
                    Some(source_id.detach()),
                    Some(id.detach()),
                )?,
            }))
        }
    }
}

/// A gitlink entry - a submodule's recorded commit pointer. Shared with
/// `wagit_git::status::tree_index_entry`, which meets the identical
/// `blob_text`-on-a-commit-object hazard for the *staged* (index-vs-HEAD)
/// side of a diff - the tree-vs-tree walk here and the tree-vs-index walk
/// there are different reads, but a gitlink's "content" is the same
/// no-blob-to-fetch fact either way. **Checked
/// against real `git diff`/a live Doom Magit revision buffer, not
/// assumed**: git shows a one-line `Subproject commit <sha>` "content"
/// on each side and diffs it like any other file - it is not an empty
/// change, and an earlier cut of this fix (#71) shipped it as one before
/// this was checked. `old`/`new` are full hex shas (or `None` for the
/// added/deleted side); `hunks_from_texts` builds the same one-line hunk
/// git's own output shows.
///
/// Never carries a `-dirty` suffix, unlike a real `git diff` invocation
/// sometimes does: that suffix is git's own worktree-vs-index/HEAD
/// presentation (confirmed against real git - it never appears in a
/// `--cached`, i.e. index-vs-HEAD, comparison, only in a bare worktree
/// one), and this function is called only from a pure tree-to-tree walk
/// with no worktree in the picture at all. `wagit_git::status`'s own
/// worktree-side reader is the one place that concept could apply, and
/// it excludes a locally-dirty submodule from producing an entry
/// altogether (`WorktreeChange::SubmoduleModification => None`) rather
/// than reproducing the suffix - see `IgnoreSubmodules`'s own doc comment
/// for why that is what makes `Untracked`/`Dirty` have nothing left to
/// filter.
pub(crate) fn gitlink_entry(
    args: &DiffArgs,
    kind: ChangeKind,
    path: &gix::bstr::BStr,
    old_path: Option<&gix::bstr::BStr>,
    old: Option<&str>,
    new: Option<&str>,
) -> FileEntry {
    let text = |sha: Option<&str>| match sha {
        Some(sha) => format!("Subproject commit {sha}\n"),
        None => String::new(),
    };
    FileEntry {
        path: path.to_string(),
        old_path: old_path.map(|p| p.to_string()),
        kind,
        mode: EntryMode::Gitlink,
        hunks: crate::diff::hunks_from_texts(&text(old), &text(new), args),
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
    tree_diff_with(args, repo, from, to, Detail::Hunks)
}

/// Which paths differ between two trees - [`tree_diff`]'s own walk with the
/// blob reads and hunk computation skipped (#120).
///
/// `diff_worktree`'s named-base arm wants this and nothing else: it re-reads
/// every path it is given against the *working tree*, so a hunk computed
/// here against `HEAD` is built and dropped. It is deliberately the same
/// function underneath rather than a cheaper walk beside it - see
/// [`Detail`] for the two things a separate walk lost.
pub(crate) fn tree_paths(
    args: &DiffArgs,
    repo: &gix::Repository,
    from: &gix::Tree<'_>,
    to: &gix::Tree<'_>,
) -> Result<Vec<String>, GitError> {
    Ok(tree_diff_with(args, repo, from, to, Detail::PathsOnly)?
        .into_iter()
        .map(|entry| entry.path)
        .collect())
}

fn tree_diff_with(
    args: &DiffArgs,
    repo: &gix::Repository,
    from: &gix::Tree<'_>,
    to: &gix::Tree<'_>,
    detail: Detail,
) -> Result<Vec<FileEntry>, GitError> {
    let mut entries = tree_changes(args, repo, from, to, detail)?;
    // `-C` swallows the source's own modification in gix; put it back.
    entries = crate::diff::restore_copy_sources(entries, || {
        tree_changes(
            &DiffArgs {
                copies: None,
                // Forces the retry onto the switch path above even when
                // the primary walk deferred to `diff.renames` (#152). The
                // retry's whole job is "the same walk, minus copy
                // detection" - deferring to config a second time would let
                // `diff.renames = copies` silently re-enable exactly what
                // it exists to turn off, since `tree_changes` cannot tell
                // "config resolved to no copies" from "asked to disable
                // them". `unwrap_or_default` is `Similarity::Default`,
                // git's own 50% - the same percentage `Rewrites::default()`
                // already carries, so a walk that deferred to config gets
                // exactly the tracking it would have anyway, just spelled
                // out explicitly rather than left for gix to resolve. This
                // retry is reachable at all only when copy detection found
                // something, which config enables only via `diff.renames =
                // copies` - and that value keeps rename detection on, so
                // there is no configuration under which forcing renames on
                // here diverges from what the primary walk actually used.
                renames: Some(args.renames.unwrap_or_default()),
                ..args.clone()
            },
            repo,
            from,
            to,
            detail,
        )
    })?;
    // Sorted by path, because git sorts its diff output by path and gix's
    // tree walk does not - it yields entries in whatever order rewrite
    // tracking produced them, which changes with `diff.renames`. wagit was
    // therefore listing a commit's files in an order that depended on the
    // reader's own git config, and differed from `git show --stat` on a
    // default one. The status sections already sort for the same reason.
    entries.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(entries)
}

/// The walk itself, without the copy-source repair - which needs to run it
/// a second time.
fn tree_changes(
    args: &DiffArgs,
    repo: &gix::Repository,
    from: &gix::Tree<'_>,
    to: &gix::Tree<'_>,
    detail: Detail,
) -> Result<Vec<FileEntry>, GitError> {
    let mut entries = Vec::new();
    let mut changes = from.changes().map_err(wrap)?;
    changes
        // `-M`/`-C`, called only when one is actually set (#152).
        //
        // `Tree::changes()` already builds its options via
        // `gix::diff::Options::from_configuration` (gix-0.86.0/src/diff.rs:
        // 51), which reads `diff.renames` correctly - `if is_configured
        // { rewrites } else { Some(Default::default()) }`. Calling
        // `track_rewrites` unconditionally, as this did until #126 measured
        // it and #152 fixed it, replaced that reading with
        // `crate::diff::rewrites`'s own `Rewrites::default()` baseline on
        // every walk where neither switch was set - an override that
        // happened to be a no-op only on a machine that configures nothing.
        // Leaving the call out entirely when neither switch is set is what
        // lets gix's own reading stand: the function that resolves
        // `diff.renames` (`gix::diff::utils::new_rewrites`) sits behind a
        // `pub(crate) mod`, unreachable from here, so there is no way for
        // wagit-git to compute "what the config says" itself - only to not
        // ask and let `Tree::changes()` already having asked stand.
        .options(|options| {
            if args.renames.is_some() || args.copies.is_some() {
                options.track_rewrites(Some(crate::diff::rewrites(args)));
            }
        })
        .for_each_to_obtain_tree(to, |change| {
            if let Some(entry) = entry_from_tree_change(args, repo, change, detail)? {
                entries.push(entry);
            }
            Ok::<_, GitError>(Action::Continue(()))
        })
        .map_err(wrap)?;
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
    // Peeled, so an annotated tag can be a side - see `refs::rev_tree`,
    // which `diff_worktree`'s base shares.
    let (from_tree, to_tree) = (
        crate::refs::rev_tree(repo, from)?,
        crate::refs::rev_tree(repo, to)?,
    );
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
