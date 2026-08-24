use thiserror::Error;

#[derive(Debug, Error)]
pub enum GitError {
    #[error("failed to open repository: {0}")]
    Open(String),

    #[error("git object access failed: {0}")]
    Object(String),

    #[error("git command failed: {0}")]
    Command(String),

    /// A repository wagit can read nothing useful from, carrying the one
    /// thing the user can do about it. Unprefixed on purpose: unlike the
    /// three above, this is not "a call failed" but "this state is not
    /// supported, here is the way out", and it is shown both as the
    /// binary's parting line and in the status row mid-session, where a
    /// `failed to open repository:` prefix would be actively wrong.
    #[error("{0}")]
    Unsupported(String),

    #[error(transparent)]
    Io(#[from] std::io::Error),
}
