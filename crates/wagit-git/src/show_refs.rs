//! The refs buffer's read - magit's `magit-refs-mode`, opened by `y`.
//!
//! Magit builds it from three `magit-refs-sections-hook` entries:
//! `magit-insert-local-branches` (`for-each-ref refs/heads` with
//! `%(HEAD)`, `%(upstream:short)`, `%(upstream:track)` and `%(subject)`),
//! `magit-insert-remote-branches` (the same over
//! `refs/remotes/<remote>`), and `magit-insert-tags`
//! (`git tag --list -n`). All three are reads, so they go through gix
//! rather than shelling out - unlike `graph`/`combined`, there is nothing
//! here git computes that gix cannot.
//!
//! Two details are magit's rather than git's, and both are load-bearing:
//! a remote's symbolic `HEAD` is *not* a row (it only marks the branch it
//! names), and a remote branch is shown with its remote prefix stripped,
//! because the heading above already says which remote it is.

use gix::bstr::ByteSlice;

use wagit_domain::GitError;
use wagit_domain::types::{
    LocalRef, RefArgs, RefCounts, RefKind, RefListing, RemoteRef, RemoteRefs, TagRef,
};

use crate::{Repository, wrap};

/// The refs buffer's focus column, resolved once for the whole read.
///
/// Magit computes each count with its own
/// `rev-list --count --left-right <focus>...<ref>`, which is why the option
/// ships off. wagit walks the *focus* side once and reuses it, so the cost
/// is one walk per ref rather than two - the same saving `ahead_behind`
/// cannot make, since there each pair is a different upstream.
struct Focus {
    reachable: std::collections::HashSet<gix::ObjectId>,
    counts: RefCounts,
}

impl Focus {
    /// `None` when counts are off, or when the focus ref does not resolve -
    /// magit's `magit-refs-refresh-buffer` turns them off in that case
    /// rather than counting against nothing.
    fn resolve(repo: &gix::Repository, focus: &str, counts: RefCounts) -> Option<Self> {
        if counts == RefCounts::Off {
            return None;
        }
        let id = repo.rev_parse_single(focus).ok()?.detach();
        Some(Focus {
            reachable: crate::refs::reachable_ids(repo, id).ok()?,
            counts,
        })
    }

    /// `(ahead, behind)` relative to the focus - commits this ref has that
    /// the focus does not, then the reverse.
    fn count(
        repo: &gix::Repository,
        focus: Option<&Self>,
        kind: RefKind,
        tip: gix::ObjectId,
    ) -> Option<(u32, u32)> {
        let focus = focus?;
        if !focus.counts.covers(kind) {
            return None;
        }
        let reachable = crate::refs::reachable_ids(repo, tip).ok()?;
        let ahead = reachable
            .iter()
            .filter(|id| !focus.reachable.contains(*id))
            .count() as u32;
        let behind = focus
            .reachable
            .iter()
            .filter(|id| !reachable.contains(*id))
            .count() as u32;
        Some((ahead, behind))
    }
}

/// The `y` popup's filters and ordering, resolved against the repository
/// once - magit hands the same `magit-buffer-refs-args` to all three
/// sections, so one of these serves the whole read.
struct Filter<'a> {
    /// `--contains=<rev>`: the commit that must be in a ref's history.
    /// Checked with a walk *per ref*, because the set to search is each
    /// ref's own - unlike the merged pair, whose set is shared.
    contains: Option<gix::ObjectId>,
    /// One reachable set per `--merged`/`--no-merged` rev, walked once
    /// because the same set answers for every ref. Two entries when both
    /// the bare and the valued switch are on - a combination git itself
    /// rejects, and which wagit simply ANDs (see [`RefArgs`]).
    merged: Vec<std::collections::HashSet<gix::ObjectId>>,
    not_merged: Vec<std::collections::HashSet<gix::ObjectId>>,
    sort: Option<&'a str>,
}

impl<'a> Filter<'a> {
    fn resolve(repo: &gix::Repository, args: &'a RefArgs) -> Self {
        let reachable_from = |rev: &str| {
            repo.rev_parse_single(rev)
                .ok()
                .and_then(|id| crate::refs::reachable_ids(repo, id.detach()).ok())
        };
        let sets = |bare: bool, valued: &Option<String>| {
            let mut out = Vec::new();
            if bare {
                out.extend(reachable_from("HEAD"));
            }
            if let Some(rev) = valued {
                out.extend(reachable_from(rev));
            }
            out
        };
        Filter {
            contains: args
                .contains
                .as_deref()
                .and_then(|rev| repo.rev_parse_single(rev).ok())
                .map(|id| id.detach()),
            merged: sets(args.merged_head, &args.merged),
            not_merged: sets(args.not_merged_head, &args.not_merged),
            sort: args.sort.as_deref(),
        }
    }

    /// Whether a ref at `tip` survives the filters. All of them are ANDed,
    /// as git ANDs repeated `for-each-ref` predicates.
    fn keeps(&self, repo: &gix::Repository, tip: gix::ObjectId) -> bool {
        if self.merged.iter().any(|set| !set.contains(&tip)) {
            return false;
        }
        if self.not_merged.iter().any(|set| set.contains(&tip)) {
            return false;
        }
        match self.contains {
            // The one predicate that has to walk the ref's own history:
            // `--contains` asks whether that commit is an *ancestor* here.
            Some(wanted) => crate::refs::reachable_ids(repo, tip)
                .map(|ids| ids.contains(&wanted))
                .unwrap_or(false),
            None => true,
        }
    }

    /// `--sort=<key>`'s ordering for one ref, or `None` to leave refname
    /// order - `for-each-ref`'s own default, and what magit gets for any
    /// key wagit does not implement.
    fn key(&self, repo: &gix::Repository, tip: gix::ObjectId) -> Option<(i64, bool)> {
        let (field, descending) = match self.sort? {
            "committerdate" => (Date::Committer, false),
            "-committerdate" => (Date::Committer, true),
            "authordate" => (Date::Author, false),
            "-authordate" => (Date::Author, true),
            _ => return None,
        };
        Some((commit_date(repo, tip, field), descending))
    }
}

#[derive(Clone, Copy)]
enum Date {
    Committer,
    Author,
}

fn commit_date(repo: &gix::Repository, tip: gix::ObjectId, field: Date) -> i64 {
    let Ok(commit) = repo.find_commit(tip) else {
        return 0;
    };
    match field {
        Date::Committer => commit.time().map(|t| t.seconds).unwrap_or(0),
        Date::Author => commit
            .author()
            .map(|a| a.time().map(|t| t.seconds).unwrap_or(0))
            .unwrap_or(0),
    }
}

/// Reorders one section's refs by `--sort`, keeping the refname order it
/// arrived in when the key is unset or unimplemented. A stable sort, so
/// refs sharing a date keep that order - which is what `for-each-ref` does
/// too.
fn sorted<T>(repo: &gix::Repository, filter: &Filter, mut rows: Vec<(gix::ObjectId, T)>) -> Vec<T> {
    if filter.sort.is_some() {
        let keyed: Vec<Option<(i64, bool)>> =
            rows.iter().map(|(tip, _)| filter.key(repo, *tip)).collect();
        if let Some(Some((_, descending))) = keyed.first().copied() {
            let mut paired: Vec<(i64, (gix::ObjectId, T))> = keyed
                .into_iter()
                .map(|k| k.map(|(date, _)| date).unwrap_or(0))
                .zip(rows)
                .collect();
            paired.sort_by_key(|(date, _)| if descending { -date } else { *date });
            rows = paired.into_iter().map(|(_, row)| row).collect();
        }
    }
    rows.into_iter().map(|(_, row)| row).collect()
}

pub fn list_refs(
    repo: &Repository,
    focus: &str,
    counts: RefCounts,
    args: &RefArgs,
    margin: bool,
) -> Result<RefListing, GitError> {
    let gix = repo.gix();
    let focus = Focus::resolve(gix, focus, counts);
    let filter = Filter::resolve(gix, args);
    Ok(RefListing {
        locals: local_branches(gix, focus.as_ref(), &filter, margin)?,
        remotes: remotes(gix, focus.as_ref(), &filter, margin)?,
        tags: tags(gix, focus.as_ref(), &filter, margin)?,
    })
}

/// A ref row's margin: its tip's *committer* name and time -
/// `magit-refs--maybe-format-margin`'s own `%cN%x00%ct`. Committer, not
/// author: the one field this buffer's margin reads the other of, from
/// every other margin-bearing buffer in wagit (#167).
///
/// `None` on any failure - a commit lookup that fails here is no worse
/// than magit's own `if-let` failing, which falls through to a bare,
/// blank margin overlay rather than an error.
fn commit_margin(repo: &gix::Repository, id: gix::ObjectId) -> Option<(String, i64)> {
    let commit = repo.find_commit(id).ok()?;
    let committer = commit.committer().ok()?;
    let name = committer.name.to_string();
    let seconds = committer.time().ok()?.seconds;
    Some((name, seconds))
}

/// Every `refs/heads/*`, refname order - `for-each-ref`'s own default,
/// which magit does not override.
///
/// A detached HEAD contributes a nameless row instead of a branch one:
/// magit pushes `(magit-refs--format-local-branch "*\0…")` carrying only
/// HEAD's subject, and makes it a `commit` section, there being no branch
/// to act on. It goes first, as magit's `push` puts it.
fn local_branches(
    repo: &gix::Repository,
    focus: Option<&Focus>,
    filter: &Filter,
    margin: bool,
) -> Result<Vec<LocalRef>, GitError> {
    let head_name = repo.head_name().ok().flatten();
    let mut out = Vec::new();

    if head_name.is_none() {
        if let Ok(id) = repo.head_id() {
            let id = id.detach();
            out.push(LocalRef {
                name: None,
                is_head: true,
                upstream: None,
                upstream_gone: false,
                ahead: 0,
                behind: 0,
                summary: crate::refs::commit_summary(repo, id)?,
                tip: id.to_string(),
                focus_count: Focus::count(repo, focus, RefKind::Local, id),
                margin: margin.then(|| commit_margin(repo, id)).flatten(),
            });
        }
    }

    let mut branches = Vec::new();
    for mut reference in refs_under(repo, "refs/heads/")? {
        let full = reference.name().as_bstr().to_owned();
        let Some(short) = full
            .strip_prefix(b"refs/heads/")
            .and_then(|b| b.to_str().ok())
        else {
            continue;
        };
        let short = short.to_string();
        let Ok(id) = reference.peel_to_id() else {
            continue;
        };
        let id = id.detach();
        if !filter.keeps(repo, id) {
            continue;
        }
        let (upstream, upstream_gone, ahead, behind) = upstream_of(repo, &short, id)?;
        branches.push((
            id,
            LocalRef {
                is_head: head_name
                    .as_ref()
                    .map(|n| n.shorten().to_string())
                    .as_deref()
                    == Some(&short),
                name: Some(short),
                upstream,
                upstream_gone,
                ahead,
                behind,
                summary: crate::refs::commit_summary(repo, id)?,
                tip: id.to_string(),
                focus_count: Focus::count(repo, focus, RefKind::Local, id),
                margin: margin.then(|| commit_margin(repo, id)).flatten(),
            },
        ));
    }
    branches.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    out.extend(sorted(repo, filter, branches));
    Ok(out)
}

/// The branch's configured upstream, whether it still exists, and the
/// counts git reports as `%(upstream:track)`.
///
/// Deliberately built from `branch.<name>.remote`/`.merge` rather than
/// from the tracking ref alone: a configured upstream whose ref has been
/// deleted is git's `[gone]`, which magit keeps and reddens rather than
/// dropping - the configuration is still there, and that is the fact worth
/// showing.
fn upstream_of(
    repo: &gix::Repository,
    branch: &str,
    tip: gix::ObjectId,
) -> Result<(Option<String>, bool, u32, u32), GitError> {
    let config = repo.config_snapshot();
    let Some(remote) = config.string(&format!("branch.{branch}.remote")) else {
        return Ok((None, false, 0, 0));
    };
    let Some(merge) = config.string(&format!("branch.{branch}.merge")) else {
        return Ok((None, false, 0, 0));
    };
    let remote = remote.to_string();
    let merge = merge.to_string();
    let upstream_branch = merge.strip_prefix("refs/heads/").unwrap_or(&merge);
    // A `.` remote means the upstream is another local branch.
    let (full, short) = if remote == "." {
        (merge.clone(), upstream_branch.to_string())
    } else {
        (
            format!("refs/remotes/{remote}/{upstream_branch}"),
            format!("{remote}/{upstream_branch}"),
        )
    };

    let Some(upstream_id) = repo
        .find_reference(full.as_str())
        .ok()
        .and_then(|mut r| r.peel_to_id().ok())
        .map(|id| id.detach())
    else {
        return Ok((Some(short), true, 0, 0));
    };
    let (ahead, behind) = crate::refs::ahead_behind(repo, tip, upstream_id)?;
    Ok((Some(short), false, ahead, behind))
}

/// One section per configured remote, in the order `git remote` lists them
/// (alphabetical), each with its branches under it.
fn remotes(
    repo: &gix::Repository,
    focus: Option<&Focus>,
    filter: &Filter,
    margin: bool,
) -> Result<Vec<RemoteRefs>, GitError> {
    let config = repo.config_snapshot();
    let mut out = Vec::new();
    for name in repo.remote_names() {
        let Ok(name) = name.to_str() else { continue };
        let pull = config
            .string(&format!("remote.{name}.url"))
            .map(|v| v.to_string());
        let push = config
            .string(&format!("remote.{name}.pushurl"))
            .map(|v| v.to_string());
        // Magit prints both when they differ, joined by ", " - a remote can
        // fetch and push from different places, and the heading is the only
        // place that says so.
        let url = match (pull, push) {
            (Some(pull), Some(push)) => format!("{pull}, {push}"),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => String::new(),
        };

        let prefix = format!("refs/remotes/{name}/");
        let head = symbolic_head(repo, &prefix);
        let mut branches = Vec::new();
        for mut reference in refs_under(repo, &prefix)? {
            let full = reference.name().as_bstr().to_owned();
            let Some(short) = full
                .strip_prefix(prefix.as_bytes())
                .and_then(|b| b.to_str().ok())
            else {
                continue;
            };
            // The remote's own HEAD is skipped rather than listed: magit
            // reads it only to mark the branch it names.
            if short == "HEAD" {
                continue;
            }
            let short = short.to_string();
            let Ok(id) = reference.peel_to_id() else {
                continue;
            };
            let id = id.detach();
            if !filter.keeps(repo, id) {
                continue;
            }
            branches.push((
                id,
                RemoteRef {
                    is_head: head.as_deref() == Some(&short),
                    name: short,
                    summary: crate::refs::commit_summary(repo, id)?,
                    tip: id.to_string(),
                    focus_count: Focus::count(repo, focus, RefKind::Remote, id),
                    margin: margin.then(|| commit_margin(repo, id)).flatten(),
                },
            ));
        }
        branches.sort_by(|a, b| a.1.name.cmp(&b.1.name));
        out.push(RemoteRefs {
            name: name.to_string(),
            url,
            branches: sorted(repo, filter, branches),
        });
    }
    Ok(out)
}

/// Which branch `refs/remotes/<remote>/HEAD` points at, short - `None`
/// when the remote has no symbolic HEAD, or when it is somehow not a
/// symref (magit skips those too, per its own `#5092`).
fn symbolic_head(repo: &gix::Repository, prefix: &str) -> Option<String> {
    let reference = repo.find_reference(format!("{prefix}HEAD").as_str()).ok()?;
    match reference.target() {
        gix::refs::TargetRef::Symbolic(name) => name
            .as_bstr()
            .strip_prefix(prefix.as_bytes())
            .and_then(|b| b.to_str().ok())
            .map(str::to_string),
        gix::refs::TargetRef::Object(_) => None,
    }
}

/// `git tag --list -n`: the tag names in refname order, each with the
/// first line of its annotation - falling back to the subject of the
/// commit a lightweight tag points at, which is what `-n` itself does.
fn tags(
    repo: &gix::Repository,
    focus: Option<&Focus>,
    filter: &Filter,
    margin: bool,
) -> Result<Vec<TagRef>, GitError> {
    let mut out = Vec::new();
    for mut reference in refs_under(repo, "refs/tags/")? {
        let full = reference.name().as_bstr().to_owned();
        let Some(short) = full
            .strip_prefix(b"refs/tags/")
            .and_then(|b| b.to_str().ok())
        else {
            continue;
        };
        let name = short.to_string();
        let direct = reference.target().try_id().map(|id| id.to_owned());
        let annotation = direct
            .and_then(|id| repo.find_object(id).ok())
            .filter(|object| object.kind == gix::object::Kind::Tag)
            .and_then(|object| object.try_into_tag().ok())
            .and_then(|tag| {
                // `decode` borrows from the tag object, so the text has to
                // be copied out before the object is dropped.
                tag.decode()
                    .ok()
                    .map(|decoded| decoded.message.to_str_lossy().into_owned())
            });
        // A tag row visits the commit, so an annotated tag is peeled
        // through rather than reporting the tag object's own id.
        let Ok(peeled) = reference.peel_to_id() else {
            continue;
        };
        let peeled = peeled.detach();
        if !filter.keeps(repo, peeled) {
            continue;
        }
        let tip = peeled.to_string();
        let message = match annotation {
            Some(text) => text
                .lines()
                .next()
                .unwrap_or_default()
                .trim_end()
                .to_string(),
            None => crate::refs::commit_summary(repo, peeled)?,
        };
        let focus_count = Focus::count(repo, focus, RefKind::Tag, peeled);
        out.push((
            peeled,
            TagRef {
                name,
                message,
                tip,
                focus_count,
                margin: margin.then(|| commit_margin(repo, peeled)).flatten(),
            },
        ));
    }
    out.sort_by(|a, b| a.1.name.cmp(&b.1.name));
    Ok(sorted(repo, filter, out))
}

fn refs_under<'a>(
    repo: &'a gix::Repository,
    prefix: &str,
) -> Result<Vec<gix::Reference<'a>>, GitError> {
    Ok(repo
        .references()
        .map_err(wrap)?
        .prefixed(prefix)
        .map_err(wrap)?
        .flatten()
        .collect())
}
