/// The one argument wagit reads. Everything else it is started with is
/// ignored, as it always has been - a mistyped flag opens the status
/// buffer rather than an error.
const REWRITE_TODO: &str = "--rewrite-todo";

fn main() -> std::process::ExitCode {
    // `GIT_SEQUENCE_EDITOR` points here while `r m`/`r w`/`r k` run, so
    // wagit is started as a filter over a rebase todo rather than as a
    // TUI - magit's `with-editor` trick, which points the same kind of
    // variable at emacsclient. Handled before anything else, including
    // reading the current directory: git runs the editor wherever it
    // likes and hands it an absolute path.
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|arg| arg == REWRITE_TODO) {
        let [_, action, target, todo] = args.as_slice() else {
            return fail(&format!(
                "{REWRITE_TODO} takes an action, a commit and a todo file"
            ));
        };
        return match wagit::rewrite_todo(action, target, std::path::Path::new(todo)) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(message) => fail(&message),
        };
    }
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => return fail(&format!("cannot read the current directory: {e}")),
    };
    // Only the TUI path logs: the `--rewrite-todo` filter above is a short-lived
    // child git starts, and a log line from it would interleave with the
    // session's own.
    wagit::logging::init();
    match wagit::run(&cwd) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(message) => fail(&message),
    }
}

/// Prints to stderr and exits non-zero. Returning `Result` from `main`
/// instead would print the error's `Debug` form ("Custom { kind: Other,
/// .. }") and still exit 1, which is neither readable nor scriptable.
fn fail(message: &str) -> std::process::ExitCode {
    eprintln!("wagit: {message}");
    std::process::ExitCode::FAILURE
}
