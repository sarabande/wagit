use thiserror::Error;

#[derive(Debug, Error)]
pub enum GitError {
    #[error("failed to open repository: {0}")]
    Open(String),

    #[error("git object access failed: {0}")]
    Object(String),

    /// The prefix sits on its own line, not glued onto git's own first
    /// one - the status row is a `Paragraph` with no wrap, so a `git`
    /// failure whose own first line is already close to a terminal's
    /// width (a `fatal:` line naming a remote URL, say) can lose its tail
    /// to twenty characters wagit added, where the unprefixed line alone
    /// would have fit. Same fix, same reason, as the sparse-index
    /// refusal's own remedy line (`wagit-git/src/status.rs`'s
    /// `explain_if_sparse`) - there it was wagit's own text at risk, here
    /// it is git's.
    #[error("git command failed:\n{0}")]
    Command(String),

    /// A repository wagit can read nothing useful from, carrying the one
    /// thing the user can do about it. Unprefixed on purpose: unlike the
    /// three above, this is not "a call failed" but "this state is not
    /// supported, here is the way out", and it is shown both as the
    /// binary's parting line and in the status row mid-session, where a
    /// `failed to open repository:` prefix would be actively wrong.
    #[error("{0}")]
    Unsupported(String),

    /// A command wagit declined to run, carrying the reason - magit's
    /// `user-error`, which its own commands raise before shelling out to
    /// git at all. Unprefixed for the same reason [`GitError::Unsupported`]
    /// is: no git command failed, so `git command failed:` would misreport
    /// what happened. Distinct from `Unsupported` because that one is
    /// about the *repository* being unreadable and doubles as the binary's
    /// parting line, where this is one operation refusing on state it can
    /// name.
    #[error("{0}")]
    Refused(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
