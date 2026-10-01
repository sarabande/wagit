//! `magit-git-mergetool`'s `["Settings"]` group - the sub-popup `! m`
//! opens under a prefix argument (magit-extras.el:46-70).
//!
//! ```text
//! [Settings]
//!   -t Override mergetool        (--tool=)
//!   =t merge.guitool
//!   =T merge.tool
//!   -r mergetool.hideResolved
//!   -b mergetool.keepBackup
//!   -k mergetool.keepTemporaries
//!   -w mergetool.writeToTemp
//! [Actions]
//!    m Invoke mergetool
//! ```
//!
//! **The gate is decided when the row is pressed**, which is why this
//! needed no sequence-carried prefix the way `C -s` and `o k` did:
//!
//! ```elisp
//! (if (and (not (eq transient-current-command 'magit-git-mergetool))
//!          current-prefix-arg)
//!     (list nil nil t)
//!   (list (magit-read-unmerged-file "Resolve")
//!         (transient-args 'magit-git-mergetool)))
//! ```
//!
//! The first conjunct is what stops the popup reopening itself: pressing
//! `m` *inside* this group invokes the tool rather than opening the group
//! again, however the prefix stands. wagit reproduces that structurally -
//! this table's own `m` runs, and only `run_actions`' `m` can open it.
//!
//! **Seven rows, three shapes, all of which wagit already had.** `-t` is
//! a `transient-option` reading over `git mergetool --tool-help`; `=t`
//! and `=T` are `magit--git-variable` writing the same list to a config
//! key; and the four `-r`/`-b`/`-k`/`-w` are `magit--git-variable:boolean`,
//! which is `magit--git-variable:choices` with `("true" "false")` - the
//! cycling infix `M`'s `O`/`h` already use.
//!
//! **Every one carries `:global t`**, so they read and write `--global`.
//! That is not cosmetic: the ordinary read consults the whole cascade and
//! would show a repository-local value about to be replaced globally,
//! which is the rule `M`'s own variable rows already follow.

use crate::transient::{Command, Match, Options, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

/// Nothing: the group is about configuration, not about a subject.
pub type Ctx = ();

pub const INVOKE: u8 = 0;
pub const SET_GUITOOL: u8 = 1;
pub const SET_TOOL: u8 = 2;
pub const CYCLE_HIDE_RESOLVED: u8 = 3;
pub const CYCLE_KEEP_BACKUP: u8 = 4;
pub const CYCLE_KEEP_TEMPORARIES: u8 = 5;
pub const CYCLE_WRITE_TO_TEMP: u8 = 6;

fn always(_ctx: &Ctx) -> bool {
    true
}

/// `-t --tool=` and nothing else.
///
/// magit draws all seven of its `["Settings"]` rows in one group, but six
/// of them are `magit--git-variable` infixes - configuration, not
/// arguments - so in wagit they are [`ACTIONS`] rows, the same split `M`'s
/// own Variables group has. This is the one that reaches the command
/// line.
pub const SWITCHES: &[Switch] = &[Switch {
    key: "-t",
    label: "Override mergetool (--tool)",
    enabled: true,
    group: "Settings",
}];

pub const VALUE_OPTIONS: &[&str] = &["-t"];

/// `magit--read-mergetool` (magit-extras.el:90): the tools `git mergetool
/// --tool-help` lists, with REQUIRE-MATCH `t`.
fn tools(service: &dyn GitService) -> Vec<String> {
    service.mergetool_tools().unwrap_or_default()
}

pub const VALUE_READERS: &[crate::transient::ValueReader<dyn GitService>] =
    &[crate::transient::ValueReader {
        chord: "-t",
        items: tools,
        default: None,
        require_match: true,
        always_read: false,
    }];

/// The two `magit--git-variable` rows, and the four boolean ones. A
/// variable row's label **is** its variable name, which is what magit
/// shows once `transient-format-description` has substituted it.
macro_rules! variable {
    ($key:literal, $name:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: "Settings",
            help: $name,
            available: always,
            enabled: always,
            command: Command::DispatchSteps {
                tag: $tag,
                steps: TOOL_STEPS,
            },
        }
    };
}

macro_rules! cycle {
    ($key:literal, $name:literal, $tag:expr) => {
        TransientAction {
            key: $key,
            group: "Settings",
            help: $name,
            available: always,
            enabled: always,
            command: Command::Dispatch($tag),
        }
    };
}

/// `magit--read-mergetool` again, for the two rows that *write* their
/// answer to a config key rather than passing it along.
///
/// A `Step` rather than `Command::DispatchInput`, because that primitive
/// offers no candidates and this reader has REQUIRE-MATCH `t` - #42's
/// rule is that a picker's offered set is its accepted set.
const TOOL_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Select mergetool (empty to unset)",
    items: Some(|service, _ctx, _answers| tools(service)),
    initial: None,
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
}];

/// `magit--git-variable:boolean` is `magit--git-variable:choices` with
/// `("true" "false")` (magit-transient.el:48), so these cycle rather than
/// read - the same shape `M`'s `O`/`h` take.
///
/// The `:default` each row declares is display-only: magit's
/// `transient-format-value` shows it when the variable is unset and the
/// read never consults it, so wagit skips it as it skips the others'.
pub fn cycle_for(tag: u8) -> Option<(&'static str, &'static [&'static str])> {
    Some(match tag {
        CYCLE_HIDE_RESOLVED => ("mergetool.hideResolved", &["true", "false"]),
        CYCLE_KEEP_BACKUP => ("mergetool.keepBackup", &["true", "false"]),
        CYCLE_KEEP_TEMPORARIES => ("mergetool.keepTemporaries", &["true", "false"]),
        CYCLE_WRITE_TO_TEMP => ("mergetool.writeToTemp", &["true", "false"]),
        _ => return None,
    })
}

/// Which config key a *reading* row writes.
pub fn variable_for(tag: u8) -> Option<&'static str> {
    Some(match tag {
        SET_GUITOOL => "merge.guitool",
        SET_TOOL => "merge.tool",
        _ => return None,
    })
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    variable!("=t", "merge.guitool", SET_GUITOOL),
    variable!("=T", "merge.tool", SET_TOOL),
    cycle!("-r", "mergetool.hideResolved", CYCLE_HIDE_RESOLVED),
    cycle!("-b", "mergetool.keepBackup", CYCLE_KEEP_BACKUP),
    cycle!("-k", "mergetool.keepTemporaries", CYCLE_KEEP_TEMPORARIES),
    cycle!("-w", "mergetool.writeToTemp", CYCLE_WRITE_TO_TEMP),
    // `(" m" "Invoke mergetool" magit-git-mergetool)` - the key really is
    // written with a leading space in magit's layout, which transient
    // strips; the row is reached with a plain `m`.
    TransientAction {
        key: "m",
        group: "Actions",
        help: "Invoke mergetool",
        available: always,
        enabled: always,
        command: Command::Dispatch(INVOKE),
    },
];

/// `--tool=` as the invocation sees it.
pub fn tool_from(options: &Options) -> Option<String> {
    options.value("-t").map(str::to_string)
}
