//! Repo status (branch + untracked/unstaged/staged file lists) via gix.
//!
//! Unlike Python's `parse_status`, there's no `git status --porcelain=v2`
//! text to parse: gix's status iterator already yields typed change kinds
//! for the index-vs-worktree (unstaged) and HEAD-tree-vs-index (staged)
//! comparisons, plus untracked files from its directory walk.
//!
//! Rename/copy tracking is on for both sides, from two different sources.
//! The staged (tree-vs-index) side reads git's own `status.renames`/
//! `diff.renames` config, as gix defaults to doing - unless `-M`/`-C` is
//! set, which overrides it (#153; until then this comment claimed the
//! config was read while the code beneath it always overrode it, the
//! shape #126/#152 found in the neighbouring tree-to-tree walk). The
//! unstaged (index-vs-worktree) side has no such config to read at all -
//! gix defaults it off entirely - so it is unconditionally turned on here
//! at git's own default threshold, with no divergence to speak of.

use std::path::Path;

use gix::diff::index::Change as TreeIndexChange;
use gix::status::Item as StatusItem;
use gix::status::index_worktree::Item as IndexWorktreeItem;

type WorktreeChange = gix::status::plumbing::index_as_worktree::Change<(), gix::submodule::Status>;
type WorktreeEntryStatus =
    gix::status::plumbing::index_as_worktree::EntryStatus<(), gix::submodule::Status>;

use crate::wrap;
use wagit_domain::GitError;
use wagit_domain::types::{
    Branch, ChangeKind, ConflictReason, DiffArgs, EntryMode, FileEntry, StatusRead,
};

fn conflict_reason(conflict: gix::status::plumbing::index_as_worktree::Conflict) -> ConflictReason {
    use gix::status::plumbing::index_as_worktree::Conflict::*;
    match conflict {
        BothDeleted => ConflictReason::BothDeleted,
        AddedByUs => ConflictReason::AddedByUs,
        DeletedByThem => ConflictReason::DeletedByThem,
        AddedByThem => ConflictReason::AddedByThem,
        DeletedByUs => ConflictReason::DeletedByUs,
        BothAdded => ConflictReason::BothAdded,
        BothModified => ConflictReason::BothModified,
    }
}

fn branch_name(repo: &gix::Repository) -> String {
    repo.head_name()
        .ok()
        .flatten()
        .map(|name| name.shorten().to_string())
        .unwrap_or_else(|| "HEAD".to_string())
}

fn branch(repo: &gix::Repository, repo_path: &Path) -> Result<Branch, GitError> {
    let name = branch_name(repo);
    // `head_commit_id`, not `head_id().ok()`: both give `None` for an
    // unborn branch, but only this one lets a `HEAD` that genuinely
    // cannot be read stay an error instead of rendering as "no commits
    // yet".
    let head_id = crate::refs::head_commit_id(repo)?;
    let upstream_ref = crate::refs::upstream_ref(repo);
    let push_ref = crate::refs::push_ref(repo);

    let (ahead, behind) = match (head_id, &upstream_ref) {
        (Some(head), Some((_, upstream))) => crate::refs::ahead_behind(repo, head, *upstream)?,
        _ => (0, 0),
    };

    let head_summary = head_id
        .map(|id| crate::refs::commit_summary(repo, id))
        .transpose()?;
    let upstream_summary = upstream_ref
        .as_ref()
        .map(|(_, id)| crate::refs::commit_summary(repo, *id))
        .transpose()?;
    let push_summary = push_ref
        .as_ref()
        .map(|(_, id)| crate::refs::commit_summary(repo, *id))
        .transpose()?;

    // Read once: `next_tag_with_distance` needs the current tag's name to
    // apply magit's "the next tag is not the current one" rule.
    //
    // **Skipped entirely on an unborn `HEAD`**, as magit skips it:
    // `magit-insert-status-headers` takes the "In the beginning there was
    // darkness" branch and never reaches `magit-insert-tags-header`.
    // Nothing rendered differs - `header_lines` returns that one line and
    // reads neither field - but both `describe` calls are doomed before
    // the first commit, and this runs on every refresh.
    let (tag, next_tag) = if head_id.is_none() {
        (None, None)
    } else {
        let tag = crate::commands::current_tag_with_distance(repo_path);
        let next = crate::commands::next_tag_with_distance(
            repo_path,
            tag.as_ref().map(|t| t.tag.as_str()),
        );
        (tag, next)
    };

    Ok(Branch {
        name,
        unborn: head_id.is_none(),
        upstream: upstream_ref.map(|(name, _)| name.shorten().to_string()),
        ahead,
        behind,
        head_summary,
        upstream_summary,
        upstream_rebase: crate::refs::upstream_uses_rebase(repo),
        push_remote: push_ref.map(|(name, _)| name.shorten().to_string()),
        push_summary,
        tag,
        next_tag,
    })
}

fn worktree_change_kind(change: &WorktreeChange) -> Option<ChangeKind> {
    match change {
        WorktreeChange::Removed => Some(ChangeKind::Deleted),
        WorktreeChange::Type { .. } | WorktreeChange::Modification { .. } => {
            Some(ChangeKind::Modified)
        }
        // A submodule's own dirty state isn't a file-level change wagit shows.
        WorktreeChange::SubmoduleModification(_) => None,
    }
}

/// A worktree file's content *as git would store it*.
///
/// For a symlink that is the **link target**, not the bytes of whatever it
/// points at - git's blob for a symlink is the target path, confirmed
/// against `git cat-file -p :link`. A plain `read_to_string` dereferences,
/// which put the target file's contents into the diff of a link.
///
/// That was survivable while every patch also claimed mode `100644` (wrong
/// content, but at least an ordinary file); once `worktree_mode` started
/// reporting `120000` correctly, the mismatched pair built patches that
/// created a *dangling* symlink named after the target's first line. The
/// two functions have to agree about what a worktree entry is, so they are
/// deliberately adjacent.
fn worktree_text(repo_path: &Path, rela_path: &str) -> String {
    let full = repo_path.join(rela_path);
    match std::fs::symlink_metadata(&full) {
        Ok(meta) if meta.is_symlink() => std::fs::read_link(&full)
            .map(|target| target.to_string_lossy().into_owned())
            .unwrap_or_default(),
        _ => std::fs::read_to_string(&full).unwrap_or_default(),
    }
}

/// The mode of a file as it sits in the worktree - the side that owns the
/// truth for an *addition*, where there is no index or tree entry to ask.
/// Pairs with `worktree_text` above, which reads the same entry's content.
///
/// `symlink_metadata`, not `metadata`: the latter follows the link and
/// would report the target's mode, so every symlink would come back a
/// regular file - the precise corruption this is here to prevent.
///
/// An unreadable path falls back to `Regular`. That is the `Default` impl
/// `EntryMode` deliberately refuses, relocated into one resolver, and it is
/// a real tradeoff rather than an oversight: `FileEntry` has nowhere to
/// carry an error, `worktree_text` degrades the same way, and a path that
/// cannot be stat'd has no hunks to build a patch from either.
pub(crate) fn worktree_mode(repo_path: &Path, rela_path: &str) -> EntryMode {
    let Ok(meta) = std::fs::symlink_metadata(repo_path.join(rela_path)) else {
        return EntryMode::Regular;
    };
    if meta.is_symlink() {
        return EntryMode::Symlink;
    }
    if meta.is_dir() {
        // An untracked *directory*, which is what gix's default
        // `UntrackedFiles::Collapsed` walk emits as a single row - **not**
        // a gitlink. A real submodule never reaches here: a modified one
        // returns `None` from `worktree_change_kind` before any mode is
        // computed, and a deleted one takes the `index_mode` branch. So
        // `Gitlink` is kept reserved for entries git actually records as
        // one, which is what makes it worth having at all; calling this
        // one a submodule would be exactly the silently-wrong data the
        // enum's missing `Default` exists to prevent. Directory rows carry
        // no hunks, so the value is never read into a patch.
        return EntryMode::Regular;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 != 0 {
            return EntryMode::Executable;
        }
    }
    EntryMode::Regular
}

/// The mode git recorded for an index entry. gix models it as bitflags
/// rather than an enum, and a submodule is `DIR | SYMLINK` (0o160000)
/// rather than a flag of its own - checked against `gix-index`'s own
/// `is_submodule`, not assumed.
pub(crate) fn index_mode(mode: gix::index::entry::Mode) -> EntryMode {
    use gix::index::entry::Mode;
    if mode.is_submodule() {
        EntryMode::Gitlink
    } else if mode.contains(Mode::SYMLINK) {
        EntryMode::Symlink
    } else if mode.contains(Mode::FILE_EXECUTABLE) {
        EntryMode::Executable
    } else {
        EntryMode::Regular
    }
}

/// The mode git recorded for a tree entry - a commit's own view of a file,
/// which is what a revision buffer's patch must use rather than whatever
/// the worktree happens to hold now.
pub(crate) fn tree_mode(mode: gix::object::tree::EntryMode) -> EntryMode {
    use gix::object::tree::EntryKind;
    match mode.kind() {
        EntryKind::Link => EntryMode::Symlink,
        EntryKind::BlobExecutable => EntryMode::Executable,
        EntryKind::Commit => EntryMode::Gitlink,
        EntryKind::Blob | EntryKind::Tree => EntryMode::Regular,
    }
}

fn index_worktree_entry(
    args: &DiffArgs,
    repo: &gix::Repository,
    repo_path: &Path,
    item: IndexWorktreeItem,
) -> Result<Option<FileEntry>, GitError> {
    match item {
        IndexWorktreeItem::Modification {
            rela_path,
            status,
            entry,
            ..
        } => {
            if let WorktreeEntryStatus::Conflict { summary, .. } = status {
                let path = rela_path.to_string();
                // A conflicted path gets git's own combined diff rather
                // than a two-way one against the "ours" blob. The two-way
                // version rendered the conflict markers as ordinary added
                // lines, which said nothing about which side was which;
                // the combined diff carries one prefix column per parent,
                // and the parser tags each region ours/base/theirs.
                let hunks = crate::commands::combined_diff(repo_path, &path)
                    .map(|text| crate::combined::parse(&text))
                    .unwrap_or_default();
                let mode = worktree_mode(repo_path, &path);
                return Ok(Some(FileEntry {
                    path,
                    old_path: None,
                    kind: ChangeKind::Conflict(conflict_reason(summary)),
                    mode,
                    hunks,
                }));
            }
            let kind = match status {
                WorktreeEntryStatus::Change(change) => worktree_change_kind(&change),
                WorktreeEntryStatus::Conflict { .. }
                | WorktreeEntryStatus::NeedsUpdate(_)
                | WorktreeEntryStatus::IntentToAdd => None,
            };
            let Some(kind) = kind else { return Ok(None) };

            let path = rela_path.to_string();
            let old = crate::refs::blob_text(repo, entry.id)?;
            let new = if kind == ChangeKind::Deleted {
                String::new()
            } else {
                worktree_text(repo_path, &path)
            };

            // A deletion has no worktree file left to stat, so the mode
            // git recorded in the index is the only truth available - and
            // it is the right one: the patch describes removing the file
            // *as the index knows it*.
            let mode = if kind == ChangeKind::Deleted {
                index_mode(entry.mode)
            } else {
                worktree_mode(repo_path, &path)
            };
            Ok(Some(FileEntry {
                path,
                old_path: None,
                kind,
                mode,
                hunks: crate::diff::hunks_from_texts(&old, &new, args),
            }))
        }
        IndexWorktreeItem::DirectoryContents { entry, .. } => {
            let path = entry.rela_path.to_string();
            let mode = worktree_mode(repo_path, &path);
            Ok(Some(FileEntry {
                path,
                old_path: None,
                kind: ChangeKind::Untracked,
                mode,
                hunks: Vec::new(),
            }))
        }
        IndexWorktreeItem::Rewrite {
            source,
            dirwalk_entry,
            copy,
            ..
        } => {
            let old_path = match &source {
                gix::status::index_worktree::RewriteSource::RewriteFromIndex {
                    source_rela_path,
                    ..
                } => source_rela_path.to_string(),
                gix::status::index_worktree::RewriteSource::CopyFromDirectoryEntry {
                    source_dirwalk_entry,
                    ..
                } => source_dirwalk_entry.rela_path.to_string(),
            };
            let old = match &source {
                gix::status::index_worktree::RewriteSource::RewriteFromIndex {
                    source_entry,
                    ..
                } => crate::refs::blob_text(repo, source_entry.id)?,
                gix::status::index_worktree::RewriteSource::CopyFromDirectoryEntry { .. } => {
                    worktree_text(repo_path, &old_path)
                }
            };
            let path = dirwalk_entry.rela_path.to_string();
            let new = worktree_text(repo_path, &path);
            let mode = worktree_mode(repo_path, &path);
            Ok(Some(FileEntry {
                path,
                old_path: Some(old_path),
                kind: if copy {
                    ChangeKind::Copied
                } else {
                    ChangeKind::Renamed
                },
                mode,
                hunks: crate::diff::hunks_from_texts(&old, &new, args),
            }))
        }
    }
}

fn tree_index_entry(
    args: &DiffArgs,
    repo: &gix::Repository,
    change: TreeIndexChange,
) -> Result<FileEntry, GitError> {
    match change {
        TreeIndexChange::Addition {
            location,
            id,
            entry_mode,
            ..
        } => {
            // A gitlink here hits the identical `blob_text`-on-a-commit
            // hazard `log::entry_from_tree_change` fixed for the
            // tree-vs-tree side (#71) - staging a submodule pointer bump
            // (`git add <submodule>`) crashed `status()`/`App::new`
            // outright before this guard existed, since a submodule's
            // recorded pointer is a commit object with no blob to read.
            if entry_mode.is_submodule() {
                return Ok(crate::log::gitlink_entry(
                    args,
                    ChangeKind::Added,
                    &location,
                    None,
                    None,
                    Some(&id.to_hex().to_string()),
                ));
            }
            let new = crate::refs::blob_text(repo, id.into_owned())?;
            Ok(FileEntry {
                path: location.into_owned().to_string(),
                old_path: None,
                kind: ChangeKind::Added,
                mode: index_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts("", &new, args),
            })
        }
        TreeIndexChange::Deletion {
            location,
            id,
            entry_mode,
            ..
        } => {
            if entry_mode.is_submodule() {
                return Ok(crate::log::gitlink_entry(
                    args,
                    ChangeKind::Deleted,
                    &location,
                    None,
                    Some(&id.to_hex().to_string()),
                    None,
                ));
            }
            let old = crate::refs::blob_text(repo, id.into_owned())?;
            Ok(FileEntry {
                path: location.into_owned().to_string(),
                old_path: None,
                kind: ChangeKind::Deleted,
                mode: index_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts(&old, "", args),
            })
        }
        TreeIndexChange::Modification {
            location,
            previous_id,
            id,
            entry_mode,
            ..
        } => {
            if entry_mode.is_submodule() {
                return Ok(crate::log::gitlink_entry(
                    args,
                    ChangeKind::Modified,
                    &location,
                    None,
                    Some(&previous_id.to_hex().to_string()),
                    Some(&id.to_hex().to_string()),
                ));
            }
            let old = crate::refs::blob_text(repo, previous_id.into_owned())?;
            let new = crate::refs::blob_text(repo, id.into_owned())?;
            Ok(FileEntry {
                path: location.into_owned().to_string(),
                old_path: None,
                kind: ChangeKind::Modified,
                mode: index_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts(&old, &new, args),
            })
        }
        TreeIndexChange::Rewrite {
            source_location,
            source_id,
            location,
            id,
            copy,
            entry_mode,
            ..
        } => {
            // Not known to be reachable - see `log::gitlink_entry`'s own
            // doc comment on why gix's rewrite detection has no content
            // to pair a gitlink by - but guarded for the same reason the
            // three arms above are.
            if entry_mode.is_submodule() {
                let kind = if copy {
                    ChangeKind::Copied
                } else {
                    ChangeKind::Renamed
                };
                return Ok(crate::log::gitlink_entry(
                    args,
                    kind,
                    &location,
                    Some(&source_location),
                    Some(&source_id.to_hex().to_string()),
                    Some(&id.to_hex().to_string()),
                ));
            }
            let old = crate::refs::blob_text(repo, source_id.into_owned())?;
            let new = crate::refs::blob_text(repo, id.into_owned())?;
            Ok(FileEntry {
                path: location.into_owned().to_string(),
                old_path: Some(source_location.into_owned().to_string()),
                kind: if copy {
                    ChangeKind::Copied
                } else {
                    ChangeKind::Renamed
                },
                mode: index_mode(entry_mode),
                hunks: crate::diff::hunks_from_texts(&old, &new, args),
            })
        }
    }
}

/// `d w`: a revision against the working tree - staged and unstaged change
/// as one diff, which is what makes it different from the status buffer's
/// two separate sections.
///
/// **`rev` is the base, and `None` means `HEAD`.** That is magit's own
/// shape rather than a convenience: `magit-diff-working-tree` is
/// `(magit-diff-setup-buffer (or rev "HEAD") nil args files 'committed)`
/// (magit-diff.el:1456), so the working-tree diff has always been "the
/// tree against *a* revision" with `HEAD` as its default. `d r` with a
/// bare revision typed into it reaches the identical
/// `magit-diff-setup-buffer` call by way of `magit-diff-range`, which is
/// why it is this read rather than a tree-to-tree one.
///
/// Magit gets this from `git diff <rev>`. Here the *paths* come from the
/// status wagit already computes, which is also what keeps untracked files
/// out of it (they aren't in `git diff <rev>` either); each path's content
/// is then compared base-blob against worktree file, so a path that is
/// staged *and* further modified reports one entry covering both, rather
/// than one entry per section.
///
/// **A named revision contributes paths of its own**, and the status read
/// cannot supply them: its paths are HEAD-relative, so a file that changed
/// between `rev` and `HEAD` but is clean on disk is absent from it and
/// present in `git diff <rev>`. With no revision the base *is* `HEAD` and
/// that second walk is skipped rather than being a diff of a tree against
/// itself.
pub fn diff_worktree(
    repository: &crate::Repository,
    rev: Option<&str>,
    args: &DiffArgs,
) -> Result<Vec<FileEntry>, GitError> {
    let repo = repository.gix();
    let repo_path = repository.workdir();
    let (_, _, unstaged, staged) = status(repository)?;

    let mut paths: Vec<String> = staged
        .iter()
        .chain(&unstaged)
        .map(|entry| entry.path.clone())
        .collect();

    let head_tree = repo
        .head_commit()
        .ok()
        .and_then(|commit| commit.tree().ok());
    let named_tree = rev
        .map(|rev| crate::refs::rev_tree(repo, rev))
        .transpose()?;

    if let Some(base) = named_tree.as_ref() {
        // An unborn `HEAD` has no tree, and skipping the walk on that
        // account made `d r <rev>` report that the revision and the
        // working tree agree when the revision holds files the tree does
        // not have - a loud failure (the old `Range` arm could not resolve
        // `HEAD` and said so) traded for a silent lie. That trade is one
        // this codebase has refused before, and a repository with no
        // commits yet is a state wagit renders rather than declines.
        // `commit_diff` already uses the empty tree for a missing side.
        let empty = repo.empty_tree();
        let head = head_tree.as_ref().unwrap_or(&empty);
        // `tree_paths` is `tree_diff`'s own walk with the blob reads and
        // hunk computation skipped - every path it reports is re-read
        // below against the *working tree*, so a hunk built here against
        // `HEAD` would be discarded entry for entry (#120).
        //
        // **Not a second, cheaper walk** - why that distinction is
        // load-bearing, and what #120's reverted first attempt lost by
        // ignoring it, is `log::Detail`'s doc. Stated there and not here:
        // a review of this very change found the account written three
        // times over and already disagreeing with itself.
        paths.extend(crate::log::tree_paths(args, repo, base, head)?);
    }

    paths.sort();
    paths.dedup();

    let base_tree = named_tree.as_ref().or(head_tree.as_ref());

    paths
        .into_iter()
        .map(|path| {
            let base_entry =
                base_tree.and_then(|tree| tree.lookup_entry_by_path(&path).ok().flatten());
            let head_mode = base_entry.as_ref().map(|entry| tree_mode(entry.mode()));
            let old = base_entry
                .map(|entry| crate::refs::blob_text(repo, entry.object_id()))
                .transpose()?;
            let worktree_path = repo_path.join(&path);
            let new = worktree_path
                .exists()
                .then(|| worktree_text(repo_path, &path));
            let kind = match (&old, &new) {
                (None, _) => ChangeKind::Added,
                (Some(_), None) => ChangeKind::Deleted,
                _ => ChangeKind::Modified,
            };
            // HEAD-against-worktree: a deletion's only surviving mode is
            // the one HEAD recorded, an addition's is the worktree file's.
            //
            // Matched on `head_mode` rather than re-testing `kind` with an
            // `unwrap_or`: `Deleted` is only produced when `old.is_some()`,
            // which requires the head entry, so the `None` case cannot
            // co-occur with it. Writing a fallback there would invite a
            // later reader to preserve a branch that can never run.
            let mode = match (kind, head_mode) {
                (ChangeKind::Deleted, Some(head_mode)) => head_mode,
                _ => worktree_mode(repo_path, &path),
            };
            let hunks = crate::diff::hunks_from_texts(
                old.as_deref().unwrap_or_default(),
                new.as_deref().unwrap_or_default(),
                args,
            );
            // `git diff <rev>` reports a path only when the two sides
            // actually differ, and equal content at an equal mode is not a
            // difference. A named base can offer such a path from *both*
            // sources at once - it differs from `HEAD`, so the status read
            // lists it, and it differs between the base and `HEAD`, so the
            // tree walk lists it too - and yet compare equal here, which
            // is a file changed since the base and put back on disk to
            // what the base holds.
            //
            // A mode-only change survives: git reports a chmod with no
            // content hunks, so emptiness alone is not the test. Nor is
            // this confined to a named base - staging a change and then
            // restoring the worktree reaches it with `rev` at `None`, and
            // `d w` listed a hunkless row there before this.
            if kind == ChangeKind::Modified && hunks.is_empty() && head_mode == Some(mode) {
                return Ok(None);
            }
            Ok(Some(FileEntry {
                path,
                old_path: None,
                kind,
                mode,
                hunks,
            }))
        })
        .collect::<Result<Vec<_>, GitError>>()
        .map(|entries| entries.into_iter().flatten().collect())
}

/// The status buffer's own read, at magit's section defaults.
///
/// The status sections and a diff buffer keep *separate* argument sets in
/// magit, so this deliberately does not consult a diff buffer's - see
/// [`status_with`], which the `RET`-on-a-header reads go through.
///
/// `diff.algorithm` is not one of those arguments and so is not kept
/// apart: magit's two sets are both empty of it, and both buffers get
/// whatever the repository configures, so the defaults are resolved here
/// exactly as the port resolves a diff buffer's.
pub fn status(repository: &crate::Repository) -> Result<StatusRead, GitError> {
    status_with(
        repository,
        &crate::diff::resolved(repository, &DiffArgs::default())?,
    )
}

/// A sparse index is one gix cannot diff at all, so *every* status read
/// fails against one - which is why this sits here rather than in
/// `Repository::open`: one check covers both the session that starts in
/// such a repository (`App::new` builds a snapshot before anything is
/// drawn) and the one where `git sparse-checkout init --sparse-index` is
/// run in another terminal mid-session and `g` is pressed.
///
/// It runs **only after a read has already failed**, so the happy path
/// pays nothing: the index is re-read to ask `is_sparse()` exactly once,
/// in the case where wagit is about to report a failure anyway.
///
/// The remedy is the one that was actually checked against git 2.55, and
/// it is not the obvious one. `git config index.sparse false` does
/// nothing on its own - the index stays sparse on disk, and neither
/// `git status`, `git add`, `git reset` nor `git sparse-checkout reapply`
/// rewrites it. `git sparse-checkout disable` does expand it, but throws
/// the sparse checkout away with it. `reapply --no-sparse-index` is the
/// one that expands the index while leaving the patterns and the worktree
/// exactly as they were - and it *also* writes `index.sparse=false` into
/// the repository's config, so later git commands do not collapse it
/// again. That is what makes it a fix rather than a one-shot.
///
/// **Three lines, with the command alone on the last one, and that is not
/// formatting taste.** The status row renders through a `Paragraph` with
/// no `wrap`, so a long line is *truncated*, and `status_height` grows the
/// row only for newline-separated lines. As one 199-character line the
/// command sat at columns 76-123 and vanished on any terminal narrower
/// than that - in precisely the mid-session case this seam exists to
/// cover. An arch-review caught it.
///
/// **The path is named rather than "this repository"**, because the read
/// is not always about the repository the user is looking at:
/// `worktree::worktree_is_dirty` opens a *sibling* worktree and calls
/// `status` on it, so `Z k` over a sparse sibling would otherwise blame
/// the healthy worktree the user is standing in - and send them to run
/// the remedy in the wrong place, since sparse-checkout state is
/// per-worktree.
fn explain_if_sparse(repository: &crate::Repository, err: GitError) -> GitError {
    if !repository.index_is_sparse() {
        return err;
    }
    GitError::Unsupported(format!(
        "{} has a sparse index, which wagit cannot read.\n\
         To expand it, keeping the sparse checkout exactly as it is, run:\n\
         git sparse-checkout reapply --no-sparse-index",
        repository.workdir().display()
    ))
}

/// Working-tree state, split the way magit's status buffer shows it.
///
/// A conflicted path is returned **twice** - once in `unstaged` carrying
/// its combined diff, once in `staged` as a bare row - because that is what
/// magit does, and the two entries mean different things: the worktree
/// content that still has markers in it, and the index that still holds
/// three stages. It has no section of its own; magit has no "Unmerged
/// changes" section, and wagit's had a name that collided with its own
/// "Unmerged into <upstream>" heading for unpushed commits.
///
/// A path deleted on one side has no worktree content, so it appears only
/// under `staged` - `both.txt` in a `UD` conflict, for instance.
pub fn status_with(
    repository: &crate::Repository,
    args: &DiffArgs,
) -> Result<StatusRead, GitError> {
    collect_status(repository, args).map_err(|err| explain_if_sparse(repository, err))
}

fn collect_status(repository: &crate::Repository, args: &DiffArgs) -> Result<StatusRead, GitError> {
    let repo = repository.gix();
    let repo_path = repository.workdir();
    let branch = branch(repo, repo_path)?;

    let mut untracked = Vec::new();
    let mut unstaged = Vec::new();
    let mut staged = Vec::new();
    let mut conflicts = Vec::new();

    let items = repo
        .status(gix::progress::Discard)
        .map_err(wrap)?
        // Unlike the staged (tree-vs-index) side, gix defaults this to
        // off; the baseline is git's own default rename detection, which
        // `-M`/`-C` then move - see `diff::rewrites`. There is no
        // `diff.renames`-equivalent config for this comparison at all
        // (gix's own doc on `index_worktree_rewrites` says so plainly),
        // so an unconditional override is not a divergence here the way
        // it was for the staged side below.
        .index_worktree_rewrites(Some(crate::diff::rewrites(args)))
        // The staged side, called only when `-M`/`-C` is actually set
        // (#153, mirroring #152's identical fix in `log.rs`'s
        // `tree_changes`). `TrackRenames::AsConfigured` - gix's own
        // default - reads `status.renames` then `diff.renames`
        // correctly; `Given(rewrites(args))` replaced that reading
        // unconditionally, which is the bug #152's review found here.
        .tree_index_track_renames(if args.renames.is_some() || args.copies.is_some() {
            gix::status::tree_index::TrackRenames::Given(crate::diff::rewrites(args))
        } else {
            gix::status::tree_index::TrackRenames::AsConfigured
        })
        .into_iter(Vec::<gix::bstr::BString>::new())
        .map_err(wrap)?;
    for item in items {
        match item.map_err(wrap)? {
            StatusItem::IndexWorktree(item) => {
                match index_worktree_entry(args, repo, repo_path, item)? {
                    Some(entry) if entry.kind == ChangeKind::Untracked => untracked.push(entry),
                    Some(entry) if matches!(entry.kind, ChangeKind::Conflict(_)) => {
                        conflicts.push(entry)
                    }
                    Some(entry) => unstaged.push(entry),
                    None => {}
                }
            }
            StatusItem::TreeIndex(change) => staged.push(tree_index_entry(args, repo, change)?),
        }
    }

    for entry in conflicts {
        // The index side is a bare row: magit shows no diff there, and
        // there is no single "staged" content to diff while three stages
        // are still present.
        staged.push(FileEntry {
            hunks: Vec::new(),
            ..entry.clone()
        });
        if !entry.hunks.is_empty() {
            unstaged.push(entry);
        }
    }
    // `-C` swallows a copy source's own modification in gix - see
    // `diff::restore_copy_sources`. Both sides can carry a copy, so both
    // are repaired.
    let without_copies = || {
        collect_status(
            repository,
            &DiffArgs {
                copies: None,
                // Forces the retry onto the switch path in the staged
                // call above even when the primary read deferred to
                // `diff.renames` (#153, the same care #152's `log.rs` fix
                // needed). Deferring to config a second time would let
                // `diff.renames = copies` silently re-enable exactly what
                // this retry exists to turn off - see that fix's own
                // comment for why `unwrap_or_default` (git's own 50%
                // rename threshold) can't diverge from what the primary
                // read actually used.
                renames: Some(args.renames.unwrap_or_default()),
                ..args.clone()
            },
        )
    };
    // Removing that one field turns into a stack overflow rather than a
    // quiet regression, confirmed by mutation-testing it: with the staged
    // side's own repair unconditional (below) and this deferring to
    // config again, a `diff.renames = copies` machine has the retry
    // re-detect the same copy, re-swallow the same source, and re-invoke
    // `without_copies()` from *inside* the recursive `collect_status` -
    // forever, since nothing about the args changes between levels. With
    // the field forced, the retry's own `copies: None` makes its own
    // repair step's `swallowed` check empty, so recursion is exactly one
    // level deep.
    // The unstaged side's copies are switch-only - `index_worktree_
    // rewrites` above has no config path to defer to - so it keeps the
    // cheap gate. The staged side's are not, since #153: config alone can
    // now produce a copy with no switch set, and there is no way to
    // predict that without looking at what the read actually found. So
    // it runs unconditionally, relying on `restore_copy_sources`'s own
    // early exit ("nothing swallowed") to make that free on the common
    // path rather than trying to re-derive the config's own answer here.
    staged = crate::diff::restore_copy_sources(staged, || {
        without_copies().map(|(_, _, _, staged)| staged)
    })?;
    if args.copies.is_some() {
        unstaged = crate::diff::restore_copy_sources(unstaged, || {
            without_copies().map(|(_, _, unstaged, _)| unstaged)
        })?;
    }
    staged.sort_by(|a, b| a.path.cmp(&b.path));
    unstaged.sort_by(|a, b| a.path.cmp(&b.path));

    Ok((branch, untracked, unstaged, staged))
}

/// `RET` on the "Unstaged changes" header - magit's `magit-diff-unstaged`:
/// the working tree against the index.
///
/// A live read, deliberately: magit re-runs `git diff` here, and after a
/// change on disk a fresh read and the snapshot on screen can legitimately
/// disagree. The `d u` popup row is the one that answers from the snapshot
/// instead, which is why a fresh read and that row can disagree.
///
/// This is the same computation `status` already does for the buffer's own
/// Unstaged section, called again rather than reimplemented: "re-read"
/// means a fresh gix status, not a different notion of what unstaged is.
pub fn diff_unstaged(
    repository: &crate::Repository,
    args: &DiffArgs,
) -> Result<Vec<FileEntry>, GitError> {
    let (_, _, unstaged, _) = status_with(repository, args)?;
    Ok(unstaged)
}

/// `RET` on the "Staged changes" header - magit's `magit-diff-staged`: the
/// index against HEAD. A live read, for the same reason as
/// [`diff_unstaged`].
pub fn diff_staged(
    repository: &crate::Repository,
    args: &DiffArgs,
) -> Result<Vec<FileEntry>, GitError> {
    let (_, _, _, staged) = status_with(repository, args)?;
    Ok(staged)
}
