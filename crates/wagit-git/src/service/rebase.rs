use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{RebaseMerges, RebaseOps};

/// `-r`'s two values, reduced to the whole flag each names - `commands.rs`
/// takes the flag ready-made rather than the port's own enum, the split
/// this file already keeps for every other field.
fn rebase_merges_flag(value: RebaseMerges) -> &'static str {
    match value {
        RebaseMerges::NoRebaseCousins => "--rebase-merges=no-rebase-cousins",
        RebaseMerges::RebaseCousins => "--rebase-merges=rebase-cousins",
    }
}

/// The domain's rebase options in this crate's own shape - the same
/// boundary conversion `merge` does, keeping `commands` free of any
/// dependency on the port's types.
fn convert_rebase<'a>(
    options: &'a wagit_domain::service::RebaseOptions,
) -> crate::commands::RebaseOptions<'a> {
    crate::commands::RebaseOptions {
        keep_empty: options.keep_empty,
        update_refs: options.update_refs,
        committer_date_is_author_date: options.committer_date_is_author_date,
        ignore_date: options.ignore_date,
        autosquash: options.autosquash,
        autostash: options.autostash,
        no_verify: options.no_verify,
        interactive: options.interactive,
        rebase_merges: options.rebase_merges.map(rebase_merges_flag),
        onto: options.onto,
    }
}

impl RebaseOps for Repository {
    fn rebase_autosquash(&self, target: &str) -> Result<(), GitError> {
        crate::commands::rebase_autosquash(self.workdir(), target)
    }
    /// `rebase-merge`/`rebase-apply` in the git dir, which is what
    /// `magit-rebase-in-progress-p` looks for.
    fn rebase_in_progress(&self) -> bool {
        let git_dir = self.gix().path().to_path_buf();
        git_dir.join("rebase-merge").exists() || git_dir.join("rebase-apply").exists()
    }
    fn rebase(&self, options: &wagit_domain::service::RebaseOptions) -> Result<(), GitError> {
        crate::commands::rebase(self.workdir(), &convert_rebase(options))
    }
    fn rebase_subset(
        &self,
        newbase: &str,
        start: &str,
        options: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        crate::commands::rebase_subset(self.workdir(), newbase, start, &convert_rebase(options))
    }
    fn rebase_continue(&self) -> Result<(), GitError> {
        crate::commands::rebase_continue(self.workdir())
    }
    /// `magit-file-line` is the *first* line of the file, and `orig-head`
    /// holds one sha with a trailing newline - so trimming is the whole of
    /// it. A `rebase-apply` rebase has no such directory and answers
    /// `None`, which is magit's `file-exists-p` guard.
    fn rebase_merge_orig_head(&self) -> Option<String> {
        let path = self.gix().path().join("rebase-merge").join("orig-head");
        let line = std::fs::read_to_string(path).ok()?;
        let head = line.lines().next()?.trim().to_string();
        (!head.is_empty()).then_some(head)
    }
    /// **No `rebase_in_progress` gate, though magit's helper has one.**
    /// That predicate is exactly "one of these two directories exists",
    /// and with neither there the read below fails and answers `None`
    /// anyway - so the guard is a check no mutation can distinguish from
    /// its absence, the same reason `stash::index_of` carries no
    /// emptiness check.
    fn rebase_head_name(&self) -> Option<String> {
        let git_dir = self.gix().path();
        let dir = if git_dir.join("rebase-merge").is_dir() {
            "rebase-merge"
        } else {
            "rebase-apply"
        };
        let line = std::fs::read_to_string(git_dir.join(dir).join("head-name")).ok()?;
        let head = line.lines().next()?.trim().to_string();
        (!head.is_empty()).then_some(head)
    }
    fn rebase_skip(&self) -> Result<(), GitError> {
        crate::commands::rebase_skip(self.workdir())
    }
    fn rebase_abort(&self) -> Result<(), GitError> {
        crate::commands::rebase_abort(self.workdir())
    }
    fn rebase_interactive(
        &self,
        base: &wagit_domain::rebase::Base,
        options: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        crate::commands::rebase_interactive(self.workdir(), base, &convert_rebase(options))
    }
    /// The rewriter is wagit's own binary, so this is the one place that
    /// asks where it is - `with-editor` resolves emacsclient for the same
    /// reason. A program that cannot find itself cannot rewrite a todo,
    /// and says so rather than running a rebase that would then do the
    /// wrong thing.
    fn rebase_todo(
        &self,
        base: &wagit_domain::rebase::Base,
        action: wagit_domain::rebase::TodoAction,
        commit: &str,
        options: &wagit_domain::service::RebaseOptions,
    ) -> Result<(), GitError> {
        let program = std::env::current_exe()
            .map_err(|e| GitError::Command(format!("cannot find wagit's own program: {e}")))?;
        let editor = crate::commands::todo_rewriter_command(&program, action, commit);
        crate::commands::rebase_todo(
            self.workdir(),
            base,
            &convert_rebase(options),
            action,
            &editor,
        )
    }
    fn rebase_edit_todo(&self) -> Result<(), GitError> {
        crate::commands::rebase_edit_todo(self.workdir())
    }
}
