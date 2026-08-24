//! Git mutations that shell out to the `git` binary directly, rather than
//! going through gix: `git apply`'s patch semantics (hunk stage/unstage/
//! discard) and infrequent one-shots (commit, stash apply/pop/drop) have
//! no gitoxide equivalent, and none of these are on the latency-sensitive
//! read path - see the wagit-git design.
//!
//! `describe_tags` is the one *read* here rather than in `status`/`log`:
//! `git describe`'s nearest-reachable-tag algorithm has no gix equivalent
//! either, and - like the mutations above - it's not on a path anything
//! calls repeatedly, so shelling out costs nothing that matters.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use wagit_domain::GitError;
use wagit_domain::service::{BisectOptions, BisectStep};
use wagit_domain::types::{ChangeKind, DiffLine, EntryMode, Hunk, LogArgs, ProcessEntry};

/// Every `git` invocation, for the `$` process buffer.
///
/// Module-level rather than owned by `Repository` because `run_git` is the
/// single choke point every command goes through, and threading a log
/// through all thirty-one `commands::` functions would be a large
/// mechanical change for the same result. Each entry records the directory
/// it ran in, so `Repository::process_log` can return exactly its own -
/// which also keeps assertions precise when tests run in parallel, since
/// each has its own temp directory.
static PROCESS_LOG: Mutex<Vec<(PathBuf, ProcessEntry)>> = Mutex::new(Vec::new());

/// How many invocations to keep. A long session should not grow without
/// bound, and magit's own buffer is something you scroll to the end of.
const LOG_LIMIT: usize = 200;

/// Subcommands wagit runs to *read* the repository rather than change it.
///
/// Magit draws this line structurally: its process buffer is fed by
/// `magit-call-process`/`magit-start-process`, the side-effecting path,
/// while probes go through `magit-git-string` and friends and are never
/// recorded. wagit funnels both through one `run_git`, so the distinction
/// is by name instead - less principled, but the alternative is a buffer in
/// which `git describe --tags` appears after every refresh and buries the
/// command you actually wanted to read.
const READ_ONLY: &[&str] = &[
    "cat-file",
    "cherry",
    "describe",
    "diff",
    "for-each-ref",
    "log",
    "ls-files",
    "ls-remote",
    "merge-base",
    "name-rev",
    "rev-parse",
    "show",
    "status",
];

/// Read-only *forms* of subcommands that otherwise write, as
/// `(subcommand, flag)`. `git branch -d` belongs in the process buffer and
/// `git branch --contains` does not, so the subcommand name alone can't
/// decide it. Magit draws the same line structurally - a probe goes
/// through `magit-git-string`, which never touches its process buffer.
const READ_ONLY_FORMS: &[(&str, &str)] = &[
    // `config` used to be blanket read-only, which would have hidden every
    // variable a popup *writes*. Reading one is the probe; setting one is
    // a command, and magit's own `magit-set` goes through `magit-call-git`.
    ("config", "--get"),
    ("branch", "--merged"),
    ("branch", "--contains"),
    ("branch", "--list"),
    // `worktree` writes (add/move/remove/prune) belong in `$`; listing is
    // a probe that runs on every worktree popup and would bury them.
    ("worktree", "list"),
    // `stash push/apply/pop/drop/branch` write and belong in `$`; `stash
    // show` (`W s`'s Stash source, and `f`'s own patch read) is a probe -
    // an arch-review catch, since `write_patch`'s `PatchSource::Stash` arm
    // is the only patch source whose subcommand isn't already `diff`/`show`
    // on its own.
    ("stash", "show"),
];

/// Subcommands that are a probe only in their *bare* form - `git remote`
/// lists, `git remote add` writes. `READ_ONLY_FORMS` can't express this:
/// it looks for a flag that is present, and here the discriminator is that
/// nothing follows at all.
const READ_ONLY_BARE: &[&str] = &["remote"];

fn is_probe(args: &[&str]) -> bool {
    let Some(sub) = args.first() else {
        return false;
    };
    READ_ONLY.contains(sub)
        || (READ_ONLY_BARE.contains(sub) && args.len() == 1)
        || READ_ONLY_FORMS
            .iter()
            .any(|(subcommand, flag)| subcommand == sub && args.contains(flag))
}

fn record(cwd: &Path, args: &[&str], code: i32, output: &str) {
    if is_probe(args) {
        return;
    }
    let Ok(mut log) = PROCESS_LOG.lock() else {
        return;
    };
    if log.len() >= LOG_LIMIT {
        let excess = log.len() - LOG_LIMIT + 1;
        log.drain(..excess);
    }
    log.push((
        cwd.to_path_buf(),
        ProcessEntry {
            code,
            command: std::iter::once("git")
                .chain(args.iter().copied())
                .collect::<Vec<_>>()
                .join(" "),
            output: output.trim_end().to_string(),
        },
    ));
}

pub fn process_log(cwd: &Path) -> Vec<ProcessEntry> {
    let Ok(log) = PROCESS_LOG.lock() else {
        return Vec::new();
    };
    log.iter()
        .filter(|(dir, _)| dir == cwd)
        .map(|(_, entry)| entry.clone())
        .collect()
}

fn run_git(args: &[&str], cwd: &Path, input: Option<&str>) -> Result<String, GitError> {
    run_git_with_env(args, cwd, input, &[])
}

/// The environment every `git` wagit runs gets, before the caller's own.
///
/// wagit owns the terminal - it is a full-screen TUI on the alternate
/// screen - and has no way to hand that terminal to an editor and take it
/// back afterwards. So git must never try to open one, and `GIT_EDITOR=true`
/// makes every editor step accept what git already generated instead: the
/// message an autosquash `squash!` concatenates, a merge message where git
/// would otherwise prompt.
///
/// Magit answers the same question with `with-editor`, pointing GIT_EDITOR
/// at emacsclient so that Emacs hosts the editor. wagit has nowhere to host
/// one, so it declines the offer rather than delegating it.
///
/// Without this, whether wagit worked depended on the shell it was started
/// from: a terminal exporting `EDITOR=hx` would have git launch helix
/// *inside* wagit's own screen mid-rebase. It is also what the test suite
/// was unknowingly relying on - see
/// `tests::git_is_never_handed_an_interactive_editor`.
const BASE_ENV: &[(&str, &str)] = &[("GIT_EDITOR", "true")];

fn run_git_with_env(
    args: &[&str],
    cwd: &Path,
    input: Option<&str>,
    env: &[(&str, &str)],
) -> Result<String, GitError> {
    let mut cmd = Command::new("git");
    cmd.arg("--no-pager")
        .args(args)
        .current_dir(cwd)
        // The caller's pairs go on last, so a command that needs its own
        // answer (rebase's sequence editor) can still give one.
        .envs(BASE_ENV.iter().copied())
        .envs(env.iter().copied());
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        cmd.stdin(Stdio::piped());
    }

    let mut child = cmd.spawn()?;
    input
        .map(|text| {
            child
                .stdin
                .take()
                .expect("stdin was piped")
                .write_all(text.as_bytes())
        })
        .transpose()?;
    let output = child.wait_with_output()?;

    let stdout_text = String::from_utf8_lossy(&output.stdout);
    let stderr_text = String::from_utf8_lossy(&output.stderr);
    let combined = [stdout_text.trim_end(), stderr_text.trim_end()]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    record(cwd, args, output.status.code().unwrap_or(-1), &combined);

    if output.status.success() {
        return Ok(stdout_text.into_owned());
    }
    // Both streams, stdout first. Git reports *what it did* on stdout and
    // *what went wrong* on stderr, and the failures that matter most are
    // the ones that did something first: a conflicting merge puts
    // "CONFLICT (content): ..." and "Automatic merge failed" on stdout
    // while stderr carries only incidental noise (rerere's "Recorded
    // preimage", progress). Taking stderr alone lost the message entirely;
    // preferring it merely buried it.
    Err(GitError::Command(combined))
}

pub fn stage_file(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["add", "--", path], cwd, None).map(|_| ())
}

/// `git add -- a b c`. A no-op on an empty list rather than a bare
/// `git add --`, which would stage nothing but still spawn a process.
pub fn stage_files(cwd: &Path, paths: &[&str]) -> Result<(), GitError> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut args = vec!["add", "--"];
    args.extend_from_slice(paths);
    run_git(&args, cwd, None).map(|_| ())
}

pub fn unstage_files(cwd: &Path, paths: &[&str]) -> Result<(), GitError> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut args = vec!["restore", "--staged", "--"];
    args.extend_from_slice(paths);
    run_git(&args, cwd, None).map(|_| ())
}

pub fn unstage_file(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["restore", "--staged", "--", path], cwd, None).map(|_| ())
}

pub fn discard_file(cwd: &Path, path: &str, untracked: bool) -> Result<(), GitError> {
    let args: &[&str] = if untracked {
        &["clean", "-f", "--", path]
    } else {
        &["restore", "--", path]
    };
    run_git(args, cwd, None).map(|_| ())
}

/// `git diff` for one unmerged path, which git renders as a combined diff.
///
/// `--no-ext-diff` is not optional: a global `diff.external` (difftastic,
/// say) would otherwise replace this with output nothing here can parse.
pub fn combined_diff(cwd: &Path, path: &str) -> Result<String, GitError> {
    run_git(&["diff", "--no-ext-diff", "--", path], cwd, None)
}

/// Magit's own log `--format`, from `magit-log.el`'s format constant:
/// form-feed-separated fields, in magit's order. `%H` is here only so the
/// caller can key decorations by a full sha - magit reads `%D` instead,
/// but `refs::decorations` already filters ref labels the way
/// `magit-format-ref-labels` does, and re-deriving that from `%D` would be
/// a worse copy.
const GRAPH_FORMAT: &str = "--format=%H%x0c%h%x0c%aN%x0c%at%x0c%s";

/// `git log --graph` for the log buffer.
///
/// `--graph` is not a wagit choice: it is in `magit-log-mode`'s own
/// default arguments. Note it **implies `--topo-order`**, so this returns
/// a different ordering from `log::recent_commits`' commit-time walk -
/// which is the parity-correct one, since magit's log buffer is
/// topo-ordered for exactly this reason.
pub fn log_graph(cwd: &Path, args: &LogArgs) -> Result<String, GitError> {
    // `--follow` needs exactly one path to follow; magit drops it rather
    // than letting git complain (`magit-log.el:1156`).
    let follow = args.follow && args.paths.len() == 1;

    let mut argv: Vec<String> = vec!["log".into(), format!("-n{}", args.limit)];
    if graph_survives(args, follow) {
        argv.push("--graph".into());
    }
    if args.reverse {
        argv.push("--reverse".into());
    }
    if args.simplify_by_decoration {
        argv.push("--simplify-by-decoration".into());
    }
    if follow {
        argv.push("--follow".into());
    }
    if let Some(order) = args.order {
        argv.push(order.flag().into());
    }
    if let Some(author) = &args.author {
        argv.push(format!("--author={author}"));
    }
    if let Some(grep) = &args.grep {
        argv.push(format!("--grep={grep}"));
    }
    if let Some(pattern) = &args.search_changes {
        argv.push(format!("-G{pattern}"));
    }
    if let Some(text) = &args.search_occurrences {
        argv.push(format!("-S{text}"));
    }
    argv.push(GRAPH_FORMAT.into());
    if !args.paths.is_empty() {
        argv.push("--".into());
        argv.extend(args.paths.iter().cloned());
    }

    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None)
}

/// `git config [--global] <key> <value>`, or `--unset` when there is no
/// value - which is how transient turns an option off, and magit's
/// `magit-set` with it.
///
/// A write, so it belongs in the `$` buffer: `config` is in `READ_ONLY`
/// for the probes wagit makes of it, and this is the form that changes
/// something - see `READ_ONLY_FORMS`.
pub fn config_set(
    cwd: &Path,
    key: &str,
    value: Option<&str>,
    global: bool,
) -> Result<(), GitError> {
    let mut argv: Vec<&str> = vec!["config"];
    if global {
        argv.push("--global");
    }
    match value {
        Some(value) => argv.extend(["--replace-all", key, value]),
        None => argv.extend(["--unset-all", key]),
    }
    run_git(&argv, cwd, None).map(|_| ())
}

/// One variable, from the whole cascade - magit's `magit-get`.
pub fn config_get(cwd: &Path, key: &str) -> Option<String> {
    run_git(&["config", "--get", key], cwd, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// One variable read from the global config alone.
pub fn config_global(cwd: &Path, key: &str) -> Option<String> {
    run_git(&["config", "--global", "--get", key], cwd, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// `git format-patch <range> [args]`, magit's `W c`.
pub fn format_patch(
    cwd: &Path,
    range: &str,
    args: &wagit_domain::types::PatchCreateArgs,
) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec!["format-patch".into(), range.to_string()];
    for (value, flag) in [
        (&args.base, "--base="),
        (&args.reroll_count, "--reroll-count="),
        (&args.range_diff, "--range-diff="),
        (&args.subject_prefix, "--subject-prefix="),
        (&args.output_directory, "--output-directory="),
        (&args.diff_algorithm, "--diff-algorithm="),
    ] {
        if let Some(value) = value {
            argv.push(format!("{flag}{value}"));
        }
    }
    if args.rfc {
        argv.push("--rfc".into());
    }
    if args.cover_letter {
        argv.push("--cover-letter".into());
    }
    // `-U`, `-M` and `-C` append their value to the flag rather than using
    // `=`, which is how git spells them and how magit's infixes are
    // declared.
    for (value, flag) in [
        (&args.context, "-U"),
        (&args.detect_renames, "-M"),
        (&args.detect_copies, "-C"),
    ] {
        if let Some(value) = value {
            argv.push(format!("{flag}{value}"));
        }
    }
    if !args.files.is_empty() {
        argv.push("--".into());
        argv.extend(args.files.iter().cloned());
    }
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// `W s`: `git diff <what> -p` written into a file, which is what
/// `magit-patch-save` saves - git's own text rather than the rows on
/// screen. A relative `file` resolves against `cwd` (the repository's own
/// toplevel), matching real Magit's `with-temp-file`, whose relative paths
/// resolve against `default-directory` - a magit buffer's is always the
/// repository root, never wherever the Emacs process itself happens to
/// have been started from. `Path::join` is a no-op when `file` is already
/// absolute, so this is safe either way.
pub fn write_patch(
    cwd: &Path,
    source: &wagit_domain::types::PatchSource,
    context: u32,
    file: &Path,
) -> Result<(), GitError> {
    use wagit_domain::types::PatchSource;
    let unified = format!("-U{context}");
    let mut argv: Vec<String> = Vec::new();
    match source {
        PatchSource::Range { from, to } => {
            argv.extend(["diff".into(), format!("{from}..{to}")]);
        }
        // A commit's own diff, which is `git show` with the log left off -
        // the same text `git diff <rev>^!` gives.
        PatchSource::Commit(sha) => {
            argv.extend(["show".into(), "--format=".into(), sha.clone()]);
        }
        PatchSource::Unstaged => argv.push("diff".into()),
        PatchSource::Staged => argv.extend(["diff".into(), "--cached".into()]),
        PatchSource::Worktree => argv.extend(["diff".into(), "HEAD".into()]),
        PatchSource::Stash(index) => {
            argv.extend([
                "stash".into(),
                "show".into(),
                "-p".into(),
                format!("stash@{{{index}}}"),
            ]);
        }
    }
    argv.push("-p".into());
    argv.push(unified);
    argv.push("--no-ext-diff".into());
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    let text = run_git(&borrowed, cwd, None)?;
    std::fs::write(cwd.join(file), text)?;
    Ok(())
}

/// `f` in the stash popup - `(magit-rev-format "0001-%f.patch" stash)`,
/// which is `git format-patch`'s own numbering plus `%f`, git's "sanitized
/// subject line, suitable for a filename" specifier, computed over the
/// stash's own commit message. `magit-rev-format` itself is `git log
/// --no-walk --format=<fmt> <rev> --` (its own doc comment prefers this
/// over `show --no-patch` for performance) - checked against the source,
/// not assumed, and confirmed live: a real stash whose message contains
/// spaces/punctuation comes back sanitized (dashes, no duplicated
/// separators).
pub fn stash_patch_filename(cwd: &Path, index: u32) -> Result<String, GitError> {
    let stash = format!("stash@{{{index}}}");
    let output = run_git(
        &["log", "--no-walk", "--format=0001-%f.patch", &stash, "--"],
        cwd,
        None,
    )?;
    Ok(output.trim().to_string())
}

/// `git am [args] [--] <paths…>`, magit's `w`.
///
/// The `--` is magit's own for the patch-file form and absent for the
/// maildir one, which takes a single directory rather than a file list.
pub fn am(
    cwd: &Path,
    args: &wagit_domain::types::AmArgs,
    separator: bool,
    paths: &[&str],
) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec!["am".into()];
    if args.three_way {
        argv.push("--3way".into());
    }
    if let Some(strip) = &args.strip {
        argv.push(format!("-p{strip}"));
    }
    for (on, flag) in [
        (args.scissors, "--scissors"),
        (args.keep, "--keep"),
        (args.keep_non_patch, "--keep-non-patch"),
        (
            args.committer_date_is_author_date,
            "--committer-date-is-author-date",
        ),
        (args.ignore_date, "--ignore-date"),
    ] {
        if on {
            argv.push(flag.to_string());
        }
    }
    if separator {
        argv.push("--".into());
    }
    argv.extend(paths.iter().map(|p| p.to_string()));
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// `git am --continue|--skip|--abort`.
pub fn am_step(cwd: &Path, flag: &str) -> Result<(), GitError> {
    run_git(&["am", flag], cwd, None).map(|_| ())
}

/// `git apply [args] -- <file>`, magit's `magit-patch-apply`.
///
/// Distinct from the `apply_patch` below, which feeds git a hunk on stdin
/// for staging: this one applies a *file* the user named.
pub fn apply_patch_file(
    cwd: &Path,
    args: &wagit_domain::types::ApplyArgs,
    file: &str,
) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec!["apply".into()];
    for (on, flag) in [
        (args.index, "--index"),
        (args.cached, "--cached"),
        (args.three_way, "--3way"),
    ] {
        if on {
            argv.push(flag.to_string());
        }
    }
    argv.push("--".into());
    argv.push(file.to_string());
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// `git subtree <subcommand> --prefix=<prefix> [args] <trailing…>`,
/// magit's `magit-git-subtree`.
///
/// The prefix goes right after the subcommand and the row's own operands
/// last, which is magit's own order.
pub fn subtree(
    cwd: &Path,
    subcommand: &str,
    prefix: &str,
    args: &wagit_domain::types::SubtreeArgs,
    trailing: &[&str],
) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec![
        "subtree".into(),
        subcommand.into(),
        format!("--prefix={prefix}"),
    ];
    if let Some(message) = &args.message {
        argv.push(format!("--message={message}"));
    }
    if args.squash {
        argv.push("--squash".into());
    }
    if let Some(annotate) = &args.annotate {
        argv.push(format!("--annotate={annotate}"));
    }
    if let Some(branch) = &args.branch {
        argv.push(format!("--branch={branch}"));
    }
    if let Some(onto) = &args.onto {
        argv.push(format!("--onto={onto}"));
    }
    if args.ignore_joins {
        argv.push("--ignore-joins".into());
    }
    if args.rejoin {
        argv.push("--rejoin".into());
    }
    argv.extend(trailing.iter().map(|t| t.to_string()));

    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// Every ref a remote advertises - `git ls-remote <remote>`, which is
/// magit's `magit-remote-list-refs`. A network call, and a probe, so it
/// stays out of the `$` buffer.
///
/// Magit drops the peeled `^{}` entries and takes the refname from column
/// 41, the sha being 40 characters and a tab; splitting on the tab is the
/// same cut without assuming the sha's length.
pub fn remote_refs(cwd: &Path, remote: &str) -> Result<Vec<String>, GitError> {
    let text = run_git(&["ls-remote", remote], cwd, None)?;
    Ok(text
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, name)| name))
        .filter(|name| !name.ends_with("^{}"))
        .map(str::to_string)
        .collect())
}

/// Which of the seven switches a submodule row passes - magit's
/// `magit-submodule-arguments`, whose filter list each suffix names
/// explicitly.
pub struct SubmoduleFilter {
    pub force: bool,
    pub recursive: bool,
    pub no_fetch: bool,
    pub tip: bool,
    pub remote: bool,
}

impl SubmoduleFilter {
    pub const FORCE: Self = SubmoduleFilter {
        force: true,
        recursive: false,
        no_fetch: false,
        tip: false,
        remote: false,
    };
    pub const RECURSIVE: Self = SubmoduleFilter {
        force: false,
        recursive: true,
        no_fetch: false,
        tip: false,
        remote: false,
    };
    /// Update's own list: everything but the two it never passes.
    pub const ALL: Self = SubmoduleFilter {
        force: true,
        recursive: true,
        no_fetch: true,
        tip: true,
        remote: true,
    };
}

/// The switches a row actually passes, in magit's own order.
fn submodule_flags(
    args: &wagit_domain::types::SubmoduleArgs,
    filter: &SubmoduleFilter,
) -> Vec<String> {
    let mut out = Vec::new();
    if filter.force && args.force {
        out.push("--force".to_string());
    }
    if filter.no_fetch && args.no_fetch {
        out.push("--no-fetch".to_string());
    }
    if filter.remote && args.remote {
        out.push("--remote".to_string());
    }
    if filter.recursive && args.recursive {
        out.push("--recursive".to_string());
    }
    // `--checkout`, `--rebase` and `--merge` are alternatives in magit's
    // own description (`[--checkout|--rebase|--merge]`), but it declares no
    // `:incompatible` for them - so all three are passed if all three are
    // toggled, and git's complaint stays git's to make.
    if filter.tip {
        for (on, flag) in [
            (args.checkout, "--checkout"),
            (args.rebase, "--rebase"),
            (args.merge, "--merge"),
        ] {
            if on {
                out.push(flag.to_string());
            }
        }
    }
    out
}

/// `git submodule <subcommand> [flags] -- <module>`, magit's `o`.
///
/// The `--` is magit's own, and matters: a module path that looks like an
/// option would otherwise be one.
pub fn submodule(
    cwd: &Path,
    subcommand: &[&str],
    args: &wagit_domain::types::SubmoduleArgs,
    filter: &SubmoduleFilter,
    modules: &[&str],
) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec!["submodule".into()];
    argv.extend(subcommand.iter().map(|s| s.to_string()));
    argv.extend(submodule_flags(args, filter));
    if !modules.is_empty() {
        argv.push("--".into());
        argv.extend(modules.iter().map(|m| m.to_string()));
    }
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// `git submodule add [--name <name>] [--force] -- <url> <path>` - magit's
/// `magit-submodule-add-1`, minus its gitdir reuse.
pub fn submodule_add(
    cwd: &Path,
    url: &str,
    path: &str,
    name: Option<&str>,
    args: &wagit_domain::types::SubmoduleArgs,
) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec!["submodule".into(), "add".into()];
    if let Some(name) = name.filter(|n| !n.is_empty()) {
        argv.push("--name".into());
        argv.push(name.to_string());
    }
    argv.extend(submodule_flags(args, &SubmoduleFilter::FORCE));
    argv.push("--".into());
    argv.push(url.to_string());
    argv.push(path.to_string());
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// Every gitlink in the superproject's index - `git ls-files --stage`
/// filtered to mode `160000`, which is magit's `magit-list-module-paths`.
pub fn list_module_paths(cwd: &Path) -> Result<Vec<String>, GitError> {
    let text = run_git(&["ls-files", "--stage"], cwd, None)?;
    Ok(text
        .lines()
        .filter_map(|line| {
            let rest = line.strip_prefix("160000 ")?;
            // `<sha> <stage>\t<path>`
            rest.split_once('\t').map(|(_, path)| path.to_string())
        })
        .collect())
}

/// Whether a module's working directory holds anything uncommitted -
/// magit's `magit-anything-modified-p` run inside it, which is what
/// `magit-submodule-remove` checks before removing one.
pub fn submodule_is_dirty(module: &Path) -> bool {
    run_git(&["status", "--porcelain"], module, None).is_ok_and(|out| !out.trim().is_empty())
}

/// `git stash push -m <message>` inside `cwd` - magit takes one in a
/// dirty module before removing it, so the work is recoverable.
pub fn stash_in(cwd: &Path, message: &str) -> Result<(), GitError> {
    run_git(&["stash", "push", "-m", message], cwd, None).map(|_| ())
}

/// `K`, `magit-file-untrack` - `git rm --cached -- <path>`.
pub fn untrack_file(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["rm", "--cached", "--", path], cwd, None).map(|_| ())
}

/// Whether `path` is currently in the index - `git ls-files --error-unmatch`,
/// a probe (`READ_ONLY`) that exits non-zero for an untracked path rather
/// than erroring in the sense wagit usually treats a failed command. Read
/// live rather than passed in, so `rename_file` never has to trust a
/// buffer's possibly-stale idea of which section a path sits in.
fn is_tracked(cwd: &Path, path: &str) -> bool {
    run_git(&["ls-files", "--error-unmatch", "--", path], cwd, None).is_ok()
}

/// Magit's own `dstfile` computation (`magit-file-rename`): a destination
/// ending in a slash moves the file *into* that directory, keeping its
/// own basename. This is `directory-name-p` - a **pure string test**,
/// checked against a real `emacs -Q --batch` (`(directory-name-p "sub")`
/// is nil, `(directory-name-p "sub/")` is t) rather than assumed. It does
/// *not* consult the filesystem: typing an existing directory's bare name
/// with no trailing slash is a literal destination, not "move into it" -
/// `rename_file`'s own existence check is what then catches that case,
/// exactly as Magit's `file-exists-p` does. An earlier cut checked
/// `cwd.join(to).is_dir()` here, which silently invented move-into
/// behaviour Magit doesn't have; caught because a test using a *tracked*
/// source passed even with this function reduced to the identity
/// function - `git mv` already does its own directory-target handling
/// natively, so only the untracked (`std::fs::rename`) branch actually
/// exercises this at all.
fn resolve_rename_destination(from: &str, to: &str) -> String {
    match to.strip_suffix('/') {
        Some(dir) => {
            let name = Path::new(from).file_name().unwrap_or_default();
            format!("{dir}/{}", name.to_string_lossy())
        }
        None => to.to_string(),
    }
}

/// `R`, `magit-file-rename` - `git mv` for a tracked file, a plain
/// filesystem rename otherwise. Refuses first if the destination already
/// exists, matching Magit's own `(when (file-exists-p dstfile) (user-error
/// "%s already exists" dstfile))` - `git mv` already refuses on its own
/// for the tracked branch, but nothing stops POSIX `rename(2)` from
/// silently clobbering an existing file on the untracked one, so this
/// check is what Magit's guard is actually protecting there.
pub fn rename_file(cwd: &Path, from: &str, to: &str) -> Result<(), GitError> {
    let dest = resolve_rename_destination(from, to);
    if cwd.join(&dest).exists() {
        return Err(GitError::Command(format!("{dest} already exists")));
    }
    if is_tracked(cwd, from) {
        run_git(&["mv", "--", from, &dest], cwd, None).map(|_| ())
    } else {
        std::fs::rename(cwd.join(from), cwd.join(&dest))?;
        Ok(())
    }
}

/// `git rm [--force] -- <path>`, the last of `magit-submodule-remove`'s
/// three commands.
pub fn remove_path(cwd: &Path, path: &str, force: bool) -> Result<(), GitError> {
    let mut argv = vec!["rm"];
    if force {
        argv.push("--force");
    }
    argv.push("--");
    argv.push(path);
    run_git(&argv, cwd, None).map(|_| ())
}

/// `git fetch --recurse-submodules --verbose --jobs=4` - what
/// `magit-fetch-modules` runs when invoked without a prefix argument, its
/// prefix carrying `("--verbose" "--jobs=4")` as its `:value`.
pub fn fetch_modules(cwd: &Path) -> Result<(), GitError> {
    run_git(
        &["fetch", "--recurse-submodules", "--verbose", "--jobs=4"],
        cwd,
        None,
    )
    .map(|_| ())
}

/// `git notes …`, magit's `T`.
///
/// `--ref=` comes before the subcommand and everything else after it,
/// which is git's own argument order and magit's
/// (`"notes" (and ref (concat "--ref=" ref)) "remove" commit`).
pub fn notes(
    cwd: &Path,
    subcommand: &[&str],
    args: &wagit_domain::types::NotesArgs,
    trailing: Option<&str>,
) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec!["notes".into()];
    if let Some(reference) = &args.notes_ref {
        argv.push(format!("--ref={reference}"));
    }
    argv.extend(subcommand.iter().map(|s| s.to_string()));
    if let Some(strategy) = &args.strategy {
        argv.push(format!("--strategy={strategy}"));
    }
    if args.dry_run {
        argv.push("--dry-run".into());
    }
    argv.extend(trailing.map(str::to_string));

    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// `git clone <args> -- <repository> <directory>`, magit's `C`.
///
/// Argument order is magit's own (`magit-clone-internal`), the `--`
/// included: a repository named like an option would otherwise be one.
pub fn clone(
    cwd: &Path,
    repository: &str,
    directory: &str,
    args: &wagit_domain::types::CloneArgs,
) -> Result<(), GitError> {
    use wagit_domain::types::CloneKind;
    let mut argv: Vec<String> = vec!["clone".into()];
    // Magit conses the row's own argument onto the front of the switches.
    match args.kind {
        CloneKind::Regular => {}
        CloneKind::Shallow => argv.push("--depth=1".into()),
        CloneKind::Bare => argv.push("--bare".into()),
        CloneKind::Mirror => argv.push("--mirror".into()),
    }
    if args.single_branch {
        argv.push("--single-branch".into());
    }
    if args.no_tags {
        argv.push("--no-tags".into());
    }
    if let Some(origin) = &args.origin {
        argv.push(format!("--origin={origin}"));
    }
    if let Some(branch) = &args.branch {
        argv.push(format!("--branch={branch}"));
    }
    if args.shared {
        argv.push("--shared".into());
    }
    if args.no_hardlinks {
        argv.push("--no-hardlinks".into());
    }
    argv.push("--".into());
    argv.push(repository.to_string());
    argv.push(directory.to_string());

    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// `git init <directory>` - magit's `I`, which then shows the new
/// repository's status buffer.
///
/// Runs from `cwd` with the target as an argument rather than `-C`, since
/// the target need not exist yet. A write, so it belongs in the `$` buffer
/// and is deliberately absent from `READ_ONLY`.
pub fn init_repository(cwd: &Path, directory: &str) -> Result<(), GitError> {
    run_git(&["init", directory], cwd, None).map(|_| ())
}

/// The worktree root `directory` belongs to, if any - magit's
/// `magit-toplevel`, which `magit-init` consults before asking whether to
/// create a repository inside an existing one.
///
/// The path need not exist yet, so this asks from the nearest ancestor
/// that does: `git -C` on a missing directory simply fails, and a missing
/// directory is inside whatever its parent is inside.
pub fn toplevel_of(directory: &Path) -> Option<String> {
    let mut probe = directory;
    loop {
        if probe.is_dir() {
            break;
        }
        probe = probe.parent()?;
    }
    let out = run_git(&["rev-parse", "--show-toplevel"], probe, None).ok()?;
    let text = out.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// How many characters an abbreviated sha gets here - magit's
/// `magit-abbrev-length`, which honours `core.abbrev` including its `auto`
/// sizing. Asking git rather than reading the config is what makes `auto`
/// work: it sizes the abbreviation to the repository.
///
/// Falls back to git's own floor of 7 if the probe fails, which it only
/// can in a repository with no commits - where there are no cherries to
/// abbreviate either.
fn abbrev_length(cwd: &Path) -> usize {
    run_git(&["rev-parse", "--short", "HEAD"], cwd, None)
        .ok()
        .map(|out| out.trim().len())
        .filter(|len| *len > 0)
        .unwrap_or(7)
}

/// `git cherry -v <focus> <ref>` - the commits `reference` has that
/// `focus` does not, **newest first**.
///
/// Git lists them oldest-first; `magit-log-wash-log` `reverse-region`s the
/// whole block for the `cherry` style, so the newest is at the top like
/// every other commit list magit draws.
///
/// Shells out because there is nothing to go through gix for: the whole
/// point of `cherry` is an *equivalent patch* comparison by patch-id,
/// which gix does not offer.
pub fn cherry(
    cwd: &Path,
    focus: &str,
    reference: &str,
) -> Result<Vec<wagit_domain::types::CherryCommit>, GitError> {
    let abbrev = format!("--abbrev={}", abbrev_length(cwd));
    let text = run_git(&["cherry", "-v", &abbrev, focus, reference], cwd, None)?;
    Ok(parse_cherry(&text))
}

/// One `<marker> <sha> <summary>` line each, reversed - `magit-log-cherry-re`
/// with magit's own reversal applied.
pub fn parse_cherry(text: &str) -> Vec<wagit_domain::types::CherryCommit> {
    text.lines()
        .filter_map(|line| {
            let (marker, rest) = line.split_at_checked(1)?;
            let rest = rest.strip_prefix(' ')?;
            let equivalent = match marker {
                "+" => false,
                "-" => true,
                _ => return None,
            };
            let (sha, summary) = rest.split_once(' ')?;
            Some(wagit_domain::types::CherryCommit {
                equivalent,
                sha: sha.to_string(),
                summary: summary.to_string(),
                // Filled by the caller, which has the repository open -
                // `git cherry` reports neither.
                author: String::new(),
                date: 0,
            })
        })
        .rev()
        .collect()
}

/// Whether `--graph` can still be passed alongside the rest.
///
/// Git refuses outright - `options '--graph' and '--reverse' cannot be used
/// together` - so this is not a nicety. Magit drops the graph in **two**
/// separate places, and both are reproduced here: the
/// `magit-log-remove-graph-args` list (`--follow`, `-G`, `-S`, `-L`) at
/// `magit-log.el:1158`, and `--reverse` at `magit-log.el:1297`. Reading
/// only the first would leave `-r` producing a fatal error.
///
/// `-L` has no field here because wagit does not implement line tracing;
/// when it does, it belongs in this list.
fn graph_survives(args: &LogArgs, follow: bool) -> bool {
    args.graph
        && !args.reverse
        && !follow
        && args.search_changes.is_none()
        && args.search_occurrences.is_none()
}

/// `None` for a combined-diff line: a conflict's prefix has one column per
/// parent, and `git apply` takes single-parent patches only. Unreachable in
/// practice - `ContextProvider::find_hunk` refuses hunk-level staging for
/// unmerged paths - but returning `None` says so rather than emitting a
/// patch that git would reject for reasons nobody could read.
fn diff_line_text(line: &DiffLine) -> Option<String> {
    match line {
        DiffLine::Context { text, .. } => Some(format!(" {text}\n")),
        DiffLine::Add { text, .. } => Some(format!("+{text}\n")),
        DiffLine::Del { text, .. } => Some(format!("-{text}\n")),
        // `\` is this line's sign column, the same way `+`/`-`/space are
        // the others'. Omitting it claims a trailing newline the file
        // does not have, which makes git refuse the patch outright on a
        // regular file and - worse - silently point a restored symlink at
        // `"target\n"`.
        DiffLine::NoNewline => Some(format!("\\{}\n", DiffLine::NO_NEWLINE_TEXT)),
        DiffLine::Conflict { .. } => None,
    }
}

/// One hunk's own `@@ ... @@` header plus its body - the part of a patch
/// that repeats per hunk, factored out so a whole-file patch
/// (`build_file_patch`) can lay several end to end under one `diff --git`
/// preamble instead of `build_patch` being copied and extended.
fn hunk_patch_block(hunk: &Hunk) -> Option<String> {
    let body: String = hunk
        .lines
        .iter()
        .map(diff_line_text)
        .collect::<Option<Vec<_>>>()?
        .concat();
    Some(format!("{}\n{body}", hunk.header()))
}

fn git_mode(mode: EntryMode) -> &'static str {
    match mode {
        EntryMode::Regular => "100644",
        EntryMode::Executable => "100755",
        EntryMode::Symlink => "120000",
        EntryMode::Gitlink => "160000",
    }
}

/// The `diff --git`/`--- `/`+++ ` preamble a patch needs, which depends on
/// whether the file exists on each side. `git apply` requires the `new
/// file mode`/`deleted file mode` line *alongside* a `/dev/null` path,
/// not just the `/dev/null` path alone - confirmed against a real `git
/// apply`, not assumed: with `--- /dev/null` and no mode line it tries to
/// open a literal path named `dev/null` and fails, rather than
/// recognising the file doesn't exist yet on that side. `Renamed`/
/// `Copied`/`Conflict` fall through to the ordinary `a/`/`b/` pair
/// unchanged - a genuinely different problem (the *old* side needs the
/// rename's source path, not `path`) this doesn't attempt to solve.
///
/// The mode comes from the `FileEntry` the hunk belongs to, resolved at
/// read time from whichever side actually holds the file - the worktree
/// for an addition, the index or tree for a deletion. It used to be
/// hardcoded `100644`, which meant an executable silently lost its `+x`
/// and, worse, a symlink became a regular file whose content was the
/// literal target string. Both were confirmed against a real `git apply`
/// before and after the fix: a patch claiming `100644` for a symlink
/// stages a `100644` blob, and one claiming `120000` stages the symlink.
fn patch_preamble(path: &str, kind: ChangeKind, mode: EntryMode) -> String {
    let mode = git_mode(mode);
    match kind {
        ChangeKind::Added => format!(
            "diff --git a/{path} b/{path}\nnew file mode {mode}\n--- /dev/null\n+++ b/{path}\n"
        ),
        ChangeKind::Deleted => format!(
            "diff --git a/{path} b/{path}\ndeleted file mode {mode}\n--- a/{path}\n+++ /dev/null\n"
        ),
        _ => format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n"),
    }
}

fn build_patch(path: &str, kind: ChangeKind, mode: EntryMode, hunk: &Hunk) -> Option<String> {
    Some(format!(
        "{}{}",
        patch_preamble(path, kind, mode),
        hunk_patch_block(hunk)?
    ))
}

/// Every one of a file's hunks as one patch - `magit-apply-diff`'s own
/// shape, which concatenates a file's hunks under a single `diff --git`
/// preamble rather than applying them one at a time.
fn build_file_patch(
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunks: &[Hunk],
) -> Option<String> {
    let blocks: Vec<String> = hunks
        .iter()
        .map(hunk_patch_block)
        .collect::<Option<Vec<_>>>()?;
    Some(format!(
        "{}{}",
        patch_preamble(path, kind, mode),
        blocks.concat()
    ))
}

fn apply_patch(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunk: &Hunk,
    apply_flags: &[&str],
) -> Result<(), GitError> {
    let Some(patch) = build_patch(path, kind, mode, hunk) else {
        return Err(GitError::Command(
            "a conflicted hunk cannot be applied as a patch".into(),
        ));
    };
    run_apply(cwd, &patch, apply_flags)
}

fn apply_file_patch(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunks: &[Hunk],
    apply_flags: &[&str],
) -> Result<(), GitError> {
    let Some(patch) = build_file_patch(path, kind, mode, hunks) else {
        return Err(GitError::Command(
            "a conflicted file cannot be applied as a patch".into(),
        ));
    };
    run_apply(cwd, &patch, apply_flags)
}

fn run_apply(cwd: &Path, patch: &str, apply_flags: &[&str]) -> Result<(), GitError> {
    let args: Vec<&str> = ["apply"]
        .into_iter()
        .chain(apply_flags.iter().copied())
        .chain(["--recount", "-"])
        .collect();
    run_git(&args, cwd, Some(patch)).map(|_| ())
}

pub fn stage_hunk(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunk: &Hunk,
) -> Result<(), GitError> {
    apply_patch(cwd, path, kind, mode, hunk, &["--cached"])
}

pub fn unstage_hunk(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunk: &Hunk,
) -> Result<(), GitError> {
    apply_patch(cwd, path, kind, mode, hunk, &["--cached", "--reverse"])
}

pub fn discard_hunk(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunk: &Hunk,
) -> Result<(), GitError> {
    apply_patch(cwd, path, kind, mode, hunk, &["--reverse"])
}

/// `a` on a hunk - `magit-apply-hunk`. Worktree only, like `discard_hunk`;
/// see `GitService::apply_hunk` for why that overlap is not a duplicate.
pub fn apply_hunk(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunk: &Hunk,
) -> Result<(), GitError> {
    apply_patch(cwd, path, kind, mode, hunk, &[])
}

/// `a` on a file - `magit-apply-diff`.
pub fn apply_file(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunks: &[Hunk],
) -> Result<(), GitError> {
    apply_file_patch(cwd, path, kind, mode, hunks, &[])
}

/// `v` on a hunk - `magit-reverse-hunk`.
pub fn reverse_hunk(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunk: &Hunk,
) -> Result<(), GitError> {
    apply_patch(cwd, path, kind, mode, hunk, &["--reverse"])
}

/// `v` on a file - `magit-reverse-file`.
pub fn reverse_file(
    cwd: &Path,
    path: &str,
    kind: ChangeKind,
    mode: EntryMode,
    hunks: &[Hunk],
) -> Result<(), GitError> {
    apply_file_patch(cwd, path, kind, mode, hunks, &["--reverse"])
}

#[derive(Default)]
pub struct CommitOptions<'a> {
    pub message: Option<&'a str>,
    pub amend: bool,
    pub no_verify: bool,
    pub no_edit: bool,
    pub only: bool,
    pub all: bool,
    pub allow_empty: bool,
    pub reset_author: bool,
    pub fixup: Option<&'a str>,
    pub squash: Option<&'a str>,
}

pub fn commit(cwd: &Path, options: &CommitOptions) -> Result<(), GitError> {
    let mut args: Vec<String> = vec!["commit".into()];
    if let Some(fixup) = options.fixup {
        args.push(format!("--fixup={fixup}"));
    }
    if let Some(squash) = options.squash {
        args.push(format!("--squash={squash}"));
    }
    if options.amend {
        args.push("--amend".into());
    }
    if options.no_edit {
        args.push("--no-edit".into());
    }
    if options.only {
        args.push("--only".into());
    }
    if options.no_verify {
        args.push("--no-verify".into());
    }
    if options.all {
        args.push("--all".into());
    }
    if options.allow_empty {
        args.push("--allow-empty".into());
    }
    if options.reset_author {
        args.push("--reset-author".into());
    }
    let input = options.message.inspect(|_| {
        args.push("-F".into());
        args.push("-".into());
    });

    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_git(&arg_refs, cwd, input).map(|_| ())
}

/// `--fixup`/`--squash` commits are meant to be folded into `target` via an
/// autosquash rebase - `target^` is the correct upstream (rebase everything
/// from target's parent forward), except when target is the repo's root
/// commit, which has no parent and needs `--root` instead.
pub fn rebase_autosquash(cwd: &Path, target: &str) -> Result<(), GitError> {
    let has_parent = run_git(&["rev-parse", &format!("{target}^")], cwd, None).is_ok();
    let parent_or_root = if has_parent {
        format!("{target}^")
    } else {
        "--root".to_string()
    };
    // `--autosquash` reorders/folds commits without user input, so the
    // sequence editor step just needs to accept the generated todo list.
    run_git_with_env(
        &[
            "rebase",
            "-i",
            "--autosquash",
            "--autostash",
            "--keep-empty",
            &parent_or_root,
        ],
        cwd,
        None,
        &[("GIT_SEQUENCE_EDITOR", "true")],
    )
    .map(|_| ())
}

fn stash_ref(index: u32) -> String {
    format!("stash@{{{index}}}")
}

fn run_stash(subcommand: &str, cwd: &Path, index: u32) -> Result<(), GitError> {
    run_git(&["stash", subcommand, &stash_ref(index)], cwd, None).map(|_| ())
}

/// `--all` already implies untracked, so the two switches collapse to one
/// flag rather than being passed together (git rejects `-u --all`).
pub fn stash_push(
    cwd: &Path,
    options: &wagit_domain::service::StashOptions,
) -> Result<(), GitError> {
    let mut args = vec!["stash", "push"];
    if options.all {
        args.push("--all");
    } else if options.include_untracked {
        args.push("--include-untracked");
    }
    if options.keep_index {
        args.push("--keep-index");
    }
    if let Some(message) = options.message {
        args.push("-m");
        args.push(message);
    }
    run_git(&args, cwd, None).map(|_| ())
}

pub fn stash_apply(cwd: &Path, index: u32) -> Result<(), GitError> {
    run_stash("apply", cwd, index)
}

pub fn stash_pop(cwd: &Path, index: u32) -> Result<(), GitError> {
    run_stash("pop", cwd, index)
}

pub fn stash_drop(cwd: &Path, index: u32) -> Result<(), GitError> {
    run_stash("drop", cwd, index)
}

/// `git stash branch <name> stash@{n}` - a new branch at the commit the
/// stash was made on, with the stash applied and dropped if it applies.
pub fn stash_branch(cwd: &Path, index: u32, name: &str) -> Result<(), GitError> {
    run_git(
        &["stash", "branch", name, &format!("stash@{{{index}}}")],
        cwd,
        None,
    )
    .map(|_| ())
}

pub fn delete_branch(cwd: &Path, name: &str) -> Result<(), GitError> {
    run_git(&["branch", "-d", name], cwd, None).map(|_| ())
}

pub fn rename_branch(cwd: &Path, from: &str, to: &str) -> Result<(), GitError> {
    run_git(&["branch", "-m", from, to], cwd, None).map(|_| ())
}

/// `u` - `magit-set-upstream-branch`: `--set-upstream-to` when `upstream`
/// is given, `--unset-upstream` otherwise.
pub fn set_upstream(cwd: &Path, branch: &str, upstream: Option<&str>) -> Result<(), GitError> {
    match upstream {
        Some(upstream) => run_git(
            &["branch", "--set-upstream-to", upstream, branch],
            cwd,
            None,
        )
        .map(|_| ()),
        None => run_git(&["branch", "--unset-upstream", branch], cwd, None).map(|_| ()),
    }
}

/// `t t` - `git tag [--force] NAME REV`, magit's `magit-tag-create`.
///
/// No `--annotate`: magit runs this through `magit-run-git-with-editor`, so
/// annotating opens an editor wagit has nowhere to host (see `BASE_ENV`).
/// The switch stays listed and dimmed rather than being quietly turned into
/// a `-m` prompt, which would be wagit's flow wearing magit's key.
pub fn tag_create(cwd: &Path, name: &str, rev: &str, force: bool) -> Result<(), GitError> {
    let mut args = vec!["tag"];
    if force {
        args.push("--force");
    }
    args.push(name);
    args.push(rev);
    run_git(&args, cwd, None).map(|_| ())
}

/// `t k` - `git tag -d NAME`.
pub fn tag_delete(cwd: &Path, name: &str) -> Result<(), GitError> {
    run_git(&["tag", "-d", name], cwd, None).map(|_| ())
}

pub struct MergeOptions<'a> {
    pub ff_only: bool,
    pub no_ff: bool,
    pub no_commit: bool,
    pub squash: bool,
    pub target: &'a str,
}

pub fn merge(cwd: &Path, options: &MergeOptions) -> Result<(), GitError> {
    let mut args: Vec<&str> = vec!["merge"];
    if options.ff_only {
        args.push("--ff-only");
    }
    if options.no_ff {
        args.push("--no-ff");
    }
    if options.no_commit {
        args.push("--no-commit");
    }
    if options.squash {
        args.push("--squash");
    }
    // `--` would be read as "no more options", not as a path separator, and
    // git takes the merge target as a bare revision.
    args.push(options.target);
    run_git(&args, cwd, None).map(|_| ())
}

/// Magit's `magit-checkout-stage`: taking a side is `checkout <side>`
/// followed by `add -u`, so choosing resolves. Restoring the conflict is
/// `checkout --merge` alone - it is the undo, and staging it would defeat
/// the point.
pub fn checkout_ours(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["checkout", "--ours", "--", path], cwd, None)?;
    run_git(&["add", "-u", "--", path], cwd, None).map(|_| ())
}

pub fn checkout_theirs(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["checkout", "--theirs", "--", path], cwd, None)?;
    run_git(&["add", "-u", "--", path], cwd, None).map(|_| ())
}

pub fn checkout_merge(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["checkout", "--merge", "--", path], cwd, None).map(|_| ())
}

pub fn remove_file(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["rm", "--", path], cwd, None).map(|_| ())
}

/// Magit's `magit-reset-internal`: a mode argument for four of the rows,
/// and for the index row no mode at all - `git reset <commit> -- .`, which
/// is what restricts it to the index.
pub fn reset(cwd: &Path, mode: &str, target: &str, path: Option<&str>) -> Result<(), GitError> {
    let mut args: Vec<&str> = vec!["reset"];
    if !mode.is_empty() {
        args.push(mode);
    }
    args.push(target);
    if let Some(path) = path {
        args.push("--");
        args.push(path);
    }
    run_git(&args, cwd, None).map(|_| ())
}

/// `git bisect start [--no-checkout] [--first-parent] <bad> <good>`.
///
/// The switches go before the revisions, as magit builds them
/// (`magit-git-bisect "start" (list args bad good)`).
pub fn bisect_start(
    cwd: &Path,
    bad: &str,
    good: &str,
    options: &BisectOptions,
) -> Result<(), GitError> {
    let mut args = vec!["bisect", "start"];
    if options.no_checkout {
        args.push("--no-checkout");
    }
    if options.first_parent {
        args.push("--first-parent");
    }
    args.push(bad);
    args.push(good);
    run_git(&args, cwd, None).map(|_| ())
}

pub fn bisect_step(cwd: &Path, step: BisectStep) -> Result<(), GitError> {
    run_git(&["bisect", step.subcommand()], cwd, None).map(|_| ())
}

pub fn merge_abort(cwd: &Path) -> Result<(), GitError> {
    run_git(&["merge", "--abort"], cwd, None).map(|_| ())
}

#[derive(Default)]
pub struct PushOptions<'a> {
    pub force_with_lease: bool,
    pub no_verify: bool,
    pub tags: bool,
    pub follow_tags: bool,
    /// Anything after the switches - `[]` pushes to the branch's configured
    /// `@{push}` target, `["-u", "origin", "HEAD"]` sets upstream, or a
    /// user-typed remote/refspec split on whitespace.
    pub remote_args: &'a [&'a str],
}

pub fn push(cwd: &Path, options: &PushOptions) -> Result<(), GitError> {
    let mut args: Vec<&str> = vec!["push"];
    if options.force_with_lease {
        args.push("--force-with-lease");
    }
    if options.no_verify {
        args.push("--no-verify");
    }
    if options.tags {
        args.push("--tags");
    }
    if options.follow_tags {
        args.push("--follow-tags");
    }
    args.extend(options.remote_args.iter().copied());
    run_git(&args, cwd, None).map(|_| ())
}

/// Configured remote names, in git's own (alphabetical) order.
/// Splits a typed command line into arguments, respecting single and
/// double quotes so `commit -m "two words"` is three arguments and not
/// four.
///
/// Deliberately not a shell: no globbing, no variable expansion, no
/// backslash escapes, no pipelines. `magit-git-command` hands its string
/// to git through a shell, but wagit runs `git` directly - it has no shell
/// in the loop to be faithful to, and pretending otherwise would promise
/// expansions that never happen.
pub fn split_args(line: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => current.push(c),
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                started = true;
            }
            None if c.is_whitespace() => {
                if started {
                    args.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            None => {
                current.push(c);
                started = true;
            }
        }
    }
    if started {
        args.push(current);
    }
    args
}

/// `! !` - `git <whatever was typed>`, magit's `magit-git-command-topdir`.
///
/// Both editor variables are pinned to `true`, not just `GIT_EDITOR`: this
/// is the one place an *arbitrary* subcommand runs, so `rebase -i` and
/// `commit` are both reachable, and either would otherwise launch `$EDITOR`
/// inside wagit's alternate screen. Accepting whatever git generates is
/// wagit's stance everywhere else; here it is also the only safe one.
pub fn run_git_command(cwd: &Path, line: &str) -> Result<(), GitError> {
    let args = split_args(line);
    if args.is_empty() {
        return Ok(());
    }
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    run_git_with_env(&borrowed, cwd, None, &[("GIT_SEQUENCE_EDITOR", "true")]).map(|_| ())
}

/// Everything the rebase popup's switches can actually set. The dimmed
/// ones (`-r --rebase-merges=`, `-i --interactive`) are absent: one takes a
/// value wagit has no way to prompt for, the other opens a todo editor.
pub struct RebaseOptions<'a> {
    pub keep_empty: bool,
    pub update_refs: bool,
    pub committer_date_is_author_date: bool,
    pub ignore_date: bool,
    pub autosquash: bool,
    pub autostash: bool,
    pub no_verify: bool,
    /// `None` for `--continue`-style rows; otherwise what to rebase onto.
    pub onto: &'a str,
}

fn rebase_args<'a>(options: &'a RebaseOptions) -> Vec<&'a str> {
    let mut args = vec!["rebase"];
    if options.keep_empty {
        args.push("--keep-empty");
    }
    if options.update_refs {
        args.push("--update-refs");
    }
    if options.committer_date_is_author_date {
        args.push("--committer-date-is-author-date");
    }
    if options.ignore_date {
        args.push("--ignore-date");
    }
    if options.autosquash {
        args.push("--autosquash");
    }
    if options.autostash {
        args.push("--autostash");
    }
    if options.no_verify {
        args.push("--no-verify");
    }
    args
}

/// `r p`/`r u`/`r e` - `git rebase [args] ONTO`.
///
/// `GIT_SEQUENCE_EDITOR=true` even though this is not `-i`: `--autosquash`
/// implies an interactive rebase in git, and the generated todo list only
/// needs accepting. Without it an autosquash launches `$EDITOR` inside
/// wagit's alternate screen - the failure `rebase_autosquash` already
/// documents.
pub fn rebase(cwd: &Path, options: &RebaseOptions) -> Result<(), GitError> {
    let mut args = rebase_args(options);
    args.push(options.onto);
    run_git_with_env(&args, cwd, None, &[("GIT_SEQUENCE_EDITOR", "true")]).map(|_| ())
}

/// `r s` - `git rebase [args] --onto NEWBASE START`, magit's "a subset":
/// replay everything after START onto NEWBASE.
pub fn rebase_subset(
    cwd: &Path,
    newbase: &str,
    start: &str,
    options: &RebaseOptions,
) -> Result<(), GitError> {
    let mut args = rebase_args(options);
    args.push("--onto");
    args.push(newbase);
    args.push(start);
    run_git_with_env(&args, cwd, None, &[("GIT_SEQUENCE_EDITOR", "true")]).map(|_| ())
}

pub fn rebase_continue(cwd: &Path) -> Result<(), GitError> {
    run_git(&["rebase", "--continue"], cwd, None).map(|_| ())
}

pub fn rebase_skip(cwd: &Path) -> Result<(), GitError> {
    run_git(&["rebase", "--skip"], cwd, None).map(|_| ())
}

pub fn rebase_abort(cwd: &Path) -> Result<(), GitError> {
    run_git(&["rebase", "--abort"], cwd, None).map(|_| ())
}

/// `A A`/`A a` - `git cherry-pick [--ff|-x] [-n] COMMIT`.
///
/// Never `--edit`: magit's own `magit-cherry-copy` runs through
/// `magit-run-git-sequencer`, which hands the editor to Emacs. Without
/// `--edit` git reuses the original message and needs no editor at all,
/// which is the only form wagit can offer.
pub fn cherry_pick(
    cwd: &Path,
    commit: &str,
    ff: bool,
    reference: bool,
    no_commit: bool,
) -> Result<(), GitError> {
    let mut args = vec!["cherry-pick"];
    if ff {
        args.push("--ff");
    }
    if reference {
        args.push("-x");
    }
    if no_commit {
        args.push("-n");
    }
    args.push(commit);
    run_git(&args, cwd, None).map(|_| ())
}

/// `V V`/`V v` - `git revert --no-edit [-n] COMMIT`.
///
/// `--no-edit` unconditionally. Magit's revert popup defaults to `--edit`
/// and hands the message to Emacs; wagit has nowhere to host that, so it
/// takes the message git generates - which is what `-E` asks for, and why
/// that switch is the one that starts on here.
pub fn revert(cwd: &Path, commit: &str, no_commit: bool) -> Result<(), GitError> {
    let mut args = vec!["revert", "--no-edit"];
    if no_commit {
        args.push("-n");
    }
    args.push(commit);
    run_git(&args, cwd, None).map(|_| ())
}

/// The three sequencer rows. `git cherry-pick --continue` and
/// `git revert --continue` are the same operation on the same `.git/sequencer`
/// state, so one subcommand serves both - magit's `magit-sequencer-continue`
/// likewise picks whichever is in progress.
pub fn sequencer_continue(cwd: &Path) -> Result<(), GitError> {
    run_git(&["cherry-pick", "--continue"], cwd, None).map(|_| ())
}

pub fn sequencer_skip(cwd: &Path) -> Result<(), GitError> {
    run_git(&["cherry-pick", "--skip"], cwd, None).map(|_| ())
}

pub fn sequencer_abort(cwd: &Path) -> Result<(), GitError> {
    run_git(&["cherry-pick", "--abort"], cwd, None).map(|_| ())
}

/// `M a` - `git remote add [-f] NAME URL`.
pub fn remote_add(cwd: &Path, name: &str, url: &str, fetch: bool) -> Result<(), GitError> {
    let mut args = vec!["remote", "add"];
    if fetch {
        args.push("-f");
    }
    args.push(name);
    args.push(url);
    run_git(&args, cwd, None).map(|_| ())
}

/// `M r` - `git remote rename FROM TO`.
pub fn remote_rename(cwd: &Path, from: &str, to: &str) -> Result<(), GitError> {
    run_git(&["remote", "rename", from, to], cwd, None).map(|_| ())
}

/// `M k` - `git remote remove NAME`.
pub fn remote_remove(cwd: &Path, name: &str) -> Result<(), GitError> {
    run_git(&["remote", "remove", name], cwd, None).map(|_| ())
}

/// `M p` - `git remote prune NAME`, dropping remote-tracking refs whose
/// branches are gone.
pub fn remote_prune(cwd: &Path, name: &str) -> Result<(), GitError> {
    run_git(&["remote", "prune", name], cwd, None).map(|_| ())
}

pub fn list_remotes(cwd: &Path) -> Result<Vec<String>, GitError> {
    Ok(run_git(&["remote"], cwd, None)?
        .lines()
        .map(str::to_string)
        .filter(|l| !l.is_empty())
        .collect())
}

pub struct FetchOptions<'a> {
    pub prune: bool,
    pub tags: bool,
    pub force: bool,
    /// Anything after the switches - `[]` fetches the branch's configured
    /// upstream remote (which plain `git fetch` already resolves),
    /// `["--all"]` every remote, or a named remote.
    pub remote_args: &'a [&'a str],
}

pub fn fetch(cwd: &Path, options: &FetchOptions) -> Result<(), GitError> {
    let mut args: Vec<&str> = vec!["fetch"];
    if options.prune {
        args.push("--prune");
    }
    if options.tags {
        args.push("--tags");
    }
    if options.force {
        args.push("--force");
    }
    args.extend(options.remote_args.iter().copied());
    run_git(&args, cwd, None).map(|_| ())
}

pub struct PullOptions<'a> {
    pub ff_only: bool,
    pub rebase: bool,
    pub force: bool,
    pub remote_args: &'a [&'a str],
}

pub fn pull(cwd: &Path, options: &PullOptions) -> Result<(), GitError> {
    let mut args: Vec<&str> = vec!["pull"];
    if options.ff_only {
        args.push("--ff-only");
    }
    if options.rebase {
        args.push("--rebase");
    }
    if options.force {
        args.push("--force");
    }
    args.extend(options.remote_args.iter().copied());
    run_git(&args, cwd, None).map(|_| ())
}

/// The nearest reachable tag, `git describe --tags` style. `None` when no
/// tag is reachable from HEAD at all (not an error - most repos have none).
/// `git branch --format=... --merged|--contains <rev>` - which local
/// branches stand in a given relation to a commit, for the revision
/// buffer's `Merged:`/`Contained:` lines.
pub fn branch_query(cwd: &Path, filter: &str, rev: &str) -> Result<String, GitError> {
    run_git(
        &["branch", "--format=%(refname:short)", filter, rev],
        cwd,
        None,
    )
}

/// `describe --tags --long`, which always spells out the distance
/// ("v1.0-0-gabc1234" even for an exact match) so the caller can split it
/// off the right without caring whether the tag name contains a dash.
pub fn describe_long(cwd: &Path, rev: &str) -> Option<String> {
    run_git(&["describe", "--tags", "--long", rev], cwd, None)
        .ok()
        .map(|s| s.trim().to_string())
}

/// `describe --contains`: the nearest tag that *contains* `rev`, as
/// "v2.0~3".
pub fn describe_contains(cwd: &Path, rev: &str) -> Option<String> {
    run_git(&["describe", "--contains", rev], cwd, None)
        .ok()
        .map(|s| s.trim().to_string())
}

pub fn describe_tags(cwd: &Path) -> Option<String> {
    run_git(&["describe", "--tags"], cwd, None)
        .ok()
        .map(|s| s.trim().to_string())
}

/// `b`/`branch/revision` in the Branch transient: `git checkout <target>`,
/// same as `magit-checkout`.
pub fn checkout(cwd: &Path, target: &str) -> Result<(), GitError> {
    run_git(&["checkout", target], cwd, None).map(|_| ())
}

/// `X f` - `git checkout <rev> -- <file>`, `magit-file-checkout`. Restores
/// one path from another revision into the worktree *and* the index -
/// unlike `checkout` above, this never moves HEAD or the current branch.
pub fn checkout_file(cwd: &Path, rev: &str, file: &str) -> Result<(), GitError> {
    run_git(&["checkout", rev, "--", file], cwd, None).map(|_| ())
}

/// `c`/`new branch` in the Branch transient: `git checkout -b <name>
/// [<start_point>]`, same as `magit-branch-and-checkout`.
pub fn create_branch_and_checkout(
    cwd: &Path,
    name: &str,
    start_point: Option<&str>,
) -> Result<(), GitError> {
    let mut args = vec!["checkout", "-b", name];
    if let Some(start_point) = start_point {
        args.push(start_point);
    }
    run_git(&args, cwd, None).map(|_| ())
}

/// Local + remote-tracking branch names, most-recently-committed first -
/// the candidate list behind the Branch transient's `b`/checkout picker.
/// Real Magit's own `magit-completing-read` (the one primitive every
/// ref-picking command in Magit shares - checkout, merge, rebase, tag,
/// stash apply, and more) leaves candidate ordering to the user's
/// completion framework; wagit has no such framework; picking "most
/// recently updated first" as its own opinionated default.
/// Tag names, newest first. `for-each-ref` over `refs/tags` rather than
/// magit's plain `git tag`, so the sort key is the same kind of date the
/// branch picker sorts by - `creatordate` reads the tag's own date for an
/// annotated tag and the commit's for a lightweight one, which is what
/// "newest" means to someone looking at the list.
///
/// Two `--sort`s because the last one is `for-each-ref`'s *primary* key:
/// date descending, and where several tags share a second (every tag a
/// script makes, and plenty made by hand) version order descending breaks
/// the tie. Plain refname order would put `v10.0` before `v9.0`.
pub fn list_tags(cwd: &Path) -> Result<Vec<String>, GitError> {
    let output = run_git(
        &[
            "for-each-ref",
            "--sort=-version:refname",
            "--sort=-creatordate",
            "--format=%(refname:short)",
            "refs/tags",
        ],
        cwd,
        None,
    )?;
    Ok(output
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// Move a branch that isn't checked out. `branch --force` rather than
/// magit's `update-ref`: it resolves the name itself, and it refuses when
/// the branch *is* checked out - a guard worth having, since that case is
/// supposed to have gone down the hard-reset path instead.
pub fn set_branch_ref(cwd: &Path, branch: &str, to: &str) -> Result<(), GitError> {
    run_git(&["branch", "--force", branch, to], cwd, None).map(|_| ())
}

pub fn list_branches_by_recency(cwd: &Path) -> Result<Vec<String>, GitError> {
    let output = run_git(
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
            "refs/remotes",
        ],
        cwd,
        None,
    )?;
    Ok(output
        .lines()
        .filter(|line| !line.ends_with("/HEAD"))
        .map(str::to_string)
        .collect())
}

/// Like `list_branches_by_recency`, but `refs/heads` only - `magit-read-
/// local-branch`'s own candidates are `magit-list-local-branch-names`,
/// which never includes a remote-tracking branch. `branch.<name>.*`
/// config only ever applies to a local branch, so a picker choosing which
/// one to configure shouldn't offer one that config could never apply to.
pub fn list_local_branches_by_recency(cwd: &Path) -> Result<Vec<String>, GitError> {
    let output = run_git(
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname:short)",
            "refs/heads",
        ],
        cwd,
        None,
    )?;
    Ok(output.lines().map(str::to_string).collect())
}

#[cfg(test)]
mod tests {
    use super::{build_file_patch, build_patch, is_probe, process_log, run_git};
    use wagit_domain::types::EntryMode;
    use wagit_domain::types::{ChangeKind, DiffLine, Hunk};

    /// `git stash show` is a probe (`write_patch`'s `PatchSource::Stash`
    /// arm, and `f`'s own patch read, both run it) - unlike `git stash
    /// push`/`apply`/`pop`/`drop`, which write and belong in `$`. An
    /// arch-review catch: `"stash"` reaching `write_patch` wasn't in
    /// `READ_ONLY_FORMS` at all, so `git stash show -p ...` was recorded
    /// as if it were a write every time it ran.
    #[test]
    fn stash_show_is_a_probe_and_stash_push_is_not() {
        assert!(is_probe(&["stash", "show", "-p", "stash@{0}"]));
        assert!(!is_probe(&["stash", "push", "-q", "-m", "wip"]));
    }

    /// The same fact, end to end through the real process log rather than
    /// the pure predicate alone - `git stash show` must never appear in
    /// `$`, even though `git stash push` (which precedes it here, to have
    /// something to show) correctly does.
    #[test]
    fn stash_show_never_reaches_the_process_log() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        run_git(&["init", "-q"], dir.path(), None).expect("init");
        run_git(
            &["config", "user.email", "test@example.com"],
            dir.path(),
            None,
        )
        .expect("config");
        run_git(&["config", "user.name", "t"], dir.path(), None).expect("config");
        std::fs::write(dir.path().join("f.txt"), "1\n").expect("write");
        run_git(&["add", "f.txt"], dir.path(), None).expect("add");
        run_git(&["commit", "-q", "-m", "init"], dir.path(), None).expect("commit");
        std::fs::write(dir.path().join("f.txt"), "2\n").expect("write");
        run_git(&["stash", "push", "-q", "-m", "wip"], dir.path(), None).expect("stash push");

        run_git(&["stash", "show", "-p", "stash@{0}"], dir.path(), None).expect("stash show");

        let log = process_log(dir.path());
        assert!(
            log.iter().any(|entry| entry.command.contains("stash push")),
            "the write is recorded: {log:?}"
        );
        assert!(
            log.iter()
                .all(|entry| !entry.command.contains("stash show")),
            "the probe is not: {log:?}"
        );
    }

    /// wagit owns the terminal - it is a full-screen TUI - so git must never
    /// try to open an editor in it. Here that is checked the way git itself
    /// resolves the question, through wagit's own runner, with a hostile
    /// editor configured in the repository to be beaten.
    ///
    /// The assertion is only *strong* where the surrounding environment
    /// doesn't already export GIT_EDITOR: a shell that sets it to `true`
    /// satisfies this either way, which is exactly how the missing setting
    /// went unnoticed. The gate runs without one.
    #[test]
    fn git_is_never_handed_an_interactive_editor() {
        let dir = tempfile::TempDir::new().expect("temp dir");
        run_git(&["init", "-q"], dir.path(), None).expect("init");
        run_git(&["config", "core.editor", "hx"], dir.path(), None).expect("config");

        let editor = run_git(&["var", "GIT_EDITOR"], dir.path(), None).expect("git var");

        assert_eq!(
            editor.trim(),
            "true",
            "a wagit-run git resolves the no-op editor, not the terminal's"
        );
    }

    #[test]
    fn build_patch_renders_a_git_apply_ready_unified_diff() {
        let hunk = Hunk {
            old_start: 1,
            old_count: 3,
            new_start: 1,
            new_count: 3,
            lines: vec![
                DiffLine::Context {
                    text: "line1".into(),
                    old_lineno: 1,
                    new_lineno: 1,
                },
                DiffLine::Del {
                    text: "line2".into(),
                    old_lineno: 2,
                },
                DiffLine::Add {
                    text: "CHANGED".into(),
                    new_lineno: 2,
                },
                DiffLine::Context {
                    text: "line3".into(),
                    old_lineno: 3,
                    new_lineno: 3,
                },
            ],
        };

        let patch = build_patch(
            "committed.txt",
            ChangeKind::Modified,
            EntryMode::Regular,
            &hunk,
        )
        .expect("an ordinary hunk builds a patch");

        assert_eq!(
            patch,
            "diff --git a/committed.txt b/committed.txt\n\
             --- a/committed.txt\n\
             +++ b/committed.txt\n\
             @@ -1,3 +1,3 @@\n\
             \x20line1\n\
             -line2\n\
             +CHANGED\n\
             \x20line3\n"
        );
    }

    #[test]
    fn build_file_patch_lays_every_hunk_under_one_diff_git_preamble() {
        let first = Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 1,
            new_count: 1,
            lines: vec![
                DiffLine::Del {
                    text: "old".into(),
                    old_lineno: 1,
                },
                DiffLine::Add {
                    text: "new".into(),
                    new_lineno: 1,
                },
            ],
        };
        let second = Hunk {
            old_start: 10,
            old_count: 1,
            new_start: 10,
            new_count: 1,
            lines: vec![DiffLine::Add {
                text: "added".into(),
                new_lineno: 10,
            }],
        };

        let patch = build_file_patch(
            "committed.txt",
            ChangeKind::Modified,
            EntryMode::Regular,
            &[first, second],
        )
        .expect("two ordinary hunks build a patch");

        assert_eq!(
            patch,
            "diff --git a/committed.txt b/committed.txt\n\
             --- a/committed.txt\n\
             +++ b/committed.txt\n\
             @@ -1 +1 @@\n\
             -old\n\
             +new\n\
             @@ -10 +10 @@\n\
             +added\n"
        );
    }

    /// `git apply` needs `new file mode` *alongside* `--- /dev/null`, not
    /// just the `/dev/null` path alone - confirmed against a real `git
    /// apply` before this was written, not assumed: without the mode
    /// line it tries to open a literal path named `dev/null` and fails.
    #[test]
    fn build_patch_for_an_added_file_uses_dev_null_and_a_mode_line() {
        let hunk = Hunk {
            old_start: 0,
            old_count: 0,
            new_start: 1,
            new_count: 1,
            lines: vec![DiffLine::Add {
                text: "brand new".into(),
                new_lineno: 1,
            }],
        };

        let patch = build_patch("new.txt", ChangeKind::Added, EntryMode::Regular, &hunk)
            .expect("an added file still builds a patch");

        assert_eq!(
            patch,
            "diff --git a/new.txt b/new.txt\n\
             new file mode 100644\n\
             --- /dev/null\n\
             +++ b/new.txt\n\
             @@ -0,0 +1 @@\n\
             +brand new\n"
        );
    }

    /// The mirror of the added case: `deleted file mode` alongside
    /// `+++ /dev/null` on the *new* side.
    #[test]
    fn build_patch_for_a_deleted_file_uses_dev_null_and_a_mode_line() {
        let hunk = Hunk {
            old_start: 1,
            old_count: 1,
            new_start: 0,
            new_count: 0,
            lines: vec![DiffLine::Del {
                text: "going away".into(),
                old_lineno: 1,
            }],
        };

        let patch = build_patch("gone.txt", ChangeKind::Deleted, EntryMode::Regular, &hunk)
            .expect("a deleted file still builds a patch");

        assert_eq!(
            patch,
            "diff --git a/gone.txt b/gone.txt\n\
             deleted file mode 100644\n\
             --- a/gone.txt\n\
             +++ /dev/null\n\
             @@ -1 +0,0 @@\n\
             -going away\n"
        );
    }
}

/// `git worktree list --porcelain` - a probe, see `READ_ONLY_FORMS`.
pub fn worktree_list(cwd: &Path) -> Result<String, GitError> {
    run_git(&["worktree", "list", "--porcelain"], cwd, None)
}

pub fn worktree_add(cwd: &Path, dir: &str, commit: &str) -> Result<(), GitError> {
    run_git(&["worktree", "add", dir, commit], cwd, None).map(|_| ())
}

pub fn worktree_add_branch(
    cwd: &Path,
    dir: &str,
    branch: &str,
    start: &str,
) -> Result<(), GitError> {
    run_git(&["worktree", "add", "-b", branch, dir, start], cwd, None).map(|_| ())
}

pub fn worktree_move(cwd: &Path, from: &str, to: &str) -> Result<(), GitError> {
    run_git(&["worktree", "move", from, to], cwd, None).map(|_| ())
}

/// `--force` because magit has already confirmed by the time this runs.
pub fn worktree_remove(cwd: &Path, path: &str) -> Result<(), GitError> {
    run_git(&["worktree", "remove", "--force", path], cwd, None).map(|_| ())
}

pub fn worktree_prune(cwd: &Path) -> Result<(), GitError> {
    run_git(&["worktree", "prune"], cwd, None).map(|_| ())
}

#[cfg(test)]
mod cherry_tests {
    use super::parse_cherry;

    /// `magit-log-cherry-re` is `^([-+]) (hash) (msg)$`, and the block is
    /// reversed. A line that does not match is skipped rather than
    /// guessed at - git prints nothing else here, but a stray line should
    /// not become a commit row.
    #[test]
    fn a_cherry_block_parses_into_marked_commits_newest_first() {
        let parsed = parse_cherry("+ abc1234 older\n- def5678 newer, already applied\n");
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].summary, "newer, already applied");
        assert!(
            parsed[0].equivalent,
            "`-` means git found an equivalent patch on the focus side"
        );
        assert_eq!(parsed[1].sha, "abc1234");
        assert!(!parsed[1].equivalent);

        assert!(parse_cherry("").is_empty());
        assert!(
            parse_cherry("fatal: bad revision\n").is_empty(),
            "a line with no marker is not a commit"
        );
    }
}
