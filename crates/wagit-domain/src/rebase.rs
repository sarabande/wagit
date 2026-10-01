//! `magit-rebase-interactive-1`, which is `r i`/`r m`/`r w`/`r k` with
//! four different arguments - the preamble every one of them shares, and
//! the todo rewriting three of them need.
//!
//! ```elisp
//! (cond ((not commit))
//!       ((not (magit-rev-ancestor-p commit "HEAD"))
//!        (user-error "%s isn't an ancestor of HEAD" commit))
//!       ((not (magit-commit-parents commit))
//!        (setq args (cons "--root" args)))
//!       ((not exact)
//!        (setq commit (concat commit "^"))))
//! ```
//!
//! `exact` is `(not magit-rebase-interactive-include-selected)` on `i`
//! alone and nil everywhere else; that variable defaults to `t`, so all
//! four rows take the `commit^` arm and there is nothing here for it to
//! decide. It is left out rather than modelled as a parameter no caller
//! could pass anything but `false` to.
//!
//! Three of the rows do not hand the todo to the user, they *rewrite* it:
//! magit points `GIT_SEQUENCE_EDITOR` at a perl one-liner that turns the
//! target's `pick` into `edit`, `reword` or `noop`. [`rewrite_todo`] is
//! that one-liner as a pure function, so the rewriting is testable without
//! a rebase, a subprocess or perl.

use crate::GitError;
use crate::service::{RebaseOps, RebaseOptions, RefsOps, StatusOps};

/// What one of the rewriting rows turns the target commit's line into -
/// `magit-rebase--perl-editor`'s `action`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TodoAction {
    /// `r m`: stop with the commit checked out, so it can be amended.
    Edit,
    /// `r w`: stop only for its message, which git then opens an editor on.
    Reword,
    /// `r k`: drop it. Magit writes `noop` and comments the original line
    /// out beneath, rather than deleting it - the todo keeps saying what
    /// was there.
    Remove,
}

impl TodoAction {
    /// The word this action is named by where it has to survive leaving
    /// the process: wagit points `GIT_SEQUENCE_EDITOR` at its own binary,
    /// so the row's choice reaches the rewriter as one argument on a
    /// command line and has to be read back from it.
    pub fn name(self) -> &'static str {
        match self {
            TodoAction::Edit => "edit",
            TodoAction::Reword => "reword",
            TodoAction::Remove => "remove",
        }
    }

    /// The inverse, for the binary reading that command line back.
    pub fn from_name(name: &str) -> Option<Self> {
        [TodoAction::Edit, TodoAction::Reword, TodoAction::Remove]
            .into_iter()
            .find(|action| action.name() == name)
    }

    /// The replacement for the matched line's `pick` keyword. `Remove`'s
    /// carries the newline that pushes the original line down, exactly as
    /// magit's `"noop\n# pick"` does.
    fn replacement(self) -> &'static str {
        match self {
            TodoAction::Edit => "edit",
            TodoAction::Reword => "reword",
            TodoAction::Remove => "noop\n# pick",
        }
    }
}

/// Where the rebase is told to start replaying from.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Base {
    /// The commit has no parents, so there is nothing to name: magit
    /// prepends `--root` to the arguments and passes no commit at all.
    Root,
    /// `<commit>^` - the parent, so the commit itself is the first one
    /// replayed and therefore the first one the todo lists.
    Since(String),
}

/// The `cond` above. `is_ancestor` is `magit-rev-ancestor-p` against
/// `HEAD` and `has_parents` is `magit-commit-parents` reduced to the
/// predicate the `cond` actually tests - both resolved by the caller,
/// which is what keeps this a pure function of the two facts.
pub fn base(commit: &str, is_ancestor: bool, has_parents: bool) -> Result<Base, GitError> {
    if !is_ancestor {
        // Magit's own wording, raised as a `user-error` before git runs.
        return Err(GitError::Refused(format!(
            "{commit} isn't an ancestor of HEAD"
        )));
    }
    if !has_parents {
        return Ok(Base::Root);
    }
    Ok(Base::Since(format!("{commit}^")))
}

/// `magit-published-branches`' default value - **not** `origin/main`,
/// which is worth knowing because it means the published-commits question
/// is dormant on any repository whose trunk is called something else.
///
/// A `defcustom` in magit, so [`questions`] takes the list rather than
/// reading this: what counts as published is a value, and wagit having
/// nowhere to configure it yet is the caller's problem, not the use
/// case's.
pub const PUBLISHED_BRANCHES: &[&str] = &["origin/master"];

/// What `magit-rebase-interactive-assert` would ask, resolved before
/// anything is asked - the session puts the questions on screen, since a
/// worker has no screen to put them on.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Questions {
    /// The published branches the commit has already reached. Non-empty
    /// means `magit-confirm` fires; the names are what it lists.
    pub published: Vec<String>,
    /// A merge commit inside the range about to be replayed.
    pub merge_in_range: bool,
}

/// `magit-rebase-interactive-assert`, minus the asking.
///
/// ```elisp
/// (when (and branches
///            (or (not delay-edit-confirm)
///                (not (all (##magit-rev-equal % commit) branches))))
///   (magit-confirm 'rebase-published ...))
/// (if (and (magit-git-lines "rev-list" "--merges" (concat since "..HEAD"))
///          (not rebase-merges))
///     (magit-read-char-case "Proceed despite merge in rebase range?  " ...))
/// ```
///
/// `delay_edit_confirm` is magit's argument of the same name, `t` for
/// `i`/`m` and nil for `w`/`k`. Its point is in magit's own comment: you
/// may have stopped at a published commit only to add new commits *after*
/// it, which modifies nothing that was published - so where every
/// publishing branch is level with the commit, the question is skipped.
/// `w` and `k` rewrite the commit itself, so they ask regardless.
pub fn questions<S: RefsOps + ?Sized>(
    service: &S,
    commit: &str,
    base: &Base,
    published: &[&str],
    delay_edit_confirm: bool,
    rebase_merges: bool,
) -> Questions {
    let reached = publishing_branches(service, commit, published);
    let delayed = delay_edit_confirm
        && reached
            .iter()
            .all(|branch| service.rev_equal(branch, commit));
    // `magit-rebase--target-commit` reads the range's near end back off
    // `since`: `<commit>^` means the commit itself was selected, and
    // `--root` means `since` *is* the commit. `Base` carries the same two
    // cases without a string to strip.
    let since = match base {
        Base::Root => commit,
        Base::Since(rev) => rev,
    };
    Questions {
        published: if delayed { Vec::new() } else { reached },
        merge_in_range: !rebase_merges && service.merges_since(since),
    }
}

/// `magit-list-publishing-branches`, which is
/// `(seq-filter (##magit-rev-ancestor-p (or rev "HEAD") %) magit-published-branches)`
/// - those of `published` the commit has already reached.
///
/// Shared by [`questions`] (the `rebase-published` question the four rows
/// ask) and [`continue_checks`] (the `amend-published` one `r r` asks),
/// because magit calls the same function from both.
fn publishing_branches<S: RefsOps + ?Sized>(
    service: &S,
    commit: &str,
    published: &[&str],
) -> Vec<String> {
    published
        .iter()
        .filter(|branch| service.is_ancestor(commit, branch))
        .map(|branch| branch.to_string())
        .collect()
}

/// `magit-rebase-continue`'s preamble, resolved before anything is asked.
///
/// ```elisp
/// (cond
///   ((not (magit-rebase-in-progress-p)) (user-error "No rebase in progress"))
///   ((magit-anything-unstaged-p t)
///    (user-error "Cannot continue rebase with unstaged changes"))
///   (t
///    (when (and (magit-anything-staged-p)
///               (file-exists-p (expand-file-name "rebase-merge" dir))
///               (not (member (magit-toplevel) magit--rebase-public-edit-confirmed)))
///      (magit-commit-amend-assert
///       (magit-file-line (expand-file-name "rebase-merge/orig-head" dir))))
///    …))
/// ```
///
/// The first arm has no field: the `r` row is offered only while a rebase
/// is in progress, so wagit refuses it by not showing it.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ContinueChecks {
    /// A refusal, not a question - magit raises `user-error` here.
    pub unstaged: bool,
    /// `magit-commit-amend-assert`'s branches. Non-empty means it asks;
    /// every one of the three guards in front of it empties this instead.
    pub amend_published: Vec<String>,
}

/// [`ContinueChecks`], read through the port.
///
/// `already_confirmed` is `(member (magit-toplevel)
/// magit--rebase-public-edit-confirmed)`. Magit keys a *list* by worktree
/// because one Emacs session spans repositories; a wagit session is one
/// repository, so the same fact is one flag. It is not persisted there
/// either - a `defvar` that resets with the session.
///
/// **Magit asks the two questions with different submodule handling** and
/// wagit collapses that: `(magit-anything-unstaged-p t)` passes
/// IGNORE-SUBMODULES where `(magit-anything-staged-p)` does not, so a
/// dirty submodule and nothing else means magit continues but still asks.
/// Both answers here come from one `status()` - the same read
/// `PatchOps::anything_unstaged` already uses for this predicate, so the
/// two spellings cannot drift apart, which is worth more than reproducing
/// a distinction that only shows on a dirty submodule.
pub fn continue_checks<S: RefsOps + StatusOps + RebaseOps + ?Sized>(
    service: &S,
    published: &[&str],
    already_confirmed: bool,
) -> Result<ContinueChecks, GitError> {
    let (_, _, unstaged, staged) = service.status()?;
    // Short-circuits in magit's own order: the refusal wins, and each of
    // the three `and` clauses in front of the assert can end it.
    let amend_published = if unstaged.is_empty() && !staged.is_empty() && !already_confirmed {
        service
            .rebase_merge_orig_head()
            .map(|commit| publishing_branches(service, &commit, published))
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    Ok(ContinueChecks {
        unstaged: !unstaged.is_empty(),
        amend_published,
    })
}

/// The `cond`'s two facts, read through the port. Separate from
/// [`interactive`] because the assert needs the base *before* anything
/// runs: which range it asks about is `<commit>^..HEAD` or, with no parent
/// to name, the commit's own.
pub fn base_for<S: RefsOps + ?Sized>(service: &S, commit: &str) -> Result<Base, GitError> {
    // `magit-commit-parents` reduced to the one thing the `cond` asks of
    // it: whether the commit has a parent at all. `<commit>^` resolving is
    // that question in git's own terms, and needs no second port method to
    // ask it.
    let has_parents = service.rev_verify(&format!("{commit}^"));
    base(commit, service.is_ancestor(commit, "HEAD"), has_parents)
}

/// `magit-rebase-interactive-1` end to end: the two facts its `cond`
/// needs, then the invocation the row asked for.
///
/// `action` is magit's EDITOR argument reduced to what varies. `None` is
/// `r i`, which passes none and lets the user edit the todo; `Some` is one
/// of the three rows that rewrite it instead.
pub fn interactive<S: RefsOps + RebaseOps + ?Sized>(
    service: &S,
    commit: &str,
    action: Option<TodoAction>,
    options: &RebaseOptions,
) -> Result<(), GitError> {
    let base = base_for(service, commit)?;
    match action {
        None => service.rebase_interactive(&base, options),
        Some(action) => service.rebase_todo(&base, action, commit, options),
    }
}

/// Rewrites the target commit's `pick` line, and nothing else.
///
/// **The commit is matched by prefix, not by an abbreviation computed to
/// match.** Magit formats its perl with `magit-rev-abbrev` and relies on
/// that spelling being character-for-character what git wrote into the
/// todo - true only while `core.abbrev` says the same thing to both. A
/// todo's hash and a full object name are the same commit when one is a
/// prefix of the other, so matching that way needs no abbreviation at all
/// and cannot drift from git's.
///
/// Only the first match is rewritten, as magit's `++$x if not $x` guard
/// intends. A commit appears once in an ordinary todo, but a
/// `--rebase-merges` one can name it again on a `reset`/`label` line -
/// those are left alone regardless, since only `pick ` is matched.
///
/// **This is exact parity with magit, not an unhandled case (#79).**
/// `magit-rebase--perl-editor` builds its own rewrite as
/// `s/^pick %s/%s %s/` (`magit-sequence.el`) - anchored on `^pick `, the
/// identical restriction. A `--rebase-merges` todo's merge commit itself
/// is written as `merge -C <hash> <label>`, never `pick`, so magit's own
/// perl cannot rewrite one either: trying to `r m`/`r w`/`r k` a merge
/// commit while rebasing with `-r` on leaves *both* implementations'
/// todo untouched. Widening the match here would be wagit doing more than
/// magit does, not less - the opposite of a gap.
pub fn rewrite_todo(todo: &str, action: TodoAction, target: &str) -> String {
    // `split_inclusive` keeps each line's own terminator, so a todo whose
    // last line has none comes back without one - a rewriter that joined
    // on '\n' would append a newline git never wrote.
    let mut rewritten = false;
    todo.split_inclusive('\n')
        .map(|line| {
            match picked_commit(line).filter(|hash| !rewritten && same_commit(hash, target)) {
                Some(hash) => {
                    rewritten = true;
                    let rest = &line["pick ".len() + hash.len()..];
                    format!("{} {hash}{rest}", action.replacement())
                }
                None => line.to_string(),
            }
        })
        .collect()
}

/// The object name a `pick` line names, if the line is one. Git writes
/// `pick <hash> <subject>`; `rebase.abbreviateCommands` would write `p`
/// instead, which magit's own regexp does not match either.
fn picked_commit(line: &str) -> Option<&str> {
    let hash = line.strip_prefix("pick ")?.split_whitespace().next()?;
    hash.chars().all(|c| c.is_ascii_hexdigit()).then_some(hash)
}

/// Whether two object names, abbreviated to whatever length each was
/// written at, are the same commit.
fn same_commit(a: &str, b: &str) -> bool {
    a.starts_with(b) || b.starts_with(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODO: &str = "pick aaaa1111 first\npick bbbb2222 second\npick cccc3333 third\n\n# Rebase aaaa1111..cccc3333 onto 99990000 (3 commands)\n";

    const ACTIONS: [TodoAction; 3] = [TodoAction::Edit, TodoAction::Reword, TodoAction::Remove];

    #[test]
    fn every_action_survives_the_round_trip_through_its_name() {
        for action in ACTIONS {
            assert_eq!(TodoAction::from_name(action.name()), Some(action));
        }
    }

    /// A todo keyword that is not one of the three rows is not an action:
    /// the binary reads this off a command line and must refuse rather
    /// than guess.
    #[test]
    fn a_word_naming_no_row_is_refused() {
        assert_eq!(TodoAction::from_name("squash"), None);
    }

    #[test]
    fn a_commit_that_is_not_an_ancestor_of_head_is_refused_in_magits_words() {
        let error = base("deadbeef", false, true).expect_err("not an ancestor");

        assert_eq!(error.to_string(), "deadbeef isn't an ancestor of HEAD");
    }

    #[test]
    fn a_commit_with_no_parents_rebases_from_the_root() {
        assert_eq!(
            base("deadbeef", true, false).expect("a root commit"),
            Base::Root
        );
    }

    #[test]
    fn an_ordinary_commit_rebases_from_its_parent() {
        assert_eq!(
            base("deadbeef", true, true).expect("an ordinary commit"),
            Base::Since("deadbeef^".to_string())
        );
    }

    #[test]
    fn the_targets_pick_becomes_edit() {
        let rewritten = rewrite_todo(TODO, TodoAction::Edit, "bbbb2222");

        assert!(rewritten.contains("edit bbbb2222 second\n"));
    }

    #[test]
    fn the_targets_pick_becomes_reword() {
        let rewritten = rewrite_todo(TODO, TodoAction::Reword, "bbbb2222");

        assert!(rewritten.contains("reword bbbb2222 second\n"));
    }

    #[test]
    fn removing_leaves_a_noop_and_comments_the_original_line_out() {
        let rewritten = rewrite_todo(TODO, TodoAction::Remove, "bbbb2222");

        assert!(rewritten.contains("noop\n# pick bbbb2222 second\n"));
    }

    #[test]
    fn the_other_commits_are_left_alone() {
        let rewritten = rewrite_todo(TODO, TodoAction::Edit, "bbbb2222");

        assert!(rewritten.contains("pick aaaa1111 first\n"));
        assert!(rewritten.contains("pick cccc3333 third\n"));
    }

    /// The comment block git appends names every commit in the range, so a
    /// rewriter that matched anywhere on the line would corrupt it.
    #[test]
    fn a_mention_outside_a_pick_line_is_not_a_match() {
        let rewritten = rewrite_todo(TODO, TodoAction::Edit, "aaaa1111");

        assert!(rewritten.contains("# Rebase aaaa1111..cccc3333 onto 99990000 (3 commands)\n"));
    }

    /// The reason this matches by prefix rather than by a computed
    /// abbreviation: git writes the todo at whatever length `core.abbrev`
    /// says, and the commit wagit holds is a full object name.
    #[test]
    fn a_full_object_name_matches_the_todos_abbreviation_of_it() {
        let rewritten = rewrite_todo(
            "pick bbbb2222 second\n",
            TodoAction::Edit,
            "bbbb2222444455556666777788889999",
        );

        assert_eq!(rewritten, "edit bbbb2222 second\n");
    }

    #[test]
    fn a_todo_that_never_mentions_the_target_is_returned_unchanged() {
        let rewritten = rewrite_todo(TODO, TodoAction::Edit, "ffff9999");

        assert_eq!(rewritten, TODO);
    }

    /// `++$x if not $x` in magit's perl: one substitution, however many
    /// lines could match.
    #[test]
    fn only_the_first_matching_pick_is_rewritten() {
        let rewritten = rewrite_todo(
            "pick bbbb2222 second\npick bbbb2222 second again\n",
            TodoAction::Edit,
            "bbbb2222",
        );

        assert_eq!(
            rewritten,
            "edit bbbb2222 second\npick bbbb2222 second again\n"
        );
    }

    /// A todo whose last line has no newline is still a todo.
    #[test]
    fn a_final_line_without_a_newline_keeps_its_shape() {
        let rewritten = rewrite_todo("pick bbbb2222 second", TodoAction::Edit, "bbbb2222");

        assert_eq!(rewritten, "edit bbbb2222 second");
    }
}
