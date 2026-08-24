//! Composition root: the only crate that builds a concrete `Repository`, wires
//! it into `App` as a `Box<dyn GitService>`, and runs the terminal event
//! loop. Nothing above this line knows which `GitService` implementation
//! it is talking to.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use ratatui::widgets::ListState;
use ratatui::{DefaultTerminal, Frame};
use wagit_app::{Flow, Key, KeyCode};

use wagit_app::App;
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_render::theme;

/// Startup failures (not a repo, a bare repo, an unreadable one) surface
/// as a plain message rather than a `GitError`: everything here runs
/// before `ratatui::init`, so there's a real terminal to print to.
pub fn run(repo_path: &Path) -> Result<(), String> {
    let keymap = wagit_app::keymap::load_keymap(None);
    let theme = theme::load_theme(None);
    let service: Box<dyn GitService> =
        Box::new(Repository::open(repo_path).map_err(|e| e.to_string())?);
    let mut app = App::with_keymap(service, keymap).map_err(|e| e.to_string())?;

    let mut terminal: DefaultTerminal = ratatui::init();
    let result = event_loop(&mut terminal, &mut app, &theme, repo_path.to_path_buf());
    // Restore before propagating: a raw-mode terminal would otherwise
    // swallow the error message we're about to print.
    ratatui::restore();
    result.map_err(|e| e.to_string())
}

/// Runs one job on its own thread, against a `Repository` that thread opens
/// for itself.
///
/// A fresh repository per job rather than a long-lived worker holding one:
/// jobs arrive one per popup action, opening is cheap next to a fetch, and
/// nothing has to be kept in sync with the session's own handle. `gix`'s
/// `Repository` is `Send`, which is what makes this possible at all.
fn dispatch(
    job: wagit_app::transient::Job<dyn GitService, wagit_domain::GitError>,
    repo_path: PathBuf,
) -> Receiver<Result<(), wagit_domain::GitError>> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let result = Repository::open(&repo_path).and_then(|repo| job(&repo));
        let _ = tx.send(result);
    });
    rx
}

fn event_loop(
    terminal: &mut DefaultTerminal,
    app: &mut App,
    theme: &theme::Theme,
    mut repo_path: PathBuf,
) -> std::io::Result<()> {
    // Owned here (not rebuilt each frame) so ratatui's List keeps a stable
    // scroll window across renders - see render()'s own doc comment for why
    // that matters beyond just fast repeated keypresses.
    let mut list_state = ListState::default();
    /// How often to repaint while a command is in flight. Short enough that
    /// a resize is picked up promptly, long enough not to spin.
    const TICK: std::time::Duration = std::time::Duration::from_millis(80);
    let mut running: Option<(Receiver<Result<(), wagit_domain::GitError>>, &'static str)> = None;
    loop {
        // The port in both directions: the session produces a `View`, the
        // renderer consumes it and reports back how many rows it could fit
        // (the page size for `move_page`). The renderer never holds an
        // `&mut App`, so drawing can't mutate session state behind our back.
        let mut metrics = Default::default();
        terminal.draw(|frame: &mut Frame| {
            metrics = wagit_render::render::render(frame, &app.view(), theme, &mut list_state);
        })?;
        app.observe(metrics);

        // While a job runs the loop keeps painting - a resize redraws, and
        // the status row goes on saying what is happening - but keypresses
        // are dropped rather than acted on: the session is not mutated from
        // two places at once, and there is nothing sensible to do with `s`
        // in the middle of a fetch.
        if let Some((rx, label)) = &running {
            match rx.try_recv() {
                Ok(result) => {
                    app.job_finished(label, result);
                    running = None;
                    continue;
                }
                Err(TryRecvError::Empty) => {}
                // The worker ended without sending - it panicked. Saying
                // "finished" would be a lie about work whose outcome nobody
                // knows.
                Err(TryRecvError::Disconnected) => {
                    let lost = wagit_domain::GitError::Command(
                        "the command ended without reporting".into(),
                    );
                    app.job_finished(label, Err(lost));
                    running = None;
                    continue;
                }
            }
            if crossterm::event::poll(TICK)? {
                let _ = crossterm::event::read()?;
            }
            continue;
        }

        let event = crossterm::event::read()?;
        let crossterm::event::Event::Key(event) = event else {
            continue;
        };
        if event.kind != crossterm::event::KeyEventKind::Press {
            continue;
        }
        // The one place crossterm crosses into the app: converted here, at
        // the composition root, so no layer above names a terminal type.
        let Some(key) = to_key(event) else { continue };

        // Popup rows now run on a worker, but the working-tree actions -
        // stage, unstage, discard, visit - are still called straight
        // through and are meant to be: they are local and finish in
        // milliseconds. This frame covers them, and costs nothing when they
        // do finish that fast.
        terminal.draw(|frame: &mut Frame| {
            let mut view = app.view();
            view.status = wagit_view::StatusLine::Busy;
            wagit_render::render::render(frame, &view, theme, &mut list_state);
        })?;

        match app.handle_key(key) {
            Flow::Continue => {}
            Flow::Quit => return Ok(()),
        }

        if let Some((job, label)) = app.take_job() {
            running = Some((dispatch(job, repo_path.clone()), label));
        }

        // `Z g`, and the tail of `Z b`/`Z c`: the session re-points at
        // another worktree. Opening a `Repository` is this layer's job -
        // `wagit-app` handed back only a path. `repo_path` moves with it,
        // or the next job would dispatch against the worktree we just left.
        if let Some(path) = app.take_reopen() {
            match Repository::open(&path).and_then(|repo| {
                let service: Box<dyn GitService> = Box::new(repo);
                app.reopen(service)
            }) {
                Ok(()) => repo_path = path,
                Err(error) => app.report_error(&error.to_string()),
            }
        }
    }
}

/// Translates a crossterm keypress into the backend-neutral `Key` the
/// session speaks. Lives in the binary, not in `wagit-app`, so crossterm is
/// not a dependency of any layer above this one - the boundary is enforced
/// by the manifests rather than by convention. Keys wagit doesn't model
/// are dropped here rather than travelling in as an `Other` that can never
/// match a binding.
fn to_key(event: crossterm::event::KeyEvent) -> Option<Key> {
    use crossterm::event::{KeyCode as Ct, KeyModifiers};
    let code = match event.code {
        Ct::Char(c) => KeyCode::Char(c),
        Ct::Enter => KeyCode::Enter,
        Ct::Esc => KeyCode::Esc,
        Ct::Backspace => KeyCode::Backspace,
        Ct::Tab => KeyCode::Tab,
        Ct::BackTab => KeyCode::BackTab,
        Ct::Up => KeyCode::Up,
        Ct::Down => KeyCode::Down,
        Ct::PageUp => KeyCode::PageUp,
        Ct::PageDown => KeyCode::PageDown,
        _ => return None,
    };
    Some(Key {
        code,
        alt: event.modifiers.contains(KeyModifiers::ALT),
    })
}
