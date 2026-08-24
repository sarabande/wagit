//! `commit_detail`: everything magit's revision buffer shows about one
//! commit - who wrote it and when, where it sits among branches and tags,
//! its full message, and its diff.
//!
//! The identity half comes from the commit object through gix, as every
//! other read here does. The graph half does not: "which branches contain
//! this commit" and "what is the nearest tag" are `git branch --contains`
//! and `git describe`, and rebuilding them over gix would mean walking
//! every branch's ancestry by hand for an answer git already has.

use std::path::Path;

use gix::bstr::ByteSlice;
use wagit_domain::GitError;
use wagit_domain::types::{Commit, CommitDetail, DiffArgs, Signature, TagDistance};

use crate::wrap;

pub fn commit_detail(
    repository: &crate::Repository,
    rev: &str,
    args: &DiffArgs,
) -> Result<CommitDetail, GitError> {
    let repo = repository.gix();
    // A log row carries an abbreviated sha, so this has to resolve rather
    // than parse.
    let id = repo.rev_parse_single(rev).map_err(wrap)?.detach();
    let commit = repo.find_commit(id).map_err(wrap)?;
    let sha = id.to_string();

    let parents = commit
        .parent_ids()
        .map(|parent| {
            Ok(Commit {
                sha: parent.shorten_or_id().to_string(),
                summary: crate::refs::commit_summary(&repo, parent.detach())?,
                decoration: None,
                // A `Parent:` line is a header field, not a margined commit
                // row - magit prints only the hash and subject there.
                author: String::new(),
                date: 0,
            })
        })
        .collect::<Result<Vec<_>, GitError>>()?;

    let parent_count = parents.len();
    let refs = crate::refs::decorations(&repo)
        .get(&id)
        .cloned()
        .unwrap_or_default();

    let cwd = repository.workdir();
    Ok(CommitDetail {
        author: signature(commit.author().map_err(wrap)?),
        committer: signature(commit.committer().map_err(wrap)?),
        message: commit
            .message_raw()
            .map_err(wrap)?
            .to_string()
            .trim_end()
            .to_string(),
        parents,
        refs,
        merged: local_branches(cwd, "--merged", &sha)?,
        contained: local_branches(cwd, "--contains", &sha)?,
        follows: follows(cwd, &sha),
        precedes: precedes(cwd, &sha),
        // A merge gets no diff, which is `git show`'s own rule and so
        // magit's: with two parents there is no single "the" diff, and
        // showing the first-parent one would silently present the second
        // parent's work as this commit's. Magit renders the empty result
        // as "(empty)". The log buffer's inline expansion still offers the
        // first-parent diff, so nothing is unreachable.
        diff: if parent_count > 1 {
            Vec::new()
        } else {
            crate::log::commit_diff(repository, &sha, args)?
        },
        sha,
    })
}

fn signature(signature: gix::actor::SignatureRef<'_>) -> Signature {
    Signature {
        name: signature.name.to_string(),
        email: signature.email.to_string(),
        // gix's DEFAULT is git's own default format, which is the point:
        // the timezone the commit was made in is part of the fact, and a
        // bare timestamp has already lost it.
        date: signature
            .time()
            .ok()
            .and_then(|time| time.format(gix::date::time::format::DEFAULT).ok())
            .unwrap_or_default(),
    }
}

/// `--format` rather than parsing `git branch`'s own output: it drops the
/// `* ` marker on the current branch, which would otherwise have to be
/// stripped back off. Local branches only, which is what magit lists here -
/// remote-tracking refs appear on the refs line and nowhere else.
fn local_branches(cwd: &Path, filter: &str, sha: &str) -> Result<Vec<String>, GitError> {
    let output = crate::commands::branch_query(cwd, filter, sha)?;
    Ok(output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// `describe --tags --long` always spells the distance out
/// ("v1.0-0-gabc1234" even for an exact match), so the suffix can be
/// stripped from the right without caring whether the tag name itself
/// contains a dash.
fn follows(cwd: &Path, sha: &str) -> Option<TagDistance> {
    let described = crate::commands::describe_long(cwd, sha)?;
    let (rest, _abbrev) = described.trim().rsplit_once('-')?;
    let (tag, distance) = rest.rsplit_once('-')?;
    Some(TagDistance {
        tag: tag.to_string(),
        commits_since: distance.parse().ok()?,
    })
}

/// The nearest tag *containing* the commit. `describe --contains` answers
/// "v2.0~3" or "v1.0^0"; only the tag name is wanted.
///
/// Magit drops this line when the tag is the one the commit already
/// `Follows` at distance 0 - a commit does not precede its own tag.
fn precedes(cwd: &Path, sha: &str) -> Option<String> {
    let described = crate::commands::describe_contains(cwd, sha)?;
    let tag = described
        .trim()
        .split(['~', '^'])
        .next()
        .filter(|tag| !tag.is_empty())?
        .to_string();
    match follows(cwd, sha) {
        Some(follows) if follows.tag == tag && follows.commits_since == 0 => None,
        _ => Some(tag),
    }
}

/// `X f`'s second step: which paths exist in a revision - `magit-file-
/// checkout`'s `magit-revision-files`, over gix rather than `git ls-tree`
/// since a tree is exactly what gix's own object graph already has.
///
/// Tree (directory) entries are filtered out. Real Magit's own reader
/// (`magit-read-file-from-rev(rev, prompt, nil, t)` - the trailing `t` is
/// `include-dirs`) offers directories too, since `git checkout <rev> --
/// <dir>` restores everything under it; wagit's row is scoped to files
/// only, a narrow, documented divergence rather than an attempt at the
/// directory case.
pub fn revision_files(repository: &crate::Repository, rev: &str) -> Result<Vec<String>, GitError> {
    let repo = repository.gix();
    let id = repo.rev_parse_single(rev).map_err(wrap)?.detach();
    let tree = repo.find_commit(id).map_err(wrap)?.tree().map_err(wrap)?;
    let mut files: Vec<String> = tree
        .traverse()
        .breadthfirst
        .files()
        .map_err(wrap)?
        .into_iter()
        .filter(|entry| !entry.mode.is_tree())
        .map(|entry| entry.filepath.to_str_lossy().into_owned())
        .collect();
    files.sort();
    Ok(files)
}
