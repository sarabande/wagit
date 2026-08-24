//! `y`, `magit-show-refs`. Every row hands a tag back: what they produce is
//! the refs buffer, which is the session's to build. `r`'s own answer
//! comes back through `Modal::Confirm`, so it is handled in
//! `prompt_confirm`, not here.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: &[String]) -> Result<(), GitError> {
    // `r` asks before it acts: magit's `magit-read-char-case`, three
    // answers and no default. The popup closes first, as the suffix is
    // `:transient nil`.
    if tag == crate::show_refs_actions::SET_COUNTS {
        use crate::show_refs_actions::{COUNTS_ALL, COUNTS_BRANCHES, COUNTS_OFF};
        app.modal = Some(Modal::choose_tagged(
            "Show commit counts for [a]ll refs, [b]ranches only, [n]othing".to_string(),
            vec![('a', COUNTS_ALL), ('b', COUNTS_BRANCHES), ('n', COUNTS_OFF)],
        ));
        return Ok(());
    }

    // The refs rows are reads too, and differ only in which ref everything
    // is compared against - magit's three commands are one
    // `magit-refs-setup-buffer` call with three focus refs.
    use crate::show_refs_actions::{REFS_CURRENT, REFS_HEAD, REFS_OTHER};
    let Some(Modal::ShowRefs(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    // Read before closing: the switches *are* the buffer's arguments, so
    // they have to survive the popup.
    let args = crate::show_refs_actions::args_from(t.options());
    app.modal = None;
    let focus = match tag {
        REFS_HEAD => "HEAD".to_string(),
        // Magit's `magit-show-refs-current` is
        // `(magit-get-current-branch)`, which is nil on a detached HEAD -
        // and `magit-refs-setup-buffer` then falls back to HEAD, which is
        // what `branch.name` already reads as.
        REFS_CURRENT => app.snapshot.branch.name.clone(),
        REFS_OTHER => match answers.first() {
            Some(name) if !name.is_empty() => name.clone(),
            _ => return Ok(()),
        },
        _ => return super::unhandled("show-refs", tag),
    };
    app.open_refs_buffer(focus, args)
}
