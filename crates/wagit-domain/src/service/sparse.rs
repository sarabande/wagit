/// `git sparse-checkout` - magit's `>` popup, which drives cone mode only
/// (`magit-sparse-checkout.el`'s own commentary says so, and its
/// `--auto-enable` refuses outright when a non-cone sparse checkout is
/// already in place).
///
/// The two predicates the popup splits its groups on are deliberately
/// *not* methods here: they are `core.sparseCheckout` and
/// `core.sparseCheckoutCone`, read through
/// [`super::ConfigOps::config_bool`] exactly as `magit-get-boolean` reads
/// them. See [`crate::sparse`] for the use cases that ask.
pub trait SparseCheckoutOps {
    /// `git sparse-checkout init --cone`, magit's `e` and the second half
    /// of its `--auto-enable`.
    ///
    /// Takes no `--sparse-index`, deliberately: magit's `-i` switch is the
    /// one row wagit dims, because gix cannot diff a sparse index and
    /// wagit would refuse to open the very repository it had just
    /// converted. A dim switch carries no parameter down here, the same
    /// way the cherry-pick popup's dim `-e` leaves
    /// [`super::SequencerOps::revert`] without an `edit`.
    fn sparse_checkout_init(&self) -> Result<(), crate::GitError>;
    /// `git sparse-checkout set <directories>...` - replaces the rules.
    fn sparse_checkout_set(&self, directories: &[String]) -> Result<(), crate::GitError>;
    /// `git sparse-checkout add <directories>...` - extends them.
    fn sparse_checkout_add(&self, directories: &[String]) -> Result<(), crate::GitError>;
    /// `git sparse-checkout reapply` - restores the sparse state after an
    /// operation (a merge, a rebase) checked out files outside it.
    fn sparse_checkout_reapply(&self) -> Result<(), crate::GitError>;
    /// `git sparse-checkout disable` - back to a full checkout, keeping
    /// the configured directories so `e` can restore them.
    fn sparse_checkout_disable(&self) -> Result<(), crate::GitError>;
}
