//! `Modal::Prompt`/`Modal::Confirm` are shared infrastructure - a bare
//! prompt or confirmation with nothing of its own behind it - reused by
//! several unrelated commands (`I`, `x`, `R`, branch `u`'s "set" half,
//! `W s`, and the confirmations `I`/`y r`/`o k --force` open). The variant
//! alone never says which command is answering, only the tag does, so
//! this is one flat table keyed by tag rather than a per-popup handler.

use super::App;
use crate::modal::{Modal, PromptCtx};
use wagit_domain::GitError;

pub(super) fn dispatch(app: &mut App, tag: u8, answers: Vec<String>) -> Result<(), GitError> {
    use crate::dispatch_actions::{
        CHECKOUT_START_POINT, CONFIRM_INIT, CONFIRM_REMOVE_MODULE, CREATE_RELEASE_TAG,
        DIFF_DWIM_RANGE, NAME_OLD_DEFAULT, OPEN_CHERRY, OPEN_INIT, PRUNE_REFSPECS_ABORT,
        PRUNE_REFSPECS_CONFIRMED, PRUNE_REFSPECS_DEFAULT, PRUNE_REFSPECS_REMOVE,
        PRUNE_TAGS_LOCAL_NO, PRUNE_TAGS_LOCAL_YES, PRUNE_TAGS_REMOTE_NO, PRUNE_TAGS_REMOTE_YES,
        RENAME_FILE, REPLACE_DEFAULT_UPSTREAM, RESET_QUICKLY, SAVE_PATCH, SET_FILE_FILTER,
        SET_UPSTREAM,
    };

    // `A h`'s conditional second read - which branch to take the cherry
    // off, asked only when more than one holds it.
    if tag == crate::dispatch_actions::HARVEST_BRANCH {
        return super::sequence::harvest_branch(app, answers);
    }

    // `magit-rebase-interactive-assert`'s answers. All three come back
    // here because they are `Modal::Confirm`/`Modal::Prompt` answers, and
    // this is where that modal's tags are read.
    if tag == crate::dispatch_actions::REBASE_ASSERTED {
        return super::rebase::asserted(app);
    }
    if tag == crate::dispatch_actions::REBASE_SELECT_OTHER {
        return super::rebase::select_other(app);
    }
    if tag == crate::dispatch_actions::REBASE_QUIT {
        return super::rebase::quit(app);
    }
    // `r r`'s own, which has no ladder behind it.
    if tag == crate::dispatch_actions::REBASE_CONTINUE_ASSERTED {
        return super::rebase::continue_asserted(app);
    }

    // `magit-diff-dwim`'s `_` arm, once the range it asked for is given.
    if tag == DIFF_DWIM_RANGE {
        let args = match app.take_prompt_ctx() {
            PromptCtx::DwimArgs(args) => args,
            // A mismatch means the tag and the payload were set
            // inconsistently where the prompt was opened - `unhandled`'s
            // failure one level down, and as silent in release as that one
            // would be without its assert. `DiffArgs::default()` is *not*
            // the popup's arguments (it carries `stat: true`), so the
            // buffer would open with switches nobody chose rather than
            // failing.
            other => {
                debug_assert!(false, "DIFF_DWIM_RANGE opened with {other:?}");
                Default::default()
            }
        };
        app.modal = None;
        let Some(spec) = answers.into_iter().next().filter(|s| !s.is_empty()) else {
            return Ok(());
        };
        let query = app.range_query(&spec)?;
        return app.open_diff_buffer_with(query, args);
    }

    // `d w` under a prefix argument, once the revision is given.
    // `magit-diff-working-tree` is `(magit-diff-setup-buffer (or rev
    // "HEAD") nil args files 'committed)` - the same call a bare revision
    // typed at `d r` reaches, which is why `DiffQuery::Worktree` already
    // carried a `rev` (#115) and this adds no variant.
    if tag == crate::dispatch_actions::DIFF_WORKTREE_REV {
        let args = match app.take_prompt_ctx() {
            PromptCtx::WorktreeArgs(args) => args,
            // As above.
            other => {
                debug_assert!(false, "DIFF_WORKTREE_REV opened with {other:?}");
                Default::default()
            }
        };
        app.modal = None;
        // An empty answer is `(or rev "HEAD")` - the row's own default,
        // not a refusal. `Match::NonEmpty` means the editor will not
        // submit one, so this is the unreachable-by-UI half stated rather
        // than a branch with a route to it.
        let rev = answers.into_iter().next().filter(|s| !s.is_empty());
        let query = crate::diff_buffer::DiffQuery::Worktree { rev };
        let args = app.command_args(&query, args);
        return app.open_diff_buffer_with(query, args);
    }

    // `C s`'s depth, once it is given (#155). magit's `read-number`
    // re-prompts until the answer is a number; wagit passes the text
    // through and lets git complain, which is #20's recorded call.
    if tag == crate::dispatch_actions::CLONE_DEPTH {
        let ctx = app.take_prompt_ctx();
        app.modal = None;
        let PromptCtx::CloneDepth {
            repository,
            directory,
            mut args,
        } = ctx
        else {
            debug_assert!(false, "CLONE_DEPTH opened with the wrong payload");
            return Ok(());
        };
        // **The text, not a parse.** magit's `read-number` re-prompts until
        // the answer is a number; wagit's value reads pass text through and
        // let git complain (#20). Parsing and falling back to 1 would make
        // `abc` clone depth 1 and report success - a silent wrong result
        // where git would have refused. An *empty* answer is magit's own
        // default, the else-branch of the `if` that asked.
        let depth = answers
            .first()
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty())
            .unwrap_or_else(|| "1".to_string());
        args.kind = wagit_domain::types::CloneKind::Shallow { depth };
        return super::clone::run(app, repository, directory, args);
    }

    // `o k`'s gitdir question (#155). The *name* is the answer, because
    // `submodule foreach` cannot be asked again once the module is gone -
    // which it already is by the time this is answered.
    if tag == crate::dispatch_actions::TRASH_MODULE_GITDIR {
        app.modal = None;
        let Some(name) = answers.first() else {
            return Ok(());
        };
        app.service.trash_module_gitdir(name)?;
        return app.refresh();
    }

    // `! m`'s file, once chosen (#155). `git mergetool` prompts on the
    // terminal even with `--gui`, and the configured tool may itself be
    // terminal-based - so this goes out through the editor slot, which is
    // the shape the row had before the settings group split it in two.
    if tag == crate::dispatch_actions::MERGETOOL_FILE {
        let tool = match app.take_prompt_ctx() {
            PromptCtx::MergetoolTool(tool) => tool,
            other => {
                debug_assert!(false, "MERGETOOL_FILE opened with {other:?}");
                None
            }
        };
        app.modal = None;
        let Some(file) = answers.into_iter().next().filter(|f| !f.is_empty()) else {
            return Ok(());
        };
        let job: crate::transient::Job<dyn wagit_domain::service::GitService, GitError> =
            Box::new(move |service| service.mergetool(&file, tool.as_deref()));
        app.start_job("Mergetool", job, true);
        return Ok(());
    }

    // `magit-update-default-branch`'s two reading branches. Both hand the
    // remote and the new name to the prompt they open, as its `Ctx`.
    if tag == REPLACE_DEFAULT_UPSTREAM || tag == NAME_OLD_DEFAULT {
        let ctx = app.take_prompt_ctx();
        app.modal = None;
        let PromptCtx::DefaultBranch { remote, newname } = ctx else {
            return Ok(());
        };
        app.modal = None;
        let Some(oldname) = answers.first().filter(|name| !name.is_empty()) else {
            return Ok(());
        };
        // The unchanged-name branch writes straight through: magit asks
        // *which* name to replace, not whether to proceed, so there is no
        // second question to put in front of it.
        if tag == REPLACE_DEFAULT_UPSTREAM {
            return wagit_domain::default_branch::set(
                app.service.as_ref(),
                &remote,
                &newname,
                oldname,
            );
        }
        super::default_branch::confirm(app, remote, newname, oldname.clone());
        return Ok(());
    }

    // The reading half of `magit-diff-toggle-file-filter`. An empty
    // answer leaves the buffer unfiltered, as an empty transient
    // argument unsets it.
    if tag == SET_FILE_FILTER {
        app.modal = None;
        let Some(diff) = app.diff.as_ref() else {
            return Ok(());
        };
        let paths = answers
            .first()
            .map(|line| wagit_domain::crm::split(line))
            .unwrap_or_default();
        let query = diff.query.clone();
        let mut args = diff.args.clone();
        args.paths = paths;
        return app.open_diff_buffer_with(query, args);
    }

    if tag == OPEN_CHERRY {
        app.modal = None;
        let (Some(head), Some(upstream)) = (answers.first(), answers.get(1)) else {
            return Ok(());
        };
        if head.is_empty() || upstream.is_empty() {
            return Ok(());
        }
        return app.open_cherry_buffer(head, upstream);
    }

    if tag == OPEN_INIT {
        app.modal = None;
        let Some(directory) = answers.first().filter(|d| !d.is_empty()).cloned() else {
            return Ok(());
        };
        return app.init_repository(directory);
    }

    if tag == RESET_QUICKLY {
        // `(magit-reset-internal (if hard "--hard" "--mixed") commit)` -
        // magit-reset.el:109, with `hard` the prefix argument the row was
        // invoked with (#123).
        let hard = matches!(
            app.take_prompt_ctx(),
            PromptCtx::ResetQuickly { hard: true }
        );
        app.modal = None;
        let Some(target) = answers.first().filter(|t| !t.is_empty()).cloned() else {
            return Ok(());
        };
        if hard {
            wagit_domain::reset::hard(app.service.as_ref(), &target)?;
        } else {
            wagit_domain::reset::mixed(app.service.as_ref(), &target)?;
        }
        return app.refresh();
    }

    // `M P`'s answers - the all-stale prompt's three, and the ordinary
    // case's confirmation.
    if matches!(
        tag,
        PRUNE_REFSPECS_DEFAULT
            | PRUNE_REFSPECS_REMOVE
            | PRUNE_REFSPECS_ABORT
            | PRUNE_REFSPECS_CONFIRMED
    ) {
        return app.finish_prune_refspecs(tag);
    }

    // `t p`'s two questions. `n` is an *answer* here rather than a cancel,
    // because `magit-tag-prune` confirms each half with `'noabort`:
    // declining the local deletion still asks about the remote one, and
    // declining both is a command that ran and did nothing.
    if tag == PRUNE_TAGS_LOCAL_YES || tag == PRUNE_TAGS_LOCAL_NO {
        if tag == PRUNE_TAGS_LOCAL_NO {
            if let Some((_, plan)) = app.pending_tag_prune.as_mut() {
                plan.local_only.clear();
            }
        }
        app.ask_tag_prune_remote();
        // Nothing left to ask means nothing left to do but the writes.
        if app.modal.is_none() {
            return app.run_tag_prune();
        }
        return Ok(());
    }
    if tag == PRUNE_TAGS_REMOTE_YES || tag == PRUNE_TAGS_REMOTE_NO {
        if tag == PRUNE_TAGS_REMOTE_NO {
            if let Some((_, plan)) = app.pending_tag_prune.as_mut() {
                plan.remote_only.clear();
            }
        }
        return app.run_tag_prune();
    }

    // `t r`'s prompt answered. The popup's `-f` travelled on the modal;
    // the name is whatever was typed, since
    // `read-string` takes anything.
    if tag == CREATE_RELEASE_TAG {
        // A ctx that is not this row's leaves `-f` off rather than
        // bailing, which is what the `bool` cell it replaced did too:
        // `std::mem::take` on an absent flag is `false`.
        let force = match app.take_prompt_ctx() {
            PromptCtx::TagRelease { force, .. } => force,
            _ => false,
        };
        app.modal = None;
        let Some(name) = answers.first().filter(|name| !name.is_empty()) else {
            return Ok(());
        };
        let name = name.clone();
        return app.create_release_tag(&name, force);
    }

    if tag == RENAME_FILE {
        let ctx = app.take_prompt_ctx();
        app.modal = None;
        let (PromptCtx::Rename(from), Some(to)) = (ctx, answers.first().cloned()) else {
            return Ok(());
        };
        if to.is_empty() {
            return Ok(());
        }
        app.service.rename_file(&from, &to)?;
        return app.refresh();
    }

    // `b l`'s starting point answered, for a name that named no branch.
    // The name itself travelled on the modal.
    if tag == CHECKOUT_START_POINT {
        let ctx = app.take_prompt_ctx();
        app.modal = None;
        let (PromptCtx::NewBranch(branch), Some(start_point)) =
            (ctx, answers.into_iter().next().filter(|s| !s.is_empty()))
        else {
            return Ok(());
        };
        wagit_domain::branch::checkout_new(app.service.as_ref(), &branch, &start_point)?;
        return app.refresh();
    }

    // `u`'s "set" half answered: which popup to reopen afterwards (`b`
    // itself, or `C`'s sub-popup) rides on the modal.
    if tag == SET_UPSTREAM {
        let ctx = app.take_prompt_ctx();
        app.modal = None;
        let (
            PromptCtx::Upstream {
                branch,
                is_configure,
            },
            Some(upstream),
        ) = (ctx, answers.into_iter().next().filter(|u| !u.is_empty()))
        else {
            return Ok(());
        };
        // Reopen the origin popup *before* the fallible write, not after -
        // every other row in it leaves the popup exactly as it was on a
        // failed git command, matching real Magit's own
        // `magit-call-git`-backed writes never closing the transient.
        app.modal = Some(if is_configure {
            Modal::branch_configure_transient(branch.clone())
        } else {
            // A rebuild from the checked-out branch alone: the region is
            // spent, the row that read it having run.
            Modal::branch_transient(crate::branch_actions::Current::on(&branch), &branch)
        });
        wagit_domain::branch::set_upstream(app.service.as_ref(), &branch, Some(&upstream))?;
        return app.refresh();
    }

    // `b k`'s set question answered - the *second* question follows, so
    // this routes on rather than running anything.
    if tag == crate::dispatch_actions::DELETE_BRANCHES {
        app.modal = None;
        return super::branch::delete_unmerged_check(app, answers);
    }

    if tag == SAVE_PATCH {
        app.modal = None;
        let Some(file) = answers.first().filter(|f| !f.is_empty()).cloned() else {
            return Ok(());
        };
        let Some(source) = app.patch_source() else {
            return Ok(());
        };
        let context = app.diff.as_ref().map(|d| d.args.context).unwrap_or(3);
        return app.service.write_patch(&source, context, &file);
    }

    if tag == CONFIRM_INIT {
        app.modal = None;
        let Some(directory) = answers.first().cloned() else {
            return Ok(());
        };
        app.service.init_repository(&directory)?;
        app.pending_reopen = Some(std::path::PathBuf::from(directory));
        return Ok(());
    }

    // `j`'s revision, in the log family. The buffer it acts in is decided
    // here rather than carried on the prompt: `self.active` cannot change
    // while a modal is open, and magit likewise resolves its `cond` after
    // the `interactive` spec has read.
    if tag == crate::dispatch_actions::JUMP_TO_REVISION {
        app.modal = None;
        let Some(rev) = answers.first().filter(|rev| !rev.is_empty()) else {
            return Ok(());
        };
        return app.jump_to_revision(&rev.clone());
    }

    // `r`'s own answer, from the refs-buffer verbosity prompt.
    if let Some(counts) = crate::show_refs_actions::count_for(tag) {
        app.modal = None;
        return app.set_ref_counts(counts);
    }

    if tag == CONFIRM_REMOVE_MODULE {
        app.modal = None;
        let Some(module) = answers.first().cloned() else {
            return Ok(());
        };
        // The confirmation only ever appears with `--force` on.
        let args = wagit_domain::types::SubmoduleArgs {
            force: true,
            ..Default::default()
        };
        let trash = answers.get(1).is_some_and(|t| t == "true");
        return app.remove_submodule(&module, &args, true, trash);
    }

    super::unhandled("prompt_confirm", tag)
}
