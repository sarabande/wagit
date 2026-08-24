//! The magit-log (`l`) popup's rows, ported from a real Magit's own
//! log-transient layout (dumped from headless Emacs).
//!
//! **12 of the 18 switches run**, and so do four of the action rows. The
//! six dim switches are exactly the ones that change git's *output shape*
//! rather than its selection (`-p`, `-s`, `-c`, `=S`, `-h`, `-L`), which
//! is why the rest were nearly free once the read went through the CLI.
//!
//! This comment said "only `l` ... is enabled; every switch and every
//! other action is a real Magit row wagit doesn't implement yet" until
//! 2026-08-23 - true when written, falsified by the switches landing, and
//! never revised. Name the live set rather than writing "every".

use crate::transient::{Command, Options, Switch, TransientAction};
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
    Switch {
        key: "-L",
        label: "Trace line evolution (-L)",
        enabled: false,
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
    Switch {
        key: "-c",
        label: "Show graph in color (--color)",
        enabled: false,
        group: "Formatting",
    },
    Switch {
        key: "-d",
        label: "Show refnames (--decorate)",
        enabled: true,
        group: "Formatting",
    },
    Switch {
        key: "=S",
        label: "Show signatures (--show-signature)",
        enabled: false,
        group: "Formatting",
    },
    Switch {
        key: "-h",
        label: "Show header (++header)",
        enabled: false,
        group: "Formatting",
    },
    Switch {
        key: "-p",
        label: "Show diffs (--patch)",
        enabled: false,
        group: "Formatting",
    },
    Switch {
        key: "-s",
        label: "Show diffstats (--stat)",
        enabled: false,
        group: "Formatting",
    },
];

/// `-n`, `-A`, `-F`, `-G`, `-S` and `--` read a value rather than
/// toggling - transient's `transient-option`.
pub const VALUE_OPTIONS: &[&str] = &["-n", "-A", "-F", "-G", "-S", "--"];

/// `-o` cycles, as magit's `transient-switches` infix does.
pub const CHOICE_OPTIONS: &[(&str, &[&str])] = &[(
    "-o",
    &["--topo-order", "--author-date-order", "--date-order"],
)];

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
/// prefix. That is harmless only while `=S` stays dimmed (it wants a gpg
/// passphrase wagit cannot host); implementing it means keying `Options` by
/// the whole chord instead.
pub fn args_from(options: &Options) -> LogArgs {
    LogArgs {
        limit: options
            .value("-n")
            .and_then(|text| text.parse().ok())
            .unwrap_or(256),
        graph: options.contains("-g"),
        decorate: options.contains("-d"),
        reverse: options.contains("-r"),
        simplify_by_decoration: options.contains("-D"),
        order: options.value("-o").and_then(order_from),
        author: options.value("-A").map(str::to_string),
        grep: options.value("-F").map(str::to_string),
        search_changes: options.value("-G").map(str::to_string),
        search_occurrences: options.value("-S").map(str::to_string),
        follow: options.contains("-f"),
        paths: options
            .value("--")
            .map(|text| text.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default(),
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
    options.set("-n", &args.limit.to_string());
    for (on, chord) in [
        (args.graph, "-g"),
        (args.decorate, "-d"),
        (args.reverse, "-r"),
        (args.simplify_by_decoration, "-D"),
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
    ] {
        if let Some(value) = value {
            options.set(chord, &value);
        }
    }
    if !args.paths.is_empty() {
        options.set("--", &args.paths.join(" "));
    }
    options
}

/// `[Refresh] g`.
pub const REFRESH_BUFFER: u8 = 1;
/// `[Margin] L`, `magit-toggle-margin`.
pub const TOGGLE_MARGIN: u8 = 2;
/// `[Margin] d`, `magit-toggle-margin-details`.
pub const TOGGLE_MARGIN_DETAILS: u8 = 3;

fn always(_ctx: &()) -> bool {
    true
}
fn never(_ctx: &()) -> bool {
    false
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
    ($key:literal, $group:literal, $help:literal) => {
        TransientAction {
            key: $key,
            group: $group,
            help: $help,
            available: always,
            enabled: never,
            command: Command::Dispatch(UNIMPLEMENTED),
        }
    };
}

pub const ACTIONS: &[TransientAction<dyn GitService, (), GitError>] = &[
    row!("l", "Log", "current", dispatch OPEN_LOG),
    row!("o", "Log", "other"),
    row!("h", "Log", "HEAD"),
    row!("u", "Log", "related"),
    // Magit renders these as an untitled column continuing "Log" - they are
    // log commands over sets of refs, not reflog commands. wagit previously
    // headed them "Reflog" and headed the actual reflog rows "Other",
    // inverting the two.
    row!("L", "", "local branches"),
    row!("b", "", "all branches"),
    row!("a", "", "all references"),
    row!("r", "Reflog", "current"),
    row!("O", "Reflog", "other"),
    row!("H", "Reflog", "HEAD"),
    row!("i", "Wiplog", "index"),
    row!("w", "Wiplog", "worktree"),
    row!("s", "Other", "shortlog"),
];

/// `magit-log-refresh`'s action rows, dumped at `transient-default-level`
/// 4. Its *switches* are `SWITCHES` above - magit shares one
/// `magit-log-infix-arguments` group between `l` and `L`, gated on
/// `magit-log-infix-arguments--show-p` so the full set shows only in a log
/// buffer, which is the only place wagit binds `L`.
///
/// Only `g` runs. `s`/`w` write persisted defaults (transient's
/// `transient-set-and-exit`/`transient-save-and-exit`) and wagit writes no
/// configuration anywhere - the same call the remote popup's Variables
/// group makes. The `[Margin]` four drive magit's margin machinery, which
/// wagit has but does not expose yet. `b` locks a buffer to its subject,
/// and wagit has one pane rather than buffers to lock.
pub const REFRESH_ACTIONS: &[TransientAction<dyn GitService, (), GitError>] = &[
    row!("g", "Refresh", "buffer", dispatch REFRESH_BUFFER),
    row!("s", "Refresh", "buffer and set defaults"),
    row!("w", "Refresh", "buffer and save defaults"),
    row!("L", "Margin", "Toggle visibility", dispatch TOGGLE_MARGIN),
    // `magit-cycle-margin-style` cycles *three* ways - age,
    // age-abbreviated, then a `format-time-string` date - and wagit has no
    // local-time formatting to render the third with. Two thirds of a
    // cycle would read as the whole one.
    row!("l", "Margin", "Cycle style"),
    row!("d", "Margin", "Toggle details", dispatch TOGGLE_MARGIN_DETAILS),
    // `magit-log-format-shortstat-margin` runs `git show --shortstat` per
    // commit; magit's own docstring calls it "experimental and rather
    // slow", and wagit rebuilds rows every frame.
    row!("x", "Margin", "Toggle shortstat"),
    row!("b", "Toggle", "buffer lock"),
];
