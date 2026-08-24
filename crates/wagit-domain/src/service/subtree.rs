use crate::types::SubtreeArgs;

pub trait SubtreeOps {
    /// `O` - `git subtree <subcommand> --prefix=<prefix> [args]
    /// <trailing…>`, magit's `magit-git-subtree`.
    fn subtree(
        &self,
        subcommand: &str,
        prefix: &str,
        args: &SubtreeArgs,
        trailing: &[&str],
    ) -> Result<(), crate::GitError>;
}
