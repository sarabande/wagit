//! `W`, magit's `magit-patch`, and `magit-patch-create` - the prefix its
//! `c` row opens.
//!
//! `W` itself has no arguments and five rows, two of which reach popups
//! that already exist: `w` opens `magit-am` and `a` opens
//! `magit-patch-apply`, the same prefix `w a` opens.
//!
//! **`magit-patch-create` is where magit's `C-m` chords live.** Seven of
//! its arguments are bound behind `RET` - which magit writes `C-m` - and
//! two of them, `C-m d r` and `C-m r`, differ only in a middle keystroke.
//! That is what made a chord a *sequence* keying its own argument rather
//! than a prefix char plus one more.
//!
//! Its `[Mail arguments]` group is entirely `:level 6`, so Doom shows it
//! empty and wagit shows nothing. Its `[Diff arguments]` group **shares
//! `magit-diff`'s own infixes** - the same sharing `d` and `D` already
//! have - which is why `-M`/`-C`/`--diff-algorithm=` run here while the
//! `d` popup leaves them dim: there they would need gix rewrite tracking,
//! here they are flags on a `git format-patch` that wagit shells out to.

use crate::transient::{Command, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::PatchCreateArgs;

/// `W`'s rows that open another popup, and `s`, which needs the showing
/// diff buffer and so is the session's.
pub const OPEN_CREATE: u8 = 1;
pub const OPEN_AM: u8 = 2;
pub const OPEN_APPLY: u8 = 3;
pub const SAVE: u8 = 4;
pub const UNIMPLEMENTED: u8 = 255;

/// Whether a diff buffer is showing - `magit-patch-save` refuses
/// elsewhere with `"Only diff buffers can be saved as patches"`.
pub type Ctx = bool;

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
}
fn in_diff_buffer(ctx: &Ctx) -> bool {
    *ctx
}

pub const ROOT_ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    TransientAction {
        key: "c",
        group: "Actions",
        help: "Create patches",
        available: always,
        enabled: always,
        command: Command::Dispatch(OPEN_CREATE),
    },
    TransientAction {
        key: "w",
        group: "Actions",
        help: "Apply patches",
        available: always,
        enabled: always,
        command: Command::Dispatch(OPEN_AM),
    },
    TransientAction {
        key: "a",
        group: "Actions",
        help: "Apply plain patch",
        available: always,
        enabled: always,
        command: Command::Dispatch(OPEN_APPLY),
    },
    TransientAction {
        key: "s",
        group: "Actions",
        help: "Save diff as patch",
        available: always,
        // Magit's own gate: `magit-patch-save` is a `user-error` outside a
        // diff buffer, there being no diff to save.
        enabled: in_diff_buffer,
        command: Command::Dispatch(SAVE),
    },
    TransientAction {
        key: "r",
        group: "Actions",
        help: "Request pull",
        available: always,
        // `magit-request-pull` runs `git request-pull` and inserts its
        // output into a *mail draft* (`compose-mail`, then
        // `message-goto-body`). The git half is one command; the command
        // is "compose a mail containing this", and wagit has nowhere to
        // host a composer - the same wall as `e`/`E` ediff.
        enabled: never,
        command: Command::Dispatch(UNIMPLEMENTED),
    },
];

/// `magit-patch-create`'s own arguments. Seven behind `C-m`, five shared
/// with `magit-diff`.
pub const CREATE_SWITCHES: &[Switch] = &[
    Switch {
        key: "C-m b",
        label: "Insert base commit (--base=)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m v",
        label: "Reroll count (--reroll-count=)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m d r",
        label: "Insert range-diff (--range-diff=)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m p",
        label: "Subject Prefix (--subject-prefix=)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m r",
        label: "RFC subject prefix (--rfc)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m l",
        label: "Add cover letter (--cover-letter)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m o",
        label: "Output directory (--output-directory=)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "-U",
        label: "Context lines (-U)",
        enabled: true,
        group: "Diff arguments",
    },
    Switch {
        key: "-M",
        label: "Detect renames (-M)",
        enabled: true,
        group: "Diff arguments",
    },
    Switch {
        key: "-C",
        label: "Detect copies (-C)",
        enabled: true,
        group: "Diff arguments",
    },
    Switch {
        key: "-A",
        label: "Diff algorithm (--diff-algorithm=)",
        enabled: true,
        group: "Diff arguments",
    },
    Switch {
        key: "--",
        label: "Limit to files (--)",
        enabled: true,
        group: "Diff arguments",
    },
];

/// Everything but `--rfc` and `--cover-letter`, which are plain toggles.
pub const CREATE_VALUE_OPTIONS: &[&str] = &[
    "C-m b", "C-m v", "C-m d r", "C-m p", "C-m o", "-U", "-M", "-C", "-A", "--",
];

/// `--subject-prefix=` and `--rfc` are magit's one `:incompatible` pair
/// here - `--rfc` *is* a subject prefix.
pub const CREATE_INCOMPATIBLE: &[&[&str]] = &[&["C-m p", "C-m r"]];

pub fn create_args_from(options: &crate::transient::Options) -> PatchCreateArgs {
    PatchCreateArgs {
        base: options.value("C-m b").map(str::to_string),
        reroll_count: options.value("C-m v").map(str::to_string),
        range_diff: options.value("C-m d r").map(str::to_string),
        subject_prefix: options.value("C-m p").map(str::to_string),
        rfc: options.contains("C-m r"),
        cover_letter: options.contains("C-m l"),
        output_directory: options.value("C-m o").map(str::to_string),
        context: options.value("-U").map(str::to_string),
        detect_renames: options.value("-M").map(str::to_string),
        detect_copies: options.value("-C").map(str::to_string),
        diff_algorithm: options.value("-A").map(str::to_string),
        files: options
            .value("--")
            .map(|text| text.split_whitespace().map(str::to_string).collect())
            .unwrap_or_default(),
    }
}

pub type CreateCtx = ();

fn create_always(_ctx: &CreateCtx) -> bool {
    true
}

/// Magit reads the range from the region or point; wagit has no commit
/// selection inside a popup, so it asks - the same one question
/// `magit-patch-create` falls back to.
const CREATE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Create patches for range",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(|service, _answers| wagit_domain::branch::checkout_candidates(service)),
    initial: None,
}];

pub const CREATE_ACTIONS: &[TransientAction<dyn GitService, CreateCtx, GitError>] =
    &[TransientAction {
        key: "c",
        group: "Actions",
        help: "Create patches",
        available: create_always,
        enabled: create_always,
        command: Command::Steps {
            steps: CREATE_STEPS,
            on_submit: |service, _ctx, options, answers| {
                let Some(range) = answers.first().filter(|r| !r.is_empty()) else {
                    return Ok(());
                };
                service.format_patch(range, &create_args_from(options))
            },
        },
    }];
