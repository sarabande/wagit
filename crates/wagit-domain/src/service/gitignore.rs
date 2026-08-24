/// Which ignore file a rule goes into - magit's `i` popup, one variant per
/// row it offers.
///
/// The two magit rows wagit does not implement have no variant: `s`
/// (a `.gitignore` in a chosen subdirectory) needs a directory prompt, and
/// `g` writes to the file named by `core.excludesFile`, which is outside
/// the repository and affects every clone on the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreTarget {
    /// `<toplevel>/.gitignore`. Tracked, so shared with every clone - and
    /// magit *stages* it afterwards, which is part of the row rather than
    /// a convenience.
    Toplevel,
    /// `$GIT_DIR/info/exclude`. Untracked, so private to this clone, and
    /// magit does not stage it - there is nothing to stage.
    GitDir,
}

pub trait GitignoreOps {
    /// Appends an ignore rule to the file `target` names, creating it if
    /// absent - magit's `magit--gitignore`. Staging the file for
    /// [`IgnoreTarget::Toplevel`] is part of the operation, as it is in
    /// magit.
    fn add_ignore_rule(&self, rule: &str, target: IgnoreTarget) -> Result<(), crate::GitError>;
}
