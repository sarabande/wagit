//! The tag popup's rows that hand a tag back rather than running: `r`
//! release, whose question `App` decides on, and (with it) the write half
//! that follows the answer.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    if tag == crate::tag_actions::DELETE {
        return delete(app, answers);
    }
    if tag == crate::tag_actions::PRUNE {
        app.modal = None;
        let Some(remote) = answers.into_iter().next().filter(|name| !name.is_empty()) else {
            return Ok(());
        };
        return app.begin_tag_prune(remote);
    }
    if tag != crate::tag_actions::RELEASE {
        return super::unhandled("tag", tag);
    }
    let Some(Modal::Tag(t)) = app.modal.as_ref() else {
        return Ok(());
    };
    // Read before closing: `magit-tag-release` passes the popup's own
    // arguments to `git tag`, and `-f` is the one of the five wagit runs.
    let force = t.options().contains("-f");
    let plan = crate::tag_actions::release_plan(app.service.as_ref());
    app.modal = None;
    match plan {
        wagit_domain::tag::Plan::Ready { tag } => app.create_release_tag(&tag, force),
        wagit_domain::tag::Plan::Ask { prompt, initial: _ } => {
            app.modal = Some(Modal::prompt(
                app.service.as_ref(),
                crate::tag_actions::RELEASE_STEPS,
                crate::dispatch_actions::CREATE_RELEASE_TAG,
                crate::modal::PromptCtx::TagRelease { force, prompt },
            ));
            Ok(())
        }
    }
}

/// `k`, `magit-tag-delete`, whose two branches differ in whether anything
/// is asked (magit-tag.el:84):
///
/// ```elisp
/// (if-let ((tags (magit-region-values 'tag)))
///     (magit-confirm t nil "Delete %d tags" nil tags)
///   (magit-read-tag "Delete tag"))
/// ```
///
/// So a region confirms once and names what it covers, and a single tag -
/// which is the read's own answer - goes straight through. The body is one
/// `git tag -d TAGS` either way; magit passes the list it got.
///
/// There is no one-tag-from-a-region case: `Outline::region` refuses a
/// one-row region, so such a press arrives here with the read's answer
/// instead. magit's own reader passes no MULTIPLE here and *would* accept
/// one, confirming with a prompt its `action` of `t` renders as a bare
/// `T?` - a wart wagit's model cannot reach.
fn delete(app: &mut App, answers: Vec<String>) -> Result<(), GitError> {
    let region = match app.modal.as_ref() {
        Some(Modal::Tag(t)) => t.ctx.region.clone(),
        _ => Vec::new(),
    };
    app.modal = None;
    if region.is_empty() {
        let Some(name) = answers.into_iter().next().filter(|n| !n.is_empty()) else {
            return Ok(());
        };
        app.service.delete_tags(&[name])?;
        return app.refresh();
    }
    let prompt = format!(
        "{}\n\nDelete {} tags? (y or n)",
        region.join("\n"),
        region.len()
    );
    app.modal = Some(Modal::confirm(
        prompt,
        crate::modal::PendingAction::DeleteTags { names: region },
    ));
    Ok(())
}
