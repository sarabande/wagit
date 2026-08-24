fn main() -> std::process::ExitCode {
    let cwd = match std::env::current_dir() {
        Ok(cwd) => cwd,
        Err(e) => return fail(&format!("cannot read the current directory: {e}")),
    };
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
