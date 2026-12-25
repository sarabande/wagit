//! Git mutations that shell out to the `git` binary directly, rather than
//! going through gix: `git apply`'s patch semantics (hunk stage/unstage/
//! discard) and infrequent one-shots (commit, stash apply/pop/drop) have
//! no gitoxide equivalent, and none of these are on the latency-sensitive
//! read path - see the wagit-git design.
//!
//! The tag reads are the ones here rather than in `status`/`log`:
//! `current_tag_with_distance` and `next_tag_with_distance` feed the
//! status header's `Tag:`/`Tags:` line, and `current_tag` is the name
//! half of the first. `describe_tags` - a single `git describe --tags`
//! whose answer the header printed verbatim - was deleted by #116.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use wagit_domain::GitError;
use wagit_domain::rebase::{Base, TodoAction};
use wagit_domain::service::{
    BisectOptions, BisectStep, CherryPickOptions, RevertOptions, TagOptions,
};
use wagit_domain::types::{
    ChangeKind, DiffLine, EntryMode, Hunk, LogArgs, ProcessEntry, ShortStat, TagDistance,
};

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
    // `magit-unmerged-files`' own read. A separate entry because the test
    // is an exact match on the subcommand and `diff-files` is not `diff` -
    // and it belongs here for magit's own reason: `magit-git-items` goes
    // through the string-returning family, which never reaches magit's
    // process buffer.
    "diff-files",
    "for-each-ref",
    "log",
    "ls-files",
    "ls-remote",
    "merge-base",
    "name-rev",
    // Has no write form at all - added alongside `submodule_diff_count`
    // (#103), which the modules-list buffer's four ahead/behind columns
    // run once per direction per populated module. `merges_since` already
    // called this before #103 and had the identical gap unnoticed, since
    // it runs far less often.
    "rev-list",
    "rev-parse",
    "shortlog",
    "show",
    "status",
    // Every call in this file reads (`[--short] <ref>`) - the write form
    // takes a second positional (`symbolic-ref <name> <ref>`), which
    // nothing here passes. Added alongside `submodule_branch` (#102): a
    // modules-list refresh runs this once per populated module, and
    // without this entry every one of those unfiltered reads pushes
    // real `$`-buffer history out of the shared, capacity-bounded
    // process log.
    "symbolic-ref",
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
    // `--list` likewise: `magit-get-tracked` reads every `remote.*.fetch`
    // through `magit-git-lines`, which never reaches magit's process
    // buffer. Without this every `P o` puts a config dump directly above
    // the `git push` you opened `$` to read.
    ("config", "--list"),
    // `submodule foreach -q printf ...` is magit's `magit-git-lines`
    // probe for the path-to-name mapping, which never reaches its process
    // buffer. Without this, `o k` under a prefix puts a `foreach` above
    // the removal you opened `$` to read.
    // `magit--read-mergetool` reads this through `magit-git-lines`.
    ("mergetool", "--tool-help"),
    ("branch", "--merged"),
    ("branch", "--contains"),
    ("branch", "--list"),
    // `worktree` writes (add/move/remove/prune) belong in `$`; listing is
    // a probe that runs on every worktree popup and would bury them.
    // `stash push/apply/pop/drop/branch` write and belong in `$`; `stash
    // show` (`W s`'s Stash source, and `f`'s own patch read) is a probe -
    // an arch-review catch, since `write_patch`'s `PatchSource::Stash` arm
    // is the only patch source whose subcommand isn't already `diff`/`show`
    // on its own.
    // `submodule_stash_count` (#103) - `magit-repolist-column-stashes`'
    // own read, run once per populated module on every list open/refresh.
];

/// Subcommands that are a probe only in their *bare* form - `git remote`
/// lists, `git remote add` writes. `READ_ONLY_FORMS` can't express this:
/// it looks for a flag that is present, and here the discriminator is that
/// nothing follows at all.
const READ_ONLY_BARE: &[&str] = &["remote"];

/// Read-only *subcommands*, which must appear **second** - unlike
/// [`READ_ONLY_FORMS`], whose flags may appear anywhere in the argv.
///
/// The distinction is not pedantry: `READ_ONLY_FORMS` tests
/// `args.contains`, so `("submodule", "foreach")` there would also match a
/// *module named* `foreach`, hiding its own `deinit` and `rm` from `$`.
/// The same was true of `worktree list` and `stash show`/`list` before
/// this split - a pre-existing imprecision rather than a new one, found
/// by a review of the `submodule foreach` entry that joined them.
const READ_ONLY_SUBCOMMANDS: &[(&str, &str)] = &[
    // `magit-list-worktrees` is a read; every other `worktree` form writes.
    ("worktree", "list"),
    // `W s` reads a stash's patch through this, where `stash push`/`apply`/
    // `pop`/`drop` all write.
    ("stash", "show"),
    ("stash", "list"),
    // `magit-submodule-remove`'s path-to-name read, which magit takes with
    // `magit-git-lines` and never shows.
    ("submodule", "foreach"),
];

fn is_probe(args: &[&str]) -> bool {
    let Some(sub) = args.first() else {
        return false;
    };
    READ_ONLY.contains(sub)
        || (READ_ONLY_BARE.contains(sub) && args.len() == 1)
        || READ_ONLY_FORMS
            .iter()
            .any(|(subcommand, flag)| subcommand == sub && args.contains(flag))
        || READ_ONLY_SUBCOMMANDS
            .iter()
            .any(|(subcommand, second)| subcommand == sub && args.get(1) == Some(second))
}

fn record(cwd: &Path, args: &[&str], code: i32, output: &str) {
    tracing::debug!(cwd = %cwd.display(), ?args, code, "git");
    if is_probe(args) {
        return;
    }
    record_command(
        cwd,
        std::iter::once("git")
            .chain(args.iter().copied())
            .collect::<Vec<_>>()
            .join(" "),
        code,
        output,
    );
}

/// One invocation, already spelled the way the `$` buffer should show it.
/// [`record`] is the git-shaped caller, which puts `git` in front of its
/// argv; `!`'s shell rows have a different program to name.
fn record_command(cwd: &Path, command: String, code: i32, output: &str) {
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
            command,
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

/// `run_git`, but handing back git's exit code alongside the error.
///
/// Only for the handful of commands where a *particular* non-zero code
/// means something other than failure - `git config --unset` exits 5 when
/// the key was not set, which magit treats as nothing to do. Everything
/// else should keep using `run_git`, where any non-zero code is an error.
fn run_git_code(args: &[&str], cwd: &Path) -> Result<String, (i32, GitError)> {
    let (code, stdout, combined) = spawn_git(args, cwd, None, &[]).map_err(|e| (-1, e.into()))?;
    if code == 0 {
        return Ok(stdout);
    }
    Err((code, GitError::Command(combined)))
}

/// The environment every *captured* `git` wagit runs gets, before the
/// caller's own.
///
/// wagit is a full-screen TUI on the alternate screen, and a git command
/// run for its output has nowhere to put an editor: its stdio is piped and
/// the screen belongs to the session. So `GIT_EDITOR=true` makes every
/// editor step accept what git already generated instead - the message an
/// autosquash `squash!` concatenates, a merge message where git would
/// otherwise prompt.
///
/// Without it, whether wagit worked depended on the shell it was started
/// from: a terminal exporting `EDITOR=hx` would have git launch helix
/// *inside* wagit's own screen mid-rebase, drawing over it with no way
/// back. It is also what the test suite was unknowingly relying on - see
/// `tests::git_is_never_handed_an_interactive_editor`.
///
/// **[`run_git_interactive`] is the deliberate exception**, and the whole
/// reason this is a property of the *runner* rather than of git: a command
/// that is meant to open an editor is run with the terminal handed to it
/// and this pinning left off. Magit answers the same question with
/// `with-editor`, pointing GIT_EDITOR at emacsclient so Emacs hosts the
/// editor; wagit hands over the real terminal and takes it back.
const BASE_ENV: &[(&str, &str)] = &[("GIT_EDITOR", "true")];

/// Runs git with wagit's terminal handed to it, for a command whose whole
/// point is to open an editor.
///
/// Three things differ from [`run_git`], and each is load-bearing:
///
/// * **stdio is inherited**, so the editor draws on the real terminal and
///   reads real keys. Nothing is captured, so nothing is reported back
///   beyond success or failure - which is the trade: you watched it happen.
/// * **`GIT_EDITOR` is not pinned**, so git resolves the editor by its own
///   rules (`core.editor`, `GIT_EDITOR`, `VISUAL`, `EDITOR`, then its
///   built-in default). Choosing for the user would be wrong twice over -
///   it is git's documented order, and magit does not override it either.
///   `env` is for a caller that has its *own* answer to give, the way
///   `run_git_with_env` is: `rebase -i` needs `GIT_SEQUENCE_EDITOR` even
///   while the message editor stays the user's.
/// * **the caller must already have suspended the TUI.** This function
///   cannot do it: the terminal belongs to the composition root, which is
///   why an editor row hands itself back rather than running on a worker.
///
/// The invocation is still recorded in the process log, so `$` shows what
/// ran even though its output went to the screen instead.
pub fn run_git_interactive(
    args: &[&str],
    cwd: &Path,
    env: &[(&str, &str)],
) -> Result<(), GitError> {
    let mut cmd = Command::new("git");
    // NO `BASE_ENV` HERE, and no test can catch its return. Adding it back
    // would pin `GIT_EDITOR=true` and silently turn every editor row into a
    // no-op - but only when the caller passes no pair of its own *and* the
    // environment exports none, which is precisely the case a hermetic test
    // cannot construct: a test that let the ambient environment decide
    // would pass or fail by the developer's shell. Verified by mutation,
    // and recorded as surviving.
    cmd.arg("--no-pager")
        .args(args)
        .current_dir(cwd)
        .envs(env.iter().copied())
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    let code = cmd.status()?.code().unwrap_or(-1);
    // Nothing was captured, so the log records the invocation with no
    // output rather than pretending to some.
    record(cwd, args, code, "");
    if code == 0 {
        return Ok(());
    }
    Err(GitError::Command(format!(
        "git {} exited {code}",
        args.join(" ")
    )))
}

fn run_git_with_env(
    args: &[&str],
    cwd: &Path,
    input: Option<&str>,
    env: &[(&str, &str)],
) -> Result<String, GitError> {
    let (code, stdout, combined) = spawn_git(args, cwd, input, env)?;
    if code == 0 {
        return Ok(stdout);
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

/// Runs git and reports `(exit code, stdout, both streams joined)`,
/// recording the invocation in the process log. The two callers above
/// differ only in whether a non-zero code is allowed to mean something.
fn spawn_git(
    args: &[&str],
    cwd: &Path,
    input: Option<&str>,
    env: &[(&str, &str)],
) -> Result<(i32, String, String), std::io::Error> {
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
    let code = output.status.code().unwrap_or(-1);
    record(cwd, args, code, &combined);
    Ok((code, stdout_text.into_owned(), combined))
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
/// `magit-git-shortlog`'s command - `git shortlog <args> <range>`, in
/// magit's argument order.
///
/// The range is a single argument and goes last, which is where magit puts
/// it (`(magit-git-insert "shortlog" args rev)`). `s` builds it as
/// `<commit>..` before calling; `r` passes what the user typed.
///
/// **That order is magit's rather than load-bearing**, and is recorded as
/// a surviving mutant: git accepts these flags after the rev too, so
/// swapping the two changes no output. It matches magit because there is
/// no reason to differ, not because anything here would notice.
pub fn shortlog(
    cwd: &Path,
    args: &wagit_domain::types::ShortlogArgs,
    range: &str,
) -> Result<String, GitError> {
    let mut argv = vec!["shortlog".to_string()];
    argv.extend(args.argv());
    argv.push(range.to_string());
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None)
}

/// `magit-unmerged-files` - `git diff-files -z --name-only
/// --diff-filter=U`, verbatim including the `-z`, so a path with a space
/// or a quote in it comes back whole rather than through git's C-style
/// quoting.
pub fn unmerged_files(cwd: &Path) -> Result<Vec<String>, GitError> {
    let out = run_git(
        &["diff-files", "-z", "--name-only", "--diff-filter=U"],
        cwd,
        None,
    )?;
    Ok(out
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect())
}

/// `! m` - `git mergetool --gui -- <file>` with the terminal handed over.
///
/// The `--` is not decoration: a file named like a revision would
/// otherwise be ambiguous, and magit passes it too.
/// `tool` is `-t --tool=`, the settings group's one row that reaches the
/// command line rather than git configuration - magit splices
/// `(transient-args 'magit-git-mergetool)` in at the same place.
pub fn mergetool(cwd: &Path, file: &str, tool: Option<&str>) -> Result<(), GitError> {
    let mut argv: Vec<String> = vec!["mergetool".into(), "--gui".into()];
    if let Some(tool) = tool {
        argv.push(format!("--tool={tool}"));
    }
    argv.push("--".into());
    argv.push(file.to_string());
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git_interactive(&borrowed, cwd, &[])
}

pub fn combined_diff(cwd: &Path, path: &str) -> Result<String, GitError> {
    run_git(&["diff", "--no-ext-diff", "--", path], cwd, None)
}

/// `-X --diff-merges=<mode>` over one commit (#73), as raw patch text for
/// [`crate::combined::parse_files`] to read.
///
/// **Shells out for the same reason `combined_diff` above does**: gix has
/// no combined diff at all, and `combined`/`dense-combined` are precisely
/// the two values that need one. `first-parent` could in principle be a
/// gix tree diff against parent 1, but it is served from here too so all
/// four values come back in one shape through one parser - a second route
/// producing `FileEntry`s a different way is exactly the drift the single
/// `DiffArgs::limit` boundary exists to prevent.
///
/// `--format=` empties `git show`'s commit header, leaving the patch
/// alone; the revision buffer builds its own headers from gix and would
/// otherwise have to skip past a second copy of them.
pub fn show_diff_merges(cwd: &Path, rev: &str, mode: &str) -> Result<String, GitError> {
    run_git(
        &[
            "show",
            "--no-ext-diff",
            "--format=",
            &format!("--diff-merges={mode}"),
            rev,
        ],
        cwd,
        None,
    )
}

/// Magit's own log `--format`, from `magit-log.el`'s format constant:
/// form-feed-separated fields, in magit's order. `%H` is here only so the
/// caller can key decorations by a full sha - magit reads `%D` instead,
/// but `refs::decorations` already filters ref labels the way
/// `magit-format-ref-labels` does, and re-deriving that from `%D` would be
/// a worse copy.
/// `magit-log-color-graph-limit`, which magit ships at 256 - the count
/// past which it drops `--color` because turning the escapes into faces
/// is too slow. wagit parses them rather than facing them and so has no
/// such cost, but the *rows it draws* have to be magit's: a log of 300
/// commits is uncoloured there, and a coloured one here would be wagit's
/// own behaviour.
const COLOR_GRAPH_LIMIT: usize = 256;

/// `magit-log-show-signatures-limit`, also 256 - "checking the signature
/// of a large number of commits is just too slow". A separate constant
/// from [`COLOR_GRAPH_LIMIT`] though they share a value, because magit
/// keeps them as two options and either could move.
const SIGNATURE_LIMIT: usize = 256;

/// Whether this read carries a `%G?` field.
///
/// **One function because it is one decision**, asked twice: once by
/// [`log_graph`] building the `--format`, and once by the parser deciding
/// how many form-feed fields to expect. Written out twice, the two drift -
/// and drifting silently shifts every field behind the verdict into the
/// wrong slot rather than failing, which a mutation of either half alone
/// proved could pass every test.
///
/// **`-n` unset drops it, the same way an over-large `-n` does** - magit's
/// `((not limit) ...)` arm at magit-log.el:1266, which sits above the
/// count test and has its own message. `is_some_and` rather than
/// `is_none_or`: an unlimited log verifies *more* signatures than any
/// limit magit would refuse, so "nothing to exceed" is exactly backwards.
pub(crate) fn signatures_survive(args: &LogArgs) -> bool {
    args.show_signature && args.limit.is_some_and(|limit| limit <= SIGNATURE_LIMIT)
}

const GRAPH_FORMAT: &str = "--format=%H%x0c%h%x0c%aN%x0c%at%x0c%s";

/// The same with `%G?` **before the author**, which is where
/// `magit-log-heading-format` puts it: between `%D` (refs) and `%aN`.
/// wagit's format carries no `%D` - decorations come from gix keyed by
/// `%H` - so "after the refs" is "after the hash" here, and the position
/// relative to every field that does survive is magit's.
const SIGNED_GRAPH_FORMAT: &str = "--format=%H%x0c%h%x0c%G?%x0c%aN%x0c%at%x0c%s";

/// What `-h`/`++header` appends to [`GRAPH_FORMAT`] - magit's
/// `magit-log-revision-headers-format`, wrapped the way
/// `magit-log.el:1285` wraps it: a newline before it and one after.
///
/// `%n` rather than a literal newline only because this lives in an argv
/// string; git treats them the same.
///
/// **The `%+` matters.** `%+b`/`%+N` emit a newline *before* the field and
/// nothing at all when it is empty, which is what makes a commit with no
/// body and no notes read `blank / Author / Committer` rather than
/// carrying two stray blank lines. Verified against a real magit log
/// buffer over a commit with a body, one with a note and one with
/// neither.
///
/// magit writes the same string twice in an `if` on `--graph` whose arms
/// are identical (`magit-log.el:1286-1288`); there is one here because
/// there is one behaviour.
const HEADER_FORMAT: &str = "%n%+b%+N%nAuthor:    %aN <%aE>%nCommitter: %cN <%cE>%n";

/// `git log --graph` for the log buffer.
///
/// `--graph` is not a wagit choice: it is in `magit-log-mode`'s own
/// default arguments. Note it **implies `--topo-order`**, so this returns
/// a different ordering from `log::recent_commits`' commit-time walk -
/// which is the parity-correct one, since magit's log buffer is
/// topo-ordered for exactly this reason.
pub fn log_graph(cwd: &Path, args: &LogArgs) -> Result<String, GitError> {
    let follow = follows_a_single_path(args);

    let mut argv: Vec<String> = vec!["log".into()];
    if let Some(limit) = args.limit {
        argv.push(format!("-n{limit}"));
    }
    if graph_survives(args) {
        argv.push("--graph".into());
        // `magit-log--maybe-drop-color-graph`: `--color` is removed unless
        // `--graph` is on *and* `-n` is set *and* the count is at most
        // `magit-log-color-graph-limit` (256), `ansi-color` being "just
        // too slow" past that. One of those three is structural - this arm
        // *is* the `--graph` test - and the other two are both live.
        //
        // **`-n` set and `-n` small are separate arms, in that order**
        // (magit-log.el:1192-1199), each with its own message. This read
        // "`LogArgs::limit` is always set - so only the count is a live
        // condition" until `=` needed an unlimited log to toggle into; the
        // sentence was true of the type and never of magit. Reading the
        // count arm alone gives the opposite answer, since an unset limit
        // exceeds nothing.
        //
        // magit's own default `-n256` survives it by one, `(> limit 256)`
        // being false at exactly 256. wagit drops silently where magit
        // messages, in both arms alike.
        if args.color && args.limit.is_some_and(|limit| limit <= COLOR_GRAPH_LIMIT) {
            argv.push("--color".into());
        }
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
    // `-L<trace>:<file>` (#78). git refuses it beside a pathspec
    // (`-L` and `--` name the same thing two ways), and magit cannot
    // produce that combination either - its reader builds the whole
    // argument including the file - so the `--` block below is skipped
    // while this is set rather than left to git to reject.
    if let Some(trace) = &args.line_trace {
        argv.push(format!("-L{trace}"));
    }
    // `magit-diff--maybe-add-stat-arguments` prepends
    // `magit-diff-extra-stat-arguments` alongside `--stat`, which defaults
    // to **nil** - so no `--stat-width` and nothing else rides along.
    if args.stat && args.graph {
        argv.push("--stat".into());
    }
    // **`--numstat` in place of `--stat`, and wagit's own addition - not
    // one Magit ever passes here.** Real Magit's log-buffer wash
    // (`magit-log-wash-rev`) parses whatever `--stat` itself printed
    // verbatim - a bar git has already scaled to *its* terminal width -
    // and never asks for `--numstat` outside the diff/revision buffer's
    // own command. wagit's `Node::DiffStatFile` carries exact counts and
    // re-scales its own bar (the same convention the diff/revision
    // buffer's diffstat already follows - see `diffstat_nodes`'s doc
    // comment), so it needs exact numbers rather than git's pre-scaled
    // bar text - which `--numstat` gives directly, uniformly whether
    // `-p` is also on or not (`log_diff::parse_numstat`). `--stat`'s own
    // block is requested only when `--graph` is on, purely for #87's
    // flat-text rendering to show - past that point nothing reads it, so
    // it would be dead output on the wire for every commit. Gated on
    // `!args.graph` in the other direction, matching `log::entries`'s own
    // condition for parsing any of this at all - with `--graph` on,
    // nothing looks at `--numstat`, and requesting it would only leak
    // extra numstat lines into #87's flat body text, which a real Magit
    // buffer never shows.
    if args.stat && !args.graph {
        argv.push("--numstat".into());
    }
    if args.patch {
        argv.push("--patch".into());
    }
    // **`--show-signature` is never passed.** magit removes it and puts
    // `%G?` in the format instead, so git does the gpg work and reports
    // one character - dropped without `-n` or past the limit, as `--color`
    // is. `%G?` sits between `%D` and `%aN` in
    // `magit-log-heading-format`; wagit's format has no `%D`, so it lands
    // right after the hash - the same position relative to every field
    // that does survive.
    let base = match signatures_survive(args) {
        true => SIGNED_GRAPH_FORMAT,
        false => GRAPH_FORMAT,
    };
    argv.push(if args.header {
        format!("{base}{HEADER_FORMAT}")
    } else {
        base.into()
    });
    // Magit's REVS, in git's own position for them: after the options and
    // before `--`. Empty leaves git to default to `HEAD`, which is what
    // every log before the "over other refs" rows passed.
    argv.extend(args.revs.iter().cloned());
    if !args.paths.is_empty() && args.line_trace.is_none() {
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
    // `git config --unset-all` exits **5** for a key that was not set, and
    // magit treats that as nothing to do: `magit-set` runs through
    // `magit-call-git` and never looks at the code, so unsetting an absent
    // variable is a no-op for every one of its `magit--git-variable`
    // infixes. Only 5 is forgiven - a config file wagit cannot write (4)
    // or an invalid key (1) still fails, which is why this checks the code
    // rather than treating every `--unset` failure as benign.
    const CONFIG_KEY_NOT_SET: i32 = 5;
    match run_git_code(&argv, cwd) {
        Ok(_) => Ok(()),
        Err((code, _)) if value.is_none() && code == CONFIG_KEY_NOT_SET => Ok(()),
        Err((_, error)) => Err(error),
    }
}

/// One variable, from the whole cascade - magit's `magit-get`.
pub fn config_get(cwd: &Path, key: &str) -> Option<String> {
    run_git(&["config", "--get", key], cwd, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Every value of a multi-valued variable, in config order - magit's
/// `magit-get-all`.
pub fn config_get_all(cwd: &Path, key: &str) -> Vec<String> {
    run_git(&["config", "--get-all", key], cwd, None)
        .map(|out| out.lines().map(str::to_string).collect())
        .unwrap_or_default()
}

/// `git config --unset <key> <value-regexp>`, matching one value of a
/// multi-valued variable.
///
/// The value is a **regexp** to git, so it is escaped here the way magit's
/// `regexp-quote` escapes it there - a refspec's `*` and `+` would
/// otherwise be quantifiers matching the wrong entry, or none.
pub fn config_unset_value(cwd: &Path, key: &str, value: &str) -> Result<(), GitError> {
    let quoted = quote_regexp(value);
    run_git(&["config", "--unset", key, &quoted], cwd, None).map(|_| ())
}

/// `magit-set-all`: unset the variable if it holds anything, then add each
/// value back.
pub fn config_set_all(cwd: &Path, key: &str, values: &[String]) -> Result<(), GitError> {
    if config_get(cwd, key).is_some() {
        run_git(&["config", "--unset-all", key], cwd, None)?;
    }
    for value in values {
        run_git(&["config", "--add", key, value], cwd, None)?;
    }
    Ok(())
}

/// Emacs' `regexp-quote`, for the characters git's own (POSIX basic)
/// value matching treats specially.
fn quote_regexp(text: &str) -> String {
    text.chars()
        .flat_map(|c| {
            let escape = matches!(c, '.' | '*' | '+' | '?' | '[' | ']' | '^' | '$' | '\\');
            escape.then_some('\\').into_iter().chain(std::iter::once(c))
        })
        .collect()
}

/// One variable as a boolean - magit's `magit-get-boolean`, which is a
/// `--bool` read compared against `"true"`.
///
/// `--bool` is what does the work: git normalises `yes`/`on`/`1` (and
/// their negatives) to `true`/`false`, where [`config_get`]'s plain
/// `--get` hands back whatever spelling the file holds. Magit also passes
/// `--include`; that is redundant for this form, since git already
/// respects `include.*` when no specific file is named.
pub fn config_bool(cwd: &Path, key: &str) -> bool {
    run_git(&["config", "--bool", "--get", key], cwd, None)
        .map(|out| out.trim() == "true")
        .unwrap_or(false)
}

/// One variable read from the global config **through `--bool`**, kept
/// as git's normalised spelling rather than reduced to a `bool`.
///
/// `magit--git-variable:boolean`'s `transient-init-value`
/// (magit-transient.el:74-81) runs exactly this, and the *value* is what
/// its cycle then advances: unset -> "true" -> "false" -> unset. A plain
/// `--get` would return `yes` as `yes`, which is in neither choice, so
/// the cycle would miss and **unset a variable the user had set** - the
/// normalisation `config_bool` above already exists for, measured against
/// git 2.55.
pub fn config_bool_global(cwd: &Path, key: &str) -> Option<String> {
    run_git(&["config", "--global", "--bool", "--get", key], cwd, None)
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
        PatchSource::Worktree(rev) => {
            argv.extend(["diff".into(), rev.clone().unwrap_or_else(|| "HEAD".into())])
        }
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

/// `git mergetool --tool-help`, filtered as `magit--read-mergetool`
/// filters it (magit-extras.el:90).
///
/// Magit drops the first line (a heading) and then takes lines while they
/// begin with **two tabs**, stripping those two characters - the listing
/// is grouped under headings at one level of indentation and the tools
/// themselves sit under them. It stops at the first line that is not so
/// indented, which is the next heading, so only the first group is
/// offered.
pub fn mergetool_tools(cwd: &Path) -> Result<Vec<String>, GitError> {
    let out = run_git(&["mergetool", "--tool-help"], cwd, None)?;
    Ok(out
        .lines()
        .skip(1)
        .take_while(|line| line.starts_with("\t\t"))
        // **The name only, where magit keeps the whole line.** Its
        // `(substring line 2)` drops the two tabs and nothing else, which
        // was right when git printed bare names - git 2.55 pads each with
        // a description (`nvimdiff  Use Neovim with a custom layout...`),
        // so magit's own candidates cannot be passed to `--tool=` at all.
        // Measured against the real output rather than assumed.
        //
        // A stated divergence rather than parity: offering a candidate
        // that git then rejects is a row that reads as working and is not,
        // which is the failure the standing rule exists to prevent - and
        // here magit's version is the broken one.
        .filter_map(|line| line[2..].split_whitespace().next().map(str::to_string))
        .collect())
}

/// `git submodule foreach -q printf "$sm_path\0$name\n"` - magit's own
/// read (magit-submodule.el:404), returning the gitdir name for `module`.
///
/// **Must be asked before `deinit`**: `foreach` visits populated modules
/// only, so once a module is deinitialised it is not in the listing at
/// all and the name is unrecoverable.
///
/// The NUL separator is magit's, and it is what makes a path containing
/// whitespace safe to parse.
pub fn module_gitdir_name(cwd: &Path, module: &str) -> Result<Option<String>, GitError> {
    let out = run_git(
        &[
            "submodule",
            "foreach",
            "-q",
            r#"printf "$sm_path\0$name\n""#,
        ],
        cwd,
        None,
    )?;
    Ok(out.lines().find_map(|line| {
        let (path, name) = line.split_once('\0')?;
        (path == module).then(|| name.to_string())
    }))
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

/// `magit-repolist-column-branch`'s read, run inside `module` - `git
/// symbolic-ref --short HEAD`. `None` on a detached HEAD rather than an
/// error: magit's own `magit-get-current-branch` is `magit-git-string`,
/// which answers nil for a failing git call instead of raising.
pub fn submodule_branch(module: &Path) -> Option<String> {
    run_git(&["symbolic-ref", "--short", "HEAD"], module, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `magit-repolist-column-version`'s read, run inside `module`: `describe
/// --tags --dirty`, falling back to the committer-date MELPA form
/// (`%cd-g%h`, `--date=format:%Y%m%d.%H%M`) when there are no tags. The
/// leading space is magit's own rule for a value starting with a digit -
/// only the fallback form ever does - and is a literal character in the
/// string, confirmed against a live dump, not merely a face position.
pub fn submodule_version(module: &Path) -> Option<String> {
    let described = run_git(&["describe", "--tags", "--dirty"], module, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|s| !s.is_empty());
    let version = described.or_else(|| {
        run_git(
            &["log", "-1", "--format=%cd-g%h", "--date=format:%Y%m%d.%H%M"],
            module,
            None,
        )
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|s| !s.is_empty())
    })?;
    Some(if version.starts_with(|c: char| c.is_ascii_digit()) {
        format!(" {version}")
    } else {
        version
    })
}

/// `@{upstream}` resolved inside `module`, as a fetch-refspec-relative
/// name (`origin/main`) - `None` when no upstream is configured, or the
/// configured one doesn't resolve to a real ref. Native git's own
/// special-ref resolution, so the `remote = "."` local-upstream case (a
/// branch tracking another local branch) is handled correctly for free,
/// rather than hand-rolling `branch.<n>.remote`/`.merge` the way
/// `magit-get-upstream-branch` does.
pub fn submodule_upstream(module: &Path) -> Option<String> {
    run_git(&["rev-parse", "--abbrev-ref", "@{upstream}"], module, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// `magit-get-push-branch`'s own algorithm (VERIFY on), run inside
/// `module`: `branch.<branch>.pushRemote` else `remote.pushDefault`,
/// joined with the branch's own name, then checked for existence.
/// Deliberately not `@{push}`, which falls back to the fetch upstream and
/// would duplicate it rather than reporting blank when nothing is
/// configured.
pub fn submodule_push_branch(module: &Path, branch: &str) -> Option<String> {
    let remote = run_git(
        &["config", "--get", &format!("branch.{branch}.pushRemote")],
        module,
        None,
    )
    .ok()
    .filter(|s| !s.trim().is_empty())
    .or_else(|| {
        run_git(&["config", "--get", "remote.pushDefault"], module, None)
            .ok()
            .filter(|s| !s.trim().is_empty())
    })?;
    let target = format!("{}/{branch}", remote.trim());
    run_git(&["rev-parse", "--verify", "-q", &target], module, None).ok()?;
    Some(target)
}

/// `magit-rev-diff-count`'s own read inside `module`: `(ahead, behind)` -
/// commits reachable from `HEAD` and not `target`, and the reverse.
/// `(None, None)` when `target` is `None` or the count can't be read -
/// magit's `and$` short-circuit, which is what makes a column blank
/// rather than `0`.
pub fn submodule_diff_count(module: &Path, target: Option<&str>) -> (Option<u32>, Option<u32>) {
    let Some(target) = target else {
        return (None, None);
    };
    let Ok(out) = run_git(
        &[
            "rev-list",
            "--left-right",
            "--count",
            &format!("HEAD...{target}"),
        ],
        module,
        None,
    ) else {
        return (None, None);
    };
    let mut parts = out.split_whitespace();
    let ahead = parts.next().and_then(|s| s.parse().ok());
    let behind = parts.next().and_then(|s| s.parse().ok());
    (ahead, behind)
}

/// `magit-repolist-column-stashes`' own count, run inside `module` -
/// `git stash list` exits 0 with empty output when there is no
/// `refs/stash`, so this never needs the `find_reference` early-return
/// `stash::list_stashes` (the gix-based read, scoped to the superproject
/// only) uses.
pub fn submodule_stash_count(module: &Path) -> u32 {
    run_git(&["stash", "list", "--format=%H"], module, None)
        .map(|out| out.lines().filter(|l| !l.trim().is_empty()).count() as u32)
        .unwrap_or(0)
}

/// `K`, `magit-file-untrack` - `git rm --cached [--force] -- <paths>`.
///
/// A slice rather than one path because magit's own body is
/// `("rm" "--cached" (and force "--force") "--" files)` - **one**
/// invocation carrying every file, whether the region selected several or
/// the minibuffer read one (magit-files.el:644). The single-file caller
/// passes a one-element slice and produces the identical argv it did
/// before (#128).
///
/// **No empty-slice guard**, deliberately. Neither caller can produce one -
/// the single-file branch passes exactly one path and the region branch
/// requires at least two - so a guard here is one no mutation could
/// distinguish from its absence, which this repo does not keep. It would
/// also turn an impossible call into a silent success where `git rm`'s own
/// "No pathspec given" is the loud answer, and trading a loud failure for a
/// quiet one is a trade recorded as refused elsewhere (#13).
pub fn untrack_files(cwd: &Path, paths: &[&str], force: bool) -> Result<(), GitError> {
    // magit's argv order exactly: the flag sits between `--cached` and the
    // `--` separator.
    let mut args = vec!["rm", "--cached"];
    if force {
        args.push("--force");
    }
    args.push("--");
    args.extend(paths.iter().copied());
    run_git(&args, cwd, None).map(|_| ())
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
/// **Each row passes only the arguments its own magit command reads, and
/// that is narrower than the popup's argument groups suggest.** Read off
/// the four command bodies rather than inferred from the layout:
///
/// ```elisp
/// (magit-run-git-with-editor "notes" (and ref (concat "--ref=" ref)) "edit"   commit)
/// (magit-run-git-with-editor "notes" (and ref (concat "--ref=" ref)) "remove" commit)
/// (magit-run-git-with-editor "notes" "merge" ref)
/// (magit-run-git-with-editor "notes" "prune" (and dry-run "--dry-run"))
/// ```
///
/// So `--ref=` reaches edit and remove only, `--dry-run` reaches prune
/// only, and **`--strategy=` reaches nothing at all**: `magit-notes-merge`
/// never calls `transient-args`, so its own infix is inert in magit too.
/// The row is still offered, because magit offers it - a switch magit
/// shows and ignores is reproduced by showing and ignoring it, not by
/// inventing a use for it.
///
/// These were one shared builder until it was caught feeding every switch
/// to every subcommand, which emits argv git rejects outright
/// (`git notes --ref=X edit --strategy=Y --dry-run <commit>`). They no
/// longer share one, and [`NotesOps`](wagit_domain::service::NotesOps)
/// no longer hands a row arguments it must not use.
///
/// `--ref=` comes before the subcommand and the operand after it, which is
/// git's own argument order and magit's.
fn notes_ref_argv(notes_ref: Option<&str>, subcommand: &str, operand: &str) -> Vec<String> {
    std::iter::once("notes".to_string())
        .chain(notes_ref.map(|reference| format!("--ref={reference}")))
        .chain([subcommand.to_string(), operand.to_string()])
        .collect()
}

/// `T T`, `magit-notes-edit` - the one notes row that really opens an
/// editor.
///
/// Every row here goes through `magit-run-git-with-editor`, but `edit` is
/// the only one whose whole content is what you would type there, so it is
/// the only one that needs the terminal. `GIT_EDITOR` is left to git, as
/// [`run_git_interactive`] leaves it everywhere.
pub fn notes_edit(cwd: &Path, notes_ref: Option<&str>, commit: &str) -> Result<(), GitError> {
    let argv = notes_ref_argv(notes_ref, "edit", commit);
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git_interactive(&borrowed, cwd, &[])
}

/// `T r`, `magit-notes-remove`.
pub fn notes_remove(cwd: &Path, notes_ref: Option<&str>, commit: &str) -> Result<(), GitError> {
    let argv = notes_ref_argv(notes_ref, "remove", commit);
    let borrowed: Vec<&str> = argv.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// `T m`, `magit-notes-merge`. Takes the ref and nothing else - not even
/// `--ref=`.
pub fn notes_merge(cwd: &Path, reference: &str) -> Result<(), GitError> {
    run_git(&["notes", "merge", reference], cwd, None).map(|_| ())
}

/// `T c`/`T a`, `magit-notes-merge-commit`/`-abort`.
pub fn notes_merge_finish(cwd: &Path, abort: bool) -> Result<(), GitError> {
    let flag = if abort { "--abort" } else { "--commit" };
    run_git(&["notes", "merge", flag], cwd, None).map(|_| ())
}

/// `T p`, `magit-notes-prune`.
pub fn notes_prune(cwd: &Path, dry_run: bool) -> Result<(), GitError> {
    let argv: Vec<&str> = ["notes", "prune"]
        .into_iter()
        .chain(dry_run.then_some("--dry-run"))
        .collect();
    run_git(&argv, cwd, None).map(|_| ())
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
    match &args.kind {
        CloneKind::Regular => {}
        CloneKind::Shallow { depth } => argv.push(format!("--depth={depth}")),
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
/// **Asked in two places and therefore written once**, which is the trap
/// `signatures_survive` beside it already records: `log_graph` asks it to
/// decide whether to pass `--graph`, and `log::entries` asks it to decide
/// whether git's output has a graph column in front of every line - which
/// is what decides whether a `-p`/`-s` block washes into real sections or
/// stays flat body text. Written out twice they drift, and the drift is
/// silent: the rows still render, just in the wrong shape.
///
/// `-L` made that concrete (#78). It drops the graph like `-G`/`-S`, so a
/// caller testing `args.graph` directly - which `entries` did - sees
/// "graph on" for output that has none, and leaves a line-traced commit's
/// diff unwashed.
///
/// `follow` is the *effective* value rather than `args.follow`: git takes
/// `--follow` only alongside exactly one path, and magit drops it rather
/// than letting git complain.
pub(crate) fn graph_survives(args: &LogArgs) -> bool {
    args.graph
        && !args.reverse
        && !follows_a_single_path(args)
        && args.search_changes.is_none()
        && args.search_occurrences.is_none()
        && args.line_trace.is_none()
}

/// `--follow` needs exactly one path to follow; magit drops it rather than
/// letting git complain (`magit-log.el:1156`).
pub(crate) fn follows_a_single_path(args: &LogArgs) -> bool {
    args.follow && args.paths.len() == 1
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
    pub author: Option<&'a str>,
    pub reuse_message: Option<&'a str>,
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
    if let Some(author) = options.author {
        args.push(format!("--author={author}"));
    }
    // git refuses `--reuse-message` alongside a message (`-m` or `-F`), so
    // the use case never sets both - `wagit_domain::commit::message_beside` is the rule, applied by every row.
    if let Some(reuse) = options.reuse_message {
        args.push(format!("--reuse-message={reuse}"));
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

pub fn delete_branches(cwd: &Path, names: &[&str], force: bool) -> Result<(), GitError> {
    let flag = if force { "-D" } else { "-d" };
    let mut argv = vec!["branch", flag];
    argv.extend_from_slice(names);
    run_git(&argv, cwd, None).map(|_| ())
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
pub fn tag_create(cwd: &Path, options: &TagOptions<'_>) -> Result<(), GitError> {
    let local_user = options.local_user.map(|u| format!("--local-user={u}"));
    let mut args = vec!["tag"];
    if options.force {
        args.push("--force");
    }
    if options.edit {
        args.push("--edit");
    }
    if options.annotate {
        args.push("--annotate");
    }
    if options.sign {
        args.push("--sign");
    }
    if let Some(local_user) = local_user.as_deref() {
        args.push(local_user);
    }
    args.push(options.name);
    args.push(options.rev);
    // An annotated, edited or signed tag has something to ask the user -
    // a message or a passphrase - and both want the terminal.
    if options.needs_terminal() {
        return run_git_interactive(&args, cwd, &[]);
    }
    run_git(&args, cwd, None).map(|_| ())
}

/// `t k` - `git tag -d NAME`.
/// `git tag -d NAME...` - one call however many, as both of magit's own
/// callers issue it.
pub fn tag_delete(cwd: &Path, names: &[String]) -> Result<(), GitError> {
    let mut argv = vec!["tag", "-d"];
    argv.extend(names.iter().map(String::as_str));
    run_git(&argv, cwd, None).map(|_| ())
}

/// `magit-remote-list-tags`: `git ls-remote --tags <remote>`, without the
/// `^{}` lines an annotated tag adds for the commit it peels to.
///
/// Magit takes the name with `(substring line 51)` - forty hex characters,
/// a tab and `refs/tags/` - which is the same cut this makes by name
/// rather than by column.
pub fn remote_tags(cwd: &Path, remote: &str) -> Result<Vec<String>, GitError> {
    let text = run_git(&["ls-remote", "--tags", remote], cwd, None)?;
    Ok(text
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, name)| name))
        .filter(|name| !name.ends_with("^{}"))
        .filter_map(|name| name.strip_prefix("refs/tags/"))
        .map(str::to_string)
        .collect())
}

pub struct MergeOptions<'a> {
    pub ff_only: bool,
    pub no_ff: bool,
    pub no_commit: bool,
    pub squash: bool,
    pub strategy: Option<&'a str>,
    pub target: &'a str,
    /// See `wagit_domain::service::MergeOptions::edit`.
    pub edit: bool,
}

pub fn merge(cwd: &Path, options: &MergeOptions) -> Result<(), GitError> {
    let mut args: Vec<String> = vec!["merge".into()];
    if options.ff_only {
        args.push("--ff-only".into());
    }
    if options.no_ff {
        args.push("--no-ff".into());
    }
    if options.no_commit {
        args.push("--no-commit".into());
    }
    if options.squash {
        args.push("--squash".into());
    }
    if let Some(strategy) = options.strategy {
        args.push(format!("--strategy={strategy}"));
    }
    if options.edit {
        args.push("--edit".into());
    }
    // `--` would be read as "no more options", not as a path separator, and
    // git takes the merge target as a bare revision.
    args.push(options.target.into());
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    if options.edit {
        // The whole point of the row is the editor, so this one goes
        // through the runner that hands the terminal over. Nothing is
        // captured; the user watched it.
        return run_git_interactive(&borrowed, cwd, &[]);
    }
    run_git(&borrowed, cwd, None).map(|_| ())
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

/// `magit-reset-worktree`, which is `magit-with-temp-index` wrapped around
/// `git checkout-index --all --force`:
///
/// ```text
/// git read-tree <target> --index-output=<gitdir>/index.wagit.<unique>
/// GIT_INDEX_FILE=<that> git checkout-index --all --force
/// ```
///
/// The first call writes *only* to the temporary file, so the real index
/// is untouched by it; the second reads the worktree's new content from
/// there. Neither moves `HEAD`, which is what makes this row not a reset.
///
/// The file is removed on both paths - magit's `unwind-protect` with its
/// `ignore-errors`, which is why a failing checkout leaves nothing behind
/// either. Its name is magit's `index.magit.<random>` with wagit's own
/// marker: the process id and a nanosecond stamp, since two wagits can
/// share a repository.
pub fn reset_worktree(cwd: &Path, gitdir: &Path, target: &str) -> Result<(), GitError> {
    with_temp_index(cwd, gitdir, Some(target), None, |index| {
        run_git_with_env(
            &["checkout-index", "--all", "--force"],
            cwd,
            None,
            &[("GIT_INDEX_FILE", index)],
        )
        .map(|_| ())
    })
}

/// `magit-with-temp-index`: run `body` against a private index file, and
/// delete it afterwards whether or not the body succeeded.
///
/// `tree` is read into that file first (`git read-tree <arg> <tree>
/// --index-output=<file>`) when given; without one the file is never
/// created at all, which git reads as an *empty* index - magit's own
/// `(magit-with-temp-index nil nil ...)`, used to build a commit holding
/// nothing but untracked files.
///
/// The name follows magit's `index.magit.<random>` in the git directory,
/// with the process id and a nanosecond stamp standing in for
/// `make-temp-name`: two wagits can share a repository.
fn with_temp_index<T>(
    cwd: &Path,
    gitdir: &Path,
    tree: Option<&str>,
    arg: Option<&str>,
    body: impl FnOnce(&str) -> Result<T, GitError>,
) -> Result<T, GitError> {
    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.as_nanos())
        .unwrap_or_default();
    let index = gitdir.join(format!("index.wagit.{}.{unique}", std::process::id()));
    let Some(index_path) = index.to_str() else {
        return Err(GitError::Command(format!(
            "temporary index path is not utf-8: {}",
            index.display()
        )));
    };

    let output = format!("--index-output={index_path}");
    let read = match tree {
        Some(tree) => {
            let mut argv = vec!["read-tree"];
            argv.extend(arg);
            argv.extend([tree, output.as_str()]);
            // Magit's own wording for a tree git will not read.
            run_git(&argv, cwd, None)
                .map(|_| ())
                .map_err(|_| GitError::Command(format!("Cannot read tree {tree}")))
        }
        None => Ok(()),
    };
    let result = read.and_then(|()| body(index_path));
    // Magit ignores a failed delete, and so does this: the outcome is the
    // body's, not the cleanup's.
    let _ = std::fs::remove_file(&index);
    result
}

/// Which untracked files a stash takes in - magit's UNTRACKED argument,
/// whose three values are `nil`, `t` and `'all`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Untracked {
    None,
    Tracked,
    All,
}

/// `magit-stash-create`: the commit a stash points at, built out of
/// plumbing rather than by `git stash`.
///
/// The shape is git's own - a merge whose first parent is the base, second
/// is the index state, and third (only with untracked files) holds those -
/// but building it by hand is what lets one *side* be stashed on its own:
///
/// * index only (`z i`): the stash's tree is the index's, so applying it
///   in reverse undoes exactly what was staged.
/// * worktree only (`z w`): the base parent becomes a throwaway
///   "pre-stash index" commit whose tree is the current index, so the
///   stash's diff against it is the unstaged half and nothing else. This
///   is the step that isolates one side, and the reason this cannot be a
///   `git stash push` with a flag.
///
/// Every `commit-tree` here passes `--no-gpg-sign`, as magit does - a
/// stash is not something to be asked for a passphrase over.
pub fn stash_create(
    cwd: &Path,
    gitdir: &Path,
    message: &str,
    index: bool,
    worktree: bool,
    untracked: Untracked,
) -> Result<String, GitError> {
    if !rev_verify(cwd, "HEAD") {
        return Err(GitError::Command(
            "You do not have the initial commit yet".to_string(),
        ));
    }
    let summary = stash_summary(cwd)?;

    // Stashing the worktree alone: the base is a commit holding the
    // *index*, so what the stash records against it is the unstaged half.
    let head = if worktree && !index {
        commit_tree(
            cwd,
            "pre-stash index",
            &write_tree_in(cwd, &[])?,
            &["HEAD"],
            &[],
        )?
    } else {
        "HEAD".to_string()
    };
    let index_commit = commit_tree(
        cwd,
        &format!("index on {summary}"),
        &write_tree_in(cwd, &[])?,
        &[&head],
        &[],
    )?;

    // `(and untracked (setq untracked (magit-untracked-files ...)) ...)` -
    // an empty listing leaves this nil, and the stash gets no third
    // parent rather than an empty one.
    let untracked_files = match untracked {
        Untracked::None => Vec::new(),
        Untracked::Tracked => untracked_files(cwd, false)?,
        Untracked::All => untracked_files(cwd, true)?,
    };
    let untracked_commit = if untracked_files.is_empty() {
        None
    } else {
        // No tree read at all: the temp index starts empty and holds only
        // the untracked files, so the commit's tree is exactly those.
        Some(with_temp_index(cwd, gitdir, None, None, |temp| {
            let env = [("GIT_INDEX_FILE", temp)];
            update_files(cwd, &untracked_files, &env)?;
            commit_tree(
                cwd,
                &format!("untracked files on {summary}"),
                &write_tree_in(cwd, &env)?,
                &[],
                &env,
            )
        })?)
    };

    with_temp_index(cwd, gitdir, Some(&index_commit), Some("-m"), |temp| {
        let env = [("GIT_INDEX_FILE", temp)];
        if worktree {
            // The worktree's own differences from the base, staged into
            // the temporary index so the stash's tree carries them.
            let changed = diff_name_only(cwd, &head, &env)?;
            if !changed.is_empty() {
                update_files(cwd, &changed, &env)?;
            }
        }
        let mut parents: Vec<&str> = vec![&head, &index_commit];
        if let Some(untracked) = untracked_commit.as_deref() {
            parents.push(untracked);
        }
        commit_tree(cwd, message, &write_tree_in(cwd, &env)?, &parents, &env)
    })
}

/// `magit-stash-store`, which is `magit-update-ref`: point `refs/stash` at
/// the new commit *and write a reflog entry*, since the stash list is that
/// reflog rather than the ref's history.
pub fn stash_store(cwd: &Path, message: &str, rev: &str) -> Result<(), GitError> {
    // The old value, or the empty string for a repository with no stash
    // yet - `update-ref`'s way of saying "expect it not to exist".
    let old = rev_parse(cwd, "refs/stash").unwrap_or_default();
    run_git(
        &[
            "update-ref",
            "--create-reflog",
            "-m",
            message,
            "refs/stash",
            rev,
            &old,
        ],
        cwd,
        None,
    )
    .map(|_| ())
}

/// `magit-stash-summary`: `<branch>: <abbreviated sha> <subject>`, the
/// text magit puts in the stash's own index/untracked commit messages.
pub fn stash_summary(cwd: &Path) -> Result<String, GitError> {
    let branch = run_git(&["symbolic-ref", "--short", "HEAD"], cwd, None)
        .map(|out| out.trim().to_string())
        .unwrap_or_else(|_| "(no branch)".to_string());
    let head = run_git(&["log", "-1", "--format=%h %s"], cwd, None)?;
    Ok(format!("{branch}: {}", head.trim()))
}

/// `magit-commit-tree`: `git commit-tree --no-gpg-sign -m MSG [-p PARENT]…
/// TREE`.
///
/// `--no-gpg-sign` is magit's and unconditional. The stash and wip paths
/// both build commits nobody signs by hand: one is a temporary holding
/// commit, the other housekeeping, and asking for a passphrase on either
/// would be unusable even where wagit could host the prompt.
pub fn commit_tree(
    cwd: &Path,
    message: &str,
    tree: &str,
    parents: &[&str],
    env: &[(&str, &str)],
) -> Result<String, GitError> {
    let mut argv = vec!["commit-tree", "--no-gpg-sign", "-m", message];
    for parent in parents {
        argv.extend(["-p", parent]);
    }
    argv.push(tree);
    Ok(run_git_with_env(&argv, cwd, None, env)?.trim().to_string())
}

/// `git write-tree` against whichever index `env` points at - the real one
/// with no pair, a temporary one with `GIT_INDEX_FILE`.
pub fn write_tree_in(cwd: &Path, env: &[(&str, &str)]) -> Result<String, GitError> {
    Ok(run_git_with_env(&["write-tree"], cwd, None, env)?
        .trim()
        .to_string())
}

/// `magit-update-files`: `git update-index --add --remove -- <files>`,
/// which stages the *worktree's* content of those paths into whichever
/// index `env` points at.
fn update_files(cwd: &Path, files: &[String], env: &[(&str, &str)]) -> Result<(), GitError> {
    let mut argv = vec!["update-index", "--add", "--remove", "--"];
    argv.extend(files.iter().map(String::as_str));
    run_git_with_env(&argv, cwd, None, env).map(|_| ())
}

/// `git diff -z --name-only <rev>`: the paths whose worktree content
/// differs from `rev`. NUL-separated, as magit reads it with
/// `magit-git-items`, so a path with a space or newline in it survives.
fn diff_name_only(cwd: &Path, rev: &str, env: &[(&str, &str)]) -> Result<Vec<String>, GitError> {
    let output = run_git_with_env(&["diff", "-z", "--name-only", rev], cwd, None, env)?;
    Ok(output
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect())
}

/// `magit-untracked-files`: `git ls-files --others [--no-empty-directory]
/// --exclude-standard`, or without the exclusion when ignored files count
/// too (magit's `'all`).
fn untracked_files(cwd: &Path, ignored: bool) -> Result<Vec<String>, GitError> {
    let mut argv = vec!["ls-files", "-z", "--others"];
    if !ignored {
        argv.push("--exclude-standard");
    }
    let output = run_git(&argv, cwd, None)?;
    Ok(output
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect())
}

/// `git checkout -- .`: the worktree back to whatever the index holds,
/// leaving the index alone. Magit's cleanup after stashing the worktree
/// half (`keep` = `index`).
pub fn checkout_index_into_worktree(cwd: &Path) -> Result<(), GitError> {
    run_git(&["checkout", "--", "."], cwd, None).map(|_| ())
}

/// `git clean --force -d [-x]`, magit's companion to that checkout when
/// untracked files were stashed too.
pub fn clean_untracked(cwd: &Path, ignored: bool) -> Result<(), GitError> {
    let mut argv = vec!["clean", "--force", "-d"];
    if ignored {
        argv.push("-x");
    }
    run_git(&argv, cwd, None).map(|_| ())
}

/// Magit's `keep` = `worktree` cleanup, after stashing the index alone:
/// the staged diff applied in reverse to the index *and* to the worktree,
/// which is what "the stashed changes are applied in reverse to both"
/// means in `magit-stash-index`'s docstring.
///
/// Two applies of one patch, in magit's order, with its
/// `--ignore-space-change`. Nothing to do when nothing is staged - `git
/// apply` refuses an empty patch, where magit's `magit-run-git-with-input`
/// on an empty buffer is a no-op.
pub fn discard_staged_changes(cwd: &Path) -> Result<(), GitError> {
    let patch = run_git(&["diff", "--cached", "--no-ext-diff"], cwd, None)?;
    if patch.trim().is_empty() {
        return Ok(());
    }
    for extra in [Some("--cached"), None] {
        let mut argv = vec!["apply", "--reverse"];
        argv.extend(extra);
        argv.extend(["--ignore-space-change", "-"]);
        run_git(&argv, cwd, Some(&patch))?;
    }
    Ok(())
}

/// The **old-style** three-argument `git merge-tree`, which magit's merge
/// preview uses and git deprecates in favour of `--write-tree`. Parity is
/// the old form: what magit's washer reads is this output, and the new
/// one's is a different thing entirely.
pub fn merge_tree(cwd: &Path, base: &str, head: &str, rev: &str) -> Result<String, GitError> {
    run_git(&["merge-tree", base, head, rev], cwd, None)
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

/// `git bisect run <shell> -c <cmdline>`.
///
/// Magit passes `(list shell-file-name shell-command-switch cmdline)` as
/// the command, so git re-invokes the *shell* at every step rather than
/// splitting the line into argv itself - which is what makes a pipeline or
/// a `&&` a legitimate answer to "Bisect shell command:". Same
/// [`shell_program`] the `!` popup's own shell rows use.
pub fn bisect_run(cwd: &Path, cmdline: &str) -> Result<(), GitError> {
    let shell = shell_program();
    run_git(&["bisect", "run", &shell, "-c", cmdline], cwd, None).map(|_| ())
}

/// `git sparse-checkout init --cone`, magit's `e`.
///
/// `--cone` is unconditional, as it is in every one of magit's own
/// invocations: `magit-sparse-checkout.el` drives cone mode only.
/// `--sparse-index` is never passed - see
/// [`wagit_domain::service::SparseCheckoutOps::sparse_checkout_init`].
pub fn sparse_checkout_init(cwd: &Path) -> Result<(), GitError> {
    run_git(&["sparse-checkout", "init", "--cone"], cwd, None).map(|_| ())
}

/// `git sparse-checkout set|add <directories>...`.
pub fn sparse_checkout_write(
    cwd: &Path,
    subcommand: &str,
    directories: &[String],
) -> Result<(), GitError> {
    let mut args: Vec<&str> = vec!["sparse-checkout", subcommand];
    args.extend(directories.iter().map(String::as_str));
    run_git(&args, cwd, None).map(|_| ())
}

/// `git sparse-checkout reapply|disable` - neither takes an operand.
pub fn sparse_checkout_plain(cwd: &Path, subcommand: &str) -> Result<(), GitError> {
    run_git(&["sparse-checkout", subcommand], cwd, None).map(|_| ())
}

pub fn merge_abort(cwd: &Path) -> Result<(), GitError> {
    run_git(&["merge", "--abort"], cwd, None).map(|_| ())
}

#[derive(Default)]
pub struct PushOptions<'a> {
    pub force_with_lease: bool,
    pub force: bool,
    pub no_verify: bool,
    pub dry_run: bool,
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
    if options.force {
        args.push("--force");
    }
    if options.no_verify {
        args.push("--no-verify");
    }
    if options.dry_run {
        args.push("--dry-run");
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

/// `!`'s `[Launch]` rows - `(magit-process-file <program> nil 0 <args>)`,
/// whose `0` destination is emacs' "discard output, do not wait".
///
/// **Spawned, not run.** All three stdio streams go to `/dev/null` so the
/// child cannot draw on wagit's alternate screen or read its keys, and the
/// handle is dropped without waiting - a windowed program outlives the
/// press, which is the point of the row. Nothing is recorded in `$` for
/// the same reason magit records nothing: there is no output to record.
///
/// A missing program still fails here, as it does in magit: `spawn`
/// reports it rather than the row silently doing nothing.
pub fn launch_detached(cwd: &Path, program: &str, args: &[&str]) -> Result<(), GitError> {
    Command::new(program)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_child| ())
        .map_err(|err| GitError::Command(format!("cannot launch {program}: {err}")))
}

/// `RET` on a file row (#180): `<editor> <path>` with the terminal inherited.
///
/// `editor` is `wagit.editor` - a program and its arguments split on
/// whitespace, `+N` (when a line is known) and the path appended last - and
/// `meowr` when unset. Like
/// [`run_git_interactive`] the caller must already have suspended the TUI;
/// unlike it nothing is recorded in `$`, which lists git invocations only.
pub fn open_in_editor(
    cwd: &Path,
    editor: Option<&str>,
    path: &str,
    line: Option<u32>,
) -> Result<(), GitError> {
    let mut words = editor
        .map(str::split_whitespace)
        .into_iter()
        .flatten()
        .map(str::to_string)
        .collect::<Vec<_>>();
    if words.is_empty() {
        words.push("meowr".to_string());
    }
    let program = words.remove(0);
    tracing::info!(%program, args = ?words, ?line, path, cwd = %cwd.display(), "editor: launch");
    let status = Command::new(&program)
        .args(&words)
        .args(line.map(|n| format!("+{n}")))
        .arg(path)
        .current_dir(cwd)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(|err| {
            tracing::warn!(%program, %err, "editor: cannot launch");
            GitError::Command(format!("cannot launch {program}: {err}"))
        })?;
    tracing::info!(%program, ?status, "editor: exited");
    if status.success() {
        return Ok(());
    }
    Err(GitError::Command(format!(
        "{program} exited {}",
        status.code().unwrap_or(-1)
    )))
}

/// The shell magit hands a command to: `shell-file-name`, which emacs
/// takes from `$SHELL` and falls back to `/bin/sh` without.
fn shell_program() -> String {
    std::env::var("SHELL")
        .ok()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| "/bin/sh".to_string())
}

/// `!`'s `s`/`S` rows - `magit-shell-command`.
///
/// ```elisp
/// (defun magit--shell-command (command &optional directory)
///   (let ((default-directory (or directory default-directory)))
///     (with-environment-variables (("GIT_PAGER" "cat"))
///       (magit-with-editor
///         (magit-start-process shell-file-name nil
///                              shell-command-switch command))))
///   (magit-process-buffer))
/// ```
///
/// **`magit-start-process`, not a terminal handover** - the command runs
/// asynchronously with its output captured, and magit then *shows* the
/// process buffer. So this is the same shape as `!`'s own row rather than
/// an editor row, and stdin is closed rather than inherited: a command
/// that tries to read gets EOF here exactly as it does under magit, whose
/// process has nothing writing to it either.
///
/// `GIT_PAGER=cat` is magit's, and the two editor pins are wagit's
/// standing answer to `magit-with-editor` - a shell command can reach
/// `git commit` or `rebase -i` just as `!` can, and either would otherwise
/// launch `$EDITOR` inside the alternate screen.
pub fn run_shell_command(cwd: &Path, line: &str) -> Result<(), GitError> {
    if line.trim().is_empty() {
        return Ok(());
    }
    let shell = shell_program();
    let output = Command::new(&shell)
        .arg("-c")
        .arg(line)
        .current_dir(cwd)
        .envs(BASE_ENV.iter().copied())
        .envs([("GIT_PAGER", "cat"), ("GIT_SEQUENCE_EDITOR", "true")])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()?;

    let stdout_text = String::from_utf8_lossy(&output.stdout);
    let stderr_text = String::from_utf8_lossy(&output.stderr);
    let combined = [stdout_text.trim_end(), stderr_text.trim_end()]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    let code = output.status.code().unwrap_or(-1);
    record_command(cwd, format!("{shell} -c {line}"), code, &combined);
    if code == 0 {
        return Ok(());
    }
    Err(GitError::Command(combined))
}

/// Everything the rebase popup's switches can actually set.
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
    /// See `wagit_domain::service::RebaseOptions::interactive`.
    pub interactive: bool,
    /// `-r --rebase-merges=`, already reduced to the whole flag
    /// (`"--rebase-merges=no-rebase-cousins"` or `"...=rebase-cousins"`)
    /// at the boundary - this module names no port type, the same split
    /// `service/rebase.rs`'s `convert_rebase` already keeps for every
    /// other field.
    pub rebase_merges: Option<&'static str>,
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
    if options.interactive {
        args.push("--interactive");
    }
    if let Some(flag) = options.rebase_merges {
        args.push(flag);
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
    run_rebase(&args, cwd, options.interactive)
}

/// `r i` - `magit-rebase-interactive`, which passes no editor of its own:
/// the todo is what the user asked to see, so git resolves the sequence
/// editor by its own rules and the terminal is already theirs.
pub fn rebase_interactive(
    cwd: &Path,
    base: &Base,
    options: &RebaseOptions,
) -> Result<(), GitError> {
    let args = interactive_args(&[], base, options);
    run_git_interactive(&args, cwd, &[])
}

/// `magit-run-git-sequencer "rebase" "-i" args (and (not (member "--root"
/// args)) commit)` - the invocation all four rows share.
///
/// `prefix` is what goes *before* the subcommand, which only `r k` uses:
/// its rewritten todo comments the original line out with `#`, so the
/// comment character has to be pinned to the one being written. Checked
/// against real git, not assumed - a repository configured with `;` dies
/// on "invalid command '#'" without the pin.
fn interactive_args<'a>(
    prefix: &[&'a str],
    base: &'a Base,
    options: &'a RebaseOptions,
) -> Vec<&'a str> {
    let mut args = prefix.to_vec();
    let mut rebase = rebase_args(options);
    rebase.insert(1, "-i");
    args.append(&mut rebase);
    args.push(match base {
        Base::Root => "--root",
        Base::Since(rev) => rev,
    });
    args
}

/// `r m`/`r w`/`r k` - the same `rebase -i`, with `sequence_editor` given
/// a filter that rewrites the todo instead of an editor that shows it.
/// **`Reword` is the one that hands the terminal over**, and the split is
/// not about the todo at all: `edit` and `noop` stop or drop a commit and
/// need no message written, where `reword` exists to open one. So two of
/// the three run on a worker with `GIT_EDITOR=true` still pinned, and the
/// third goes through [`run_git_interactive`] with only the *sequence*
/// editor named - the todo filter and the message editor being different
/// variables is what lets one row be both.
pub fn rebase_todo(
    cwd: &Path,
    base: &Base,
    options: &RebaseOptions,
    action: TodoAction,
    sequence_editor: &str,
) -> Result<(), GitError> {
    let prefix: &[&str] = match action {
        TodoAction::Remove => &["-c", "core.commentChar=#"],
        TodoAction::Edit | TodoAction::Reword => &[],
    };
    let args = interactive_args(prefix, base, options);
    let env = [("GIT_SEQUENCE_EDITOR", sequence_editor)];
    match action {
        TodoAction::Reword => run_git_interactive(&args, cwd, &env),
        TodoAction::Edit | TodoAction::Remove => {
            run_git_with_env(&args, cwd, None, &env).map(|_| ())
        }
    }
}

/// The command those three point `GIT_SEQUENCE_EDITOR` at: wagit's own
/// binary, in the mode that rewrites a todo and exits.
/// Magit's answer here is `with-editor`: `GIT_EDITOR` points at
/// emacsclient, so Emacs hosts what git wanted to open. This is the same
/// move with wagit in Emacs' place - and it needs no perl, no sed and no
/// shell, since the rewriting is [`wagit_domain::rebase::rewrite_todo`].
///
/// Git runs the sequence editor through a shell whenever the string holds
/// anything a shell would notice, so the program is single-quoted: a
/// wagit installed under a path with a space in it is otherwise two words.
pub fn todo_rewriter_command(program: &Path, action: TodoAction, target: &str) -> String {
    let quoted = program.display().to_string().replace('\'', r"'\''");
    format!("'{quoted}' --rewrite-todo {} {target}", action.name())
}

/// `git rebase --edit-todo` - reopens the todo of a rebase already
/// underway, which is the whole of `magit-rebase-edit`.
pub fn rebase_edit_todo(cwd: &Path) -> Result<(), GitError> {
    run_git_interactive(&["rebase", "--edit-todo"], cwd, &[])
}

/// The two ways a rebase can run, and the one thing that decides between
/// them.
///
/// **Not interactive**: `GIT_SEQUENCE_EDITOR=true` even though `-i` was not
/// asked for, because `--autosquash` implies an interactive rebase in git
/// and the generated todo only needs accepting. Without the pin an
/// autosquash launches `$EDITOR` inside wagit's alternate screen.
///
/// **Interactive**: the todo is exactly what the user asked to see, so the
/// pin comes off and the terminal is handed over. Pinning here would make
/// `-i` silently accept a list it never showed - the switch's whole point,
/// undone.
fn run_rebase(args: &[&str], cwd: &Path, interactive: bool) -> Result<(), GitError> {
    if interactive {
        return run_git_interactive(args, cwd, &[]);
    }
    run_git_with_env(args, cwd, None, &[("GIT_SEQUENCE_EDITOR", "true")]).map(|_| ())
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
    run_rebase(&args, cwd, options.interactive)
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

/// `A A`/`A a` - `git cherry-pick [--edit] [--ff|-x] [-n] COMMIT`.
///
/// `--edit` was once impossible here - magit runs this through
/// `magit-run-git-sequencer`, which hands the editor to Emacs, and wagit
/// had nowhere to put one. It goes through [`run_git_interactive`] now, so
/// the switch is the user's again.
pub fn cherry_pick(cwd: &Path, options: &CherryPickOptions) -> Result<(), GitError> {
    let mut args: Vec<String> = vec!["cherry-pick".into()];
    if options.edit {
        args.push("--edit".into());
    }
    if options.ff {
        args.push("--ff".into());
    }
    if options.reference {
        args.push("-x".into());
    }
    if options.no_commit {
        args.push("-n".into());
    }
    args.extend(replay_args(options.mainline, options.strategy));
    args.extend(options.commits.iter().map(|c| (*c).to_string()));
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    if options.edit {
        return run_git_interactive(&borrowed, cwd, &[]);
    }
    run_git(&borrowed, cwd, None).map(|_| ())
}

/// The two arguments `magit-cherry-pick` and `magit-revert` share -
/// `magit-cherry-pick:--mainline` and `magit-merge:--strategy`, both
/// `transient-option`s, so both spelled `--name=value`.
fn replay_args(mainline: Option<&str>, strategy: Option<&str>) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(mainline) = mainline {
        args.push(format!("--mainline={mainline}"));
    }
    if let Some(strategy) = strategy {
        args.push(format!("--strategy={strategy}"));
    }
    args
}

/// `V V`/`V v` - `git revert --no-edit [-n] COMMIT`.
///
/// `--no-edit` unconditionally. Magit's revert popup defaults to `--edit`
/// and hands the message to Emacs; wagit has nowhere to host that, so it
/// takes the message git generates - which is what `-E` asks for, and why
/// that switch is the one that starts on here.
pub fn revert(cwd: &Path, options: &RevertOptions) -> Result<(), GitError> {
    // `--edit` is magit's own default here (`:value '("--edit")`), so the
    // no-edit form is the one that has to be asked for.
    let mut args: Vec<String> = vec![
        "revert".into(),
        if options.edit { "--edit" } else { "--no-edit" }.into(),
    ];
    if options.no_commit {
        args.push("-n".into());
    }
    args.extend(replay_args(options.mainline, options.strategy));
    args.extend(options.commits.iter().map(|c| (*c).to_string()));
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    run_git(&borrowed, cwd, None).map(|_| ())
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

/// `magit-rev-diff-count` (magit-git.el:2435): "the commits in A but not B
/// and vice versa", as `rev-list --count --left-right A...B`. Only the
/// left half is wanted here, so this returns it alone rather than the pair
/// magit's own function hands back - `magit-get-next-tag` takes its `car`
/// and nothing else reads the other side.
///
/// **This is what the `Precedes:` count is, and it is deliberately not the
/// `~N` in `describe --contains`'s own output** (#149). That suffix is a
/// *first-parent generation distance*, so a commit merged in from a side
/// branch is invisible to it; this counts every commit reachable from the
/// tag and not from the rev. On a repository with one merge between them
/// they read 1 and 2.
pub fn rev_diff_count(cwd: &Path, a: &str, b: &str) -> Option<u32> {
    let out = run_git(
        &["rev-list", "--count", "--left-right", &format!("{a}...{b}")],
        cwd,
        None,
    )
    .ok()?;
    out.split_whitespace().next()?.parse().ok()
}

/// `git show --quiet --show-signature <sha>`'s raw text, for `=g`'s own
/// read (#74). `--quiet` drops the diff and diffstat, which this has no
/// use for - only the `gpg:` lines it prints ahead of the commit's own
/// headers matter, and `signature::parse` is what reads those out.
///
/// `Option`, like `describe_long`/`describe_contains` beside it: a
/// revision buffer with `=g` on has no signature to show for most
/// commits, and that is an ordinary outcome rather than a read failure.
pub fn show_signature(cwd: &Path, sha: &str) -> Option<String> {
    run_git(&["show", "--quiet", "--show-signature", sha], cwd, None).ok()
}

/// `magit-get-current-tag` - the closest tag reachable from `HEAD`, by
/// name alone.
///
/// **Not [`describe_tags`], though they look alike.** magit asks with
/// `--long`, which forces the `TAG-N-gHASH` form even when `HEAD` *is* the
/// tag, and then strips the suffix with its own regex
/// (`\(.+\)-\(?:0[0-9]*\|\([0-9]+\)\)-g[0-9a-z]+\(-dirty\)?$`).
/// Plain `git describe --tags` returns a bare `v1` on the tag and
/// `v1-3-gabc` off it, so stripping *that* would have to guess whether a
/// suffix is part of the name. `--long` is what removes the guess, which
/// is why magit passes it and why this does too.
///
/// **The name half of [`current_tag_with_distance`]**, not a second
/// transcription of it. `magit-get-current-tag` is one function with a
/// WITH-DISTANCE parameter, and wagit briefly had two independent
/// rsplits of the same string - already diverging on how they validated
/// the distance field (all-digits by hand in one, `parse::<u32>` in the
/// other). One reader, as `reset_actions` reuses `branch_actions::
/// branch_step` and `sequence_actions` reuses `merge_actions::strategies`.
///
/// No `--dirty` here, and the reason recorded until #116 was wrong: magit
/// passes it only when WITH-DISTANCE is the symbol `'dirty`
/// (magit-git.el:2066), **never** for a plain `t`. So asking for the
/// distance is not what would add it.
pub fn current_tag(cwd: &Path) -> Option<String> {
    current_tag_with_distance(cwd).map(|tag| tag.tag)
}

/// `magit-log-format-shortstat-margin`'s own read: `git show --format=
/// --shortstat <rev>`, one commit at a time.
///
/// **Per commit rather than one batched `git log --shortstat`, and that is
/// behaviour rather than caution.** Measured against git 2.55: on a merge
/// commit `git show --format= --shortstat` prints ` 1 file changed, 1
/// insertion(+)` where `git log -1 --format= --shortstat` prints nothing
/// at all, `git log` not diffing a merge without being asked. Batching
/// would be one subprocess instead of up to 256 and would blank every
/// merge row's margin - approximately right, which is the one outcome the
/// standing parity rule forbids. Magit's own docstring calls this style
/// "experimental and rather slow"; the cost is part of what the row
/// does. Measured on this repository at magit's own `-n256`: ~3.6s of
/// wall clock for the 256 reads, which is a real pause on `L x` and
/// on any `g` taken while the style is on. It is synchronous like
/// every other read here - "what a read produces is a buffer, which
/// is the session's business, not a worker's" - so this is expected
/// rather than a hang.
///
/// `Ok(None)` is a commit git reported nothing for (an empty commit), or
/// a line that is not a shortstat - magit's `if-let`/`string-match` pair
/// declines both and leaves the margin blank.
pub fn commit_shortstat(cwd: &Path, rev: &str) -> Result<Option<ShortStat>, GitError> {
    let out = run_git(&["show", "--format=", "--shortstat", rev], cwd, None)?;
    // `magit-git-string` takes the first line and returns nil on empty
    // output, which is the `if-let` that guards the regexp.
    Ok(out.lines().next().and_then(crate::shortstat::parse))
}

/// `magit-get-current-tag` **with distance** - the closest tag reachable
/// from `HEAD`, and how far past it `HEAD` sits.
///
/// The status header's `Tag:` line, which was `git describe --tags` until
/// this replaced it (#116). That answered `v1-3-g<sha>` and wagit printed
/// it verbatim, where magit prints `v1 (3)`: the two are a different read,
/// not a different format.
///
/// Same `--long`-then-strip as [`current_tag`], whose doc explains why the
/// flag is load-bearing; this keeps the digits that one throws away.
/// `--dirty` is *not* passed - `magit-insert-tags-header` asks with
/// WITH-DISTANCE `t` rather than `'dirty`, so no `-dirty` suffix is ever
/// in the string to strip.
pub fn current_tag_with_distance(cwd: &Path) -> Option<TagDistance> {
    let described = run_git(&["describe", "--long", "--tags"], cwd, None).ok()?;
    let described = described.trim();
    let (rest, hash) = described.rsplit_once('-')?;
    let (name, distance) = rest.rsplit_once('-')?;
    let hash_looks_right = hash
        .strip_prefix('g')
        .is_some_and(|hex| !hex.is_empty() && hex.chars().all(|c| c.is_ascii_alphanumeric()));
    let distance = distance.parse::<u32>().ok()?;
    (hash_looks_right && !name.is_empty()).then(|| TagDistance {
        tag: name.to_string(),
        commits_since: distance,
    })
}

/// `magit-get-next-tag` with distance - the closest tag `HEAD` is
/// reachable *from*, and how many commits it holds that `HEAD` does not.
///
/// `git describe --contains` names the tag plus the path back to `HEAD`
/// (`v2~1`), so the name is everything before the first `^` or `~` -
/// magit's own `"^[^^~]+"`.
///
/// **Dropped when it is the current tag**, which is magit's
/// `(unless (equal str (magit-get-current-tag rev)) ...)`: standing on
/// `v1`, `--contains` answers a bare `v1`, and reporting it as the *next*
/// tag would print `Tags: v1, v1`.
///
/// The count is the left side of `rev-list --count --left-right
/// <next>...HEAD` - `magit-rev-diff-count`'s "commits in A but not B",
/// of which magit takes the `car`.
pub fn next_tag_with_distance(cwd: &Path, current: Option<&str>) -> Option<TagDistance> {
    let described = run_git(&["describe", "--contains", "HEAD"], cwd, None).ok()?;
    let name: String = described
        .trim()
        .chars()
        .take_while(|c| *c != '^' && *c != '~')
        .collect();
    if name.is_empty() || Some(name.as_str()) == current {
        return None;
    }
    let counts = run_git(
        &[
            "rev-list",
            "--count",
            "--left-right",
            &format!("{name}...HEAD"),
        ],
        cwd,
        None,
    )
    .ok()?;
    let distance = counts.split_whitespace().next()?.parse::<u32>().ok()?;
    Some(TagDistance {
        tag: name,
        commits_since: distance,
    })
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

/// `magit-branch-create`: `git branch <name> <start-point>`, which creates
/// the branch and leaves `HEAD` where it is - the whole difference between
/// it and `create_branch_and_checkout` above.
pub fn create_branch(cwd: &Path, name: &str, start_point: &str) -> Result<(), GitError> {
    run_git(&["branch", name, start_point], cwd, None).map(|_| ())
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

/// `git branch --edit-description <branch>`, the branch popup's `d`.
///
/// Through [`run_git_interactive`] rather than the captured runner: the
/// description is exactly what you type, so this is `T T`'s case and not
/// `T r`'s. Git refuses an empty result ("Aborting due to empty branch
/// description"), which is its own answer to a cancelled edit.
pub fn edit_branch_description(cwd: &Path, branch: &str) -> Result<(), GitError> {
    run_git_interactive(&["branch", "--edit-description", branch], cwd, &[])
}

pub fn list_branches_by_recency(cwd: &Path) -> Result<Vec<String>, GitError> {
    let output = run_git(
        &[
            "for-each-ref",
            "--sort=-committerdate",
            SYMREF_FORMAT,
            "refs/heads",
            "refs/remotes",
        ],
        cwd,
        None,
    )?;
    Ok(named_refs(&output))
}

/// `magit-list-refs`'s own format and filter: `%(symref)` is empty for an
/// ordinary ref and names the target for a symbolic one, and magit drops
/// every ref for which it is set.
///
/// Filtering by *name* instead does not work, which is how a shipped bug
/// got in: `%(refname:short)` renders `refs/remotes/origin/HEAD` as the
/// bare `origin`, so an `ends_with("/HEAD")` test never fired and the
/// checkout picker offered `origin` as something to check out - which
/// detaches HEAD rather than failing.
const SYMREF_FORMAT: &str = "--format=%(symref)\t%(refname:short)";

fn named_refs(output: &str) -> Vec<String> {
    output
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(symref, _)| symref.is_empty())
        .map(|(_, name)| name.to_string())
        .collect()
}

/// The git directory's own `*_HEAD` files, which
/// `magit-read-starting-point` offers alongside the refnames -
/// `(directory-files (magit-gitdir) nil "_HEAD\\'")`, a listing by
/// *filename* rather than the fixed `magit-list-special-refnames` set. So
/// it is whatever is actually there: `ORIG_HEAD` after a reset,
/// `FETCH_HEAD` after a fetch, `MERGE_HEAD` mid-merge. Plain `HEAD` does
/// not match the suffix, which is why magit conses it on separately.
///
/// Sorted, as `directory-files` returns its entries sorted, so the list a
/// picker shows does not depend on the order the filesystem happens to
/// hand them back.
pub fn head_pseudo_refs(git_dir: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(git_dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with("_HEAD"))
        .collect();
    names.sort();
    names
}

/// `magit-list-special-refnames` (magit-git.el:2193) - a **fixed** list,
/// filtered to the entries that exist as files in the gitdir.
///
/// **Not [`head_pseudo_refs`] above, though they overlap.** That one is
/// `(directory-files (magit-gitdir) nil "_HEAD\\'")` - a filename glob,
/// so it reports whatever is on disk and cannot report plain `HEAD`,
/// which does not end in `_HEAD`. This one is a closed list that *does*
/// include `HEAD` and excludes anything not on it (`REBASE_HEAD`, say).
/// magit uses the glob for `magit-read-starting-point` and this for
/// `magit-list-refnames`' `include-special`; they are different readers
/// answering different questions, and confusing them is easy.
/// `(magit-rev-format "%s" rev)` - a commit's subject line.
///
/// `log --no-walk` rather than `show --no-patch`, which is the shape
/// `magit-rev-format` itself uses and the one `stash_patch_filename`
/// already copies; magit's own doc comment prefers it for performance.
pub fn rev_subject(cwd: &Path, rev: &str) -> Option<String> {
    run_git(&["log", "--no-walk", "--format=%s", rev, "--"], cwd, None)
        .ok()
        .map(|out| out.trim_end_matches('\n').to_string())
}

/// `magit-rev-abbrev`, which is `(magit-rev-format "%h" rev)` - the
/// abbreviation git itself chooses, so it honours `core.abbrev` without
/// this having to read it.
pub fn rev_abbrev(cwd: &Path, rev: &str) -> Option<String> {
    run_git(&["log", "--no-walk", "--format=%h", rev, "--"], cwd, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|sha| !sha.is_empty())
}

pub fn special_refnames(git_dir: &Path) -> Vec<String> {
    [
        "HEAD",
        "ORIG_HEAD",
        "FETCH_HEAD",
        "MERGE_HEAD",
        "CHERRY_PICK_HEAD",
    ]
    .into_iter()
    .filter(|name| git_dir.join(name).exists())
    .map(str::to_string)
    .collect()
}

/// `magit-list-refnames` with no arguments: `refs/heads`, `refs/remotes`
/// and `refs/tags`, short names, symbolic refs excluded - the candidate
/// list behind every "read a ref" prompt in magit that is not narrowed to
/// branches.
/// `magit-list-remote-branches`: every ref under `refs/remotes/<remote>`,
/// by **full** refname.
///
/// Full because `M P` matches these against a refspec's destination,
/// which is written `refs/remotes/origin/*`. Symbolic refs are dropped for
/// the reason `SYMREF_FORMAT` gives - `refs/remotes/origin/HEAD` is one,
/// and it belongs to no refspec.
pub fn remote_tracking_refs(cwd: &Path, remote: &str) -> Result<Vec<String>, GitError> {
    let namespace = format!("refs/remotes/{remote}");
    let output = run_git(
        &["for-each-ref", "--format=%(symref)\t%(refname)", &namespace],
        cwd,
        None,
    )?;
    Ok(named_refs(&output))
}

/// `git update-ref -d <ref>`.
pub fn delete_ref(cwd: &Path, refname: &str) -> Result<(), GitError> {
    run_git(&["update-ref", "-d", refname], cwd, None).map(|_| ())
}

/// `git ls-files` - every tracked path, relative to the worktree root.
/// Cheap where a filesystem walk is not, and ignored trees are absent by
/// construction rather than by filtering: on this repository that is 29
/// directories against roughly 6350 on disk.
pub fn tracked_files(cwd: &Path) -> Result<Vec<String>, GitError> {
    Ok(run_git(&["ls-files", "-z"], cwd, None)?
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect())
}

/// `git config --path <key>` - the value with git's own path expansion
/// applied, so `~/`, `~user/` and a bare `~` come back as real paths.
/// `core.excludesFile` is the case: the string the config holds is often
/// one no filesystem call resolves.
pub fn config_path(cwd: &Path, key: &str) -> Option<String> {
    let value = run_git(&["config", "--path", key], cwd, None).ok()?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_string())
}

/// `magit-untracked-files` and `magit--untracked-directories`, which are
/// the same `git status` at two different `--untracked-files` modes: `all`
/// lists a wholly-untracked directory as the files inside it, `normal`
/// collapses it to one entry ending in a slash. Magit keeps a porcelain
/// line whose first byte is `?` or `!` and drops the three-byte status
/// prefix; `dirs_only` is the directory listing's extra condition.
pub fn untracked_entries(
    cwd: &Path,
    directory: &str,
    mode: &str,
    dirs_only: bool,
) -> Result<Vec<String>, GitError> {
    let mode = format!("--untracked-files={mode}");
    let mut args = vec!["status", "-z", "--porcelain", &mode];
    if !directory.is_empty() {
        args.push("--");
        args.push(directory);
    }
    Ok(run_git(&args, cwd, None)?
        .split('\0')
        .filter(|entry| entry.len() > 3)
        .filter(|entry| entry.starts_with('?') || entry.starts_with('!'))
        .filter(|entry| !dirs_only || entry.ends_with('/'))
        .map(|entry| entry[3..].to_string())
        .collect())
}

/// `magit-rev-branch`: `git name-rev` limited to local branches, anchored
/// the way `magit-rev-name` anchors it, with magit's `[~^]` filter on the
/// result - `main~3` is a commit behind `main`, not `main`.
pub fn rev_branch(cwd: &Path, rev: &str) -> Option<String> {
    let name = run_git(
        &[
            "name-rev",
            "--name-only",
            "--no-undefined",
            "--refs=refs/heads/*",
            "--exclude=*/HEAD",
            "--exclude=*/refs/heads/*",
            rev,
        ],
        cwd,
        None,
    )
    .ok()?;
    let name = name.trim();
    (!name.is_empty() && !name.contains(['~', '^'])).then(|| name.to_string())
}

/// `z r`'s plumbing - `magit-wip.el`'s half of the work-in-progress refs.
///
/// The worktree as a tree, through `magit-with-temp-index`.
///
/// **The real index is never touched**, which is the point: a wip
/// snapshot of the worktree must not disturb what is staged. `read-tree`
/// writes a *separate* index file with `--index-output=`, and only the
/// two commands that follow are pointed at it with `GIT_INDEX_FILE`.
///
/// `add -u .` rather than `add -A`: magit stages tracked files only, and
/// the untracked path in its own code is a different call with an
/// explicit file list.
pub fn worktree_tree(cwd: &Path, git_dir: &Path, parent: &str) -> Result<String, GitError> {
    let index = git_dir.join(format!("index.wagit.{}", std::process::id()));
    let scratch = index.display().to_string();
    let result = (|| {
        run_git(
            &[
                "read-tree",
                "--reset",
                "-i",
                parent,
                &format!("--index-output={scratch}"),
            ],
            cwd,
            None,
        )?;
        let env = [("GIT_INDEX_FILE", scratch.as_str())];
        run_git_with_env(&["add", "-u", "."], cwd, None, &env)?;
        Ok(run_git_with_env(&["write-tree"], cwd, None, &env)?
            .trim()
            .to_string())
    })();
    // Magit's `unwind-protect`: the scratch index goes whether or not the
    // tree was read.
    let _ = std::fs::remove_file(&index);
    result
}

/// `git symbolic-ref HEAD` - the branch HEAD points at, or `None` when it
/// is detached. Magit reads it with `magit-git-string`, which answers nil
/// rather than signalling, so a failure here is that same nil.
pub fn symbolic_ref_head(cwd: &Path) -> Option<String> {
    run_git(&["symbolic-ref", "HEAD"], cwd, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|head| !head.is_empty())
}

/// `git update-ref --create-reflog -m <message> <ref> <rev>`. The reflog
/// is a wip ref's whole history, the ref itself naming only the latest
/// snapshot - which is why this is not [`update_ref`].
pub fn update_wip_ref(cwd: &Path, refname: &str, rev: &str, message: &str) -> Result<(), GitError> {
    run_git(
        &["update-ref", "--create-reflog", "-m", message, refname, rev],
        cwd,
        None,
    )
    .map(|_| ())
}

/// `magit-git-failure "diff-tree" "--quiet" a b "--"` - the trees differ
/// when the command *fails*, git's usual exit-status-as-answer.
pub fn trees_differ(cwd: &Path, a: &str, b: &str) -> bool {
    run_git(&["diff-tree", "--quiet", a, b, "--"], cwd, None).is_err()
}

/// `git update-ref -m <reason> <ref> <new> [<old>]`: move a ref and write
/// the reflog entry that says why. A given `old` makes it a
/// compare-and-swap - git refuses the update unless the ref still holds
/// that value.
pub fn update_ref(
    cwd: &Path,
    refname: &str,
    new: &str,
    reason: &str,
    old: Option<&str>,
) -> Result<(), GitError> {
    let mut args = vec!["update-ref", "-m", reason, refname, new];
    args.extend(old);
    run_git(&args, cwd, None).map(|_| ())
}

pub fn list_refnames(cwd: &Path) -> Result<Vec<String>, GitError> {
    let output = run_git(
        &[
            "for-each-ref",
            SYMREF_FORMAT,
            "refs/heads",
            "refs/remotes",
            "refs/tags",
        ],
        cwd,
        None,
    )?;
    Ok(named_refs(&output))
}

/// Whether a revision resolves - magit's `magit-rev-verify`. `^{commit}`
/// is magit's own suffix, and it matters: without it a tag object or a
/// tree would answer yes to a question asked about a commit.
pub fn rev_verify(cwd: &Path, rev: &str) -> bool {
    run_git(
        &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
        cwd,
        None,
    )
    .is_ok()
}

/// `git rev-parse <rev>` - magit's `magit-rev-parse`, the resolved object
/// name rather than a yes/no.
pub fn rev_parse(cwd: &Path, rev: &str) -> Result<String, GitError> {
    run_git(&["rev-parse", rev], cwd, None).map(|out| out.trim().to_string())
}

/// `magit-ref-abbrev` - the short name a revision resolves to, or `None`.
pub fn abbrev_ref(cwd: &Path, rev: &str) -> Option<String> {
    run_git(&["rev-parse", "--verify", "--abbrev-ref", rev], cwd, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|name| !name.is_empty())
}

/// `magit-ref-fullname` - the `refs/...` form, which is what a fetch
/// refspec's destination is written against.
pub fn ref_fullname(cwd: &Path, rev: &str) -> Option<String> {
    run_git(
        &["rev-parse", "--verify", "--symbolic-full-name", rev],
        cwd,
        None,
    )
    .ok()
    .map(|out| out.trim().to_string())
    .filter(|name| !name.is_empty())
}

/// `magit-rev-equal` - `git diff --quiet A B`, whose exit status is the
/// whole answer: zero when the two commits have identical trees.
///
/// A *tree* comparison, not an id one, and the difference is real: an
/// empty commit on top of a branch is `rev-equal` to it and not the same
/// commit. [`wagit_domain::cherry`] deliberately uses id equality instead,
/// and says why there.
pub fn rev_equal(cwd: &Path, a: &str, b: &str) -> bool {
    run_git(&["diff", "--quiet", a, b], cwd, None).is_ok()
}

/// Whether `<since>..HEAD` holds a merge commit -
/// `(magit-git-lines "rev-list" "--merges" (concat since "..HEAD"))`
/// reduced to the predicate its one caller tests it with.
pub fn merges_since(cwd: &Path, since: &str) -> bool {
    run_git(
        &["rev-list", "--merges", &format!("{since}..HEAD")],
        cwd,
        None,
    )
    .is_ok_and(|out| !out.trim().is_empty())
}

/// `magit-rev-ancestor-p`. `--is-ancestor` reports through the exit code
/// and prints nothing, so a failure here is the answer "no" rather than an
/// error worth surfacing.
pub fn is_ancestor(cwd: &Path, ancestor: &str, descendant: &str) -> bool {
    run_git(
        &["merge-base", "--is-ancestor", ancestor, descendant],
        cwd,
        None,
    )
    .is_ok()
}

/// Every `remote.<name>.fetch`, split into `(remote, source, destination)`.
///
/// `magit-get-tracked` reads these out of `git config --local --list` with
/// a regexp; the same read, parsed here so the domain sees three fields
/// rather than a config line. The leading `+` (force) is stripped, as
/// magit's `\+?` strips it, and only the first `:` splits - a refspec has
/// exactly one.
pub fn fetch_refspecs(cwd: &Path) -> Vec<(String, String, String)> {
    let Ok(out) = run_git(&["config", "--local", "--list"], cwd, None) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let remote = key.strip_prefix("remote.")?.strip_suffix(".fetch")?;
            let (src, dst) = value.trim_start_matches('+').split_once(':')?;
            Some((remote.to_string(), src.to_string(), dst.to_string()))
        })
        .collect()
}

/// The repository's own authors, most commits first - `git shortlog -n -s
/// -e HEAD`, which magit reads for `--author=`'s candidates. Each line is
/// leading spaces, a count, a tab, then `Name <email>`; magit keeps what
/// follows the tab, and so does this.
pub fn commit_authors(cwd: &Path) -> Result<Vec<String>, GitError> {
    let output = run_git(&["shortlog", "-n", "-s", "-e", "HEAD"], cwd, None)?;
    Ok(output
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .map(|(_, person)| person.to_string())
        .collect())
}

/// The branches under `refs/remotes/<remote>/`, relative to that remote -
/// magit's `magit-list-remote-branch-names REMOTE t`, which strips the
/// `refs/remotes/<remote>/` prefix off each name. What the fetch popup's
/// `o` completes over, and a local read: these are the tracking refs this
/// repository already holds, not what the remote advertises now.
///
/// The namespace argument is an equivalent mutant and is recorded here
/// rather than tested around: widening it to `refs/remotes` produces the
/// same list, since a ref belonging to another remote fails the prefix
/// strip below and drops out anyway. It narrows what git walks, not what
/// comes back.
pub fn list_remote_branches_by_recency(cwd: &Path, remote: &str) -> Result<Vec<String>, GitError> {
    let namespace = format!("refs/remotes/{remote}");
    let output = run_git(
        &[
            "for-each-ref",
            "--sort=-committerdate",
            SYMREF_FORMAT,
            &namespace,
        ],
        cwd,
        None,
    )?;
    let prefix = format!("{remote}/");
    Ok(named_refs(&output)
        .into_iter()
        .filter_map(|name| name.strip_prefix(&prefix).map(str::to_string))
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
            SYMREF_FORMAT,
            "refs/heads",
        ],
        cwd,
        None,
    )?;
    Ok(named_refs(&output))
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

    /// `submodule_branch` (#102) runs this once per populated module on
    /// every modules-list open/refresh - an arch-review catch: it wasn't
    /// in `READ_ONLY` at all, so it was pushing real `$`-buffer history
    /// out of the shared, capacity-bounded process log on every `l`/`g`.
    /// Every call site in this file reads (`[--short] <ref>`); the write
    /// form takes a second positional nothing here passes.
    #[test]
    fn symbolic_ref_is_a_probe() {
        assert!(is_probe(&["symbolic-ref", "--short", "HEAD"]));
        assert!(is_probe(&["symbolic-ref", "HEAD"]));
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

/// `git symbolic-ref --short refs/remotes/<remote>/HEAD`, the local record
/// of a remote's default branch. The answer comes back fully qualified
/// (`origin/main`), and magit keeps only the branch half.
pub fn remote_head(cwd: &Path, remote: &str) -> Option<String> {
    let refname = format!("refs/remotes/{remote}/HEAD");
    run_git(&["symbolic-ref", "--short", &refname], cwd, None)
        .ok()
        .map(|out| out.trim().to_string())
        .filter(|value| !value.is_empty())
        .and_then(|value| {
            value
                .strip_prefix(&format!("{remote}/"))
                .map(str::to_string)
        })
}

/// `git remote set-head --auto <remote>` - a network call.
pub fn set_remote_head_auto(cwd: &Path, remote: &str) -> Result<(), GitError> {
    run_git(&["remote", "set-head", "--auto", remote], cwd, None).map(|_| ())
}

/// Every local branch paired with its upstream, magit's own `for-each-ref`
/// read. A branch with no upstream comes back with an empty second field,
/// which is `None` here.
pub fn branch_upstreams(cwd: &Path) -> Result<Vec<(String, Option<String>)>, GitError> {
    let out = run_git(
        &[
            "for-each-ref",
            "refs/heads",
            "--format=%(refname:short)\t%(upstream:short)",
        ],
        cwd,
        None,
    )?;
    Ok(out
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(2, '\t');
            let branch = parts.next()?.trim();
            if branch.is_empty() {
                return None;
            }
            let upstream = parts.next().unwrap_or("").trim();
            Some((
                branch.to_string(),
                (!upstream.is_empty()).then(|| upstream.to_string()),
            ))
        })
        .collect())
}

/// `git merge-base <a> <b>`, the commit a `...` range diffs from.
pub fn merge_base(cwd: &Path, a: &str, b: &str) -> Result<String, GitError> {
    run_git(&["merge-base", a, b], cwd, None).map(|out| out.trim().to_string())
}

/// `magit-reflog-refresh-buffer`'s own read, argument for argument:
/// `git reflog show --format=%h%x00%aN%x00%gd%x00%gs --date=raw -n<limit>
/// <ref> --`.
///
/// `%gd` is asked for because of the *date*, not the selector: with
/// `--date=raw` it renders `HEAD@{1787885810 -0600}`, and that payload is
/// the only place this format carries a timestamp. Magit never prints the
/// selector - it numbers the rows itself - which is why nothing here keeps
/// it either.
///
/// `limit: None` omits `-n` entirely rather than passing an unbounded
/// sentinel - `=` (`magit-log-toggle-commit-limit`) unsets
/// `magit-buffer-log-args`' `-n` the same way, and `git reflog show` with
/// none shows the whole reflog (#165).
pub fn reflog_entries(
    cwd: &Path,
    refname: &str,
    limit: Option<usize>,
) -> Result<Vec<wagit_domain::types::ReflogEntry>, GitError> {
    let limit = limit.map(|n| format!("-n{n}"));
    let mut args = vec![
        "reflog",
        "show",
        "--format=%h%x00%aN%x00%gd%x00%gs",
        "--date=raw",
    ];
    if let Some(limit) = &limit {
        args.push(limit);
    }
    args.push(refname);
    args.push("--");
    let output = run_git(&args, cwd, None)?;
    Ok(output.lines().filter_map(reflog_row).collect())
}

/// One line, or `None` for one git prints that this format cannot fill.
///
/// Magit drops such a row too, and names the case: "If the reflog entries
/// have been pruned, the output of `git reflog show' includes a partial
/// line that refers to the hash of the youngest expired reflog entry" -
/// its washer returns early when the date is missing.
fn reflog_row(line: &str) -> Option<wagit_domain::types::ReflogEntry> {
    let mut fields = line.split('\0');
    let (sha, author, selector, subject) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next().unwrap_or_default(),
    );
    let date = selector
        .split_once("@{")
        .and_then(|(_, rest)| rest.split_once('}'))
        .map(|(inside, _)| inside)
        .and_then(|inside| inside.split_whitespace().next())
        .and_then(|seconds| seconds.parse().ok())?;
    let subject = wagit_domain::reflog::split(subject);
    Some(wagit_domain::types::ReflogEntry {
        sha: sha.to_string(),
        action: subject.action,
        summary: subject.summary,
        author: author.to_string(),
        date,
    })
}

#[cfg(test)]
mod reflog_tests {
    use super::reflog_row;

    #[test]
    fn a_row_is_its_four_nul_separated_fields() {
        let row = reflog_row("0baf57d\0Test\0HEAD@{1787885810 -0600}\0commit: second")
            .expect("a complete row");
        assert_eq!(row.sha, "0baf57d");
        assert_eq!(row.author, "Test");
        assert_eq!(row.date, 1787885810, "the seconds, not the timezone");
        assert_eq!(
            (row.action.as_str(), row.summary.as_str()),
            ("commit", "second")
        );
    }

    /// Magit drops a row whose date it cannot read, and names the case:
    /// "If the reflog entries have been pruned, the output of `git reflog
    /// show' includes a partial line that refers to the hash of the
    /// youngest expired reflog entry." Keeping such a row instead would
    /// date it to the epoch and sort it under everything else.
    #[test]
    fn a_row_without_a_readable_date_is_dropped() {
        assert!(reflog_row("0baf57d").is_none(), "a bare hash");
        assert!(
            reflog_row("0baf57d\0Test\0HEAD\0commit: second").is_none(),
            "a selector with no bracketed payload to read seconds from"
        );
    }
}
