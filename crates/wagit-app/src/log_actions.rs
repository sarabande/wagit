//! The magit-log (`l`) popup's rows, ported from a real Magit's own
//! log-transient layout (dumped from headless Emacs).
//!
//! **Every switch runs, and every one of the ten action rows.** `-h` left
//! the dim group with #76, `-c` with #77, `=S` with #85, `-p`/`-s` with
//! #87 and `-L` - the last of them - with #78.
//!
//! Counts here have gone stale three times in as many days: "eight of the
//! ten" an hour after `u` landed, "six dim switches" an hour after `-h`
//! did, "17 of the 18" until `-L` emptied the set. They survive now only
//! because `the_log_popup_partitions_its_switches_into_a_named_live_set`
//! and its two siblings fail when they drift, which is the durable half
//! of the lesson the note below carries.
//!
//! This comment said "only `l` ... is enabled; every switch and every
//! other action is a real Magit row wagit doesn't implement yet" until
//! 2026-08-23 - true when written, falsified by the switches landing, and
//! never revised. Name the live set rather than writing "every".

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::{LogArgs, LogOrder};

pub const OPEN_LOG: u8 = 0;
const UNIMPLEMENTED: u8 = 255;

pub const SWITCHES: &[Switch] = &[
    Switch {
        key: "-n",
        label: "Limit number of commits (-n256)",
        enabled: true,
        group: "Commit limiting",
    },
    Switch {
        key: "-A",
        label: "Limit to author (--author)",
        enabled: true,
        group: "Commit limiting",
    },
    Switch {
        key: "-F",
        label: "Search messages (--grep)",
        enabled: true,
        group: "Commit limiting",
    },
    Switch {
        key: "-G",
        label: "Search changes (-G)",
        enabled: true,
        group: "Commit limiting",
    },
    Switch {
        key: "-S",
        label: "Search occurrences (-S)",
        enabled: true,
        group: "Commit limiting",
    },
    // `git log -L<start>,<end>:<file>` changes what a log *is* rather
    // than how it is drawn: the entries become "commits touching this
    // range", each carrying that range's diff (#78). Live, and it reaches
    // the same washing `-p` already drives - which is why it also had to
    // make `commands::graph_survives` the one place that decides whether
    // git's output carries a graph column, since `-L` drops the graph
    // while the popup's own `-g` stays on.
    //
    // **One free-text line where magit reads twice, and the value
    // produced is identical.** `magit-read-file-trace` is
    // `(concat (magit-read-string "Trace") ":" (magit-read-file-from-rev
    // "HEAD" "File"))` - a file completed against HEAD's tree, then a
    // free string, joined. wagit's `ValueReader` reads once, so the whole
    // `<trace>:<file>` is typed at one prompt; a picker cannot help here
    // even in principle, since neither half is the answer on its own.
    // The reachable *values* are exactly magit's - this is the same
    // presentation-mechanics divergence `-i`/`-X` record, not a
    // behavioural one.
    Switch {
        key: "-L",
        label: "Trace line evolution (-L)",
        enabled: true,
        group: "Commit limiting",
    },
    Switch {
        key: "-D",
        label: "Simplify by decoration (--simplify-by-decoration)",
        enabled: true,
        group: "History simplification",
    },
    Switch {
        key: "--",
        label: "Limit to files (--)",
        enabled: true,
        group: "History simplification",
    },
    Switch {
        key: "-f",
        label: "Follow renames when showing single-file log (--follow)",
        enabled: true,
        group: "History simplification",
    },
    Switch {
        key: "-o",
        label: "Order commits by (--[topo|author-date|date]-order)",
        enabled: true,
        group: "Commit ordering",
    },
    Switch {
        key: "-r",
        label: "Reverse order (--reverse)",
        enabled: true,
        group: "Commit ordering",
    },
    Switch {
        key: "-g",
        label: "Show graph (--graph)",
        enabled: true,
        group: "Formatting",
    },
    // `--color` makes *git* wrap the graph lanes in ANSI escapes, which
    // magit turns into faces with `ansi-color` (and drops past 256
    // commits, because that library is too slow). wagit parses the lane
    // art in `wagit_git::graph` and paints every lane with
    // `theme.log_graph` - which is magit's *uncoloured* appearance drawn
    // correctly, not a missing one. Turning it on needs an ANSI-aware
    // parser (the escapes land in the columns the lane parser reads) and
    // a lane palette. See #77.
    Switch {
        key: "-c",
        label: "Show graph in color (--color)",
        enabled: true,
        group: "Formatting",
    },
    Switch {
        key: "-d",
        label: "Show refnames (--decorate)",
        enabled: true,
        group: "Formatting",
    },
    // **git does the verification, and magit never passes the flag.** It
    // removes `--show-signature` from the argv and puts `%G?` in the
    // `--format` instead - git's own one-character verdict - then uses it
    // for exactly one thing, the face on the hash. So this is a format
    // field and a colour, not a gpg call: #85. The `d` popup's `=g` is a
    // different wall (#74), which is why they are no longer one ticket.
    //
    // Held on #86: the seven `magit-signature-*` colours on the reference
    // machine are not established, and picking them would be a guess.
    Switch {
        key: "=S",
        label: "Show signatures (--show-signature)",
        enabled: true,
        group: "Formatting",
    },
    // `++header` is magit's *own* pseudo-argument, marked "Implemented by
    // Magit" in its own group - the `++` prefix is transient's mark for an
    // argument the prefix consumes rather than passing to git. Live since
    // #76: `commands::HEADER_FORMAT` appends magit's own
    // `magit-log-revision-headers-format` to the log's `--format`.
    Switch {
        key: "-h",
        label: "Show header (++header)",
        enabled: true,
        group: "Formatting",
    },
    // `-p`/`-s` are one feature: a log entry that *holds* diff content.
    // wagit's log rows are leaves - `TAB` on a commit does nothing, which
    // is magit's own behaviour (no washer, `children: 0`) and a documented
    // invariant here - so this is an outline change rather than a
    // rendering one, and whether magit makes such a commit foldable wants
    // a dump before either is built. See #75.
    Switch {
        key: "-p",
        label: "Show diffs (--patch)",
        enabled: true,
        group: "Formatting",
    },
    Switch {
        key: "-s",
        label: "Show diffstats (--stat)",
        enabled: true,
        group: "Formatting",
    },
];

/// `magit-log-refresh`'s second `[Arguments]` group (magit-log.el:557),
/// `:if-not-mode magit-log-mode` - the five rows drawn over the status and
/// log-select buffers. Same keys and values as the shared table above
/// (`magit-log:-n` / `magit-log:--*-order` are the very infixes `l`
/// uses), so toggling one writes the same `Options` entry `args_from`
/// already reads; only the heading differs. `$enabled` is false for the
/// status buffer, whose commit sections have no graph/colour/decoration/
/// order/limit parameters yet (#168).
macro_rules! reduced_switches {
    ($enabled:expr) => {
        &[
            Switch {
                key: "-n",
                label: "Limit number of commits (-n256)",
                enabled: $enabled,
                group: "Arguments",
            },
            Switch {
                key: "-o",
                label: "Order commits by (--[topo|author-date|date]-order)",
                enabled: $enabled,
                group: "Arguments",
            },
            Switch {
                key: "-g",
                label: "Show graph (--graph)",
                enabled: $enabled,
                group: "Arguments",
            },
            Switch {
                key: "-c",
                label: "Show graph in color (--color)",
                enabled: $enabled,
                group: "Arguments",
            },
            Switch {
                key: "-d",
                label: "Show refnames (--decorate)",
                enabled: $enabled,
                group: "Arguments",
            },
        ]
    };
}
pub const REDUCED_SWITCHES: &[Switch] = reduced_switches!(true);
pub const REDUCED_SWITCHES_UNWIRED: &[Switch] = reduced_switches!(false);

/// `-n`, `-A`, `-F`, `-G`, `-S` and `--` read a value rather than
/// toggling - transient's `transient-option`.
pub const VALUE_OPTIONS: &[&str] = &["-n", "-A", "-F", "-G", "-S", "--", "-L"];

/// `-o` cycles, as magit's `transient-switches` infix does.
pub const CHOICE_OPTIONS: &[(&str, &[&str])] = &[(
    "-o",
    &["--topo-order", "--author-date-order", "--date-order"],
)];

/// `magit-log-move-to-revision`'s own read (#161).
///
/// `(magit-completing-read "In log, jump to" (magit-list-refnames nil t)
/// nil 'any nil 'magit-revision-history DEF)` - so the candidates are
/// every ref **plus** `magit-list-special-refnames`, and REQUIRE-MATCH is
/// `'any`: a revision the list does not offer is a perfectly good answer,
/// which is why the "not visible" case below exists at all.
///
/// The DEF is resolved in `App::open_jump_to_revision` rather than here
/// and arrives on the prompt's own `Ctx`. It is not a constant: magit's
/// is `(or (and$ (magit-commit-at-point) (magit-rev-fixup-target $))
/// (magit-get-current-branch))`, so on a `fixup!` commit it is the commit
/// being fixed up - a git read over the row under point, which is App's
/// business rather than a step table's.
pub const JUMP_STEPS: &[Step<dyn GitService, crate::modal::PromptCtx>] = &[Step {
    require_match: Match::NonEmpty,
    prompt: "In log, jump to",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(|service, _ctx, _answers| {
        let mut names = service.list_refnames().unwrap_or_default();
        names.extend(service.special_refnames());
        names
    }),
    initial: Some(|_service, ctx, _answers| match ctx {
        crate::modal::PromptCtx::JumpToRevision { default } => default.clone(),
        _ => String::new(),
    }),
}];

/// `magit-log-mode`'s own `magit-log-default-arguments`, which is
/// `("--graph" "-n256" "--decorate")` - so a log opened without touching a
/// switch matches magit's.
pub const DEFAULTS: &[&str] = &["-g", "-d"];
pub const DEFAULT_VALUES: &[(&str, &str)] = &[("-n", "256")];

/// The popup's switches as the arguments the log buffer reads with.
///
/// Keyed by each chord's last character, which is how `Options` stores
/// them. **`-S` and `=S` collide on `'S'`** - magit binds "Search
/// occurrences" and "Show signatures" to chords that differ only in their
/// prefix. That is harmless only while `=S` stays dimmed; implementing it
/// means keying `Options` by the whole chord instead.
///
/// **The reason recorded here for `=S` used to be wrong**, which is worse
/// than a missing one: it said the switch "wants a gpg passphrase wagit
/// cannot host". `--show-signature` *verifies* a signature rather than
/// making one, so no passphrase is involved - it needs the public keyring
/// and somewhere to render `gpg: Good signature from ...`. That is the
/// same wall as the `d` popup's `=g`, and both are #74.
pub fn args_from(options: &Options) -> LogArgs {
    LogArgs {
        // An unset `-n` is an **unlimited** log, not the mode default:
        // `magit-log-get-commit-limit` answers nil when no argument
        // matches, and every reader of it treats nil as "no limit". The
        // 256 lives in `magit-log-mode`'s default *arguments*, which is
        // where `DEFAULT_VALUES` already puts it - putting it here as
        // well made unlimited unrepresentable, so `=` had nothing to
        // toggle into.
        //
        // **A `-n` that will not parse is unlimited too**, where it used
        // to be 256, and that is magit's own reading rule rather than a
        // consequence of `parse().ok()`: `magit-log-get-commit-limit`
        // matches `^-n\([0-9]+\)?$`, so `-nabc` is not *found* at all and
        // the answer is nil. Magit cannot reach the state - its `:reader`
        // is `transient-read-number-N+`, which re-prompts - where wagit's
        // value options deliberately do not validate (the recorded call
        // for `=s`'s own `-m`: pass the text through and let git
        // complain). The divergence wagit keeps is that the text is
        // dropped rather than reaching git, so no complaint arrives; if
        // that ever matters, `DiffArgs::requested_algorithm` (#109) is
        // the shape for carrying the raw spelling alongside the parsed
        // value.
        //
        // **A bare `-n` cannot occur here**, though magit's regexp admits
        // one (the digit group is optional) - and magit *crashes* on it,
        // `(match-str 1 "-n")` being nil and `string-to-number` not
        // nil-safe. It is unreachable structurally rather than by luck:
        // `Options::set` removes a chord whose value is empty, which is
        // how transient turns a value option off, so there is no state in
        // which `-n` is present and its value is not.
        limit: options.value("-n").and_then(|text| text.parse().ok()),
        graph: options.contains("-g"),
        color: options.contains("-c"),
        show_signature: options.contains("=S"),
        patch: options.contains("-p"),
        stat: options.contains("-s"),
        decorate: options.contains("-d"),
        reverse: options.contains("-r"),
        simplify_by_decoration: options.contains("-D"),
        header: options.contains("-h"),
        order: options.value("-o").and_then(order_from),
        author: options.value("-A").map(str::to_string),
        grep: options.value("-F").map(str::to_string),
        search_changes: options.value("-G").map(str::to_string),
        search_occurrences: options.value("-S").map(str::to_string),
        line_trace: options.value("-L").map(str::to_string),
        follow: options.contains("-f"),
        // `magit:--` is defined **once** (magit-diff.el) and referenced by
        // both this prefix and the diff one, so it splits the same way in
        // both: `:reader #'magit-read-files`, i.e.
        // `magit-completing-read-multiple`, whose `crm-separator` is a
        // comma. This split on whitespace until the two spellings were
        // put side by side - so `src, tests` typed here produced
        // `["src,", "tests"]` where the diff popup produced the two paths.
        paths: options
            .value("--")
            .map(wagit_domain::crm::split)
            .unwrap_or_default(),
        // Not a switch: the revs come from the *row* rather than from the
        // popup's arguments, which is why `magit-log-refresh` can change
        // every argument here and leave `magit-buffer-revisions` alone.
        // Whoever dispatched the row fills them in.
        revs: Vec::new(),
    }
}

fn order_from(flag: &str) -> Option<LogOrder> {
    match flag {
        "--topo-order" => Some(LogOrder::Topo),
        "--author-date-order" => Some(LogOrder::AuthorDate),
        "--date-order" => Some(LogOrder::Date),
        _ => None,
    }
}

/// The inverse of [`args_from`]: the popup `L` opens is seeded from the
/// buffer's own arguments rather than from magit's defaults, which is the
/// whole difference between `L` and `l`.
pub fn options_from(args: &LogArgs) -> Options {
    let mut options = Options::new();
    // Left unset for an unlimited log, so `L` opens showing the switch
    // off and `L g` reads it back as unlimited rather than silently
    // re-limiting the buffer to 256 on the next refresh.
    if let Some(limit) = args.limit {
        options.set("-n", &limit.to_string());
    }
    for (on, chord) in [
        (args.graph, "-g"),
        (args.decorate, "-d"),
        (args.reverse, "-r"),
        (args.simplify_by_decoration, "-D"),
        (args.color, "-c"),
        (args.patch, "-p"),
        (args.stat, "-s"),
        (args.header, "-h"),
        (args.follow, "-f"),
    ] {
        if on {
            options.enable(chord);
        }
    }
    for (value, chord) in [
        (args.order.map(|o| o.flag().to_string()), "-o"),
        (args.author.clone(), "-A"),
        (args.grep.clone(), "-F"),
        (args.search_changes.clone(), "-G"),
        (args.search_occurrences.clone(), "-S"),
        (args.line_trace.clone(), "-L"),
    ] {
        if let Some(value) = value {
            options.set(chord, &value);
        }
    }
    if !args.paths.is_empty() {
        options.set("--", &args.paths.join(","));
    }
    options
}

/// `magit-reflog-limit`, which magit ships at 256 and its buffer's own
/// `+`/`-` change. wagit has neither key yet, so this is the whole of it.
pub const REFLOG_LIMIT: usize = 256;
/// `[Reflog] r`, `magit-reflog-current` - the current branch's log, or
/// `HEAD`'s when the head is detached.
pub const OPEN_REFLOG_CURRENT: u8 = 4;
/// `[Reflog] H`, `magit-reflog-head`.
pub const OPEN_REFLOG_HEAD: u8 = 5;
/// `[Reflog] O`, `magit-reflog-other`, which reads a ref first.
pub const OPEN_REFLOG_OTHER: u8 = 6;

/// `magit-read-local-branch-or-ref`'s candidates: every local branch, then
/// every ref under `refs/`. REQUIRE-MATCH is `t` - a reflog is a thing git
/// keeps *for a ref it has*, so a name it does not know is not an answer.
fn local_branch_or_ref<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    let mut candidates = service.list_local_branches().unwrap_or_default();
    candidates.extend(service.list_refnames().unwrap_or_default());
    candidates
}

/// `magit-read-local-branch-or-ref`'s DEF, `(or (magit-local-branch-at-point)
/// secondary-default (magit-get-current-branch))`. The first arm needs a
/// *branch section* under point, which wagit's status buffer does not
/// model as one, so the reachable arm is the last - the same narrowing
/// `magit--default-starting-point` records, and honest in the same way:
/// the prefill is editable, so nothing is unreachable, it is just not
/// offered.
fn local_branch_or_ref_default(
    service: &dyn GitService,
    _ctx: &Ctx,
    _answers: &[String],
) -> String {
    service.current_branch().unwrap_or_default()
}

const REFLOG_OTHER_STEPS: &[crate::transient::Step<dyn GitService, Ctx>] =
    &[crate::transient::Step {
        require_match: crate::transient::Match::Exact,
        prompt: "Show reflog for (enter to confirm, esc to cancel):",
        items: Some(local_branch_or_ref),
        initial: Some(local_branch_or_ref_default),
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
    }];

/// `[Log] L`, `magit-log-branches`.
pub const OPEN_LOG_BRANCHES: u8 = 7;
/// `[Log] b`, `magit-log-all-branches`.
pub const OPEN_LOG_ALL_BRANCHES: u8 = 8;
/// `[Log] a`, `magit-log-all`.
pub const OPEN_LOG_ALL: u8 = 9;
/// `[Log] o`, `magit-log-other`, which reads its revs first.
pub const OPEN_LOG_OTHER: u8 = 10;
/// `[Log] u`, `magit-log-related` - revs derived rather than read, so
/// the row prompts for nothing.
pub const OPEN_LOG_RELATED: u8 = 11;
/// `[Other] s`, `magit-shortlog` - a prefix of its own, so this opens a
/// popup rather than a buffer.
pub const OPEN_SHORTLOG: u8 = 12;

/// `magit-log-read-revs`' candidates: `magit-list-refnames nil t`.
///
/// The **only** call site in wagit that passes INCLUDE-SPECIAL non-nil, so
/// this is the one prompt where `HEAD` is a candidate rather than merely a
/// default. Magit's special list is a fixed five filtered by whether the
/// file is in the git directory; `head_pseudo_refs` reports the `*_HEAD`
/// files that exist, so the fixed list is applied to it here and plain
/// `HEAD` - which does not end in `_HEAD`, and always exists - is added.
fn refnames_and_special<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    const SPECIAL: [&str; 4] = ["ORIG_HEAD", "FETCH_HEAD", "MERGE_HEAD", "CHERRY_PICK_HEAD"];
    let mut candidates = service.list_refnames().unwrap_or_default();
    candidates.push("HEAD".to_string());
    let present = service.head_pseudo_refs();
    candidates.extend(
        SPECIAL
            .iter()
            .filter(|name| present.iter().any(|found| found == *name))
            .map(|name| name.to_string()),
    );
    candidates
}

/// REQUIRE-MATCH is `'any`: "do not require a match but do require
/// non-empty input". A rev need not be a refname - `magit-log-other`'s own
/// docstring offers ranges - so a candidate list that refused everything
/// else would refuse half of what the row is for.
///
/// Magit's DEF is `(or (magit-branch-or-commit-at-point)
/// (magit-get-previous-branch))`, and both halves are reachable now that a
/// `Step` sees the popup's `Ctx` (#47). The order matters: filling in only
/// the second would put the *wrong* rev in the editor in exactly the case
/// where the first applies.
fn log_other_default(service: &dyn GitService, at_point: &Ctx, _answers: &[String]) -> String {
    at_point
        .clone()
        .or_else(|| wagit_domain::branch::previous_branch(service))
        .unwrap_or_default()
}

const LOG_OTHER_STEPS: &[crate::transient::Step<dyn GitService, Ctx>] = &[crate::transient::Step {
    require_match: crate::transient::Match::NonEmpty,
    prompt: "Log rev,s (enter to confirm, esc to cancel):",
    items: Some(refnames_and_special),
    initial: Some(log_other_default),
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `[Refresh] g`.
pub const REFRESH_BUFFER: u8 = 1;
/// `[Margin] L`, `magit-toggle-margin`.
pub const TOGGLE_MARGIN: u8 = 2;
/// `[Margin] d`, `magit-toggle-margin-details`.
pub const TOGGLE_MARGIN_DETAILS: u8 = 3;
/// `[Margin] l`, `magit-cycle-margin-style`.
pub const CYCLE_MARGIN_STYLE: u8 = 4;
/// `[Margin] x`, `magit-toggle-log-margin-style`.
pub const TOGGLE_SHORTSTAT: u8 = 5;
/// `[Refresh] s`, `transient-set-and-exit` - `magit-log--set-value`
/// without its SAVE argument.
pub const SET_DEFAULTS: u8 = 6;

/// What the log popup was opened on - `magit-branch-or-commit-at-point`,
/// resolved once when it opens, the way magit resolves point at the moment
/// a reader runs. `l o` is the row that wants it; the rest ignore it.
pub type Ctx = Option<String>;

fn always(_ctx: &Ctx) -> bool {
    true
}

/// Which buffer `L` (`magit-log-refresh`) was invoked over - resolved
/// once when the popup opens, the same moment `Ctx` above is resolved for
/// `l`. `magit-mode-map` binds `L` to this command everywhere; `Buffer`
/// itself can't be named here (`wagit-app`'s own `app` module owns it),
/// so this is the three cases that actually reach it (#166) - the fourth,
/// where `L` is `magit-margin-settings` instead, never builds this Ctx at
/// all.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RefreshBuffer {
    Log,
    Status,
    LogSelect,
}

fn refresh_always(_ctx: &RefreshBuffer) -> bool {
    true
}
fn refresh_never(_ctx: &RefreshBuffer) -> bool {
    false
}
fn only_log(ctx: &RefreshBuffer) -> bool {
    *ctx == RefreshBuffer::Log
}
/// `x`'s reader is `LogBuffer::margin_shortstat` - which the log-select
/// buffer's own `LogBuffer` also carries, but the status buffer has
/// nothing playing that part at all (its commit rows have no per-buffer
/// shortstat state, and its snapshot build never reads one). Dim there
/// rather than absent: magit shows this row unconditionally, so an
/// absent row would be wagit inventing a gate magit hasn't got, where a
/// dim one says what it plainly is - not built yet.
fn log_or_select(ctx: &RefreshBuffer) -> bool {
    matches!(ctx, RefreshBuffer::Log | RefreshBuffer::LogSelect)
}

macro_rules! row {
    ($key:literal, $group:literal, $help:literal, dispatch $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: always,
            command: Command::Dispatch($tag),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    row!("l", "Log", "current", dispatch OPEN_LOG),
    TransientAction {
        key: "o",
        group: "Log",
        help: "other",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: OPEN_LOG_OTHER,
            steps: LOG_OTHER_STEPS,
        },
    },
    row!("u", "Log", "related", dispatch OPEN_LOG_RELATED),
    // Magit renders these as an untitled column continuing "Log" - they are
    // log commands over sets of refs, not reflog commands. wagit previously
    // headed them "Reflog" and headed the actual reflog rows "Other",
    // inverting the two.
    row!("L", "", "local branches", dispatch OPEN_LOG_BRANCHES),
    row!("b", "", "all branches", dispatch OPEN_LOG_ALL_BRANCHES),
    row!("a", "", "all references", dispatch OPEN_LOG_ALL),
    row!("r", "Reflog", "current", dispatch OPEN_REFLOG_CURRENT),
    TransientAction {
        key: "O",
        group: "Reflog",
        help: "other",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: OPEN_REFLOG_OTHER,
            steps: REFLOG_OTHER_STEPS,
        },
    },
    row!("H", "Reflog", "HEAD", dispatch OPEN_REFLOG_HEAD),
    // `magit-shortlog` is a `transient-define-prefix`, not a command, so
    // this opens a *second* popup - stacked over `l`, which is what
    // `transient--do-stack` does and what #80 taught the engine. Its rows
    // fill `*magit-shortlog*`, the one buffer here that is not a section
    // outline. See `shortlog_actions`.
    row!("s", "Other", "shortlog", dispatch OPEN_SHORTLOG),
];

macro_rules! refresh_row {
    ($key:literal, $group:literal, $help:literal, dispatch $tag:expr) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: refresh_always,
            enabled: refresh_always,
            command: Command::Dispatch($tag),
        }
    };
    ($key:literal, $group:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: refresh_always,
            enabled: refresh_never,
            command: Command::Dispatch(UNIMPLEMENTED),
        }
    };
}

/// `magit-log-refresh`'s action rows, dumped at `transient-default-level`
/// 4 - real Magit's `[Refresh]` and `[Margin]` groups carry no `:if` at
/// all (every row in them is always *listed*), and only `[Toggle]` is
/// `:if-mode magit-log-mode` on the whole group.
///
/// **`Ctx` here is [`RefreshBuffer`], not the `Option<String>` the `l`
/// popup's own `ACTIONS` table uses** - `Modal::LogRefresh` and
/// `Modal::LogMenu` are separate enum variants free to carry different
/// Transient types, and this one needs to know which of magit's three
/// reachable buffers (#166) opened it, since two of its rows
/// (`REFRESH_BUFFER`, `SET_DEFAULTS`) call straight into log-buffer-only
/// methods (`App::log`, `App::open_log_with`) that panic or silently
/// re-point the session if reached from anywhere else.
///
/// **Every row is listed everywhere except `[Toggle] b`, which magit
/// itself hides outside the log buffer.** Whether a listed row is *apt*
/// is a separate, per-row question - see each one below.
///
/// Stated as the *complement* on purpose: naming the live set is what
/// this sentence did through three separate staleness episodes - "only
/// `g` runs" before `L`/`d` were wired up, "`g`, `L`, `l` and `d`" before
/// `x`, and "`g`, `L`, `l`, `d` and `x`" before `s` - each time while the
/// paragraph itself was *about* quantifiers going stale. The dim set is
/// the half that shrinks toward empty and then stops; the live set grows
/// with every feature. `the_log_refresh_popup_partitions_its_rows_into_a_named_live_set`
/// (log buffer) and the per-buffer tests in `commit_limit_inherited_buffers.rs`'s
/// sibling are what actually hold the line.
pub const REFRESH_ACTIONS: &[TransientAction<dyn GitService, RefreshBuffer, GitError>] = &[
    // Generic in every buffer that reaches this popup: magit's own `g`
    // here is just `(magit-refresh)`, the same thing plain `g` runs
    // anywhere. `App::open_l_popup`'s dispatch handler branches on which
    // buffer this is - the log buffer's own re-read (`open_log_with`,
    // which also honours the switches this popup edits) versus a plain
    // `App::refresh()` for the other two, which have no switches here to
    // apply.
    refresh_row!("g", "Refresh", "buffer", dispatch REFRESH_BUFFER),
    // `transient-set-and-exit`, and reading it as a lesser grade of `w`
    // below is wrong: `transient-set`'s own docstring is "Set active
    // transient's value **for this Emacs session**", and
    // `magit-log--set-value` without its SAVE argument is
    // `(put mode 'magit-log-current-arguments args)` - pure in-memory,
    // no file. Nothing about wagit's no-configuration rule ruled it out,
    // and the dim reason recorded here for a long time said it did.
    //
    // It writes clause **3** of `magit-log--get-value`'s cascade, so it
    // could not land before clauses 1-2 did (#105): those read the
    // showing buffer's own arguments and outrank it, which is the
    // commonest case a user presses this in. It is also `g` plus that
    // write - `magit-log--set-value` ends with `(setq
    // magit-buffer-log-args args)` and `(magit-refresh)`.
    //
    // **Dim outside the log buffer** - not absent, since magit shows it
    // unconditionally - because wagit's cascade (#105) has a clause for
    // `magit-log-mode` alone; the status and log-select buffers have no
    // `[Arguments]` group here to write a default for in the first place
    // (that reduced group is its own gap - #166's own write-up records
    // it rather than approximating it).
    TransientAction {
        key: "s",
        group: "Refresh",
        help: "buffer and set defaults",
        available: refresh_always,
        enabled: only_log,
        command: Command::Dispatch(SET_DEFAULTS),
    },
    // `transient-save-and-exit`, which reaches `transient-save-values`
    // and writes `transient-values.el`. wagit writes no configuration
    // anywhere - the same call the remote popup's Variables group makes -
    // so this one is permanent.
    refresh_row!("w", "Refresh", "buffer and save defaults"),
    refresh_row!("L", "Margin", "Toggle visibility", dispatch TOGGLE_MARGIN),
    refresh_row!("l", "Margin", "Cycle style", dispatch CYCLE_MARGIN_STYLE),
    refresh_row!("d", "Margin", "Toggle details", dispatch TOGGLE_MARGIN_DETAILS),
    // `magit-toggle-log-margin-style`. The numbers are one `git show
    // --shortstat` per commit - magit's own docstring calls the style
    // "experimental and rather slow" - so wagit resolves them with a
    // *read* rather than while drawing, the cherry buffer's own
    // precedent for author and date. The read fills the entries already
    // held rather than re-running the log, because
    // `magit-set-buffer-margins` re-formats washed sections and does not
    // re-read either.
    //
    // **Dim in the status buffer alone.** Both the log and log-select
    // buffers carry a `LogBuffer` with its own `margin_shortstat`; the
    // status buffer's commit rows (Recent/Unpushed/Unpulled) have no
    // per-buffer shortstat state and no read that would fill one. Magit
    // shows this row unconditionally, so dim rather than absent.
    TransientAction {
        key: "x",
        group: "Margin",
        help: "Toggle shortstat",
        available: refresh_always,
        enabled: log_or_select,
        command: Command::Dispatch(TOGGLE_SHORTSTAT),
    },
    // `magit-toggle-buffer-lock` binds a buffer to its current subject so
    // a later command opens a second one instead. wagit has one pane and
    // one buffer per kind, so there is nothing to lock it against -
    // permanently dim wherever it is listed at all, and magit's own
    // `[:if-mode magit-log-mode ...]` on the whole group is what makes it
    // listed only in the log buffer.
    TransientAction {
        key: "b",
        group: "Toggle",
        help: "buffer lock",
        available: only_log,
        enabled: refresh_never,
        command: Command::Dispatch(UNIMPLEMENTED),
    },
];
