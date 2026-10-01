//! What `t r` (`magit-tag-release`) names the new tag, and how the
//! *previous* release is found among the tags a repository already has.
//!
//! Three rules stacked, all magit's:
//!
//! * `magit-release-tag-regexp` decides whether a tag is a release at all,
//!   and splits it into a prefix (`v`, `release-`, …) and a version.
//! * `magit-tag-version-regexp-alist` overrides Emacs'
//!   `version-regexp-alist` while those versions are compared, so
//!   `1.0-rc.1` sorts *below* `1.0` rather than above it.
//! * `magit-release-commit-regexp` reads a version straight off `HEAD`'s
//!   subject, which is what lets the row skip its prompt entirely.
//!
//! Written out rather than run as a regex, the same choice
//! [`crate::reflog`] and [`crate::range`] make: the rules are short, and
//! spelling them out is what lets each one carry why it is there.

use crate::service::prelude::GitService;
use crate::service::{PushOptions, PushTarget};

/// The optional first group of `magit-release-tag-regexp`:
/// `v`/`version`/`r`/`release`, then optionally one of `-_/`.
///
/// Longest-first within each alternative, because Emacs' own
/// `\(?:v\(?:ersion\)?\|r\(?:elease\)?\)` is greedy: `version1.0` gets the
/// prefix `version`, not `v` followed by an unparseable `ersion1.0`.
const PREFIXES: [&str; 4] = ["version", "v", "release", "r"];

/// `magit-tag-version-regexp-alist`, which *replaces* Emacs'
/// `version-regexp-alist` for the duration of the sort. Each entry is a
/// separator between two number groups and the (negative) component it
/// contributes, which is what puts a pre-release below the release.
const QUALIFIERS: [(&str, i64); 12] = [
    ("snapshot", -4),
    ("cvs", -4),
    ("git", -4),
    ("bzr", -4),
    ("svn", -4),
    ("hg", -4),
    ("darcs", -4),
    ("unknown", -4),
    ("alpha", -3),
    ("beta", -2),
    ("pre", -1),
    ("rc", -1),
];

/// `magit-release-commit-regexp`: `\`Release version \(.+\)\'`.
const RELEASE_COMMIT_PREFIX: &str = "Release version ";

/// A tag that parses as a release, and the version it sorts by.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    /// The tag's `v`/`release-`/… prefix, kept because the next release
    /// tag reuses it verbatim.
    pub prefix: String,
    /// The version as written, e.g. `1.2.3-rc.1`.
    pub version: String,
    /// The comparison key - Emacs' `version-to-list` under the alist
    /// above. Compared element by element with the shorter side padded
    /// with zeros, which is `version-list-<`'s own rule and the reason a
    /// trailing `-1` (an `rc`) loses to a bare `1.0`.
    key: Vec<i64>,
}

/// `magit-release-tag-regexp` applied to one tag.
pub fn parse_release(tag: &str) -> Option<Release> {
    let (prefix, version) = split_prefix(tag)?;
    Some(Release {
        tag: tag.to_string(),
        prefix: prefix.to_string(),
        version: version.to_string(),
        key: version_key(version)?,
    })
}

/// The prefix/version split, trying the longer alternative first and no
/// prefix last - the order Emacs' alternation and its optional group
/// produce between them.
fn split_prefix(tag: &str) -> Option<(&str, &str)> {
    for candidate in PREFIXES {
        let Some(rest) = tag.strip_prefix(candidate) else {
            continue;
        };
        // `[-_/]?` - one separator, or none.
        let rest = rest.strip_prefix(['-', '_', '/']).unwrap_or(rest);
        if is_version(rest) {
            let prefix = &tag[..tag.len() - rest.len()];
            return Some((prefix, rest));
        }
    }
    is_version(tag).then_some(("", tag))
}

/// The regexp's second group: `[0-9]+(\.[0-9]+)*` and then optionally
/// `-[a-zA-Z0-9-]+(\.[a-zA-Z0-9-]+)*`.
fn is_version(text: &str) -> bool {
    let (numbers, suffix) = match text.split_once('-') {
        Some((numbers, suffix)) => (numbers, Some(suffix)),
        None => (text, None),
    };
    let numbers_ok = !numbers.is_empty()
        && numbers
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit()));
    let suffix_ok = suffix.is_none_or(|suffix| {
        !suffix.is_empty()
            && suffix.split('.').all(|part| {
                !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
            })
    });
    numbers_ok && suffix_ok
}

/// Emacs' `version-to-list`, narrowed to what the tag regexp can produce:
/// runs of digits, separated either by `.` (a plain component separator)
/// or by a qualifier from the alist above.
///
/// `None` where Emacs *signals* - a version whose separator the alist has
/// no entry for, which its own docstring warns about ("has to contain
/// entries for the separators allowed here"). Magit lets that error out of
/// `magit--list-releases` and takes the whole command down with it; wagit
/// drops the tag instead, which is the same answer for every tag that
/// does parse and an answer at all for the rest.
fn version_key(version: &str) -> Option<Vec<i64>> {
    let mut key = Vec::new();
    let mut rest = version;
    loop {
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits == 0 {
            return None;
        }
        key.push(rest[..digits].parse().ok()?);
        rest = &rest[digits..];
        if rest.is_empty() {
            return Some(key);
        }
        let separator_len =
            rest.len() - rest.trim_start_matches(|c: char| !c.is_ascii_digit()).len();
        let (separator, after) = rest.split_at(separator_len);
        if separator != "." {
            key.push(qualifier(separator)?);
        }
        if after.is_empty() {
            // `1.0-alpha`: a qualifier can end the string, and does not
            // need a number of its own after it.
            return Some(key);
        }
        rest = after;
    }
}

/// One separator's contribution, or `None` for one the alist does not
/// name.
fn qualifier(separator: &str) -> Option<i64> {
    // `^[-._+]$` - a bare separator character, which the alist maps as
    // low as a snapshot.
    if separator.len() == 1 && "-._+".contains(separator) {
        return Some(-4);
    }
    // Every other entry is `^[-._+ ]?<word>\.?$`.
    let core = separator
        .strip_prefix(['-', '.', '_', '+', ' '])
        .unwrap_or(separator);
    let core = core.strip_suffix('.').unwrap_or(core);
    QUALIFIERS
        .iter()
        .find(|(word, _)| *word == core)
        .map(|(_, value)| *value)
}

/// `magit--list-releases`: the tags that parse as releases, highest first.
///
/// Magit sorts `git tag -n`'s output, which is alphabetical; wagit's tag
/// listing is by recency. That decides nothing but the order of two tags
/// carrying the *same* version (`1.0` beside `v1.0`), which magit's own
/// sort leaves to the input order too.
pub fn list_releases(tags: &[String]) -> Vec<Release> {
    let mut releases: Vec<Release> = tags.iter().filter_map(|tag| parse_release(tag)).collect();
    // Descending, and stable, as magit's `:lessp version-list-< :reverse t`
    // is.
    releases.sort_by(|a, b| compare(&b.key, &a.key));
    releases
}

/// `version-list-<`, which pads the shorter side with zeros rather than
/// calling it smaller: `1.0` and `1.0.0` are the same version, and
/// `1.0-rc.1` (`(1 0 -1 1)`) is below both.
fn compare(a: &[i64], b: &[i64]) -> std::cmp::Ordering {
    let width = a.len().max(b.len());
    (0..width)
        .map(|i| {
            (
                a.get(i).copied().unwrap_or(0),
                b.get(i).copied().unwrap_or(0),
            )
        })
        .find_map(|(a, b)| match a.cmp(&b) {
            std::cmp::Ordering::Equal => None,
            other => Some(other),
        })
        .unwrap_or(std::cmp::Ordering::Equal)
}

/// `magit-release-commit-regexp` against `HEAD`'s subject: the version a
/// release commit names, which is what lets `t r` skip its prompt.
pub fn release_commit_version(subject: &str) -> Option<&str> {
    let version = subject.strip_prefix(RELEASE_COMMIT_PREFIX)?;
    // `\(.+\)\'` - at least one character, and the subject ends there.
    (!version.is_empty()).then_some(version)
}

/// What `t r` does next: name the tag outright, or ask.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    /// `HEAD` is a release commit and a previous release tag says how such
    /// a tag is spelled here, so there is nothing to ask.
    Ready { tag: String },
    /// Magit's two `read-string` cases, which differ in wording and in
    /// what they open holding.
    Ask { prompt: String, initial: String },
}

/// `magit-tag-release`'s `interactive` form, minus the branch that cannot
/// fire here.
///
/// That branch is its sisyphus check: with no version in `HEAD`'s subject,
/// magit tries to `require` the sisyphus package and - if it loads, and
/// the *previous tag's* subject looks like a release commit - refuses with
/// "Use `sisyphus-create-release' first". wagit has no package to load, so
/// the `require` is always nil and the arm is dead.
///
/// The message half of magit's form is dead here for a different reason:
/// it is built only when the arguments carry `--annotate`, `--sign` or
/// `--local-user=`, and all three of those switches are permanently dimmed
/// in wagit's tag popup (they want an editor or a gpg passphrase on the
/// terminal wagit owns). So the tag this produces is always lightweight,
/// and there is no message to compose.
pub fn release_plan(tags: &[String], head_subject: &str) -> Plan {
    let previous = list_releases(tags).into_iter().next();
    let version = release_commit_version(head_subject);
    match (previous, version) {
        // No release tag yet. Magit forces the message through an editor
        // here (`(cl-pushnew "--edit" args)`) so the first one gets
        // reviewed; wagit has no editor to hand the terminal to, and the
        // tag is lightweight anyway, so what is left is the prompt.
        (None, version) => Plan::Ask {
            prompt: "Create first release tag".to_string(),
            initial: version.map_or_else(String::new, first_release_tag),
        },
        // The commit says which version this is, and the previous tag says
        // how a release tag is spelled here. Nothing to ask.
        (Some(previous), Some(version)) => Plan::Ready {
            tag: format!("{}{version}", previous.prefix),
        },
        (Some(previous), None) => Plan::Ask {
            prompt: format!("Create release tag (previous was {})", previous.tag),
            initial: previous.tag,
        },
    }
}

/// The first release tag's prefill: magit prepends `v` to a version that
/// starts with a digit, and offers anything else as written.
fn first_release_tag(version: &str) -> String {
    if version.starts_with(|c: char| c.is_ascii_digit()) {
        format!("v{version}")
    } else {
        version.to_string()
    }
}

/// What `t p` (`magit-tag-prune`) found: the tags one side has and the
/// other does not, each offered for deletion separately.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Prune {
    /// Local tags the remote has never heard of - `git tag -d`.
    pub local_only: Vec<String>,
    /// Tags only the remote has - `git push <remote> :<tag>`.
    pub remote_only: Vec<String>,
}

impl Prune {
    /// Magit says "Same tags exist locally and remotely" and asks nothing.
    pub fn is_empty(&self) -> bool {
        self.local_only.is_empty() && self.remote_only.is_empty()
    }
}

/// `magit-tag-prune`'s two `cl-set-difference` calls.
///
/// Order is the input's, where Emacs' `cl-set-difference` conses and so
/// hands back the reverse. Nothing downstream depends on it: `git tag -d`
/// takes its arguments in any order, and the prompt counts rather than
/// listing.
pub fn prune_plan(local: &[String], remote: &[String]) -> Prune {
    let missing = |from: &[String], other: &[String]| -> Vec<String> {
        from.iter()
            .filter(|tag| !other.contains(tag))
            .cloned()
            .collect()
    };
    Prune {
        local_only: missing(local, remote),
        remote_only: missing(remote, local),
    }
}

/// `magit-tag-prune`'s write half, in its order: the local deletion first
/// (`magit-call-git`, synchronous), then the remote one (`magit-run-git-
/// async`) as a push of empty refspecs.
///
/// Each half is skipped when its list is empty, which is also what
/// declining its question leaves behind - magit clears the list rather
/// than branching, and `magit-call-git "tag" "-d" nil` would be a `git
/// tag -d` with no arguments.
pub fn prune(service: &dyn GitService, remote: &str, plan: &Prune) -> Result<(), crate::GitError> {
    if !plan.local_only.is_empty() {
        service.delete_tags(&plan.local_only)?;
    }
    if !plan.remote_only.is_empty() {
        let refspecs: Vec<String> = plan
            .remote_only
            .iter()
            .map(|tag| format!(":{tag}"))
            .collect();
        service.push(&PushOptions {
            force_with_lease: false,
            force: false,
            no_verify: false,
            dry_run: false,
            tags: false,
            follow_tags: false,
            target: PushTarget::Refspecs {
                remote,
                refspecs: &refspecs,
            },
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tags(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_release_tag_splits_into_its_prefix_and_its_version() {
        for (tag, prefix, version) in [
            ("v1.2.3", "v", "1.2.3"),
            ("1.2.3", "", "1.2.3"),
            ("version-2.0", "version-", "2.0"),
            ("release/3.0", "release/", "3.0"),
            ("r_4", "r_", "4"),
            ("v1.0-rc.1", "v", "1.0-rc.1"),
        ] {
            let release = parse_release(tag).unwrap_or_else(|| panic!("{tag} is a release tag"));
            assert_eq!(
                (release.prefix.as_str(), release.version.as_str()),
                (prefix, version)
            );
        }
    }

    /// The alternation is greedy, so `version1.0` is not `v` followed by
    /// something unparseable.
    #[test]
    fn the_longer_prefix_wins() {
        let release = parse_release("version1.0").expect("a release tag");
        assert_eq!(release.prefix, "version");
    }

    #[test]
    fn a_tag_that_is_not_a_version_is_not_a_release() {
        for tag in ["rc1", "nightly", "v", "1.2.", "v-", "1..2", ""] {
            assert!(parse_release(tag).is_none(), "{tag}");
        }
    }

    /// The whole point of `magit-tag-version-regexp-alist`: a qualifier
    /// contributes a *negative* component, so a release candidate sorts
    /// below the release it precedes.
    #[test]
    fn a_pre_release_sorts_below_the_release() {
        let releases = list_releases(&tags(&["v1.0", "v1.0-rc.1", "v0.9", "v1.0-alpha"]));
        assert_eq!(
            releases.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(),
            vec!["v1.0", "v1.0-rc.1", "v1.0-alpha", "v0.9"]
        );
    }

    /// `version-list-<` pads rather than comparing lengths, so these are
    /// the same version and the sort leaves them in the order given.
    #[test]
    fn trailing_zeros_do_not_change_a_version() {
        let releases = list_releases(&tags(&["v1.0", "v1.0.0"]));
        assert_eq!(
            releases.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(),
            vec!["v1.0", "v1.0.0"]
        );
    }

    #[test]
    fn numbers_are_compared_as_numbers_not_as_text() {
        let releases = list_releases(&tags(&["v1.9", "v1.10"]));
        assert_eq!(releases.first().expect("a release").tag, "v1.10");
    }

    /// Magit signals here - `version-to-list` errors on a separator its
    /// alist has no entry for, and nothing catches it. Dropping the tag
    /// keeps the rest of the answer.
    #[test]
    fn a_tag_with_an_unknown_qualifier_is_dropped_rather_than_fatal() {
        let releases = list_releases(&tags(&["v1.0-custom.1", "v0.9"]));
        assert_eq!(
            releases.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(),
            vec!["v0.9"]
        );
    }

    #[test]
    fn a_release_commit_names_its_version() {
        assert_eq!(
            release_commit_version("Release version 1.2.3"),
            Some("1.2.3")
        );
        assert_eq!(release_commit_version("Release version "), None);
        assert_eq!(release_commit_version("release version 1.2.3"), None);
        assert_eq!(release_commit_version("Bump to 1.2.3"), None);
        assert_eq!(
            release_commit_version("Bump: Release version 1.2.3"),
            None,
            "anchored at the start - magit's regexp opens with \\`"
        );
    }

    /// The case that asks nothing: the commit names the version and the
    /// previous tag says how to spell it.
    #[test]
    fn a_release_commit_beside_a_previous_tag_names_the_tag_outright() {
        let plan = release_plan(&tags(&["v1.0", "v0.9"]), "Release version 1.1");
        assert_eq!(
            plan,
            Plan::Ready {
                tag: "v1.1".to_string()
            }
        );
    }

    /// The prefix comes from the previous tag, not from a house style.
    #[test]
    fn the_new_tag_reuses_the_previous_tags_prefix() {
        let plan = release_plan(&tags(&["release-1.0"]), "Release version 1.1");
        assert_eq!(
            plan,
            Plan::Ready {
                tag: "release-1.1".to_string()
            }
        );
    }

    #[test]
    fn without_a_release_commit_the_previous_tag_is_offered_for_editing() {
        let plan = release_plan(&tags(&["v0.9", "v1.0"]), "Fix a typo");
        assert_eq!(
            plan,
            Plan::Ask {
                prompt: "Create release tag (previous was v1.0)".to_string(),
                initial: "v1.0".to_string(),
            }
        );
    }

    /// The first release: magit prepends `v` to a version starting with a
    /// digit, and asks either way.
    #[test]
    fn the_first_release_tag_is_always_asked_about() {
        assert_eq!(
            release_plan(&[], "Release version 1.0"),
            Plan::Ask {
                prompt: "Create first release tag".to_string(),
                initial: "v1.0".to_string(),
            }
        );
        assert_eq!(
            release_plan(&[], "Release version alpha"),
            Plan::Ask {
                prompt: "Create first release tag".to_string(),
                initial: "alpha".to_string(),
            }
        );
        assert_eq!(
            release_plan(&tags(&["nightly"]), "A first commit"),
            Plan::Ask {
                prompt: "Create first release tag".to_string(),
                initial: String::new(),
            },
            "a tag that is not a release leaves this the first one"
        );
    }
}
