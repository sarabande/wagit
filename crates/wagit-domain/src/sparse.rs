//! `>`, magit's `magit-sparse-checkout` - the use cases behind the popup's
//! rows, which are the two that are more than one call.
//!
//! `e`/`d`/`r` are a single service call each and go straight through
//! [`crate::service::SparseCheckoutOps`]; `s`/`a` are not, because magit
//! runs `magit-sparse-checkout--auto-enable` first - see [`set_directories`].

use crate::GitError;
use crate::service::{ConfigOps, SparseCheckoutOps};

/// `magit-sparse-checkout-enabled-p`: `(magit-get-boolean
/// "core.sparsecheckout")`. Decides which of the popup's two mutually
/// exclusive halves is offered, resolved once when it opens.
pub fn enabled<S: ConfigOps + ?Sized>(service: &S) -> bool {
    service.config_bool("core.sparseCheckout")
}

/// `core.sparsecheckoutcone`, the second half of `--auto-enable`'s test.
fn cone<S: ConfigOps + ?Sized>(service: &S) -> bool {
    service.config_bool("core.sparseCheckoutCone")
}

/// Magit's own `user-error`, with the one word naming the program
/// substituted: its literal string is "Magit's sparse checkout
/// functionality requires cone mode", and printing *that* from a program
/// called wagit would read as though Emacs were somehow involved. The
/// refusal itself is magit's, not wagit's - `magit-sparse-checkout.el`
/// drives cone mode only, by design.
pub const CONE_REQUIRED: &str = "wagit's sparse checkout functionality requires cone mode";

/// `magit-sparse-checkout--auto-enable`: a procedure, not a flag.
///
/// Already sparse but *not* in cone mode is the one case it refuses; not
/// sparse at all is initialised on the spot, and magit's own comment
/// there is worth keeping - it calls `git sparse-checkout init --cone`
/// directly rather than reusing its `e` command, because `e` is
/// asynchronous and `set`/`add` have to follow it in order.
fn auto_enable<S: SparseCheckoutOps + ConfigOps + ?Sized>(service: &S) -> Result<(), GitError> {
    if !enabled(service) {
        return service.sparse_checkout_init();
    }
    if !cone(service) {
        return Err(GitError::Refused(CONE_REQUIRED.to_string()));
    }
    Ok(())
}

/// `s`, `magit-sparse-checkout-set` - replace the configured directories.
pub fn set_directories<S: SparseCheckoutOps + ConfigOps + ?Sized>(
    service: &S,
    directories: &[String],
) -> Result<(), GitError> {
    auto_enable(service)?;
    service.sparse_checkout_set(directories)
}

/// `a`, `magit-sparse-checkout-add` - extend them.
pub fn add_directories<S: SparseCheckoutOps + ConfigOps + ?Sized>(
    service: &S,
    directories: &[String],
) -> Result<(), GitError> {
    auto_enable(service)?;
    service.sparse_checkout_add(directories)
}

/// The directories a typed line names, split as
/// `completing-read-multiple` splits its own input.
///
/// Kept as a named re-export rather than inlined at the call sites: `>`'s
/// two prompts are the reason the rule was worked out, and the name says
/// what the answer *means* here.
pub use crate::crm::split as split_directories;
