//! `B s`, `magit-bisect-run` - the one bisect row that is two commands.

use crate::GitError;
use crate::service::{BisectOps, BisectOptions};

/// `magit-bisect-run`, whose shape is stated in its own docstring:
///
/// > Unlike "git bisect run" this can be used before bisecting has begun.
/// > In that case it behaves like "git bisect start; git bisect run".
///
/// ```elisp
/// (when (and bad good)
///   (magit-bisect-start--assert bad good args)
///   ;; Avoid `magit-git-bisect' because it's asynchronous, but the
///   ;; next "git bisect run" call requires the bisect to be started.
///   (magit-with-toplevel
///     (magit-process-git (list :file ...BISECT_CMD_OUTPUT) "bisect" "start" bad good args)
///     (magit-refresh)))
/// (magit-git-bisect "run" (list shell-file-name shell-command-switch cmdline))
/// ```
///
/// **Magit's own comment is the decision this function exists to hold**:
/// the start has to *finish* before the run begins, which magit buys by
/// dropping to a synchronous `magit-process-git` where every other bisect
/// row goes through the asynchronous `magit-git-bisect`. wagit's rows are
/// synchronous already, so the ordering is just the `?` between the two
/// calls - but it is still an ordering, and a `run` issued before its
/// `start` bisects whatever session was already there.
///
/// `start` is `None` for the mid-session row, which is `git bisect run`'s
/// ordinary meaning: a session is already under way and only the script is
/// read.
pub fn run_script<S: BisectOps + ?Sized>(
    service: &S,
    start: Option<(&str, &str)>,
    options: &BisectOptions,
    cmdline: &str,
) -> Result<(), GitError> {
    if let Some((bad, good)) = start {
        service.bisect_start(bad, good, options)?;
    }
    service.bisect_run(cmdline)
}
