/// Which ignore file a rule goes into - magit's `i` popup, one variant per
/// row it offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreTarget<'a> {
    /// `<toplevel>/.gitignore`. Tracked, so shared with every clone - and
    /// magit *stages* it afterwards, which is part of the row rather than
    /// a convenience.
    Toplevel,
    /// `$GIT_DIR/info/exclude`. Untracked, so private to this clone, and
    /// magit does not stage it - there is nothing to stage.
    GitDir,
    /// `<dir>/.gitignore`, for a directory inside the worktree.
    /// `magit-gitignore-in-subdir` stages it exactly as the top-level one
    /// is staged - both are tracked files, and its `magit--gitignore` call
    /// passes the same `t`.
    Subdir(&'a str),
    /// The file `core.excludesFile` names - resolved by *git*, not here.
    ///
    /// The value is a path git expands on read (`~/`, `~user/`), so the
    /// string the config holds is not always one a filesystem call can
    /// use. Carrying it through would mean reimplementing those rules;
    /// `git config --path` already knows them, so the variant names the
    /// setting and the git layer asks. Magit's own `:description` shows the
    /// *unexpanded* value, which is why the label still reads it plainly.
    ///
    /// It is outside the repository and affects every clone on the machine.
    ///
    /// That blast radius is real, and it is also **magit's own gate rather
    /// than a reason to refuse**: the suffix carries `:inapt-if-not
    /// (##magit-get "core.excludesfile")`, so the row is dim until the
    /// user has set that variable themselves. Nothing is written anywhere
    /// the user has not already pointed git at. Not staged - the file is
    /// not in any repository.
    System,
}

pub trait GitignoreOps {
    /// Appends an ignore rule to the file `target` names, creating it if
    /// absent - magit's `magit--gitignore`. Staging the file for
    /// [`IgnoreTarget::Toplevel`] is part of the operation, as it is in
    /// magit.
    fn add_ignore_rule(&self, rule: &str, target: IgnoreTarget<'_>) -> Result<(), crate::GitError>;
    /// `magit-untracked-files` - every untracked path under `directory`
    /// (the whole worktree when empty), relative to the worktree root.
    /// `--untracked-files=all`, so a wholly-untracked directory is listed
    /// as the files inside it.
    fn untracked_files(&self, directory: &str) -> Result<Vec<String>, crate::GitError>;
    /// `magit--untracked-directories` - directories holding *only*
    /// untracked files, trailing slash and all. The same read at
    /// `--untracked-files=normal`, which is what makes git collapse them
    /// into one entry; the two listings are deliberately different modes
    /// of the same command rather than one filtered two ways.
    fn untracked_directories(&self, directory: &str) -> Result<Vec<String>, crate::GitError>;
    /// The directories `i s` can write a rule into, relative to the
    /// worktree root, shallowest first.
    ///
    /// Git's own answer rather than a filesystem walk: those on the way to
    /// a tracked file, plus those holding only untracked ones. That is the
    /// set where a `.gitignore` could be staged, and it leaves out ignored
    /// trees by construction - a walk enumerated `target/` and everything
    /// under it, ~6350 directories against 29, synchronously on the key
    /// handler.
    fn list_directories(&self) -> Result<Vec<String>, crate::GitError>;
}
