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

/// `c c` - kept apart from [`super::file::FileOps`] on purpose: committing
/// is magit's own separate `c` popup, not a staging action.
pub trait CommitOps {
    fn commit(&self, options: &CommitOptions) -> Result<(), crate::GitError>;
}
