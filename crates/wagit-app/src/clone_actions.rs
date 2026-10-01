//! `C`, magit's `magit-clone`.
//!
//! Six switches and four rows at Doom's default verbosity. Magit's other
//! five switches and three rows are hidden by level (`-S`, `-t`, `>` at 6;
//! `-g`, `-l`, `-d`, `-e` at 7) and so are absent here too.
//!
//! **`-s --shared` looks hidden and is not.** Its layout entry reads
//! `("-s" "Share objects" ("-s" "--shared" :level 7))`, and
//! `transient--parse-suffix` takes only the car and cadr of a list-shaped
//! argument - so that `:level` is silently discarded and the row sits at
//! level 1. A dump reporting it visible is right; the `:level` is a magit
//! typo.
//!
//! **Every row hands a tag back rather than running a job**, like the diff
//! and refs popups: a clone ends by re-pointing the session, which is the
//! session's business and not a worker's.
//!
//! `b` bare and `m` mirror run the clone but do *not* re-point. Magit
//! shows a status buffer for a bare repository; wagit cannot, because
//! `Repository::open` refuses one outright - it reads unstaged diffs off
//! the worktree, and a bare clone has none. The clone is the command and
//! wagit does it; only magit's "then show it" half has nowhere to go, and
//! the status row says where the clone landed instead.

use crate::transient::{Command, Match, Step, Switch, TransientAction};
use std::borrow::Cow;
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::{CloneArgs, CloneKind};

/// Tags this popup hands back to `App`, one per `[Clone]` row.
pub const CLONE_REGULAR: u8 = 1;
pub const CLONE_SHALLOW: u8 = 2;
pub const CLONE_BARE: u8 = 3;
pub const CLONE_MIRROR: u8 = 4;

pub type Ctx = ();

fn always(_ctx: &Ctx) -> bool {
    true
}

macro_rules! live {
    ($key:literal, $label:literal, $group:literal) => {
        Switch {
            key: $key,
            label: $label,
            enabled: true,
            group: $group,
        }
    };
}

pub const SWITCHES: &[Switch] = &[
    live!(
        "-B",
        "Clone a single branch (--single-branch)",
        "Fetch arguments"
    ),
    live!("-n", "Do not clone tags (--no-tags)", "Fetch arguments"),
    live!("-o", "Set name of remote (--origin=)", "Setup arguments"),
    live!("-b", "Set HEAD branch (--branch=)", "Setup arguments"),
    live!("-s", "Share objects (--shared)", "Local sharing arguments"),
    live!(
        "-h",
        "Do not use hardlinks (--no-hardlinks)",
        "Local sharing arguments"
    ),
];

/// `-o` and `-b` read a name, as `transient-option` does.
pub const VALUE_OPTIONS: &[&str] = &["-o", "-b"];

pub fn args_from(options: &crate::transient::Options, kind: CloneKind) -> CloneArgs {
    CloneArgs {
        single_branch: options.contains("-B"),
        no_tags: options.contains("-n"),
        origin: options.value("-o").map(str::to_string),
        branch: options.value("-b").map(str::to_string),
        shared: options.contains("-s"),
        no_hardlinks: options.contains("-h"),
        kind,
    }
}

/// Which `[Clone]` row a tag names.
pub fn kind_for(tag: u8) -> Option<CloneKind> {
    match tag {
        CLONE_REGULAR => Some(CloneKind::Regular),
        // The depth is magit's default until the prefix branch reads one.
        CLONE_SHALLOW => Some(CloneKind::Shallow {
            depth: "1".to_string(),
        }),
        CLONE_BARE => Some(CloneKind::Bare),
        CLONE_MIRROR => Some(CloneKind::Mirror),
        _ => None,
    }
}

/// Magit's `magit-clone-read-repository`, a `magit-read-char-case` with
/// four answers. The choice is load-bearing rather than cosmetic: `[u]`
/// expands a bare name through `magit-clone-name-alist` while `[p]` must
/// not, or a relative path would be turned into a github url.
const SOURCE_KINDS: &[char] = &['u', 'p', 'l', 'b'];

/// The second question, which magit words differently per kind.
fn source_prompt<C>(_ctx: &C, answers: &[String]) -> Cow<'static, str> {
    Cow::Borrowed(match answers.first().map(String::as_str) {
        Some("p") => "Clone repository",
        Some("l") => "Clone repository: file://",
        Some("b") => "Clone from bundle",
        // `[u]`, and the fallback for an answer that cannot arrive.
        _ => "Clone from url or name",
    })
}

/// `magit-clone-name-alist`, as prefixes rather than regexps: which
/// prefixes select a host, the git variable naming the default owner, and
/// the suffix `magit-clone-url-format` gives that host.
///
/// **The github entry's prefixes are optional**, which is the load-bearing
/// detail: its regexp is `\`\(?:github:\|gh:\)?\([^:]+\)\'`, so *any*
/// colon-free name becomes a github url. That is exactly why
/// `magit-clone-read-repository` asks `[u]` against `[p]` first - under
/// `[u]` a relative path like `some/dir` would be turned into
/// `git@github.com:some/dir.git`.
const HOSTS: &[(&[&str], bool, &str, &str, &str)] = &[
    (
        &["github:", "gh:"],
        true,
        "github.com",
        "github.user",
        ".git",
    ),
    (
        &["gitlab:", "gl:"],
        false,
        "gitlab.com",
        "gitlab.user",
        ".git",
    ),
    (
        &["sourcehut:", "sh:"],
        false,
        "git.sr.ht",
        "sourcehut.user",
        "",
    ),
];

/// What the two answers mean together - magit's `[u]` branch expands a
/// name to a url, `[l]` prefixes `file://`, and the other two are already
/// what git wants.
///
/// A `[u]` answer that already looks like a url (it contains `://` or `@`)
/// is passed through, which is magit's own test.
///
/// `None` where magit raises a `user-error`: a shorthand that names no
/// owner, with the host's owner variable unset. Magit refuses before
/// running anything, and so does wagit.
pub fn repository_from(
    user: impl Fn(&str) -> Option<String>,
    answers: &[String],
) -> Option<String> {
    let kind = answers.first().map(String::as_str).unwrap_or("u");
    let typed = answers.get(1).cloned().unwrap_or_default();
    match kind {
        "l" => Some(format!("file://{typed}")),
        "p" | "b" => Some(typed),
        _ => {
            if typed.contains("://") || typed.contains('@') {
                return Some(typed);
            }
            for (prefixes, optional, host, user_var, suffix) in HOSTS {
                // A colon left over means this entry's regexp does not
                // match: its capture group is `[^:]+`. Skipping to the next
                // entry is what `seq-some` does, and returning early here
                // instead would have made `gl:` unreachable behind
                // github's optional prefix.
                let Some(name) = prefixes
                    .iter()
                    .find_map(|prefix| typed.strip_prefix(prefix))
                    .or_else(|| (*optional && !typed.contains(':')).then_some(typed.as_str()))
                    .filter(|name| !name.contains(':'))
                else {
                    continue;
                };
                // Magit uses the name as given when it already names an
                // owner, and otherwise looks the owner up in a git
                // variable.
                let full = if name.contains('/') {
                    name.to_string()
                } else {
                    format!("{}/{name}", user(user_var)?)
                };
                return Some(format!("git@{host}:{full}{suffix}"));
            }
            Some(typed)
        }
    }
}

/// `magit-clone--url-to-name`: the last path segment, minus a trailing
/// `.git`. Magit offers it as the default answer to "Clone to".
pub fn directory_from<C>(service: &dyn GitService, _ctx: &C, answers: &[String]) -> String {
    let Some(url) = repository_from(|key| service.config_string(key), answers) else {
        return String::new();
    };
    let trimmed = url.trim_end_matches('/');
    let tail = trimmed
        .rsplit(['/', ':'])
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches(".git");
    tail.to_string()
}

/// `magit-clone-read-args`' three reads, named individually so both step
/// tables can be composed from them rather than copied - the `ROW_*`
/// precedent `branch_actions` sets for sharing a row between two tables.
const SOURCE_KIND_STEP: Step<dyn GitService, Ctx> = Step {
    require_match: Match::Free,
    prompt: "Clone from [u]rl or name, [p]ath, [l]ocal url, [b]undle",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: Some(SOURCE_KINDS),
    items: None,
    initial: None,
};

const SOURCE_STEP: Step<dyn GitService, Ctx> = Step {
    require_match: Match::Free,
    prompt: "Clone from url or name",
    prompt_for: Some(source_prompt),
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: None,
    initial: None,
};

const DIRECTORY_STEP: Step<dyn GitService, Ctx> = Step {
    require_match: Match::Free,
    prompt: "Clone to",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: None,
    initial: Some(directory_from),
};

const CLONE_STEPS: &[Step<dyn GitService, Ctx>] = &[SOURCE_KIND_STEP, SOURCE_STEP, DIRECTORY_STEP];

/// `magit-clone-shallow`'s fourth read, asked **only** under a prefix
/// argument: `(if current-prefix-arg (read-number "Depth: " 1) 1)`
/// (magit-clone.el:185).
///
/// A bare prompt opened by the handler rather than a fourth step on the
/// row, for `d w`'s reason: the row asks it only under the prefix, and a
/// `Step` is declared statically. It comes *last* because that is where
/// `magit-clone-read-args` leaves off.
///
/// **No validation**, where magit's `read-number` re-prompts until the
/// answer is a number: wagit's value reads pass the text through and let
/// git complain, which is #20's recorded call for `-m --mainline=`.
pub(crate) const DEPTH_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    require_match: Match::Free,
    // magit's own prompt, minus `read-number`'s trailing ": ".
    prompt: "Depth",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: None,
    initial: None,
}];

macro_rules! clone_row {
    ($key:literal, $help:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: "Clone",
            help: $help,
            available: always,
            enabled: always,
            command: Command::DispatchSteps {
                tag: $tag,
                steps: CLONE_STEPS,
            },
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    clone_row!("C", "regular", CLONE_REGULAR),
    clone_row!("s", "shallow", CLONE_SHALLOW),
    clone_row!("b", "bare", CLONE_BARE),
    clone_row!("m", "mirror", CLONE_MIRROR),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// `magit-clone--name-to-url`, whose first entry has an *optional*
    /// prefix - so a colon-free name is a github name whether it says so
    /// or not, and only the `[p]` answer keeps a path a path.
    fn url(kind: &str, typed: &str, user: Option<&str>) -> Option<String> {
        repository_from(
            |_| user.map(str::to_string),
            &[kind.to_string(), typed.to_string()],
        )
    }

    #[test]
    fn a_url_shorthand_expands_the_way_magits_alist_does() {
        let some = Some("someone");
        // An owner/name pair, with and without the optional prefix.
        for typed in ["owner/widgets", "gh:owner/widgets", "github:owner/widgets"] {
            assert_eq!(
                url("u", typed, some).as_deref(),
                Some("git@github.com:owner/widgets.git"),
                "{typed}"
            );
        }
        // The other two hosts require their prefix, and sourcehut's url
        // format omits the `.git` suffix.
        assert_eq!(
            url("u", "gl:owner/widgets", some).as_deref(),
            Some("git@gitlab.com:owner/widgets.git")
        );
        assert_eq!(
            url("u", "sh:owner/widgets", some).as_deref(),
            Some("git@git.sr.ht:owner/widgets")
        );
        // No owner: the host's git variable supplies one, and magit
        // refuses outright when it is unset.
        assert_eq!(
            url("u", "widgets", some).as_deref(),
            Some("git@github.com:someone/widgets.git")
        );
        assert_eq!(url("u", "widgets", None), None);
        // Anything already url-shaped is passed through untouched.
        for typed in ["https://example.com/a/b.git", "git@example.com:a/b.git"] {
            assert_eq!(url("u", typed, some).as_deref(), Some(typed), "{typed}");
        }
    }

    /// The three other answers do no expansion at all - which is the
    /// point of asking, since `../widgets` is a colon-free name and would
    /// otherwise become a github url.
    #[test]
    fn a_path_a_bundle_and_a_local_url_are_left_alone() {
        assert_eq!(url("p", "../widgets", None).as_deref(), Some("../widgets"));
        assert_eq!(
            url("b", "/tmp/w.bundle", None).as_deref(),
            Some("/tmp/w.bundle")
        );
        assert_eq!(
            url("l", "/srv/widgets", None).as_deref(),
            Some("file:///srv/widgets")
        );
        assert_eq!(
            url("u", "../widgets", Some("someone")).as_deref(),
            Some("git@github.com:../widgets.git"),
            "the same string under [u] - which is why magit asks first"
        );
    }
}
