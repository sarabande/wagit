//! Which of a remote's fetch refspecs are *stale*, and which
//! remote-tracking refs exist only because of them - `M P`,
//! `magit-remote-prune-refspecs`.
//!
//! "A refspec is stale if there no longer exists at least one branch on
//! the remote that would be fetched due to that refspec. A stale refspec
//! is problematic because its existence causes Git to refuse to fetch
//! according to the remaining non-stale refspecs." Magit's own words, and
//! the reason this row exists at all.
//!
//! Everything here is a decision over three lists - the configured
//! refspecs, what the remote advertises, and what is under
//! `refs/remotes/<remote>` locally - so it is all pure. The reads and the
//! writes are the service's.

use crate::GitError;
use crate::service::{ConfigOps, RefsOps, RemoteOps};

/// One stale refspec, with the tracking refs that existed only because of
/// it. Magit deletes those and leaves every other stale branch alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stale {
    /// As configured, `+` and all: the value `git config --unset` has to
    /// match.
    pub refspec: String,
    pub tracking: Vec<String>,
}

/// What `M P` found, which decides what it asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// Magit's `message`, and nothing else.
    Nothing,
    /// Every configured refspec is stale, which magit will not simply
    /// delete: with none left the remote could not be fetched at all, so
    /// it offers the two ways out instead.
    AllStale,
    /// The ordinary case: prune these, after one confirmation.
    Prune(Vec<Stale>),
}

/// `magit--refspec-re`: `\`\(\+\)?\([^:]+\):\(.*\)\'` - an optional force
/// marker, the source, and the destination. A refspec that does not match
/// is skipped, as magit's `when` skips it.
fn split(refspec: &str) -> Option<(&str, &str)> {
    let body = refspec.strip_prefix('+').unwrap_or(refspec);
    let (theirs, ours) = body.split_once(':')?;
    // `[^:]+` - the source cannot be empty and cannot contain a colon,
    // which `split_once` already guarantees for the second half only.
    (!theirs.is_empty()).then_some((theirs, ours))
}

/// Magit turns a refspec's glob into a regexp by replacing the first `*`
/// with `.*` and matching it *unanchored* - so `refs/heads/*` is "contains
/// `refs/heads/` followed by anything". Written out rather than run as a
/// regex, which is also what keeps a refspec's own `.` from being a
/// wildcard here.
fn matches(pattern: &str, candidate: &str) -> bool {
    let Some((before, after)) = pattern.split_once('*') else {
        // No glob: magit compares with `member`, an exact match.
        return pattern == candidate;
    };
    let Some(start) = candidate.find(before) else {
        return false;
    };
    candidate[start + before.len()..].contains(after)
}

/// `magit-remote-prune-refspecs`' own scan.
///
/// `refspecs` are `remote.<remote>.fetch`'s values, `remote_refs` what
/// `git ls-remote` advertises (full refnames), and `tracking` the full
/// refnames under `refs/remotes/<remote>`.
pub fn plan(refspecs: &[String], remote_refs: &[String], tracking: &[String]) -> Plan {
    let stale: Vec<Stale> = refspecs
        .iter()
        .filter_map(|refspec| {
            let (theirs, ours) = split(refspec)?;
            if remote_refs.iter().any(|remote| matches(theirs, remote)) {
                return None;
            }
            Some(Stale {
                refspec: refspec.clone(),
                // The tracking refs this refspec would have created.
                // Magit's non-glob arm is `(list (car (member ours
                // tracking)))`, which yields a one-element list holding
                // *nil* when there is no such ref - and then tries to
                // delete it. An absent ref is nothing to delete here.
                tracking: tracking
                    .iter()
                    .filter(|track| matches(ours, track))
                    .cloned()
                    .collect(),
            })
        })
        .collect();

    if stale.is_empty() {
        Plan::Nothing
    } else if stale.len() == refspecs.len() {
        Plan::AllStale
    } else {
        Plan::Prune(stale)
    }
}

/// The write half: drop each stale refspec from the config, then delete
/// the tracking refs that existed only because of it.
///
/// Magit's order, per refspec rather than per kind - the `config --unset`
/// and the `update-ref -d`s for one refspec go together, so a failure
/// part-way leaves the remaining refspecs untouched rather than half of
/// each.
pub fn prune<S: ConfigOps + RefsOps + ?Sized>(
    service: &S,
    remote: &str,
    stale: &[Stale],
) -> Result<(), GitError> {
    let variable = format!("remote.{remote}.fetch");
    for entry in stale {
        service.config_unset_value(&variable, &entry.refspec)?;
        for track in &entry.tracking {
            service.delete_ref(track)?;
        }
    }
    Ok(())
}

/// The all-stale prompt's `s`: replace the lot with the refspec a freshly
/// added remote would have had.
pub fn restore_default_refspec<S: ConfigOps + ?Sized>(
    service: &S,
    remote: &str,
) -> Result<(), GitError> {
    service.config_set_all(
        &format!("remote.{remote}.fetch"),
        &[format!("+refs/heads/*:refs/remotes/{remote}/*")],
    )
}

/// The all-stale prompt's `r`: `git remote rm`, leaving no refspecs to
/// argue about.
pub fn remove_remote<S: RemoteOps + ?Sized>(service: &S, remote: &str) -> Result<(), GitError> {
    service.remove_remote(remote)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    /// The default refspec, against a remote that still has branches.
    #[test]
    fn a_refspec_matching_a_branch_on_the_remote_is_not_stale() {
        let plan = plan(
            &strings(&["+refs/heads/*:refs/remotes/origin/*"]),
            &strings(&["refs/heads/main", "refs/tags/v1"]),
            &strings(&["refs/remotes/origin/main"]),
        );

        assert_eq!(plan, Plan::Nothing);
    }

    /// A refspec for one branch that the remote no longer has, beside one
    /// that is fine - so this is the ordinary prune rather than the
    /// all-stale prompt.
    #[test]
    fn a_refspec_matching_nothing_is_stale_and_names_its_tracking_refs() {
        let plan = plan(
            &strings(&[
                "+refs/heads/main:refs/remotes/origin/main",
                "+refs/heads/gone:refs/remotes/origin/gone",
            ]),
            &strings(&["refs/heads/main"]),
            &strings(&["refs/remotes/origin/main", "refs/remotes/origin/gone"]),
        );

        assert_eq!(
            plan,
            Plan::Prune(vec![Stale {
                refspec: "+refs/heads/gone:refs/remotes/origin/gone".to_string(),
                tracking: strings(&["refs/remotes/origin/gone"]),
            }])
        );
    }

    /// Only the refs *this* refspec would have created are named. Magit
    /// says so outright: "Other stale branches are not removed."
    #[test]
    fn a_glob_refspec_claims_only_the_refs_it_would_have_fetched() {
        let plan = plan(
            &strings(&[
                "+refs/heads/*:refs/remotes/origin/*",
                "+refs/pull/*:refs/remotes/origin/pr/*",
            ]),
            &strings(&["refs/heads/main"]),
            &strings(&[
                "refs/remotes/origin/main",
                "refs/remotes/origin/pr/1",
                "refs/remotes/origin/pr/2",
            ]),
        );

        assert_eq!(
            plan,
            Plan::Prune(vec![Stale {
                refspec: "+refs/pull/*:refs/remotes/origin/pr/*".to_string(),
                tracking: strings(&["refs/remotes/origin/pr/1", "refs/remotes/origin/pr/2"]),
            }]),
            "the branch tracking refs are not this refspec's to delete"
        );
    }

    /// The case with its own prompt: deleting every refspec would leave a
    /// remote that cannot be fetched at all.
    #[test]
    fn every_refspec_being_stale_is_its_own_answer() {
        let plan = plan(
            &strings(&["+refs/pull/*:refs/remotes/origin/pr/*"]),
            &strings(&["refs/heads/main"]),
            &strings(&["refs/remotes/origin/pr/1"]),
        );

        assert_eq!(plan, Plan::AllStale);
    }

    /// A stale refspec whose tracking refs are already gone - after a
    /// `git remote prune`, say. There is still a config entry to remove.
    #[test]
    fn a_stale_refspec_with_no_tracking_refs_left_is_still_stale() {
        let plan = plan(
            &strings(&[
                "+refs/heads/*:refs/remotes/origin/*",
                "+refs/heads/gone:refs/remotes/origin/gone",
            ]),
            &strings(&["refs/heads/main"]),
            &strings(&["refs/remotes/origin/main"]),
        );

        assert_eq!(
            plan,
            Plan::Prune(vec![Stale {
                refspec: "+refs/heads/gone:refs/remotes/origin/gone".to_string(),
                tracking: Vec::new(),
            }])
        );
    }

    /// The glob is one `*` turned into `.*`, not a regex: a `.` in a
    /// refspec matches a literal dot.
    #[test]
    fn a_dot_in_a_refspec_is_a_dot() {
        assert!(matches("refs/heads/v1.0", "refs/heads/v1.0"));
        assert!(!matches("refs/heads/v1.0", "refs/heads/v1x0"));
        assert!(matches("refs/heads/*", "refs/heads/anything"));
        assert!(!matches("refs/pull/*", "refs/heads/main"));
    }

    /// Anything that is not `<source>:<destination>` is skipped, as
    /// magit's `when (string-match ...)` skips it.
    #[test]
    fn a_refspec_that_does_not_parse_is_ignored() {
        assert_eq!(
            split("+refs/heads/*:refs/remotes/origin/*"),
            Some(("refs/heads/*", "refs/remotes/origin/*"))
        );
        assert_eq!(split("refs/heads/main"), None, "no colon");
        assert_eq!(split(":refs/remotes/origin/main"), None, "no source");
    }
}
