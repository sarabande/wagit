use crate::types::ProcessEntry;

/// Repo-wide probes and the escape hatch, too small individually to earn
/// their own ports.
pub trait MiscOps {
    /// `magit-get-current-tag` - the closest tag reachable from `HEAD`, by
    /// name alone. `l s s`'s prompt defaults to it.
    ///
    /// The name *alone* is what separates this from the status header's
    /// own read (`commands::current_tag_with_distance`), which is the same
    /// `--long`-then-strip and keeps the digits. Both pass `--long`
    /// because that is what makes the answer unambiguous when the tag's
    /// own name contains dashes.
    fn current_tag(&self) -> Option<String>;
    /// Every `git` command wagit has run in this repository, oldest first -
    /// magit's `$` process buffer. The status row shows one command's
    /// outcome and is cleared by the next keypress; this is where it goes
    /// afterwards.
    fn process_log(&self) -> Vec<ProcessEntry>;
    /// `! !`/`! p` - run an arbitrary git subcommand in the repository
    /// root, magit's `magit-git-command-topdir`. The escape hatch for
    /// everything wagit has no row for; its output lands in `$` like any
    /// other write.
    fn run_git_command(&self, line: &str) -> Result<(), crate::GitError>;
    /// `! s`/`! S` - the same through a shell, magit's
    /// `magit-shell-command`. Captured and logged rather than handed the
    /// terminal, because `magit--shell-command` is `magit-start-process`
    /// followed by `magit-process-buffer` - asynchronous with its output
    /// shown, not an editor row.
    fn run_shell_command(&self, line: &str) -> Result<(), crate::GitError>;
    /// `l s`'s two rows - `git shortlog <args> <range>`, whose output is
    /// shown verbatim.
    ///
    /// A *read*: `magit-git-shortlog` inserts it with `magit-git-insert`,
    /// the family that never touches magit's process buffer, and
    /// `shortlog` is in wagit's `READ_ONLY` list for the same reason.
    fn shortlog(
        &self,
        args: &crate::types::ShortlogArgs,
        range: &str,
    ) -> Result<String, crate::GitError>;
    /// `magit-unmerged-files` - `git diff-files -z --name-only
    /// --diff-filter=U`, which is the candidate list `! m`'s picker
    /// offers.
    ///
    /// Its own read rather than a filter over the status: magit asks git
    /// this question directly, and a status read resolves rather more
    /// (three stages, both sides' content) for an answer that is a list of
    /// paths.
    fn unmerged_files(&self) -> Result<Vec<String>, crate::GitError>;
    /// `! m` - `git mergetool --gui -- <file>`, with the terminal handed
    /// over.
    ///
    /// **Interactive even with `--gui`**: git prompts per file ("Hit
    /// return to start merge resolution tool") and the configured tool may
    /// itself be terminal-based, so this is the `run_git_interactive` case
    /// rather than the captured one. magit runs it through
    /// `magit-run-git-async` into its process buffer, which amounts to the
    /// same thing there.
    ///
    /// No `args`: magit passes `(transient-args 'magit-git-mergetool)`,
    /// which on the plain invocation is that prefix's saved value - and
    /// wagit writes no configuration anywhere, so it is empty. The
    /// settings that would fill it are prefix-argument-only; see the row.
    fn mergetool(&self, file: &str, tool: Option<&str>) -> Result<(), crate::GitError>;
    /// `!`'s `[Launch]` rows - `magit-process-file <program> nil 0 <args>`,
    /// whose `0` destination means *discard the output and do not wait*.
    ///
    /// So the child is detached rather than run: nothing is captured,
    /// nothing lands in `$`, and the row returns as soon as the program is
    /// started. That is the whole difference from `run_git_command` and
    /// what makes launching a windowed program from a terminal sane - it
    /// does not want wagit's screen and wagit does not wait for its exit.
    fn launch_detached(&self, program: &str, args: &[&str]) -> Result<(), crate::GitError>;

    /// The merge tools `git mergetool --tool-help` lists - magit's
    /// `magit--read-mergetool` (magit-extras.el:90), which takes the
    /// lines indented by two tabs and offers them with REQUIRE-MATCH `t`.
    fn mergetool_tools(&self) -> Result<Vec<String>, crate::GitError>;
    /// `RET` on a file row (#180) - open the worktree file `path` (relative
    /// to the root) in an editor, with the terminal handed over.
    ///
    /// `line` is the 1-based worktree line to land on, passed as `+N` before
    /// the path (vim's convention, which `meowr` follows - #247). The
    /// editor is `wagit.editor` (program plus arguments, the path appended),
    /// defaulting to `meowr`. An editor row in the `T T` sense - it cannot
    /// go to a worker.
    fn open_in_editor(&self, path: &str, line: Option<u32>) -> Result<(), crate::GitError>;
}
