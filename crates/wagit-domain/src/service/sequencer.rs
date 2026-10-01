/// The cherry-pick popup's arguments, as a struct rather than five
/// positional parameters - the shape [`super::CommitOptions`] already
/// takes, and for the same reason: the last two arrived later and read as
/// nothing at a call site otherwise.
pub struct CherryPickOptions<'a> {
    /// Every commit the run applies, **in the order git receives them**.
    ///
    /// A slice because magit's body is one `magit-run-git-sequencer
    /// "cherry-pick" args commits` (magit-sequence.el:344) - a single
    /// invocation whether the region selected several or the minibuffer
    /// read one (#129). Ordering is the *caller's*: cherry-pick's reader
    /// reverses the region and revert's does not.
    pub commits: &'a [&'a str],
    /// `-F --ff`, which magit's prefix starts on.
    pub ff: bool,
    /// `-x`, referencing the original cherry in the message.
    pub reference: bool,
    /// `-n --no-commit`, which is `A a` Apply rather than `A A` Pick.
    pub no_commit: bool,
    /// `-e --edit`, which magit's cherry-pick prefix offers and its revert
    /// prefix starts *on* (`:value '("--edit")`). Like the merge popup's
    /// own edit row this decides how the command runs, not just its argv:
    /// git is handed wagit's terminal so the editor can use it.
    pub edit: bool,
    /// `-m --mainline=`: which parent of a merge to replay against.
    /// Carried as text, not a number - magit's own reader validates and
    /// wagit's value options have no validation step, so an unusable
    /// answer surfaces as git's own complaint.
    pub mainline: Option<&'a str>,
    /// `=s --strategy=`.
    pub strategy: Option<&'a str>,
}

/// The revert popup's arguments. Deliberately its own struct: magit's two
/// popups share `--mainline`/`--strategy` and nothing else - `--ff` and
/// `-x` are cherry-pick's alone, and `--no-edit` is unconditional here.
pub struct RevertOptions<'a> {
    /// See [`CherryPickOptions::edit`].
    pub edit: bool,
    /// See [`CherryPickOptions::commits`]. **Not reversed**, unlike
    /// cherry-pick's: `magit-revert-read-args` (magit-sequence.el:394) has
    /// no `nreverse` where `magit-cherry-pick-read-args` does.
    pub commits: &'a [&'a str],
    pub no_commit: bool,
    pub mainline: Option<&'a str>,
    pub strategy: Option<&'a str>,
}

/// `.git/sequencer` - cherry-pick and revert, magit's `A`/`V` popups. Kept
/// separate from [`super::rebase::RebaseOps`] because the two are genuinely
/// different state files.
pub trait SequencerOps {
    /// Whether a cherry-pick or revert is half-finished -
    /// `magit-sequencer-in-progress-p`. Both popups show only
    /// Continue/Skip/Abort while it is true.
    fn sequencer_in_progress(&self) -> bool;
    /// `A A`/`A a` - `git cherry-pick [args] COMMIT`.
    fn cherry_pick(&self, options: &CherryPickOptions) -> Result<(), crate::GitError>;
    /// `V V`/`V v` - `git revert --no-edit [args] COMMIT`.
    fn revert(&self, options: &RevertOptions) -> Result<(), crate::GitError>;
    fn sequencer_continue(&self) -> Result<(), crate::GitError>;
    fn sequencer_skip(&self) -> Result<(), crate::GitError>;
    fn sequencer_abort(&self) -> Result<(), crate::GitError>;
}
