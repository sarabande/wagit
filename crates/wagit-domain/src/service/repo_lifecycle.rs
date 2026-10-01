use crate::types::CloneArgs;

/// Creating and locating whole repositories - `magit-clone`/`magit-init`
/// and the toplevel probe they both need.
pub trait RepoLifecycleOps {
    /// `C` - `git clone <args> -- <repository> <directory>`, magit's
    /// `magit-clone`. The session re-points at the clone afterwards, as
    /// magit shows its status buffer - except for a bare or mirror clone,
    /// which has no worktree for wagit to open.
    fn clone(
        &self,
        repository: &str,
        directory: &str,
        args: &CloneArgs,
    ) -> Result<(), crate::GitError>;
    /// `I` - `git init <directory>`, magit's `magit-init`. The session
    /// then re-points at the new repository, as magit shows its status
    /// buffer.
    fn init_repository(&self, directory: &str) -> Result<(), crate::GitError>;
    /// The worktree root `directory` belongs to, if any - magit's
    /// `magit-toplevel`. `magit-init` asks before creating a repository
    /// inside an existing one, or re-initialising one.
    fn toplevel_of(&self, directory: &str) -> Option<String>;
    /// This repository's own worktree root - what magit buffers carry as
    /// `default-directory`, and so what `expand-file-name` resolves a
    /// relative answer against. Distinct from [`Self::toplevel_of`], which
    /// asks about some *other* directory and can answer `None`; a session
    /// always has one of these, having been opened on it.
    fn worktree_root(&self) -> String;
}
