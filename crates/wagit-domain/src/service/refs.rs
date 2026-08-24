use crate::types::{CherryCommit, CherryListing, RefArgs, RefCounts, RefListing};

/// The refs buffer (`y`) and the cherry reads it and `Y` share.
pub trait RefsOps {
    /// Everything the refs buffer (`y`) lists: local branches with their
    /// upstream and its ahead/behind counts, then one section per remote,
    /// then tags. One read rather than three, because magit inserts all
    /// three from one buffer refresh and the primary column's width is
    /// computed across them.
    ///
    /// `focus` is the ref every row is compared against, and `counts`
    /// which rows are actually compared - magit computes a count only when
    /// it will show one, each being its own `rev-list --count`. A `focus`
    /// that does not resolve turns counts off entirely, as
    /// `magit-refs-refresh-buffer` does.
    fn list_refs(
        &self,
        focus: &str,
        counts: RefCounts,
        args: &RefArgs,
    ) -> Result<RefListing, crate::GitError>;
    /// `git cherry -v <focus> <ref>` - the commits `reference` has that
    /// `focus` does not, which is the body of a ref row in the refs
    /// buffer. Newest first: git lists them oldest-first and magit
    /// `reverse-region`s the lot.
    ///
    /// A probe, so `READ_ONLY` keeps it out of the `$` buffer.
    fn cherries(&self, focus: &str, reference: &str) -> Result<Vec<CherryCommit>, crate::GitError>;
    /// `Y` - magit's `magit-cherry`, which is `cherries` plus the two
    /// header lines its buffer opens with. One read rather than three,
    /// because magit builds the whole buffer from one refresh.
    fn cherry_listing(&self, head: &str, upstream: &str) -> Result<CherryListing, crate::GitError>;
}
