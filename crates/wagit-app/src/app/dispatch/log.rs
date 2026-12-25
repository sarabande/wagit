//! `L`, `magit-log-refresh` (`Modal::LogRefresh`) and `l`, `magit-log`
//! (`Modal::LogMenu`'s own `g`/refresh row). The margin rows are
//! `:transient t` in magit - they change the buffer and leave the popup
//! open, unlike everything else here.

use super::App;
use crate::log_actions::RefreshBuffer;
use crate::modal::Modal;
use wagit_domain::GitError;

/// The revisions of a `LogBuffer`'s commit rows, in order - `--graph`'s
/// commit-less fork/join lines carry none and are skipped, so this is
/// shorter than `entries` whenever the graph branches.
fn commit_revs(log: &crate::log_buffer::LogBuffer) -> Vec<String> {
    log.entries
        .iter()
        .filter_map(|entry| match entry {
            wagit_domain::types::LogEntry::Commit { commit, .. } => Some(commit.sha.clone()),
            _ => None,
        })
        .collect()
}

/// The `LogBuffer` `x` (`[Margin] Toggle shortstat`) actually mutates -
/// the log buffer's own, or the one the log-select buffer carries. `enabled`
/// already keeps this row dim in the status buffer, which has no such
/// buffer at all.
fn shortstat_target(
    app: &mut App,
    buffer: RefreshBuffer,
) -> Option<&mut crate::log_buffer::LogBuffer> {
    match buffer {
        RefreshBuffer::Log => Some(app.log_mut()),
        RefreshBuffer::LogSelect => Some(&mut app.log_select_mut().log),
        RefreshBuffer::Status => None,
    }
}

pub(super) fn dispatch_refresh(app: &mut App, tag: u8) -> Result<(), GitError> {
    if tag == crate::log_actions::TOGGLE_MARGIN
        || tag == crate::log_actions::TOGGLE_MARGIN_DETAILS
        || tag == crate::log_actions::CYCLE_MARGIN_STYLE
    {
        // Through `active_margin_mut` rather than `app.log_mut().margin`,
        // which is the same buffer here - `L` opens this popup only over
        // the log - but says the thing magit says: a margin suffix edits
        // *the buffer it was invoked over*. It is also what keeps that
        // accessor's `Buffer::Log` arm a live one.
        let Some(margin) = app.active_margin_mut() else {
            return Ok(());
        };
        if tag == crate::log_actions::TOGGLE_MARGIN {
            margin.toggle_visible();
        } else if tag == crate::log_actions::TOGGLE_MARGIN_DETAILS {
            margin.toggle_details();
        } else {
            margin.cycle_style();
        }
        return Ok(());
    }
    // `magit-toggle-log-margin-style` flips its flag and calls
    // `magit-set-buffer-margins`, which re-formats the margins of the
    // sections **already washed** - it does not re-run the log. So this
    // fills the numbers onto the entries already held rather than
    // re-reading: a re-read would make `L x` an implicit `g`, showing a
    // commit made in another terminal since the buffer opened, which
    // magit's own keypress does not.
    //
    // The numbers ride on the entries because magit's formatter resolves
    // them lazily, once per wash, where wagit rebuilds every row every
    // frame. Turning the style *off* clears them again rather than
    // leaving up to 256 shortstats on entries nothing will draw.
    //
    // `:transient t` in magit, so the popup stays open either way - the
    // same shape the other three margin rows above already have.
    //
    // **Dim in the status buffer** (`log_actions::log_or_select`), which
    // has no `LogBuffer` at all to carry the flag or the numbers - the
    // status buffer's commit sections have no per-buffer shortstat state,
    // which is this row's own recorded gap there (#166).
    if tag == crate::log_actions::TOGGLE_SHORTSTAT {
        let Some(Modal::LogRefresh(t)) = app.modal.as_ref() else {
            return Ok(());
        };
        let buffer = *t.ctx();
        let Some(log) = shortstat_target(app, buffer) else {
            return Ok(());
        };
        let shortstat = !log.margin_shortstat;
        let filled = if shortstat {
            let revs: Vec<String> = commit_revs(log);
            // The read first: a failure must leave the flag alone, or
            // the margin would claim numbers the entries do not carry.
            Some(app.service.commit_shortstats(&revs)?)
        } else {
            None
        };
        let log = shortstat_target(app, buffer).expect("checked above");
        let mut counts = filled.into_iter().flatten();
        for entry in &mut log.entries {
            if let wagit_domain::types::LogEntry::Commit { commit, .. } = entry {
                // `Some(None)` where git reported nothing, `None` where
                // the style is off - the two levels of `Option` that
                // `Commit::shortstat` distinguishes.
                commit.shortstat = shortstat.then(|| counts.next().flatten());
            }
        }
        log.margin_shortstat = shortstat;
        // The numbers ride on the *entries*, so writing them is not
        // enough on its own - the rows are built from them and have to be
        // built again. The other three margin rows need no rebuild
        // because they change only how an existing row is drawn.
        log.rebuild();
        return Ok(());
    }
    // `magit-log--set-value` is `(put mode 'magit-log-current-arguments
    // args)` followed by exactly what `g` below does - the buffer's own
    // arguments, then a refresh. `s` is therefore `g` plus clause 3's
    // write, and falling through to it keeps the two from drifting.
    //
    // **Dim outside the log buffer** (`only_log`), so this guard is a
    // belt for a row `enabled` already keeps from being pressed - the
    // diff popup's twin needs the equivalent check live because `D` can
    // open over a revision where the row genuinely is apt; here it never
    // is except in the log buffer.
    if tag == crate::log_actions::SET_DEFAULTS {
        if !matches!(app.modal, Some(Modal::LogRefresh(ref t)) if *t.ctx() == RefreshBuffer::Log) {
            return Ok(());
        }
        if let Some(Modal::LogRefresh(t)) = app.modal.as_ref() {
            // `(seq-filter #'atom args)` - `magit-log-prefix`'s own
            // `transient-prefix-value` splits `--` out before
            // `magit-log--set-value` ever sees the value, and clause 3
            // is defined to hand back `files` nil.
            app.set_log_defaults(t.options().without_file_limit());
        }
        return dispatch_refresh(app, crate::log_actions::REFRESH_BUFFER);
    }
    if tag == crate::log_actions::REFRESH_BUFFER {
        let Some(Modal::LogRefresh(t)) = app.modal.as_ref() else {
            return Ok(());
        };
        let buffer = *t.ctx();
        // `magit-log-refresh`'s own `g` row is `(magit-log-refresh)`
        // again - which is just `(magit-refresh)` under another name.
        // Only the log buffer's re-read needs this popup's own switches;
        // the other two have no `[Arguments]` group here to apply (#166's
        // own recorded gap) and are the same plain refresh `g` runs
        // anywhere else.
        if buffer == RefreshBuffer::Status {
            app.modal = None;
            return app.refresh();
        }
        // The log-select buffer applies the reduced group to its own
        // `LogArgs` - `magit-buffer-log-args` - and keeps the revs, which
        // belong to the selection rather than to the popup.
        if buffer == RefreshBuffer::LogSelect {
            let mut args = crate::log_actions::args_from(t.options());
            args.revs = app.log_select().log.args.revs.clone();
            app.modal = None;
            app.log_select_mut().log.args = args;
            return app.refresh_buffer(crate::app::Buffer::LogSelect);
        }
        let mut args = crate::log_actions::args_from(t.options());
        // The revs are the *buffer's*, not the popup's:
        // `magit-log-refresh` re-reads `magit-buffer-revisions` and
        // rebinds only the arguments. Without this, refreshing a log
        // opened over `--all` would quietly walk back to `HEAD` - the
        // switches are all this popup knows about.
        args.revs = app.log().args.revs.clone();
        app.modal = None;
        // `L g` is `magit-refresh`, not a buffer setup - no mode is
        // re-run, so the shortstat margin survives it.
        return app.open_log_with(args, true);
    }
    super::unhandled("log_refresh", tag)
}

pub(super) fn dispatch_menu(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    // The three reflog rows. `magit-reflog-current` falls back to `HEAD`
    // for a detached head, which is the one difference between it and
    // `magit-reflog-head`; `magit-reflog-other` has read its ref already.
    let refname = if tag == crate::log_actions::OPEN_REFLOG_CURRENT {
        Some(
            app.service
                .current_branch()
                .unwrap_or_else(|| "HEAD".to_string()),
        )
    } else if tag == crate::log_actions::OPEN_REFLOG_HEAD {
        Some("HEAD".to_string())
    } else if tag == crate::log_actions::OPEN_REFLOG_OTHER {
        answers.first().filter(|ref_| !ref_.is_empty()).cloned()
    } else {
        None
    };
    if let Some(refname) = refname {
        app.modal = None;
        return app.open_reflog_buffer(refname);
    }
    if tag == crate::log_actions::OPEN_REFLOG_OTHER {
        // An empty answer: nothing to open, and the popup has closed the
        // way every other stepped row leaves it.
        app.modal = None;
        return Ok(());
    }
    // A prefix invoked from a prefix, so `l` is suspended rather than
    // replaced and `q` in the shortlog popup comes back to it.
    if tag == crate::log_actions::OPEN_SHORTLOG {
        // Point has not moved since `l` opened, so its own `Ctx` is
        // what `magit-read-branch-or-commit` would look at.
        let at_point = match app.modal.as_ref() {
            Some(Modal::LogMenu(t)) => t.ctx.clone(),
            _ => None,
        };
        app.open_sub_transient(Modal::shortlog(at_point));
        return Ok(());
    }
    let Some(revs) = log_revs(app, tag, answers) else {
        return super::unhandled("log_menu", tag);
    };
    let Some(Modal::LogMenu(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    // Read before closing: the switches *are* the buffer's arguments, so
    // they have to survive the popup.
    let mut args = crate::log_actions::args_from(t.options());
    app.modal = None;
    let Some(revs) = revs else {
        // `o` with nothing typed. The row is the only one here that can be
        // answered emptily, and there is no log to open over no revs.
        return Ok(());
    };
    args.revs = revs;
    app.open_log_with(args, false)
}

/// `l s`'s rows. `r` has its answer already - the popup's steps read it -
/// so this runs the command and opens the buffer over it.
///
/// The shortlog buffer replaces what is showing rather than stacking:
/// `magit-git-shortlog` ends in `switch-to-buffer-other-window`, and the
/// popup itself is over by then. Only *popups* stack; see
/// `App::modal_parents`.
pub(super) fn dispatch_shortlog(
    app: &mut App,
    tag: u8,
    answers: Vec<String>,
) -> Result<(), GitError> {
    if tag != crate::shortlog_actions::RANGE && tag != crate::shortlog_actions::SINCE {
        return super::unhandled("shortlog", tag);
    }
    let Some(Modal::Shortlog(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    let args = crate::shortlog_actions::args_from(t.options());
    let Some(range) = answers.first().filter(|answer| !answer.is_empty()).cloned() else {
        // Nothing typed: no shortlog to show, and the popup closes the way
        // every other stepped row leaves it.
        app.modal = None;
        return Ok(());
    };
    app.modal = None;
    // `magit-shortlog-since` appends the two dots itself
    // (`(magit-git-shortlog (concat commit "..") args)`), so the user
    // types a commit and gets a range.
    let range = match tag {
        crate::shortlog_actions::SINCE => format!("{range}.."),
        _ => range,
    };
    let text = app.service.shortlog(&args, &range)?;
    let subject = format!("git shortlog {} {range}", args.argv().join(" "));
    app.open_shortlog_buffer(&text, subject);
    Ok(())
}

/// Which revs a `[Log]` row walks, or `None` for a tag that is not one of
/// them. The inner `None` is "this row was answered with nothing".
///
/// `l` walks no named revs at all: git defaults to `HEAD`, which is what
/// wagit has always passed and what keeps an unborn or detached head
/// working. `L` and `b` name `HEAD` alongside their selectors when it is
/// detached, because `--branches` does not reach a detached head - and `a`
/// does not, because `--all` includes it already.
fn log_revs(app: &App, tag: u8, answers: Vec<String>) -> Option<Option<Vec<String>>> {
    let detached = || app.service.current_branch().is_none();
    let with_head = |selectors: &[&str]| {
        let mut revs: Vec<String> = Vec::new();
        if detached() {
            revs.push("HEAD".to_string());
        }
        revs.extend(selectors.iter().map(|flag| flag.to_string()));
        Some(Some(revs))
    };
    match tag {
        crate::log_actions::OPEN_LOG => Some(Some(Vec::new())),
        crate::log_actions::OPEN_LOG_BRANCHES => with_head(&["--branches"]),
        crate::log_actions::OPEN_LOG_ALL_BRANCHES => with_head(&["--branches", "--remotes"]),
        crate::log_actions::OPEN_LOG_ALL => Some(Some(vec!["--all".to_string()])),
        // Derived rather than read: `magit-log-related`'s whole command is
        // its interactive spec, so the row prompts for nothing and the
        // list arrives complete. Empty is impossible - the spec falls back
        // to `HEAD` - but it goes through the same `Option` as `o` because
        // the caller cannot tell the two apart.
        crate::log_actions::OPEN_LOG_RELATED => {
            Some(Some(wagit_domain::log::related_revs(&*app.service)))
        }
        // `magit-log-read-revs` reads "one or more revs ... separated by a
        // space, or even ranges" and splits the answer on `[, ]`, so one
        // answer here is several revs.
        crate::log_actions::OPEN_LOG_OTHER => Some({
            let revs: Vec<String> = answers
                .iter()
                .flat_map(|answer| answer.split([',', ' ']))
                .filter(|rev| !rev.is_empty())
                .map(str::to_string)
                .collect();
            (!revs.is_empty()).then_some(revs)
        }),
        _ => None,
    }
}
