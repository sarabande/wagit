//! `A h`/`A d`/`A n`/`A s` - the cherry-pick popup's cherry-move rows.
//!
//! They hand back rather than running from the popup because each has to
//! read something first, and two of them because what they read *next*
//! depends on the answer already given: harvest asks which branch to take
//! the cherry off only when more than one holds it.
//!
//! The sequence itself is `wagit_domain::cherry`; what lives here is
//! magit's `read-args` - which reader each row uses, and the guard it puts
//! between the reads and the work.

use super::App;
use crate::modal::Modal;
use wagit_domain::GitError;
use wagit_domain::cherry::{Direction, Move};
use wagit_domain::service::CherryPickOptions;

/// The popup's arguments, read while it is still open. `magit--cherry-move`
/// passes them straight through to its `magit--cherry-pick`, so unlike the
/// squash row these rows do honour the switches.
#[derive(Clone, Default, Debug)]
pub(crate) struct Args {
    edit: bool,
    ff: bool,
    reference: bool,
    mainline: Option<String>,
    strategy: Option<String>,
}

impl Args {
    /// A one-element slice: the cherry-move rows read a single commit, and
    /// `magit--cherry-move-read-args`' own region branch is #129's sibling
    /// rather than part of it - those rows carry reachability guards this
    /// does not.
    fn options<'a>(&'a self, commits: &'a [&'a str]) -> CherryPickOptions<'a> {
        CherryPickOptions {
            commits,
            // `magit--cherry-move` passes the popup's args through to its
            // `magit--cherry-pick`, `-e` included.
            edit: self.edit,
            ff: self.ff,
            reference: self.reference,
            // `magit--cherry-move` never applies without committing: the
            // commit has to exist on `dst` before `src` can be walked back
            // off it.
            no_commit: false,
            mainline: self.mainline.as_deref(),
            strategy: self.strategy.as_deref(),
        }
    }
}

fn args_of(app: &App) -> Args {
    let Some(Modal::CherryPick(t)) = app.modal.as_ref() else {
        debug_assert!(false, "the cherry-pick popup dispatched without being open");
        return Args::default();
    };
    let options = t.options();
    Args {
        edit: options.contains("-e"),
        ff: options.contains("-F"),
        reference: options.contains("-x"),
        mainline: options.value("-m").map(str::to_string),
        strategy: options.value("=s").map(str::to_string),
    }
}

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    use crate::sequence_actions::{DONATE, HARVEST, SPINOFF, SPINOUT};

    let args = args_of(app);
    app.modal = None;
    let mut answers = answers.into_iter();
    let Some(commit) = answers.next().filter(|commit| !commit.is_empty()) else {
        return Ok(());
    };

    if tag == HARVEST {
        // `dst` is where we already are, which is also what the guard
        // resolves - so it is read once, here.
        let dst = wagit_domain::cherry::guard(
            app.service.as_ref(),
            &commit,
            "harvest",
            Direction::Toward,
            false,
        )?;
        let branches = wagit_domain::cherry::containing(app.service.as_ref(), &commit);
        if branches.len() > 1 {
            let modal = Modal::prompt_over(
                app.service.as_ref(),
                crate::sequence_actions::HARVEST_BRANCH_STEPS,
                crate::dispatch_actions::HARVEST_BRANCH,
                branches,
                crate::modal::PromptCtx::Cherry { commit, dst, args },
            );
            app.modal = Some(modal);
            return Ok(());
        }
        // 0 branches is magit's nil SRC: nothing holds the commit, so
        // there is nothing to take it off and the row is a plain
        // cherry-pick.
        let src = branches.into_iter().next();
        return harvest(app, &commit, src.as_deref(), &dst, &args);
    }

    // The three "away" rows. All move the commit off the branch the guard
    // resolves, and differ only in what they move it *onto*.
    let verb = match tag {
        DONATE => "donate",
        SPINOUT => "spinout",
        SPINOFF => "spinoff",
        // Every other arm of `dispatch_from_modal` routes an unmatched tag
        // here rather than letting it land on whichever handler is written
        // last. Not reachable today - this popup emits tags 1-4 and revert
        // emits none - but this repo has already run the wrong handler for
        // a build once, when `b l`'s tags collided with the spin rows'.
        _ => return super::unhandled("cherry-pick", tag),
    };
    let src = wagit_domain::cherry::guard(
        app.service.as_ref(),
        &commit,
        verb,
        Direction::Away,
        // Only donate takes ALLOW-DETACHED: it is the one row that does not
        // need a branch to move the commit off.
        tag == DONATE,
    )?;

    let (dst, start_point) = if tag == DONATE {
        let Some(dst) = answers.next().filter(|dst| !dst.is_empty()) else {
            return Ok(());
        };
        (dst, None)
    } else {
        // `magit-branch-read-args` reads the starting point first.
        let (Some(start), Some(name)) = (answers.next(), answers.next()) else {
            return Ok(());
        };
        if name.is_empty() {
            return Ok(());
        }
        (name, Some(start))
    };

    wagit_domain::cherry::cherry_move(
        app.service.as_ref(),
        &Move {
            src: Some(&src),
            dst: &dst,
            start_point: start_point.as_deref(),
            checkout_dst: tag == SPINOFF,
        },
        &args.options(&[commit.as_str()]),
    )?;
    app.refresh()
}

/// Harvest's own argument set: `dst` is the branch we are standing on, so
/// there is no checkout up front - `checkout_dst` here means "come back
/// here afterwards", once `src` has been rewritten.
fn harvest(
    app: &mut App,
    commit: &str,
    src: Option<&str>,
    dst: &str,
    args: &Args,
) -> Result<(), GitError> {
    wagit_domain::cherry::cherry_move(
        app.service.as_ref(),
        &Move {
            src,
            dst,
            start_point: None,
            checkout_dst: true,
        },
        &args.options(&[commit]),
    )?;
    app.refresh()
}

/// The answer to `A h`'s conditional second question, once given.
pub(super) fn harvest_branch(app: &mut App, answers: Vec<String>) -> Result<(), GitError> {
    let ctx = app.take_prompt_ctx();
    app.modal = None;
    let crate::modal::PromptCtx::Cherry { commit, dst, args } = ctx else {
        return Ok(());
    };
    let Some(branch) = answers.into_iter().next().filter(|b| !b.is_empty()) else {
        return Ok(());
    };
    harvest(app, &commit, Some(&branch), &dst, &args)
}
