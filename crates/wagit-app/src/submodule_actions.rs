//! `o`, magit's `magit-submodule`.
//!
//! Seven switches and nine rows, and **each row passes only a subset of
//! the switches**: `magit-submodule-arguments` takes a filter list per
//! suffix, so Populate sees only `--recursive` even when `--force` is on.
//! That split is reproduced in `wagit-git`'s `SubmoduleFilter` rather than
//! here, since it is about argv.
//!
//! **The row labels are magit's own, and they name the git command.** Each
//! suffix carries a `:description` like
//! `"Populate       git submodule update --init [--recursive]"`, and a
//! `magit--git-submodule-suffix` faces the bracketed arguments by whether
//! they are currently on. wagit has no per-fragment facing inside a row
//! label, so the text is reproduced and the highlighting is not - the
//! switch list above already says which arguments are set. Magit wraps
//! Update's description onto two lines; wagit's rows are one line each, so
//! it is joined.
//!
//! Which modules a row offers is magit's own predicate: Register and
//! Populate want modules with **no** working directory
//! (`magit-module-no-worktree-p`), Update and Synchronize want ones that
//! have one, and Unpopulate and Remove take either - a module can be
//! registered without being populated, so `deinit` still has work to do.
//!
//! **No row here reads a region, and that is #132's finding rather than
//! its remaining work.** Five of these rows share `magit-module-confirm`,
//! whose first move is `(magit-region-values 'module)`, and `k`'s own
//! reader is `(magit-region-values 'magit-module-section t)` - so on paper
//! every one of them has a region branch. Neither can fire under this
//! configuration: a `module` section is inserted only by
//! `magit-insert-modules`, whose docstring says it "isn't part of
//! `magit-status-sections-hook`'s default value", and the modules-list
//! buffer is `tabulated-list-mode`, which has no sections at all. wagit
//! draws that listing as an outline for want of a table widget, so a
//! region *is* selectable there - which is exactly why these rows must go
//! on ignoring it. Building the branch would put behaviour in wagit that
//! no magit key can reach, the converse-parity violation #10 was about.
//!
//! `l` List modules opens the modules-list buffer -
//! `crate::submodule_list_buffer`, magit's `magit-submodule-list-mode`
//! (derives `magit-repolist-mode` <- `tabulated-list-mode`, a dedicated
//! buffer - the section-based alternative real magit also has,
//! `magit-insert-modules`/`-overview`, sits outside the default
//! `magit-status-sections-hook` in stock magit and in the reference
//! machine's Doom alike, so it was never a candidate). The row was dim until issue #100's
//! wayfinder split (#101-#104): the stated reason ("wagit's buffers are
//! outlines, not tables") was wrong - the refs buffer already proves
//! width-computed columns render fine inside a section outline - and the
//! real wall was narrower than that framing suggested besides.
//!
//! **Full column parity landed across #101-#103: Path, Version, Branch,
//! the four ahead/behind columns, stash count, branch count** - populated
//! modules only, sorted ascending by path
//! (`magit-submodule-list-sort-key`'s own default). Every column past Path
//! is a read scoped to the module's own directory (`git -C <module> ...`,
//! the pattern `submodule_is_dirty`/`submodule_stash` already use - an
//! earlier framing of this as needing a new "open a second repository"
//! capability overstated it) - see
//! `wagit_domain::types::SubmoduleListEntry` for what each field means.
//! **The four ahead/behind columns read blank, not `0`, when their
//! reference doesn't resolve** for a module (no upstream configured, or
//! no `pushRemote`/`pushDefault`) - magit's own `and$` short-circuit,
//! confirmed against a live dump: a module with an auto-set upstream but
//! no push-remote (the ordinary state right after `git submodule add`)
//! reads `0`/`0` on the upstream pair and blank on the push-remote pair.
//! Stash count and branch count are unconditional - `0` there is a real,
//! valid count, never blank.
//!
//! `RET` on a row is `magit-repolist-status` (#104): a real
//! cross-repository visit, re-pointing the whole session at that module
//! through the same `App::take_reopen` the worktree and clone visits use.
//! That completes the family - **this popup has no unimplemented rows
//! left**.
//!
//! `magit-submodule-list-mode-map` binds nothing of its own; everything
//! else comes from `magit-repolist-mode-map` and, through its `:parent`,
//! `tabulated-list-mode-map`. Dumped rather than recalled, the repolist
//! half is `C-m` status, `m`/`u` mark/unmark, `f` fetch-marked, `5`
//! find-file-other-frame and a `dired-jump` remap - all declined: the
//! marking pair and the fetch that consumes it need a multi-select cursor
//! wagit has nowhere (the wall `K`'s region case already hit), and the
//! last two need a second window and a file manager respectively. From
//! the parent map, `n`/`p`/`q`/`g` already match what every wagit buffer
//! does, and `S` `tabulated-list-sort` plus `{`/`}`/`M-<left>`/
//! `M-<right>` (narrow/widen/step columns) are declined for a shared
//! reason: they operate on the *column at point*, and wagit's cursor
//! addresses rows only. A fixed Path-ascending default stands in for the
//! sort, matching `magit-submodule-list-sort-key`'s own initial value.

use crate::transient::{Command, Match, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::SubmoduleArgs;

/// `k` hands a tag back rather than running: magit checks each module for
/// uncommitted changes first and either refuses it or asks, and both
/// answers are the session's to give.
pub const REMOVE: u8 = 1;
/// `l` - hands a tag back rather than running a job: what a read produces
/// is a buffer, the same rule the stash popup's own `l` follows. Needs no
/// module at point; `magit-list-submodules` takes no argument.
pub const LIST: u8 = 2;

pub type Ctx = ();

fn always(_ctx: &Ctx) -> bool {
    true
}

macro_rules! live {
    ($key:literal, $label:literal) => {
        Switch {
            key: $key,
            label: $label,
            enabled: true,
            group: "Arguments",
        }
    };
}

pub const SWITCHES: &[Switch] = &[
    live!("-f", "Force (--force)"),
    live!("-r", "Recursive (--recursive)"),
    live!("-N", "Do not fetch (--no-fetch)"),
    live!("-C", "Checkout tip (--checkout)"),
    live!("-R", "Rebase onto tip (--rebase)"),
    live!("-M", "Merge tip (--merge)"),
    live!("-U", "Use upstream tip (--remote)"),
];

pub fn args_from(options: &crate::transient::Options) -> SubmoduleArgs {
    SubmoduleArgs {
        force: options.contains("-f"),
        recursive: options.contains("-r"),
        no_fetch: options.contains("-N"),
        checkout: options.contains("-C"),
        rebase: options.contains("-R"),
        merge: options.contains("-M"),
        remote: options.contains("-U"),
    }
}

/// Modules with no working directory - what Register and Populate exist to
/// give one to.
fn unpopulated<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    modules(service, |populated| !populated)
}

/// Modules that have a working directory, which Update and Synchronize
/// need in order to act inside one.
fn populated<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    modules(service, |populated| populated)
}

/// Every module, populated or not. Magit's Unpopulate deliberately does
/// not filter: `deinit` also removes the url a `register` left behind, so
/// it has work to do on a module with no worktree.
fn any_module<C>(service: &dyn GitService, _ctx: &C, _answers: &[String]) -> Vec<String> {
    modules(service, |_| true)
}

fn modules(service: &dyn GitService, keep: impl Fn(bool) -> bool) -> Vec<String> {
    service
        .list_submodules()
        .unwrap_or_default()
        .into_iter()
        .filter(|module| keep(module.populated))
        .map(|module| module.path)
        .collect()
}

/// `magit-submodule-add`'s three questions: a url, then a path
/// *prefilled from the url*, then a name prefilled from the path.
///
/// `magit-submodule-read-path` is a `read-directory-name` seeded with the
/// url's last component (its regexp is `\\([^./]+\\)\\(\\.git\\)?$`), and
/// `magit-submodule-read-name-for-path` offers the path as the name.
const ADD_STEPS: &[Step<dyn GitService, Ctx>] = &[
    Step {
        require_match: Match::Free,
        prompt: "Add submodule (remote url)",
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: None,
        initial: None,
    },
    Step {
        require_match: Match::Free,
        prompt: "Add submodules at path",
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: None,
        initial: Some(|_service, _ctx, answers| {
            path_from_url(answers.first().map(String::as_str).unwrap_or_default())
        }),
    },
    Step {
        require_match: Match::Free,
        prompt: "Submodule name",
        prompt_for: None,
        answered_by: None,
        answered_by_ctx: None,
        choices: None,
        items: None,
        initial: Some(|_service, _ctx, answers| answers.get(1).cloned().unwrap_or_default()),
    },
];

/// The url's last component, minus a trailing `.git` - magit's own
/// `\\([^./]+\\)\\(\\.git\\)?$`, which is why a trailing slash is ignored
/// and a dot ends the match.
pub fn path_from_url(url: &str) -> String {
    let trimmed = url.trim_end_matches('/').trim_end_matches(".git");
    trimmed
        .rsplit(['/', ':'])
        .next()
        .unwrap_or(trimmed)
        .to_string()
}

macro_rules! module_row {
    ($key:literal, $help:literal, $items:expr, $run:expr) => {
        TransientAction {
            key: $key,
            group: "One module actions",
            help: $help,
            available: always,
            enabled: always,
            command: Command::Steps {
                steps: $items,
                on_submit: $run,
            },
        }
    };
}

const REGISTER_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Register",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(unpopulated),
    initial: None,
}];
const POPULATE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Populate",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(unpopulated),
    initial: None,
}];
const UPDATE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Update",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(populated),
    initial: None,
}];
const SYNC_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Synchronize",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(populated),
    initial: None,
}];
const UNPOPULATE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Unpopulate",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(any_module),
    initial: None,
}];
pub const REMOVE_STEPS: &[Step<dyn GitService, Ctx>] = &[Step {
    require_match: Match::Exact,
    prompt: "Remove module",
    prompt_for: None,
    answered_by: None,
    answered_by_ctx: None,
    choices: None,
    items: Some(any_module),
    initial: None,
}];

fn module(answers: &[String]) -> Option<&str> {
    answers
        .first()
        .map(String::as_str)
        .filter(|module| !module.is_empty())
}

pub const ACTIONS: &[TransientAction<dyn GitService, Ctx, GitError>] = &[
    module_row!(
        "a",
        "Add            git submodule add [--force]",
        ADD_STEPS,
        |service, _ctx, options, answers| {
            let (Some(url), Some(path)) = (answers.first(), answers.get(1)) else {
                return Ok(());
            };
            if url.is_empty() || path.is_empty() {
                return Ok(());
            }
            service.submodule_add(
                url,
                path,
                answers.get(2).map(String::as_str),
                &args_from(options),
            )
        }
    ),
    module_row!(
        "r",
        "Register       git submodule init",
        REGISTER_STEPS,
        |service, _ctx, _options, answers| {
            match module(answers) {
                Some(m) => service.submodule_register(m),
                None => Ok(()),
            }
        }
    ),
    module_row!(
        "p",
        "Populate       git submodule update --init [--recursive]",
        POPULATE_STEPS,
        |service, _ctx, options, answers| {
            match module(answers) {
                Some(m) => service.submodule_populate(m, &args_from(options)),
                None => Ok(()),
            }
        }
    ),
    module_row!(
        "u",
        "Update         git submodule update [--force] [--no-fetch] \
         [--remote] [--recursive] [--checkout|--rebase|--merge]",
        UPDATE_STEPS,
        |service, _ctx, options, answers| {
            match module(answers) {
                Some(m) => service.submodule_update(m, &args_from(options)),
                None => Ok(()),
            }
        }
    ),
    module_row!(
        "s",
        "Synchronize    git submodule sync [--recursive]",
        SYNC_STEPS,
        |service, _ctx, options, answers| {
            match module(answers) {
                Some(m) => service.submodule_synchronize(m, &args_from(options)),
                None => Ok(()),
            }
        }
    ),
    module_row!(
        "d",
        "Unpopulate     git submodule deinit [--force]",
        UNPOPULATE_STEPS,
        |service, _ctx, options, answers| {
            match module(answers) {
                Some(m) => service.submodule_unpopulate(m, &args_from(options)),
                None => Ok(()),
            }
        }
    ),
    TransientAction {
        key: "k",
        group: "One module actions",
        help: "Remove",
        available: always,
        enabled: always,
        command: Command::DispatchSteps {
            tag: REMOVE,
            steps: REMOVE_STEPS,
        },
    },
    TransientAction {
        key: "l",
        group: "Populated modules actions",
        help: "List modules",
        available: always,
        enabled: always,
        command: Command::Dispatch(LIST),
    },
    TransientAction {
        key: "f",
        group: "Populated modules actions",
        help: "Fetch modules",
        available: always,
        enabled: always,
        command: Command::Immediate(|service, _ctx, _options| service.fetch_modules()),
    },
];

#[cfg(test)]
mod tests {
    use super::path_from_url;

    /// `magit-submodule-read-path` seeds the path prompt with the url's
    /// last component, by `\\([^./]+\\)\\(\\.git\\)?$` - so a `.git` suffix
    /// goes and a trailing slash is ignored.
    #[test]
    fn the_path_is_offered_from_the_urls_last_component() {
        for (url, expected) in [
            ("https://example.com/owner/widgets.git", "widgets"),
            ("git@example.com:owner/widgets.git", "widgets"),
            ("https://example.com/owner/widgets/", "widgets"),
            ("../widgets", "widgets"),
            ("widgets", "widgets"),
        ] {
            assert_eq!(path_from_url(url), expected, "for {url}");
        }
    }
}
