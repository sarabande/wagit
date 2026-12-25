//! Opt-in tracing (#183): `WAGIT_LOG=<filter>` appends events to a file.
//!
//! Off unless the variable is set - no file is created and no subscriber is
//! installed, so the `tracing` events in `wagit-app` and `wagit-git` cost a
//! branch each. A TUI owns the terminal, so the sink is always a file, never
//! stderr. The value is a `tracing` filter: `debug`, `info`, or something
//! targeted like `wagit_git=trace,wagit_app=debug`.

use std::path::PathBuf;

/// Where the log goes: `$XDG_STATE_HOME/wagit/wagit.log`, else
/// `$HOME/.local/state/wagit/wagit.log`. `None` with neither set.
///
/// Pure over the two variables so it can be tested without touching the
/// process environment. An empty variable counts as unset, as the XDG spec
/// asks.
pub fn log_path(state_home: Option<&str>, home: Option<&str>) -> Option<PathBuf> {
    fn non_empty(v: Option<&str>) -> Option<&str> {
        v.filter(|v| !v.is_empty())
    }
    non_empty(state_home)
        .map(|dir| PathBuf::from(dir).join("wagit"))
        .or_else(|| non_empty(home).map(|dir| PathBuf::from(dir).join(".local/state/wagit")))
        .map(|dir| dir.join("wagit.log"))
}

/// Installs the file subscriber when `WAGIT_LOG` asks for one. A failure to
/// open the file is reported on stderr *before* the terminal is taken, and
/// leaves the session running unlogged - a diagnostic must not cost the
/// session it is diagnosing.
pub fn init() {
    let Some(filter) = std::env::var("WAGIT_LOG").ok().filter(|v| !v.is_empty()) else {
        return;
    };
    let state = std::env::var("XDG_STATE_HOME").ok();
    let home = std::env::var("HOME").ok();
    let Some(path) = log_path(state.as_deref(), home.as_deref()) else {
        eprintln!("wagit: WAGIT_LOG is set but neither XDG_STATE_HOME nor HOME is");
        return;
    };
    let opened = path
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
        });
    match opened {
        Ok(file) => {
            let subscriber = tracing_subscriber::fmt()
                .with_env_filter(tracing_subscriber::EnvFilter::new(filter))
                .with_writer(std::sync::Mutex::new(file))
                .with_ansi(false)
                .finish();
            if tracing::subscriber::set_global_default(subscriber).is_ok() {
                tracing::info!(log = %path.display(), version = env!("CARGO_PKG_VERSION"), "logging on");
            }
        }
        Err(e) => eprintln!("wagit: cannot open the log {}: {e}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xdg_state_home_wins_over_home() {
        assert_eq!(
            log_path(Some("/s"), Some("/h")),
            Some(PathBuf::from("/s/wagit/wagit.log"))
        );
    }

    #[test]
    fn home_is_the_fallback_and_an_empty_variable_is_unset() {
        let expected = Some(PathBuf::from("/h/.local/state/wagit/wagit.log"));
        assert_eq!(log_path(None, Some("/h")), expected);
        assert_eq!(log_path(Some(""), Some("/h")), expected);
    }

    #[test]
    fn nothing_to_go_on_is_none() {
        assert_eq!(log_path(None, None), None);
        assert_eq!(log_path(Some(""), Some("")), None);
    }
}
