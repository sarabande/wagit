//! Stash listing (read path, via gix's reflog on `refs/stash`) - mutation
//! ops (`apply`/`pop`/`drop`) live in `commands` since they shell out to
//! `git`.

use gix::bstr::ByteSlice;

use crate::wrap;
use wagit_domain::GitError;
use wagit_domain::types::{DiffArgs, Stash, StashDiff};

/// `stash@{0}` is the most recent stash, matching `refs/stash`'s reflog
/// read newest-first - the same order `git stash list` prints.
pub fn list_stashes(repository: &crate::Repository) -> Result<Vec<Stash>, GitError> {
    let repo = repository.gix();
    let Ok(stash_ref) = repo.find_reference("refs/stash") else {
        return Ok(Vec::new());
    };

    let mut platform = stash_ref.log_iter();
    let Some(lines) = platform.rev().map_err(wrap)? else {
        return Ok(Vec::new());
    };

    lines
        .enumerate()
        .map(|(index, line)| {
            let line = line.map_err(wrap)?;
            // magit reads `%aN` and `%at` here through a second format; the
            // reflog line already carries both in the signature git wrote
            // with it, so there is nothing to ask git for twice.
            Ok(Stash {
                index: index as u32,
                message: line.message.to_str_lossy().into_owned(),
                author: line.signature.name.to_string(),
                date: line.signature.time.seconds,
            })
        })
        .collect()
}

/// The three diffs magit's `magit-stash-show` renders - one per parent of
/// the stash's merge commit.
///
/// The ref pairs were checked against a real Doom Magit's stash buffer
/// rather than inferred: `Unstaged` is the index commit against the stash
/// itself, `Staged` is HEAD against the index commit, and `Untracked
/// files` is the third parent's own content. `commit_diff` already falls
/// back to the empty tree for a parentless commit, which is exactly what
/// `stash@{N}^3` is.
pub fn stash_diff(
    repository: &crate::Repository,
    index: u32,
    args: &DiffArgs,
) -> Result<StashDiff, GitError> {
    let stash = format!("stash@{{{index}}}");
    Ok(StashDiff {
        unstaged: crate::log::diff_range(repository, &format!("{stash}^2"), &stash, args)?,
        staged: crate::log::diff_range(
            repository,
            &format!("{stash}^"),
            &format!("{stash}^2"),
            args,
        )?,
        // Absent unless the stash was taken with `-u`; magit simply shows
        // no Untracked section then, so an unresolvable ref is empty here
        // rather than an error.
        untracked: match repository
            .gix()
            .rev_parse_single(format!("{stash}^3").as_str())
        {
            Ok(_) => crate::log::commit_diff(repository, &format!("{stash}^3"), args)?,
            Err(_) => Vec::new(),
        },
    })
}
