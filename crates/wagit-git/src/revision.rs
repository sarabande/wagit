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
use wagit_domain::types::{Commit, CommitDetail, DiffArgs, FileEntry, Signature, TagDistance};

use crate::wrap;

/// `=g`'s own read (#74), gated on `DiffArgs::show_signature`: a second
/// shell-out beside the branch/tag containment reads above, since gix can
/// hand back a signature's raw bytes but will not verify one - that needs
/// gpg (or `ssh-keygen -Y`) and its keyring/trust model, which only the
/// `git` binary itself has here.
fn signature_block(
    cwd: &Path,
    sha: &str,
    args: &DiffArgs,
) -> Option<wagit_domain::types::SignatureBlock> {
    if !args.show_signature {
        return None;
    }
    crate::signature::parse(&crate::commands::show_signature(cwd, sha)?)
}

pub fn commit_detail(
    repository: &crate::Repository,
    rev: &str,
    args: &DiffArgs,
) -> Result<CommitDetail, GitError> {
    let repo = repository.gix();
    // A log row carries an abbreviated sha, so this has to resolve rather
    // than parse.
    // Peeled: `d c` reads free text, so an annotated tag is an ordinary
    // answer and names a tag object rather than a commit.
    let commit = crate::refs::rev_commit(repo, rev)?;
    // The *commit's* id, not the revision's: an annotated tag's own object
    // id decorates nothing and would name the tag in the header.
    let id = commit.id().detach();
    let sha = id.to_string();

    let parents = commit
        .parent_ids()
        .map(|parent| {
            Ok(Commit {
                // Not a `%G?` read - only the log's `=S` asks for one.
                signature: None,
                sha: parent.shorten_or_id().to_string(),
                summary: crate::refs::commit_summary(repo, parent.detach())?,
                decoration: None,
                // A `Parent:` line is a header field, not a margined commit
                // row - magit prints only the hash and subject there.
                author: String::new(),
                date: 0,
                // No margin here either, for the same reason.
                shortstat: None,
            })
        })
        .collect::<Result<Vec<_>, GitError>>()?;

    let parent_count = parents.len();
    let refs = crate::refs::decorations(repo)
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
        signature: signature_block(cwd, &sha, args),
        // A merge gets no diff *by default*, which is `git show`'s own
        // rule and so magit's: with two parents there is no single "the"
        // diff, and showing the first-parent one would silently present
        // the second parent's work as this commit's. Magit renders the
        // empty result as "(empty)".
        //
        // `-X --diff-merges=` (#73) is how magit lets you ask for one
        // anyway, and it is consulted only here - a merge is the one kind
        // of commit the flag means anything for, so `git show` is asked
        // rather than a second gix route being built beside `commit_diff`.
        // A non-merge ignores it exactly as git does.
        diff: if parent_count > 1 {
            merge_diff(repository, &sha, args)?
        } else {
            crate::log::commit_diff(repository, &sha, args)?
        },
        sha,
    })
}

/// A merge commit's diff under `-X --diff-merges=` (#73), or none at all
/// when the switch is unset - git's own default, and what wagit did
/// unconditionally before this.
///
/// **`Off` and unset produce the same empty result and are still two
/// states**, because magit offers both: `[o]ff` is how a `first-parent`
/// set earlier in the same popup is undone without going through
/// `[u]nspecified`, and git accepts the value too.
///
/// Its short-circuit is a **recorded equivalent mutant**, not an untested
/// branch: deleting it leaves every test green, because real
/// `git show --diff-merges=off` prints no diff either (measured, not
/// assumed). It is kept for the cost rather than the result - the arm
/// spawns a process to be told what is already known - and written down
/// here rather than propped up with a test that could only assert on
/// timing.
///
/// `DiffArgs::limit` is *not* applied here: the port adapter applies it
/// to whatever `commit_detail` returns, so doing it again would be the
/// second boundary that split exists to avoid.
fn merge_diff(
    repository: &crate::Repository,
    sha: &str,
    args: &DiffArgs,
) -> Result<Vec<FileEntry>, GitError> {
    let Some(mode) = args.diff_merges else {
        return Ok(Vec::new());
    };
    if mode == wagit_domain::types::DiffMerges::Off {
        return Ok(Vec::new());
    }
    let text = crate::commands::show_diff_merges(repository.workdir(), sha, mode.as_git_value())?;
    Ok(crate::combined::parse_files(&text))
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

/// The nearest tag *containing* the commit, and how far it is -
/// `magit-get-next-tag` with its `with-distance` argument, which is how
/// `magit-insert-revision-headers` calls it (magit-diff.el:3237).
///
/// **The name and the number come from two different commands, and only
/// the name comes from `describe`** (#149). `describe --contains` answers
/// "v2.0~3" or "v1.0^0" and magit takes `^[^^~]+` off the front of it -
/// the tag, with the suffix discarded. The count is then a *second* read,
/// `magit-rev-diff-count`, and it is a different quantity: `~3` is a
/// first-parent generation distance, where the count is every commit in
/// the tag and not in this rev. Building the line by analogy with
/// `Follows:` - whose count really is `describe`'s own suffix, see
/// [`follows`] - prints a plausible wrong number.
///
/// Magit drops this line when the tag is the one the commit already
/// `Follows` at distance 0 - a commit does not precede its own tag. The
/// guard here is `follows.tag == tag && commits_since == 0` where magit
/// compares the name alone; the two are equivalent rather than merely
/// close, since a tag both reachable from and containing `rev` *is* `rev`.
///
/// **A failed count drops the whole line, where magit would still print
/// one**, the tag having already been resolved by the time it asks. That
/// is the `?` on `rev_diff_count`, and it is a knowing divergence in a
/// path nothing is expected to reach: `rev-list` is being handed a tag
/// `describe` has just named and a sha that resolved. Reporting a tag with
/// a made-up distance would be the worse answer, and `CommitDetail` has
/// nowhere to carry "the name is known and the number is not".
fn precedes(cwd: &Path, sha: &str) -> Option<TagDistance> {
    let described = crate::commands::describe_contains(cwd, sha)?;
    let tag = described
        .trim()
        .split(['~', '^'])
        .next()
        .filter(|tag| !tag.is_empty())?
        .to_string();
    match follows(cwd, sha) {
        Some(follows) if follows.tag == tag && follows.commits_since == 0 => None,
        _ => Some(TagDistance {
            commits_since: crate::commands::rev_diff_count(cwd, &tag, sha)?,
            tag,
        }),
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
    // Peeled, and this one failed *silently*: the caller
    // `unwrap_or_default()`s, so an annotated tag emptied the picker.
    let tree = crate::refs::rev_tree(repo, rev)?;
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
