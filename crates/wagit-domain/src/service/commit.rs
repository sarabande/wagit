#[derive(Default)]
pub struct CommitOptions<'a> {
    pub message: Option<&'a str>,
    /// `--author=`, magit's `magit:--author`. Mutually exclusive with
    /// `reset_author` as far as git is concerned; magit lets you set both
    /// and so does wagit, leaving the complaint git's to make - the same
    /// stance the pull popup's `--ff-only`/`--rebase` pair already takes.
    pub author: Option<&'a str>,
    /// `--reuse-message=`, magit's `magit-commit:--reuse-message`. Takes
    /// the named commit's authorship as well as its log message, which is
    /// why it is a flag on the argv rather than a prefill for `message` -
    /// and why git refuses it alongside `-m`.
    pub reuse_message: Option<&'a str>,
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

/// `c c` - kept apart from [`super::file::FileOps`] on purpose: committing
/// is magit's own separate `c` popup, not a staging action.
pub trait CommitOps {
    fn commit(&self, options: &CommitOptions) -> Result<(), crate::GitError>;
    /// The people who have committed here, most commits first, each as
    /// `Name <email>` - `git shortlog -n -s -e HEAD` with its leading
    /// count and tab stripped, which is what `magit-transient-read-person`
    /// completes `--author=` over.
    fn commit_authors(&self) -> Result<Vec<String>, crate::GitError>;
}
