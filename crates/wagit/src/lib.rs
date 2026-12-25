//! Composition root: the only crate that builds a concrete `Repository`, wires
//! it into `App` as a `Box<dyn GitService>`, and runs the terminal event
//! loop. Nothing above this line knows which `GitService` implementation
//! it is talking to.

pub mod logging;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};

use ratatui::widgets::ListState;
use ratatui::{DefaultTerminal, Frame};
use wagit_app::driver::{Driver, InFlight, Runner, Settled};
use wagit_app::{Key, KeyCode};

use wagit_app::App;
use wagit_domain::service::prelude::*;
use wagit_git::Repository;
use wagit_render::theme;

/// `wagit --rewrite-todo <action> <commit> <file>`: the mode `r m`/`r w`/
/// `r k` point `GIT_SEQUENCE_EDITOR` at, which rewrites one line of a
/// rebase todo and exits.
///
/// Magit rewrites the same line with a perl one-liner. wagit is already a
/// program git can run, so it points the variable at itself instead -
/// `with-editor`'s move, which aims `GIT_EDITOR` at emacsclient so Emacs
/// hosts what git wanted to open. Nothing here needs perl, sed or a
/// shell, and the rewriting itself is a pure function in the domain.
///
/// **A failure has to be loud.** git aborts a rebase whose sequence
/// editor exits non-zero, which is the right outcome for a todo that
/// could not be rewritten; exiting zero would run the todo untouched and
/// silently do something else than the row asked for.
pub fn rewrite_todo(action: &str, commit: &str, todo: &Path) -> Result<(), String> {
    let action = wagit_domain::rebase::TodoAction::from_name(action)
        .ok_or_else(|| format!("{action} is not a rebase action"))?;
    let text = std::fs::read_to_string(todo)
        .map_err(|e| format!("cannot read {}: {e}", todo.display()))?;
    let rewritten = wagit_domain::rebase::rewrite_todo(&text, action, commit);
    std::fs::write(todo, rewritten).map_err(|e| format!("cannot write {}: {e}", todo.display()))
}

/// Startup failures (not a repo, a bare repo, an unreadable one) surface
/// as a plain message rather than a `GitError`: everything here runs
/// before `ratatui::init`, so there's a real terminal to print to.
pub fn run(repo_path: &Path) -> Result<(), String> {
    let keymap = wagit_app::keymap::load_keymap(None);
    let theme = theme::load_theme(None);
    let service: Box<dyn GitService> =
        Box::new(Repository::open(repo_path).map_err(|e| e.to_string())?);
    let mut app = App::with_keymap(service, keymap).map_err(|e| e.to_string())?;

    let mut driver = Driver::new(TerminalRunner {
        terminal: ratatui::init(),
        repo_path: repo_path.to_path_buf(),
    });
    // Best-effort (#173): `ratatui::init`/`restore` don't touch mouse
    // capture at all, and a failure here shouldn't cost keyboard use of
    // the whole session - the mouse just silently won't scroll.
    let _ = enable_mouse_capture();
    let result = event_loop(&mut driver, &mut app, &theme);
    // Restore before propagating: a raw-mode terminal would otherwise
    // swallow the error message we're about to print.
    let _ = disable_mouse_capture();
    ratatui::restore();
    result.map_err(|e| e.to_string())
}

/// The real [`Runner`]: worker threads, a screen it can give up, and the
/// repository every job is opened against.
///
/// It owns the terminal because it is the thing that hands the screen to an
/// editor and takes it back; the event loop borrows it back to draw. This
/// is the one adapter no test can reach - it needs a real terminal and a
/// real thread - which is why it is kept to exactly the three things that
/// need one: spawning, screen handover, and noticing a worker that died.
/// Ordering, quitting, re-pointing and refusing keys while busy all live in
/// `Driver`, where scripted runners can drive them.
struct TerminalRunner {
    terminal: DefaultTerminal,
    repo_path: PathBuf,
}

impl TerminalRunner {
    fn terminal_mut(&mut self) -> &mut DefaultTerminal {
        &mut self.terminal
    }
}

/// A background job's result on its way back from the worker.
struct Worker(Receiver<Result<(), wagit_domain::GitError>>);

impl InFlight for Worker {
    fn try_take(&mut self) -> Option<Result<(), wagit_domain::GitError>> {
        match self.0.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            // The worker ended without sending - it panicked. Saying
            // "finished" would be a lie about work whose outcome nobody
            // knows.
            Err(TryRecvError::Disconnected) => Some(Err(wagit_domain::GitError::Command(
                "the command ended without reporting".into(),
            ))),
        }
    }
}

impl Runner for TerminalRunner {
    type InFlight = Worker;

    /// A fresh repository per job rather than a long-lived worker holding
    /// one: jobs arrive one per popup action, opening is cheap next to a
    /// fetch, and nothing has to be kept in sync with the session's own
    /// handle. `gix`'s `Repository` is `Send`, which is what makes this
    /// possible at all.
    fn run_background(
        &mut self,
        job: wagit_app::transient::Job<dyn GitService, wagit_domain::GitError>,
        _label: &'static str,
    ) -> Worker {
        let (tx, rx) = std::sync::mpsc::channel();
        let repo_path = self.repo_path.clone();
        std::thread::spawn(move || {
            let result = Repository::open(&repo_path).and_then(|repo| job(&repo));
            let _ = tx.send(result);
        });
        Worker(rx)
    }

    /// `ratatui::restore()` leaves the alternate screen and raw mode -
    /// which is exactly what an editor needs, and exactly what it needs
    /// back afterwards. The restore happens whether the job succeeded or
    /// not: an editor that failed still had the terminal. Whatever it drew
    /// is still on the screen underneath, so the screen is cleared before
    /// the next frame paints over it.
    fn run_on_terminal(
        &mut self,
        job: wagit_app::transient::Job<dyn GitService, wagit_domain::GitError>,
        _label: &'static str,
    ) -> Result<(), wagit_domain::GitError> {
        // Paired with `enable_mouse_capture()` below (#173): mouse-report
        // mode is a terminal setting, not something `ratatui::restore`
        // undoes, so left on it would have the editor reading raw mouse
        // escape codes on its own stdin.
        let _ = disable_mouse_capture();
        ratatui::restore();
        let result = Repository::open(&self.repo_path).and_then(|repo| job(&repo));
        self.terminal = ratatui::init();
        let _ = enable_mouse_capture();
        let _ = self.terminal.clear();
        result
    }

    fn open(&mut self, path: &Path) -> Result<Box<dyn GitService>, wagit_domain::GitError> {
        Repository::open(path).map(|repo| Box::new(repo) as Box<dyn GitService>)
    }

    fn repointed(&mut self, path: &Path) {
        self.repo_path = path.to_path_buf();
    }
}

fn event_loop(
    driver: &mut Driver<TerminalRunner>,
    app: &mut App,
    theme: &theme::Theme,
) -> std::io::Result<()> {
    // Owned here (not rebuilt each frame) so ratatui's List keeps a stable
    // scroll window across renders - see render()'s own doc comment for why
    // that matters beyond just fast repeated keypresses.
    let mut list_state = ListState::default();
    /// How often to repaint while a command is in flight. Short enough that
    /// a resize is picked up promptly, long enough not to spin.
    const TICK: std::time::Duration = std::time::Duration::from_millis(80);
    loop {
        // The port in both directions: the session produces a `View`, the
        // renderer consumes it and reports back how many rows it could fit
        // (the page size for `move_page`). The renderer never holds an
        // `&mut App`, so drawing can't mutate session state behind our back.
        let mut metrics = Default::default();
        driver
            .runner_mut()
            .terminal_mut()
            .draw(|frame: &mut Frame| {
                metrics = wagit_render::render::render(frame, &app.view(), theme, &mut list_state);
            })?;
        app.observe(metrics);

        // While a job runs the loop keeps painting - a resize redraws, and
        // the status row goes on saying what is happening - but keypresses
        // are dropped rather than acted on. The dropping is `Driver`'s rule
        // now; what stays here is only the part that needs a terminal to
        // drop keys *from*.
        if driver.is_running() {
            if driver.poll(app) == Settled::Running && crossterm::event::poll(TICK)? {
                let _ = crossterm::event::read()?;
            }
            continue;
        }

        // The one place crossterm crosses into the app: converted here, at
        // the composition root, so no layer above names a terminal type.
        // A scroll notch becomes the same `Key` an arrow press produces
        // (#173) - see `scroll_key`'s own doc for why that, rather than a
        // dispatch of its own.
        let key = match crossterm::event::read()? {
            crossterm::event::Event::Key(event)
                if event.kind == crossterm::event::KeyEventKind::Press =>
            {
                to_key(event)
            }
            crossterm::event::Event::Mouse(event) => scroll_key(event.kind),
            _ => None,
        };
        let Some(key) = key else { continue };

        // Popup rows run on a worker, but the working-tree actions - stage,
        // unstage, discard, visit - are still called straight through and
        // are meant to be: they are local and finish in milliseconds. This
        // frame covers them, and costs nothing when they do finish that
        // fast.
        driver
            .runner_mut()
            .terminal_mut()
            .draw(|frame: &mut Frame| {
                let mut view = app.view();
                view.status = wagit_view::StatusLine::Busy;
                wagit_render::render::render(frame, &view, theme, &mut list_state);
            })?;

        // One call, and everything the keypress produced: both job slots,
        // the result coming back, `Z g`'s re-pointing, and quitting.
        if driver.drive(app, key) == Settled::Quit {
            return Ok(());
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
        ctrl: event.modifiers.contains(KeyModifiers::CONTROL),
    })
}

/// A scroll-wheel notch is converted to the same `Key` an arrow press
/// produces (#173), rather than a dispatch of its own: that reuses
/// `move_line`/a popup's own Up-Down handling untouched, and honours
/// whatever the user's keymap has "up"/"down" bound to. Every other
/// mouse event - clicks, drags, motion, horizontal scroll - is not
/// modelled and resolves to no action, the same rule `KeyCode::Other`
/// states for an unmodelled key.
fn scroll_key(kind: crossterm::event::MouseEventKind) -> Option<Key> {
    use crossterm::event::MouseEventKind as Mk;
    match kind {
        Mk::ScrollDown => Some(Key::new(KeyCode::Down)),
        Mk::ScrollUp => Some(Key::new(KeyCode::Up)),
        _ => None,
    }
}

/// `ratatui::init`/`restore` enable/disable raw mode and the alternate
/// screen only - mouse capture is a separate terminal setting neither of
/// them touches, so it is toggled here alongside every `init`/`restore`
/// pair (#173).
fn enable_mouse_capture() -> std::io::Result<()> {
    crossterm::execute!(std::io::stdout(), crossterm::event::EnableMouseCapture)
}

/// The inverse of [`enable_mouse_capture`] - left off, a terminal stays in
/// mouse-report mode after wagit exits or hands the screen to an editor.
fn disable_mouse_capture() -> std::io::Result<()> {
    crossterm::execute!(std::io::stdout(), crossterm::event::DisableMouseCapture)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode as Ct, KeyEvent, KeyModifiers, MouseEventKind};

    /// A downward wheel notch is the same `Key` a `Down` arrow press
    /// produces, so it drives `move_line`/a popup's own Down handling
    /// through the identical, already-tested path (#173) rather than a
    /// second dispatch of its own.
    #[test]
    fn scrolling_down_is_the_down_arrow() {
        assert_eq!(
            scroll_key(MouseEventKind::ScrollDown),
            Some(Key::new(KeyCode::Down))
        );
    }

    #[test]
    fn scrolling_up_is_the_up_arrow() {
        assert_eq!(
            scroll_key(MouseEventKind::ScrollUp),
            Some(Key::new(KeyCode::Up))
        );
    }

    /// Clicks, drags, motion and horizontal scroll are deliberately not
    /// modelled (#173's own scope: vertical wheel scroll only) - stated as
    /// a test rather than left as an unasserted side effect of the
    /// wildcard arm, so narrowing it later is a visible decision.
    #[test]
    fn every_other_mouse_event_is_ignored() {
        use crossterm::event::MouseButton;

        for kind in [
            MouseEventKind::Down(MouseButton::Left),
            MouseEventKind::Up(MouseButton::Left),
            MouseEventKind::Drag(MouseButton::Left),
            MouseEventKind::Moved,
            MouseEventKind::ScrollLeft,
            MouseEventKind::ScrollRight,
        ] {
            assert_eq!(
                scroll_key(kind),
                None,
                "{kind:?} should not move the cursor"
            );
        }
    }

    /// **Ctrl reached the session as the bare key**, so every `C-<x>` ran
    /// whatever `<x>` is bound to - `C-u` ran `u`, which is unstage.
    ///
    /// That contradicted `KeyCode`'s own documented rule, that a key this
    /// framework does not model "simply resolves to no action": a dropped
    /// modifier is not an unmodelled key, it is a *different* key wearing
    /// another one's binding. Found while binding the prefix argument
    /// (#123), whose key is `C-u`.
    #[test]
    fn ctrl_is_carried_across_the_boundary_rather_than_dropped() {
        let ctrl_u = to_key(KeyEvent::new(Ct::Char('u'), KeyModifiers::CONTROL))
            .expect("ctrl+u is a key wagit models");

        assert_ne!(
            ctrl_u,
            Key::char('u'),
            "C-u must not arrive as the bare `u` that unstages"
        );
        assert_eq!(ctrl_u, Key::ctrl(KeyCode::Char('u')));
    }

    /// The other two modifier states still convert as they did, so adding
    /// ctrl cannot have silently changed what a plain or alt key means.
    #[test]
    fn a_plain_or_alt_key_is_unchanged_by_ctrl_arriving() {
        assert_eq!(
            to_key(KeyEvent::new(Ct::Char('n'), KeyModifiers::NONE)),
            Some(Key::char('n'))
        );
        assert_eq!(
            to_key(KeyEvent::new(Ct::Char('n'), KeyModifiers::ALT)),
            Some(Key::alt(KeyCode::Char('n')))
        );
    }
}
