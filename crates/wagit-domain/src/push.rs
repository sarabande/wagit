//! The 3 push-transient actions: push to the branch's configured
//! `@{push}` target, set upstream, or push to a typed remote/refspec. Kept
//! independent of `App`/ratatui, same rationale as `commit`.

use crate::GitError;
use crate::service::{
    BranchOps, ConfigOps, PushOptions, PushTarget, RefsOps, RemoteOps, SyncOps, TagOps,
};

#[derive(Default, Clone, Copy)]
pub struct Switches {
    pub force_with_lease: bool,
    /// `-F`, magit's plain `--force`. Distinct from `-f`
    /// `--force-with-lease` beside it, which is the safe one.
    pub force: bool,
    pub no_verify: bool,
    /// `-n`, `--dry-run`.
    pub dry_run: bool,
    pub tags: bool,
    pub follow_tags: bool,
}

fn push_with<S: SyncOps + ?Sized>(
    service: &S,
    switches: Switches,
    target: PushTarget,
) -> Result<(), GitError> {
    service.push(&PushOptions {
        force_with_lease: switches.force_with_lease,
        force: switches.force,
        no_verify: switches.no_verify,
        dry_run: switches.dry_run,
        tags: switches.tags,
        follow_tags: switches.follow_tags,
        target,
    })
}

/// `p`: push to the current branch's `@{push}` target.
pub fn push<S: SyncOps + ?Sized>(service: &S, switches: Switches) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Configured)
}

/// `u`: no upstream configured yet - set it to `origin/<branch>` and push.
pub fn set_upstream<S: SyncOps + ?Sized>(service: &S, switches: Switches) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::SetUpstream)
}

/// `e`: push to a remote/refspec the user typed, e.g. "origin my-branch".
pub fn push_to<S: SyncOps + ?Sized>(
    service: &S,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Explicit(target))
}

/// `t`: every tag, to a remote the user picked. Magit's `magit-push-tags`.
/// The switches ride along, so `-f` forces the tag push too.
pub fn push_tags<S: SyncOps + ?Sized>(
    service: &S,
    remote: &str,
    switches: Switches,
) -> Result<(), GitError> {
    push_with(
        service,
        Switches {
            tags: true,
            ..switches
        },
        PushTarget::Explicit(remote),
    )
}

/// `T`: one tag, to one remote. Magit's `magit-push-tag`, which reads the
/// tag and then where to send it - two prompts, which is why this row
/// stayed dimmed until the transient engine could ask twice.
pub fn push_tag<S: SyncOps + ?Sized>(
    service: &S,
    tag: &str,
    remote: &str,
    switches: Switches,
) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Tag { tag, remote })
}

/// The tag step's candidates. Falls back to an empty list on failure, like
/// `branch::checkout_candidates` - the step still takes typed text.
pub fn tag_candidates<S: TagOps + ?Sized>(service: &S) -> Vec<String> {
    service.list_tags().unwrap_or_default()
}

/// `m`: every matching branch, to a remote the user picked - magit's
/// `magit-push-matching`, whose refspec is the bare `:`.
pub fn push_matching<S: SyncOps + ?Sized>(
    service: &S,
    remote: &str,
    switches: Switches,
) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Matching { remote })
}

/// `r`: one or more refspecs, to a remote the user picked - magit's
/// `magit-push-refspecs`. The refspecs arrive already split on
/// `crm-separator`, since that is how `magit-completing-read-multiple`
/// reads them.
pub fn push_refspecs<S: SyncOps + ?Sized>(
    service: &S,
    remote: &str,
    refspecs: &[String],
    switches: Switches,
) -> Result<(), GitError> {
    push_with(service, switches, PushTarget::Refspecs { remote, refspecs })
}

/// `magit-get-tracked`: which remote branch a remote-tracking ref stands
/// for, as `(remote, ref-on-the-remote)`, or `None` when no fetch refspec
/// covers it.
///
/// Each refspec's destination is a glob with at most one `*`; magit turns
/// it into `\(.+\)` and substitutes the capture back into the source. The
/// same rule here without a regex engine: split the destination on `*`, and
/// require the full name to start and end with the two halves.
///
/// **Not the same question as "does the ref resolve".** A remote-tracking
/// ref can exist with no refspec covering it (a single-branch clone that
/// has since been pushed to), and a *local* branch named `origin/x`
/// shadows one, since `rev-parse` prefers `refs/heads/`. That is exactly
/// why `magit-git-push` asks this rather than asking whether the ref
/// verifies.
pub fn tracked<S: RefsOps + ConfigOps + ?Sized>(
    service: &S,
    refname: &str,
) -> Option<(String, String)> {
    let full = service.ref_fullname(refname)?;
    tracked_by(&full, &service.fetch_refspecs())
}

/// The pure half of [`tracked`]: match a full ref name against the fetch
/// refspecs. Separated because the glob rule is the whole of the
/// behaviour and needs no service to exercise.
fn tracked_by(full: &str, refspecs: &[(String, String, String)]) -> Option<(String, String)> {
    refspecs.iter().find_map(|(remote, src, dst)| {
        let matched = match dst.split_once('*') {
            Some((prefix, suffix)) => full
                .strip_prefix(prefix)
                .and_then(|rest| rest.strip_suffix(suffix))
                .filter(|star| !star.is_empty())
                .map(|star| src.replace('*', star)),
            None => (dst == full).then(|| src.clone()),
        }?;
        Some((remote.clone(), matched))
    })
}

/// `magit-push-other`'s refspec, from `magit-git-push`.
///
/// The destination is qualified with `refs/heads/` **only** when the target
/// is not already a tracking ref. Magit's own comment: "If the remote
/// branch already exists, then we do not have to qualify the target, which
/// we prefer to avoid doing because using the default namespace is wrong in
/// obscure cases."
pub fn push_other_refspec<S: RefsOps + ConfigOps + RemoteOps + ?Sized>(
    service: &S,
    source: &str,
    target: &str,
) -> Option<(String, String)> {
    let (remote, branch) = split_remote_branch(service, target)?;
    let namespace = if tracked(service, target).is_some() {
        ""
    } else {
        "refs/heads/"
    };
    Some((remote, format!("{source}:{namespace}{branch}")))
}

/// `magit-split-branch-name`'s remote half: the longest configured remote
/// name the target starts with, and the rest.
///
/// **Not `split_once('/')`.** Magit resolves the remote against
/// `magit-list-remotes` rather than against the first slash, and a remote
/// name may itself contain one (`my/remote`) - splitting on the first
/// slash would push `feature:refs/heads/remote/feature` to a remote called
/// `my`. Both halves must be non-empty, which is the `\`\([^/]+\)/\(.+\)`
/// its reader guards with.
pub(crate) fn split_remote_branch<S: RemoteOps + ?Sized>(
    service: &S,
    target: &str,
) -> Option<(String, String)> {
    let mut remotes = service.list_remotes().unwrap_or_default();
    // Longest first, so `my/remote` wins over a `my` that also exists.
    remotes.sort_by_key(|r| std::cmp::Reverse(r.len()));
    remotes.into_iter().find_map(|remote| {
        let branch = target
            .strip_prefix(&remote)
            .and_then(|rest| rest.strip_prefix('/'))
            .filter(|branch| !branch.is_empty())?;
        Some((remote, branch.to_string()))
    })
}

/// `o` Push another branch - `magit-push-other`.
pub fn push_other<S: SyncOps + RefsOps + ConfigOps + RemoteOps + ?Sized>(
    service: &S,
    source: &str,
    target: &str,
    switches: Switches,
) -> Result<(), GitError> {
    let Some((remote, refspec)) = push_other_refspec(service, source, target) else {
        // `GitError::Refused`, not `Command`: magit raises this as a
        // `user-error` before shelling out, and `Command`'s "git command
        // failed:" prefix would misreport a git run that never happened.
        return Err(GitError::Refused(format!(
            "`{target}' doesn't have the form REMOTE/BRANCH"
        )));
    };
    let refspecs = [refspec];
    push_with(
        service,
        switches,
        PushTarget::Refspecs {
            remote: &remote,
            refspecs: &refspecs,
        },
    )
}

/// `magit-push-other`'s default target, which is a `cond` rather than one
/// lookup: a *local* branch offers its own push-branch or upstream, and a
/// commit that is an ancestor of HEAD falls back to the current branch's.
/// Anything else has no default at all.
pub fn push_other_default<S: RefsOps + ConfigOps + BranchOps + ?Sized>(
    service: &S,
    source: &str,
) -> Option<String> {
    let local = service
        .list_local_branches()
        .unwrap_or_default()
        .into_iter()
        .any(|b| b == source);
    if local {
        return push_branch_of(service, source).or_else(|| upstream_of(service, source));
    }
    if service.is_ancestor(source, "HEAD") {
        let current = service.current_branch()?;
        return push_branch_of(service, &current).or_else(|| upstream_of(service, &current));
    }
    None
}

/// `magit-get-push-branch` **without** VERIFY - the name a push would go
/// to, whether or not that ref exists yet. Absorb's own copy verifies;
/// this one is a prompt's default, and magit calls it here with no second
/// argument.
fn push_branch_of<S: ConfigOps + ?Sized>(service: &S, branch: &str) -> Option<String> {
    let remote = service
        .config_string(&format!("branch.{branch}.pushRemote"))
        .or_else(|| service.config_string("remote.pushDefault"))?;
    Some(format!("{remote}/{branch}"))
}

/// `magit-get-upstream-branch` - `<branch>@{upstream}` abbreviated, which
/// is how the upstream of a branch *other* than the checked-out one is
/// asked for.
fn upstream_of<S: RefsOps + ?Sized>(service: &S, branch: &str) -> Option<String> {
    service.abbrev_ref(&format!("{branch}@{{upstream}}"))
}

/// Every remote-tracking branch, remote-qualified - the target picker's
/// candidates (`magit-list-remote-branch-names` with no remote).
/// The target picker's candidates - `magit-read-remote-branch`'s own
/// `cl-union` with `remote` nil and `local-branch` the source:
/// `<remote>/<source>` for every remote, then every remote-tracking branch.
///
/// The first half is what the row is usually *for*: pushing a branch that
/// has never been pushed, where no tracking ref exists to offer and the
/// computed default is empty too. Without it the picker holds nothing the
/// user wants in exactly that case.
pub fn remote_branch_candidates<S: RemoteOps + BranchOps + ?Sized>(
    service: &S,
    source: &str,
) -> Vec<String> {
    let remotes = service.list_remotes().unwrap_or_default();
    let mut candidates: Vec<String> = if source.is_empty() {
        Vec::new()
    } else {
        remotes
            .iter()
            .map(|remote| format!("{remote}/{source}"))
            .collect()
    };
    for remote in &remotes {
        for branch in service.list_remote_branches(remote).unwrap_or_default() {
            let name = format!("{remote}/{branch}");
            if !candidates.contains(&name) {
                candidates.push(name);
            }
        }
    }
    candidates
}

#[cfg(test)]
mod tests {
    use super::tracked_by;

    fn spec(remote: &str, src: &str, dst: &str) -> (String, String, String) {
        (remote.to_string(), src.to_string(), dst.to_string())
    }

    /// `magit-get-tracked`'s glob rule, which decides `magit-git-push`'s
    /// namespace. The destination carries at most one `*` and the captured
    /// part is substituted back into the source - magit spells it by
    /// turning `*` into `\(.+\)`, so an *empty* capture must not match.
    #[test]
    fn a_refspecs_glob_decides_which_remote_branch_a_ref_tracks() {
        let ordinary = [spec("origin", "refs/heads/*", "refs/remotes/origin/*")];

        type Case<'a> = (
            &'a str,
            &'a [(String, String, String)],
            Option<(&'a str, &'a str)>,
        );
        let cases: [Case; 6] = [
            // The everyday clone refspec.
            (
                "refs/remotes/origin/feature",
                &ordinary,
                Some(("origin", "refs/heads/feature")),
            ),
            // A branch with a slash captures whole - `.+` is greedy and
            // the separator is not special.
            (
                "refs/remotes/origin/topic/one",
                &ordinary,
                Some(("origin", "refs/heads/topic/one")),
            ),
            // `\(.+\)` needs a character: the bare prefix names no branch.
            ("refs/remotes/origin/", &ordinary, None),
            // A ref no refspec covers - a single-branch clone that has
            // since been pushed to. It resolves, and is still untracked,
            // which is exactly why `magit-git-push` asks this rather than
            // asking whether the ref verifies.
            ("refs/remotes/other/feature", &ordinary, None),
            // A star-less refspec matches itself...
            (
                "refs/remotes/origin/main",
                &[spec(
                    "origin",
                    "refs/heads/main",
                    "refs/remotes/origin/main",
                )],
                Some(("origin", "refs/heads/main")),
            ),
            // ...and nothing else. A single-branch clone tracks exactly
            // one ref, and every other one is untracked.
            (
                "refs/remotes/origin/other",
                &[spec(
                    "origin",
                    "refs/heads/main",
                    "refs/remotes/origin/main",
                )],
                None,
            ),
        ];

        for (full, refspecs, expected) in cases {
            assert_eq!(
                tracked_by(full, refspecs),
                expected.map(|(r, s)| (r.to_string(), s.to_string())),
                "{full}"
            );
        }
    }
}
