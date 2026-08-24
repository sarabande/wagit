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
//! `l` List modules is the one dim row: `magit-list-submodules` opens a
//! `tabulated-list-mode` buffer, a widget wagit has not got - its buffers
//! are section outlines, not tables.

use crate::transient::{Command, Step, Switch, TransientAction};
use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::SubmoduleArgs;

/// `k` hands a tag back rather than running: magit checks each module for
/// uncommitted changes first and either refuses it or asks, and both
/// answers are the session's to give.
pub const REMOVE: u8 = 1;
pub const UNIMPLEMENTED: u8 = 255;

pub type Ctx = ();

fn always(_ctx: &Ctx) -> bool {
    true
}
fn never(_ctx: &Ctx) -> bool {
    false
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
fn unpopulated(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    modules(service, |populated| !populated)
}

/// Modules that have a working directory, which Update and Synchronize
/// need in order to act inside one.
fn populated(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
    modules(service, |populated| populated)
}

/// Every module, populated or not. Magit's Unpopulate deliberately does
/// not filter: `deinit` also removes the url a `register` left behind, so
/// it has work to do on a module with no worktree.
fn any_module(service: &dyn GitService, _answers: &[String]) -> Vec<String> {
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
const ADD_STEPS: &[Step<dyn GitService>] = &[
    Step {
        prompt: "Add submodule (remote url)",
        prompt_for: None,
        answered_by: None,
        choices: None,
        items: None,
        initial: None,
    },
    Step {
        prompt: "Add submodules at path",
        prompt_for: None,
        answered_by: None,
        choices: None,
        items: None,
        initial: Some(|_service, answers| {
            path_from_url(answers.first().map(String::as_str).unwrap_or_default())
        }),
    },
    Step {
        prompt: "Submodule name",
        prompt_for: None,
        answered_by: None,
        choices: None,
        items: None,
        initial: Some(|_service, answers| answers.get(1).cloned().unwrap_or_default()),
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

const REGISTER_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Register",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(unpopulated),
    initial: None,
}];
const POPULATE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Populate",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(unpopulated),
    initial: None,
}];
const UPDATE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Update",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(populated),
    initial: None,
}];
const SYNC_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Synchronize",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(populated),
    initial: None,
}];
const UNPOPULATE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Unpopulate",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(any_module),
    initial: None,
}];
pub const REMOVE_STEPS: &[Step<dyn GitService>] = &[Step {
    prompt: "Remove module",
    prompt_for: None,
    answered_by: None,
    choices: None,
    items: Some(any_module),
    initial: None,
}];

fn module<'a>(answers: &'a [String]) -> Option<&'a str> {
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
        // `magit-list-submodules` opens a `tabulated-list-mode` buffer, and
        // wagit's buffers are section outlines rather than tables.
        enabled: never,
        command: Command::Dispatch(UNIMPLEMENTED),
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
