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

use crate::transient::{Command, Match, Step, Switch, TransientAction};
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
        label: "Insert base commit (--base)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m v",
        label: "Reroll count (--reroll-count)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m d r",
        label: "Insert range-diff (--range-diff)",
        enabled: true,
        group: "Patch arguments",
    },
    Switch {
        key: "C-m p",
        label: "Subject Prefix (--subject-prefix)",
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
        label: "Output directory (--output-directory)",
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
        label: "Diff algorithm (--diff-algorithm)",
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

/// What `magit-patch-create` resolves before it reads anything: the
/// commits a region covers, in row order (#130).
///
/// `(magit-region-values 'commit t)` - **commits only**, where
/// `magit-diff--dwim`'s own reader one file over passes `'(commit branch)`.
/// A region of refs-buffer branch rows therefore answers `d d` and not
/// this row, which is why `ContextProvider` has two readers rather than
/// one shared by both.
///
/// Resolved when the popup opens rather than per keypress, as every other
/// popup's scope is: nothing can change the region while a popup is up,
/// since it consumes every key.
#[derive(Clone)]
pub struct CreateCtx {
    pub region: Vec<String>,
}

fn create_always(_ctx: &CreateCtx) -> bool {
    true
}

/// Whether the region has already answered the range read - magit's
/// `if-let`, as a [`Step`] predicate.
fn region_answers(ctx: &CreateCtx) -> bool {
    !ctx.region.is_empty()
}

/// The range `magit-patch-create` formats, from whichever of its two arms
/// answered (magit-patch.el:104):
///
/// ```elisp
/// (if-let ((revs (magit-region-values 'commit t)))
///     (concat (car (last revs)) "^.." (car revs))
///   (let ((range (magit-read-range-or-commit "Create patches for range or commit")))
///     (if (string-search ".." range) range (format "%s~..%s" range range))))
/// ```
///
/// Both arms turn one *endpoint* into a range that includes it - the
/// region's `^` and the bare answer's `~` - because `git format-patch
/// <rev>` on its own means `<rev>..HEAD`, a different set of patches.
fn create_range(ctx: &CreateCtx, answer: Option<&String>) -> Option<String> {
    if let (Some(newest), Some(oldest)) = (ctx.region.first(), ctx.region.last()) {
        return Some(format!("{oldest}^..{newest}"));
    }
    let answer = answer.filter(|range| !range.is_empty())?;
    Some(if answer.contains("..") {
        answer.clone()
    } else {
        format!("{answer}~..{answer}")
    })
}

/// Magit reads the range from the region *or* asks - and wagit's popup
/// now resolves the region too, so this is the `if-let`'s second arm
/// alone: `Step::answered_by_ctx` skips it outright when the region has
/// answered (#130), which is the same engine hook `A`/`V` use.
const CREATE_STEPS: &[Step<dyn GitService, CreateCtx>] = &[Step {
    require_match: Match::NonEmpty,
    prompt: "Create patches for range",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: Some(region_answers),
    choices: None,
    items: Some(|service, _ctx, _answers| wagit_domain::branch::checkout_candidates(service)),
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
            on_submit: |service, ctx, options, answers| {
                let Some(range) = create_range(ctx, answers.first()) else {
                    return Ok(());
                };
                service.format_patch(&range, &create_args_from(options))
            },
        },
    }];
