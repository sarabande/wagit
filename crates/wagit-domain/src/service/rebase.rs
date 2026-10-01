/// `--rebase-merges[=(rebase-cousins|no-rebase-cousins)]`'s two values.
///
/// **There is no bare-flag state, and that took reading
/// `magit-sequence.el` to see** (#79): the ticket that asked for this
/// assumed `-r` carries transient's `:allow-empty t`, the same shape
/// `d`'s `-M`/`-C` use - it does not. The row's reader is a custom
/// function, `magit-rebase-merges-select-mode`, not
/// `transient-read-number-N+` or a bare `completing-read`:
///
/// ```elisp
/// (defun magit-rebase-merges-select-mode (&rest _ignore)
///   (magit-read-char-case nil t
///     (?n "[n]o-rebase-cousins" "no-rebase-cousins")
///     (?r "[r]ebase-cousins" "rebase-cousins")))
/// ```
///
/// `magit-read-char-case` expands to `read-char-choice` restricted to
/// exactly the characters listed - `n` or `r` here - so the reader can
/// only ever return one of the two strings; there is no third answer that
/// produces "set, with no value" the way an empty `-M`/`-C` line does.
/// Unset is still reachable, but from the *other* direction: pressing `-r`
/// again once it is set unsets it without re-reading at all, which is
/// `transient-infix-read`'s ordinary "no `:always-read`" rule for any
/// `transient-option` (see issue #39's own note) and needs nothing special
/// here. So `-r` is a plain two-choice [`crate::transient::ValueReader`]
/// row, the same shape `-i --ignore-submodules=` already uses (#71) - not
/// an empty-value option.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RebaseMerges {
    /// `[n]o-rebase-cousins`, `magit-read-char-case`'s first (default)
    /// clause.
    NoRebaseCousins,
    /// `[r]ebase-cousins`.
    RebaseCousins,
}

impl RebaseMerges {
    /// The literal value git reads after `--rebase-merges=`.
    pub fn as_git_value(self) -> &'static str {
        match self {
            RebaseMerges::NoRebaseCousins => "no-rebase-cousins",
            RebaseMerges::RebaseCousins => "rebase-cousins",
        }
    }
}

/// The rebase popup's switches, as far as wagit can apply them.
pub struct RebaseOptions<'a> {
    pub keep_empty: bool,
    pub update_refs: bool,
    pub committer_date_is_author_date: bool,
    pub ignore_date: bool,
    pub autosquash: bool,
    pub autostash: bool,
    pub no_verify: bool,
    /// `-i --interactive`. Like the merge and sequencer popups' `--edit`
    /// this decides *how* the command runs as well as its argv: git opens
    /// the todo list in the user's sequence editor, so wagit's terminal is
    /// handed over rather than the command going to a worker.
    pub interactive: bool,
    /// `-r --rebase-merges=`. `None` passes nothing, which is git's own
    /// default (merges are flattened, dropped from the todo entirely).
    pub rebase_merges: Option<RebaseMerges>,
    pub onto: &'a str,
}

/// `.git/rebase-merge`/`rebase-apply` - kept separate from
/// [`super::sequencer::SequencerOps`] because a rebase and a cherry-pick/
/// revert sequence are genuinely different state files, not two names for
/// one thing.
pub trait RebaseOps {
    fn rebase_autosquash(&self, target: &str) -> Result<(), crate::GitError>;
    /// Whether a rebase is half-finished - `magit-rebase-in-progress-p`.
    /// The rebase popup shows only Continue/Skip/Edit/Abort while true.
    fn rebase_in_progress(&self) -> bool;
    /// `r p`/`r u`/`r e` - `git rebase [args] ONTO`.
    fn rebase(&self, options: &RebaseOptions) -> Result<(), crate::GitError>;
    /// `r s` - `git rebase [args] --onto NEWBASE START`.
    fn rebase_subset(
        &self,
        newbase: &str,
        start: &str,
        options: &RebaseOptions,
    ) -> Result<(), crate::GitError>;
    fn rebase_continue(&self) -> Result<(), crate::GitError>;
    /// The commit `r r`'s amend-assert asks about:
    /// `(magit-file-line (expand-file-name "rebase-merge/orig-head" dir))`,
    /// guarded by `(file-exists-p (expand-file-name "rebase-merge" dir))`.
    ///
    /// One method for both halves, because a caller that has the line has
    /// already answered the existence question. `None` therefore covers
    /// the `rebase-apply` case too - magit's guard names `rebase-merge`
    /// specifically, so an `am`-style rebase reaches no assert.
    fn rebase_merge_orig_head(&self) -> Option<String>;
    /// `(magit-rebase--get-state-lines "head-name")` - the ref being
    /// rebased, which `magit-log-related` uses as the branch name when
    /// `HEAD` is detached mid-rebase.
    ///
    /// **Reads from whichever state directory exists**, unlike
    /// [`RebaseOps::rebase_merge_orig_head`] beside it: magit's helper
    /// picks `rebase-merge/` when that directory is there and
    /// `rebase-apply/` otherwise, and only `r r`'s amend-assert names
    /// `rebase-merge` specifically. Gated on a rebase actually being in
    /// progress, as the helper is.
    fn rebase_head_name(&self) -> Option<String>;
    fn rebase_skip(&self) -> Result<(), crate::GitError>;
    fn rebase_abort(&self) -> Result<(), crate::GitError>;
    /// `r i` - `magit-rebase-interactive`, whose EDITOR argument is nil:
    /// the todo is exactly what the user asked to see, so git resolves the
    /// sequence editor by its own rules and wagit's terminal goes with it.
    fn rebase_interactive(
        &self,
        base: &crate::rebase::Base,
        options: &RebaseOptions,
    ) -> Result<(), crate::GitError>;
    /// `r m`/`r w`/`r k` - the same `rebase -i`, with the todo rewritten
    /// before git runs it. `commit` is the one line to rewrite; `base` is
    /// where the rebase starts, which is that commit's parent.
    fn rebase_todo(
        &self,
        base: &crate::rebase::Base,
        action: crate::rebase::TodoAction,
        commit: &str,
        options: &RebaseOptions,
    ) -> Result<(), crate::GitError>;
    /// `r e` while a rebase is underway - `magit-rebase-edit`, which is
    /// `git rebase --edit-todo` and nothing else. Always opens the user's
    /// sequence editor, so always through the terminal.
    fn rebase_edit_todo(&self) -> Result<(), crate::GitError>;
}
