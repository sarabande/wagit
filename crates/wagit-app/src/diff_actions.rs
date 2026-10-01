//! The `d`/Diff transient's tables, ported from a real Doom Magit's
//! `magit-diff` layout (dumped, not recalled - keys, order and wording all
//! come from `transient--layout` plus each infix's own definition).
//!
//! **Every row here hands a tag back rather than running a job.** A diff
//! *reads*, and what it produces is a buffer - which is the session's
//! business, not a worker's. That is what `Command::Dispatch`/`DispatchSteps`
//! are for, and why this table has no `Immediate` rows at all.
//!
//! The switches are magit's thirteen, in magit's three columns. **The
//! live set is `--`, `-U`, `-w`, `-b`, `-M`, `-C`, `-s`, `-i`, `-W`, `-A`,
//! `-X` and `=g`** - everything but `-x`, which is permanently dim: no
//! external diff driver is ever involved here, so there is nothing for it
//! to disallow. Named rather than counted on purpose: this bullet read
//! "six run" while listing five of them, having been written before `-s`
//! landed and never revised, then read "Ten run" for exactly as long as it
//! took `-X` to land beside it. A count is the claim a new feature
//! falsifies in silence; the *list* is the one a reader can check.
//!
//! **The dim set gets no sentence of its own here, and that is the fix
//! rather than an omission.** It had one - "the two remaining dim ones
//! are `-A`, `-x`" - which #109 falsified while updating the live list
//! six lines above it, the fourth time a count in this file went stale.
//! Two places to edit is what makes one of them get missed, so `-x`'s
//! reason lives inline above and there is no second tally to keep in step.
//!
//! `-U` and the `-w`/`-b` pair have real equivalents in imara-diff; `-M`/`-C`
//! configure gix's own rewrite tracking (see `wagit_git::diff::rewrites`);
//! `--` is applied to the entries a read produces; `-s` is one of the two
//! switches magit's popup opens *on*; `=g` shells out to `git show
//! --show-signature` for the gpg verification gix cannot do (#74). `-i`
//! (#71) reads one of `untracked`/`dirty`/`all` and filters gitlink
//! entries by `DiffArgs::keeps_gitlink` - the ticket that filed it assumed
//! a per-submodule status read was missing, which turned out to be wrong:
//! see that method's own doc comment for why all three values are exactly
//! correct with no such read at all. `-W` (#72) extends every hunk to its
//! enclosing function via `wagit_git::diff::function_context`, git's own
//! *default* boundary test (`xdiff/xemit.c`'s `def_ff`) - not the
//! per-language `userdiff.c` table, which is reachable only through
//! `.gitattributes` and so out of scope; see that module's own doc for
//! the empirical check establishing that boundary. `-X` (#73) reads one
//! of `off`/`first-parent`/`combined`/`dense-combined` and is consulted
//! by `wagit_git::revision::commit_detail` alone, a merge being the only
//! commit it means anything for. `-A` (#109) reads one of
//! `magit-diff-select-algorithm`'s four names and hands the raw string
//! down as `DiffArgs::requested_algorithm`, which the port resolves
//! against `diff.algorithm` - the row winning, as git's own
//! `--diff-algorithm=` outranks the config. Three of the four are
//! servable and `patience` is refused **by name**, which is what that
//! config path has done since #66; the row was dim in full for that one
//! value, which cost the other three.
//!
//! **Some of these carry transient keywords the engine had to grow for.**
//! `-M`/`-C` carry `:allow-empty t`, which is
//! `with_empty_value_options`: a bare `-M` is an answer (git's own
//! threshold) where an empty `-U` is an unset. `-X` and `-A` carry
//! `:always-read t`, which is `ValueReader::always_read`: pressing a set
//! value option normally unsets it without reading, and these two re-read
//! instead - they have to, since each one's own `[u]nspecified` answer is
//! what unsets it.

use crate::transient::{Command, Match, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::branch::checkout_candidates;
use wagit_domain::service::prelude::*;

/// Tags this popup hands back to `App`. Meaningful only against
/// `Modal::Diff`, like every other table's tags.
pub const DIFF_RANGE: u8 = 1;
pub const DIFF_UNSTAGED: u8 = 2;
pub const DIFF_STAGED: u8 = 3;
pub const DIFF_WORKTREE: u8 = 4;
pub const SHOW_COMMIT: u8 = 5;
pub const SHOW_STASH: u8 = 6;
pub const DIFF_DWIM: u8 = 7;
/// `p`, `magit-diff-paths` - two files on disk rather than any revision.
pub const DIFF_PATHS: u8 = 8;

macro_rules! dimmed {
    ($key:literal, $label:literal, $group:literal) => {
        Switch {
            key: $key,
            label: $label,
            enabled: false,
            group: $group,
        }
    };
}

/// **The two switches magit's diff popup opens *on***, and neither is a
/// prefix `:value` - which is why they are easy to miss.
/// `magit-diff--get-value` falls back to the *mode's*
/// `magit-diff-default-arguments` when no transient value has been saved,
/// and both `magit-diff-mode` and `magit-revision-mode` carry
/// `("--stat" "--no-ext-diff")`.
///
/// `-x` is in that list too and is not here: it is permanently dim (there
/// is no external driver for wagit to disallow), and a dim switch reading
/// "on" would be claiming something the user cannot act on. Showing it off
/// is the lesser of the two misreadings, and is what `V`'s `-E` decided
/// the opposite way *because* that one is live.
pub const DEFAULTS: &[&str] = &["-s"];

pub const SWITCHES: &[Switch] = &[
    // `magit:--`, a `transient-files` multi-value argument. Live: the
    // limit is applied to the entries a diff read produces, which is what
    // `git diff -- <path>` does to a diff's file list.
    Switch {
        key: "--",
        label: "Limit to files",
        enabled: true,
        group: "Limit arguments",
    },
    // A `transient-option` reading one of `untracked`/`dirty`/`all`
    // (`magit-diff-select-ignore-submodules`'s own char-case), each
    // hiding a submodule whose only change is at or below that level.
    // **The ticket's own premise was wrong** (#71): it assumed a
    // per-submodule status read was the missing piece. Checked against
    // real git across every read wagit's diff machinery can produce a
    // gitlink entry from (see `IgnoreSubmodules`'s own doc comment for
    // the full argument, empirically pinned rather than assumed): all
    // three values are exactly correct with no status read at all - `All`
    // is the one with an observable effect, dropping a gitlink entry
    // outright (`DiffArgs::keeps_gitlink`).
    Switch {
        key: "-i",
        label: "Ignore submodules (--ignore-submodules)",
        enabled: true,
        group: "Limit arguments",
    },
    // The two wagit can answer: whitespace is folded away when deciding
    // whether lines differ, and the lines are still printed as written.
    Switch {
        key: "-b",
        label: "Ignore whitespace changes (--ignore-space-change)",
        enabled: true,
        group: "Limit arguments",
    },
    Switch {
        key: "-w",
        label: "Ignore all whitespace (--ignore-all-space)",
        enabled: true,
        group: "Limit arguments",
    },
    // imara-diff's `UnifiedDiffConfig` takes a context length, so this is
    // a real argument rather than a `git diff` flag with no equivalent
    // here. (This comment used to call it "the one switch of magit's
    // thirteen wagit can apply", which stopped being true the moment
    // `-w`/`-b` landed beside it.)
    Switch {
        key: "-U",
        label: "Context lines (-U)",
        enabled: true,
        group: "Context arguments",
    },
    // `--function-context` extends each hunk to the whole enclosing
    // function. git finds "enclosing function" with its per-language
    // `userdiff.c` table, reachable only through an explicit
    // `.gitattributes diff=<name>` entry (checked live: an unconfigured
    // `.py` gets the identical treatment as an unrecognised extension) -
    // wagit does not read gitattributes at all, so only git's own
    // *default* fallback is ported (`wagit_git::diff::function_context`,
    // reproduced from `xdiff/xemit.c`). That default is what nearly every
    // real repository's diffs actually use for this feature. See #72.
    Switch {
        key: "-W",
        label: "Show surrounding functions (--function-context)",
        enabled: true,
        group: "Context arguments",
    },
    // **Live for three of its four values, refusing the fourth by name**
    // (#109). `magit-diff-select-algorithm` offers `default`, `minimal`,
    // `patience` and `histogram`; `imara_diff::Algorithm` has `Myers`,
    // `MyersMinimal` and `Histogram`, so `patience` alone has nothing to
    // point at.
    //
    // The row was dim in full for that one value, which cost the other
    // three - `wagit_git::diff::algorithm_from` has mapped them since
    // #66 and refused `patience` **by name** rather than serving
    // Histogram under it. Offering a value that then errors is not an
    // approximation: it is the behaviour `diff.algorithm = patience`
    // already has, and refusing is what keeps it from being one.
    Switch {
        key: "-A",
        label: "Diff algorithm (--diff-algorithm)",
        enabled: true,
        group: "Tune arguments",
    },
    // `magit-diff-select-merges` reads `off`/`first-parent`/`combined`/
    // `dense-combined`, or `[u]nspecified` - which returns nil and so
    // *unsets* the option rather than naming a fifth value. All four
    // settable ones run (#73): `revision::commit_detail` consults them,
    // since a merge is the only commit they mean anything for.
    //
    // **The one infix in anything wagit ports that carries
    // `:always-read t`**, which is a real engine difference rather than a
    // detail: pressing a *set* value option normally unsets it without
    // reading, and here it re-reads instead. That has to be so, because
    // this reader's own `[u]nspecified` is what unsets it - without the
    // opt-out a set row would have two ways to reach "unset" and no way
    // to reach its three siblings without clearing it first.
    Switch {
        key: "-X",
        label: "Diff merges (--diff-merges)",
        enabled: true,
        group: "Tune arguments",
    },
    // `magit-diff:-M`/`-C`: `transient-option`s with `:allow-empty t`, so
    // each is either unset, set bare, or set to a similarity percentage.
    Switch {
        key: "-M",
        label: "Detect renames (-M)",
        enabled: true,
        group: "Tune arguments",
    },
    Switch {
        key: "-C",
        label: "Detect copies (-C)",
        enabled: true,
        group: "Tune arguments",
    },
    // Permanently dimmed rather than omitted: magit needs it because its
    // diff buffers honour `diff.external` (a difftastic config turns one
    // into output magit can't section at all). wagit's diffs come from
    // gix, so there is no external driver to disallow.
    dimmed!(
        "-x",
        "Disallow external diff drivers (--no-ext-diff)",
        "Tune arguments"
    ),
    // `magit-diff:--stat`. Live, and one of the two switches magit's
    // popup opens *on* - see `DEFAULTS`.
    Switch {
        key: "-s",
        label: "Show stats (--stat)",
        enabled: true,
        group: "Tune arguments",
    },
    // `--show-signature` makes git verify the commit's GPG signature and
    // print the verification above the message. gix can hand back a
    // signature's raw bytes but will not verify one - that needs gpg (or
    // `ssh-keygen -Y`) and its keyring/trust model - so this shells out to
    // `git show --show-signature` instead (`wagit_git::commands::
    // show_signature`) and washes its `gpg:` lines the way
    // `magit-diff-wash-signature` does, into a revision buffer's own
    // `(signature)` section (#74). Only meaningful for a commit, which is
    // why `DiffArgs::show_signature` is consulted by `commit_detail`
    // alone - a plain worktree/staged/unstaged/range diff has no single
    // commit whose signature this could be.
    Switch {
        key: "=g",
        label: "Show signature (--show-signature)",
        enabled: true,
        group: "Tune arguments",
    },
];

/// `D`'s `F` reads the same `magit:--` argument the switch does, so the
/// prompt is worded as magit words it: `"Limit to file,s: "` - the comma
/// inside the word is transient's own way of showing that the answer is a
/// list.
pub const FILE_FILTER_STEPS: &[crate::transient::Step<dyn GitService, crate::modal::PromptCtx>] =
    &[crate::transient::Step {
        require_match: Match::Free,
        prompt: "Limit to file,s",
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: None,
        initial: None,
    }];

/// `-U` reads a number and `--` reads a comma-separated file list, as
/// `transient-option` and `transient-files` respectively do; `-i` reads
/// one of three fixed labels (#71) and `-X` one of four (#73), both the
/// `ValueReader`+REQUIRE-MATCH shape `-s --strategy=` already uses for
/// `:choices`.
pub const VALUE_OPTIONS: &[&str] = &["-U", "--", "-M", "-C", "-i", "-X", "-A"];

/// `magit-diff-select-ignore-submodules`'s own `u`/`d`/`a` char-case, in
/// its own order. wagit has no one-keystroke value-setting mechanism, so
/// this reuses the completing-picker `ValueReader` already built for
/// `:choices`-style options (`-s --strategy=`'s own shape) rather than
/// inventing a second one for this single row - a presentation-mechanics
/// divergence, not a behavioural one: which three values are reachable,
/// and what each one does, matches magit exactly.
pub const IGNORE_SUBMODULES: &[&str] = &["untracked", "dirty", "all"];

pub fn ignore_submodule_choices(_service: &dyn GitService) -> Vec<String> {
    IGNORE_SUBMODULES.iter().map(|s| s.to_string()).collect()
}

/// `magit-diff-select-merges`' four *settable* answers, in its own order.
/// Its fifth, `[u]nspecified`, returns nil and unsets - which an empty
/// line already does here, so it is not a candidate.
pub const DIFF_MERGES: &[&str] = &["off", "first-parent", "combined", "dense-combined"];

pub fn diff_merges_choices(_service: &dyn GitService) -> Vec<String> {
    DIFF_MERGES.iter().map(|s| s.to_string()).collect()
}

/// `magit-diff-select-algorithm`'s four *settable* answers, in its own
/// order. Its fifth, `[u]nspecified`, returns nil and unsets - which an
/// empty line already does here, so it is not a candidate.
///
/// `default` is git's `myers` under the name magit's chooser uses; the
/// chooser never offers `myers` itself, so neither does this.
/// `algorithm_from` accepts both spellings, being the config path's
/// parser too.
pub const DIFF_ALGORITHMS: &[&str] = &["default", "minimal", "patience", "histogram"];

pub fn diff_algorithm_choices(_service: &dyn GitService) -> Vec<String> {
    DIFF_ALGORITHMS.iter().map(|s| s.to_string()).collect()
}

pub const VALUE_READERS: &[crate::transient::ValueReader<dyn GitService>] = &[
    crate::transient::ValueReader {
        chord: "-i",
        items: ignore_submodule_choices,
        default: None,
        require_match: true,
        always_read: false,
    },
    crate::transient::ValueReader {
        chord: "-X",
        items: diff_merges_choices,
        default: None,
        require_match: true,
        // `:always-read t` - see the row's own comment. `-A` below carries
        // it too, and for the same reason.
        always_read: true,
    },
    crate::transient::ValueReader {
        chord: "-A",
        items: diff_algorithm_choices,
        default: None,
        require_match: true,
        // `:always-read t`, and for `-X`'s reason exactly:
        // `magit-diff-select-algorithm`'s own `[u]nspecified` is how the
        // option is unset, so the press-to-unset shortcut would leave a
        // set row with two routes to "unset" and none to its siblings.
        always_read: true,
    },
];

/// The two that carry transient's `:allow-empty t`, so a bare `-M`/`-C` is
/// an answer rather than an unset - which is what makes "git's own
/// threshold" reachable beside a specific percentage.
pub const EMPTY_VALUE_OPTIONS: &[&str] = &["-M", "-C"];

/// The popup's switches as the arguments a diff buffer reads with.
///
/// Kept apart from the status sections' own set, exactly as magit keeps
/// `magit-diff-arguments` and `magit-diff-section-arguments` apart - which
/// is why `status()` still reads at the default and only
/// `status_with`/the diff entry points take these.
pub fn args_from(options: &crate::transient::Options) -> wagit_domain::types::DiffArgs {
    wagit_domain::types::DiffArgs {
        // `magit:--` is a `transient-files` multi-value argument read
        // through `magit-read-files`, i.e. `magit-completing-read-multiple`
        // - so one typed line, split on `crm-separator`.
        paths: options
            .value("--")
            .map(|text| wagit_domain::crm::split(text))
            .unwrap_or_default(),
        context: options
            .value("-U")
            .and_then(|text| text.parse().ok())
            .unwrap_or(DEFAULT_CONTEXT),
        renames: similarity(options, "-M"),
        copies: similarity(options, "-C"),
        // `-w` wins when both are on, as git's xdiff tests
        // `XDF_IGNORE_WHITESPACE` first - ignoring all whitespace subsumes
        // ignoring changes in its amount.
        whitespace: if options.contains("-w") {
            wagit_domain::types::Whitespace::IgnoreAll
        } else if options.contains("-b") {
            wagit_domain::types::Whitespace::IgnoreChange
        } else {
            wagit_domain::types::Whitespace::Significant
        },
        stat: options.contains("-s"),
        ignore_submodules: options.value("-i").and_then(ignore_submodules_from_str),
        show_signature: options.contains("=g"),
        diff_merges: options
            .value("-X")
            .and_then(wagit_domain::types::DiffMerges::from_git_value),
        function_context: options.contains("-W"),
        // The row's raw answer, unparsed (#109) - the port resolves it
        // against `diff.algorithm`, with this winning when both name one
        // as git's own precedence has it. Unset leaves the configuration
        // in charge, which is the state magit is in whenever `-A` is.
        requested_algorithm: options.value("-A").map(str::to_string),
        // Always the default here: this is the *resolved* value and the
        // port fills it in before any producer sees it.
        algorithm: wagit_domain::types::DiffAlgorithm::default(),
    }
}

/// The inverse of [`args_from`]: `D` opens seeded from the showing
/// buffer's arguments rather than from the defaults, as `L` does.
///
/// Three lines leaves `-U` *unset*, because that is git's implicit default
/// and magit's diff arguments do not name it: `magit-diff-mode` and
/// `magit-revision-mode` both default to `("--stat" "--no-ext-diff")`.
/// An absent `-U` and an explicit `-U3` produce the same diff, so nothing
/// is lost by not distinguishing them - and the row stops claiming to hold
/// a value magit never put there.
pub fn options_from(args: &wagit_domain::types::DiffArgs) -> crate::transient::Options {
    let mut options = crate::transient::Options::new();
    // **`--` was missing here, and its absence was a shipped bug rather
    // than an omission in new code**: `D` builds its options with this
    // and its `g` row reads them straight back through `args_from`, so a
    // buffer opened with a path filter lost it on the next refresh. Found
    // while `d`'s own `magit-log--get-value` clause 1 started using the
    // same function. Joined with `","` because `args_from` splits with
    // `crm::split` - `magit:--`'s reader is `magit-read-files`, i.e.
    // `magit-completing-read-multiple`, whose separator is a comma.
    if !args.paths.is_empty() {
        options.set("--", &args.paths.join(","));
    }
    if args.context != DEFAULT_CONTEXT {
        options.set("-U", &args.context.to_string());
    }
    match args.whitespace {
        wagit_domain::types::Whitespace::IgnoreAll => options.enable("-w"),
        wagit_domain::types::Whitespace::IgnoreChange => options.enable("-b"),
        wagit_domain::types::Whitespace::Significant => {}
    }
    for (similarity, chord) in [(args.renames, "-M"), (args.copies, "-C")] {
        match similarity {
            Some(wagit_domain::types::Similarity::Percent(percent)) => {
                options.set(chord, &percent.to_string());
            }
            // The bare switch, which carries no value to set.
            Some(wagit_domain::types::Similarity::Default) => options.enable(chord),
            None => {}
        }
    }
    if args.stat {
        options.enable("-s");
    }
    if let Some(algorithm) = &args.requested_algorithm {
        options.set("-A", algorithm);
    }
    if let Some(ignore) = args.ignore_submodules {
        options.set("-i", ignore_submodules_to_str(ignore));
    }
    if args.show_signature {
        options.enable("=g");
    }
    if args.function_context {
        options.enable("-W");
    }
    if let Some(mode) = args.diff_merges {
        options.set("-X", mode.as_git_value());
    }
    options
}

/// `-i`'s value round-trips through these two rather than
/// `IgnoreSubmodules` implementing `Display`/`FromStr` itself: the exact
/// three spellings are git's own argument values (`--ignore-submodules=
/// <untracked|dirty|all>`), which belongs with the popup that reads and
/// writes them, not on the domain type.
///
/// **Swapping the `untracked`/`dirty` arms with each other is an
/// equivalent mutant, confirmed by hand rather than assumed**: no test
/// can catch it, because `keeps_gitlink` treats the two identically (see
/// `IgnoreSubmodules`'s own doc comment) - there is nowhere downstream
/// the swap could be observed. `all` is the one arm an actual mistake
/// here would be catchable through, and is.
fn ignore_submodules_from_str(text: &str) -> Option<wagit_domain::types::IgnoreSubmodules> {
    use wagit_domain::types::IgnoreSubmodules;
    match text {
        "untracked" => Some(IgnoreSubmodules::Untracked),
        "dirty" => Some(IgnoreSubmodules::Dirty),
        "all" => Some(IgnoreSubmodules::All),
        _ => None,
    }
}

fn ignore_submodules_to_str(ignore: wagit_domain::types::IgnoreSubmodules) -> &'static str {
    use wagit_domain::types::IgnoreSubmodules;
    match ignore {
        IgnoreSubmodules::Untracked => "untracked",
        IgnoreSubmodules::Dirty => "dirty",
        IgnoreSubmodules::All => "all",
    }
}

/// `-M`/`-C`'s value, which `:allow-empty t` lets be nothing at all: the
/// bare switch is git's own default threshold, and anything git would not
/// read as a percentage is treated the same way rather than refused - the
/// reader magit gives these (`transient-read-number-N+`) will not produce
/// one.
fn similarity(
    options: &crate::transient::Options,
    chord: &str,
) -> Option<wagit_domain::types::Similarity> {
    let value = options.value(chord);
    if value.is_none() && !options.contains(chord) {
        return None;
    }
    Some(
        value
            .and_then(|text| text.parse().ok())
            .map_or(wagit_domain::types::Similarity::Default, |percent| {
                wagit_domain::types::Similarity::Percent(percent)
            }),
    )
}

/// Git's own, which magit does not override.
const DEFAULT_CONTEXT: u32 = 3;

fn always(_ctx: &()) -> bool {
    true
}
fn revisions<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    checkout_candidates(service)
}

fn stashes<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    service
        .list_stashes()
        .unwrap_or_default()
        .iter()
        .map(|stash| format!("stash@{{{}}}", stash.index))
        .collect()
}

/// Magit reads one range spec here ("main..feature", or a bare revision).
///
/// **One declaration, two instantiations.** `d r` is a transient row, so
/// its steps carry the diff popup's own `()` context; `d d`'s `_` arm is a
/// bare prompt carrying [`crate::modal::PromptCtx::DwimArgs`]. Same
/// question, same candidates, two context types - so the body is written
/// once and stamped at both, the way `RESET_STEPS` is shared between the
/// branch and reset popups rather than copied.
macro_rules! range_steps {
    ($ctx:ty) => {
        &[Step::<dyn GitService, $ctx> {
            require_match: Match::NonEmpty,
            prompt: "Diff for range (a..b, or a revision to diff against HEAD):",
            items: Some(revisions),
            initial: None,
            prompt_for: None,
            answered_by: None,
            answered_by_ctx: None,
            choices: None,
        }]
    };
}

/// `d r`, inside the diff popup.
pub(crate) const RANGE_STEPS: &[Step<dyn GitService, ()>] = range_steps!(());

/// `d d`'s `_` arm, which asks the same question with no popup behind it.
pub(crate) const RANGE_STEPS_PROMPT: &[Step<dyn GitService, crate::modal::PromptCtx>] =
    range_steps!(crate::modal::PromptCtx);

/// `d w` under a prefix argument - `magit-diff-working-tree`'s own
/// `(and current-prefix-arg (magit-read-branch-or-commit "Diff working
/// tree and commit"))` (magit-diff.el:1452).
///
/// A bare prompt rather than a step on the row, because the row asks
/// *only* under a prefix: a `Step` is declared statically and would make
/// the question unconditional, and `answered_by` cannot serve either - it
/// consults the popup's own `Options`, and the prefix argument is not one
/// of them. The handler holds the flag and the service at the moment the
/// row runs, which is `b l`'s precedent for a read that depends on live
/// state rather than on a table.
///
/// `Match::NonEmpty` is `magit-read-branch-or-commit`'s own: it is
/// `magit-completing-read` with REQUIRE-MATCH `'any`, so any non-empty
/// revision spec is accepted - which is what lets `HEAD~1`, a tag, or a
/// raw sha be typed rather than only a listed branch.
pub(crate) const WORKTREE_REV_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] =
    &[Step::<dyn GitService, crate::modal::PromptCtx> {
        require_match: Match::NonEmpty,
        prompt: "Diff working tree and commit",
        items: Some(revisions),
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    }];

/// `magit-diff-paths` reads two file names, each with `read-file-name`'s
/// MUSTMATCH set - so both must already exist. `Match::Free` because a
/// path is not one of a candidate list, and the existence check is the
/// read that follows.
const PATHS_STEPS: &[Step<dyn GitService, ()>] = &[
    Step {
        require_match: Match::Free,
        prompt: "First file",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
    Step {
        require_match: Match::Free,
        prompt: "Second file",
        items: None,
        initial: None,
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    },
];

const COMMIT_STEPS: &[Step<dyn GitService, ()>] = &[Step {
    require_match: Match::NonEmpty,
    prompt: "Show commit (enter to confirm, esc to cancel):",
    items: Some(revisions),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

const STASH_STEPS: &[Step<dyn GitService, ()>] = &[Step {
    require_match: Match::Exact,
    prompt: "Show stash (enter to confirm, esc to cancel):",
    items: Some(stashes),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

macro_rules! tagged {
    ($key:literal, $help:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: "Actions",
            help: $help,
            available: always,
            enabled: |_| true,
            command: Command::Dispatch($tag),
        }
    };
    ($key:literal, $help:literal, $tag:expr, $steps:expr) => {
        TransientAction {
            key: $key,
            group: "Actions",
            help: $help,
            available: always,
            enabled: |_| true,
            command: Command::DispatchSteps {
                tag: $tag,
                steps: $steps,
            },
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, (), GitError>] = &[
    // `d` Dwim - `magit-diff-dwim`, which diffs whatever is at point.
    // **Not a second spelling of `RET`**: on a commit it runs
    // `magit-diff-range "<v>^..<v>"`, a plain diff over a range, where
    // `RET` (`magit-show-commit`) opens the revision buffer with its
    // headers, message and diffstat. Two different buffers from one
    // commit. It is also not blocked on `--`, which an earlier reading of
    // the triage had it as.
    tagged!("d", "Dwim", DIFF_DWIM),
    tagged!("r", "Diff range", DIFF_RANGE, RANGE_STEPS),
    // `p` diffs two arbitrary filesystem paths. It was dim for having "no
    // equivalent in a gix tree diff", which was true of the tree walk and
    // beside the point: `--no-index` is not a tree diff, and the two sides
    // go straight to the same text differ every other hunk comes from.
    tagged!("p", "Diff paths", DIFF_PATHS, PATHS_STEPS),
    tagged!("u", "Diff unstaged", DIFF_UNSTAGED),
    tagged!("s", "Diff staged", DIFF_STAGED),
    tagged!("w", "Diff worktree", DIFF_WORKTREE),
    tagged!("c", "Show commit", SHOW_COMMIT, COMMIT_STEPS),
    tagged!("t", "Show stash", SHOW_STASH, STASH_STEPS),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// `DEFAULTS` and `DiffMode::Diff.defaults()` are the same magit
    /// property - `(get 'magit-diff-mode 'magit-diff-default-arguments)` -
    /// reached from the popup side and the read side. Magit has one
    /// source; wagit spells it twice because one is a chord list and the
    /// other a `DiffArgs`, so this pins them together rather than letting
    /// `d` and `RET` drift into disagreeing about the diffstat.
    #[test]
    fn the_popups_defaults_are_the_diff_modes_own() {
        assert_eq!(
            args_from(&{
                let mut options = crate::transient::Options::new();
                for chord in DEFAULTS {
                    options.enable(chord);
                }
                options
            }),
            crate::diff_buffer::DiffMode::Diff.defaults(),
            "one magit property, two spellings"
        );
    }
}
