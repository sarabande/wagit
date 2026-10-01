//! The stash popup's two handing-back rows: Drop, whose index becomes a
//! confirmation prompt, and Show, whose result is a buffer.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8) -> Result<(), GitError> {
    let Some(Modal::Stash(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    // Before the target is resolved, because this row has none:
    // `magit-stash-list` lists them all, and requiring a stash at point
    // would make `z l` do nothing in a repository whose cursor is
    // anywhere else - including one with no stashes at all, the case you
    // are most likely to be checking.
    if tag == crate::stash_actions::LIST_STASHES {
        app.modal = None;
        return app.open_stashes_buffer();
    }
    // `(magit-region-values 'stash)`, which only Drop reads - resolved when
    // the popup opened, as its `target` was.
    let region = t.ctx.region.clone();
    let Some(index) = t.ctx.target else {
        return Ok(());
    };
    match tag {
        // `magit-stash-drop`'s two branches (magit-stash.el:374): a region
        // confirms once and names what it covers, and a single stash - which
        // in magit is `magit-read-stash`'s answer and here is the row at
        // point - takes wagit's own stand-in for that read.
        //
        // **Newest first.** magit's body loops over `(nreverse values)`,
        // and it has to: a stash is named by its position, so dropping
        // `stash@{0}` renumbers everything above it.
        //
        // The identical wart `dispatch/tag.rs`'s own delete handler
        // records: `(magit-region-values 'stash)` passes no MULTIPLE
        // either, so a mark planted and never moved is a valid one-item
        // region there and confirms a drop of "1" stash - where wagit's
        // shared `Outline::region` (#125) treats any one-row span as no
        // region at all and falls to the stash at point, asking nothing.
        // A model wagit's outline cannot reach without per-caller MULTIPLE
        // awareness, which no other region reader here has either.
        crate::stash_actions::CONFIRM_DROP if !region.is_empty() => {
            let named: Vec<String> = region.iter().map(|i| format!("stash@{{{i}}}")).collect();
            let prompt = format!(
                "{}\n\nDrop {} stashes? (y or n)",
                named.join("\n"),
                region.len()
            );
            let mut indices = region;
            indices.reverse();
            app.modal = Some(Modal::confirm(
                prompt,
                crate::modal::PendingAction::DropStashes { indices },
            ));
            Ok(())
        }
        crate::stash_actions::CONFIRM_DROP => {
            app.modal = Some(Modal::confirm(
                format!("Drop stash@{{{index}}}? (y or n)"),
                crate::modal::PendingAction::DropStash { index },
            ));
            Ok(())
        }
        // The same `DiffQuery` `RET` on a stash row builds, so `v` and
        // `RET` cannot drift into two notions of what a stash shows.
        crate::stash_actions::SHOW_STASH => {
            app.modal = None;
            app.open_diff_buffer(crate::diff_buffer::DiffQuery::Stash(index))
        }
        _ => super::unhandled("stash", tag),
    }
}
