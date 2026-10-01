/// `magit-tag-create`'s arguments - `magit-tag-arguments`, which is the
/// whole of the popup's Arguments group.
///
/// Four of the five decide *how* the command runs as well as its argv:
/// `--edit` and `--annotate` open an editor for the message, `--sign` and
/// `--local-user=` want gpg's passphrase prompt. All four need wagit's
/// terminal, which is why the row hands itself back rather than going to a
/// worker.
pub struct TagOptions<'a> {
    pub name: &'a str,
    pub rev: &'a str,
    pub force: bool,
    pub edit: bool,
    pub annotate: bool,
    pub sign: bool,
    pub local_user: Option<&'a str>,
}

impl TagOptions<'_> {
    /// Whether this tag needs the terminal - an editor for the message, or
    /// gpg asking for a passphrase.
    pub fn needs_terminal(&self) -> bool {
        self.edit || self.annotate || self.sign || self.local_user.is_some()
    }
}

/// `t`, `magit-tag`.
pub trait TagOps {
    /// Tag names, newest first - the push popup's tag picker, the tag
    /// equivalent of `list_branches_by_recency`.
    fn list_tags(&self) -> Result<Vec<String>, crate::GitError>;
    /// `t t` - `git tag [--force] NAME REV`. Always a lightweight tag:
    /// annotating opens an editor, which wagit declines (see the tag
    /// popup's dimmed `-a`).
    fn create_tag(&self, options: &TagOptions<'_>) -> Result<(), crate::GitError>;
    /// `t k` and `t p` - `git tag -d NAME...`, one call for however many.
    ///
    /// Plural because magit's own two callers are:
    /// `magit-tag-delete` passes whatever the region marked, and
    /// `magit-tag-prune` the whole set it found missing from the remote.
    /// One call rather than a loop is what both of them issue.
    fn delete_tags(&self, names: &[String]) -> Result<(), crate::GitError>;
}
