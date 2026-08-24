/// `t`, `magit-tag`.
pub trait TagOps {
    /// Tag names, newest first - the push popup's tag picker, the tag
    /// equivalent of `list_branches_by_recency`.
    fn list_tags(&self) -> Result<Vec<String>, crate::GitError>;
    /// `t t` - `git tag [--force] NAME REV`. Always a lightweight tag:
    /// annotating opens an editor, which wagit declines (see the tag
    /// popup's dimmed `-a`).
    fn create_tag(&self, name: &str, rev: &str, force: bool) -> Result<(), crate::GitError>;
    /// `t k` - `git tag -d NAME`.
    fn delete_tag(&self, name: &str) -> Result<(), crate::GitError>;
}
