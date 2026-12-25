//! `l`/Log transient's rows whose revisions are *derived* rather than
//! typed - currently just `u`, `magit-log-related`.

use crate::service::{BranchOps, ConfigOps, RebaseOps, RefsOps};

/// `l u` - the revs `magit-log-related` walks: the current branch, its
/// push target, its upstream, and the upstream's own upstream when that
/// upstream is itself local.
///
/// The whole command is its interactive spec (`magit-log.el:699`); the
/// body is a plain `magit-log-setup-buffer`, so this produces the list and
/// the ordinary log row opens the buffer.
///
/// **Order is part of the behaviour**: `(list current head target upstream
/// upup)` with the nils dropped, so a caller cannot sort or dedupe it.
/// Magit propertizes `current` and `target` with a face on the way past -
/// that decorates the name shown in the buffer's header and does not
/// change the rev handed to git, so there is nothing to reproduce here.
///
/// `head` is `"HEAD"` in exactly two situations, and they are not the same
/// one: detached *during a rebase*, where the rebased ref stands in for
/// the branch and `HEAD` is logged beside it; and detached with no branch
/// to name at all, where `HEAD` is the whole list.
pub fn related_revs<S>(service: &S) -> Vec<String>
where
    S: BranchOps + RefsOps + ConfigOps + RebaseOps + ?Sized,
{
    let mut head = None;
    let current = service.current_branch().or_else(|| {
        match service
            .rebase_head_name()
            .and_then(|refname| service.abbrev_ref(&refname))
        {
            Some(rebasing) => {
                head = Some("HEAD".to_string());
                Some(rebasing)
            }
            None => crate::branch::previous_branch(service),
        }
    });

    let Some(current) = current else {
        return vec!["HEAD".to_string()];
    };

    let target = push_branch(service, &current);
    let upstream = upstream_of(service, &current);
    let upup = upstream
        .as_ref()
        .filter(|up| is_local_branch(service, up))
        .and_then(|up| upstream_of(service, up));

    [Some(current), head, target, upstream, upup]
        .into_iter()
        .flatten()
        .collect()
}

/// `magit-get-push-branch branch t` - `<pushRemote>/<branch>`, and only if
/// that ref resolves.
///
/// The remote is `magit-get-push-remote`: `branch.<name>.pushRemote`, else
/// `remote.pushDefault`. Deliberately not git's `@{push}`, which falls back
/// to the fetch upstream under `push.default = simple` and would make the
/// target a duplicate of the upstream in the common case - the same
/// narrower reading the status buffer's `Push:` header already takes.
///
/// The `verify` argument is `t` at this one call site, so it is not a
/// parameter here: an unverified push branch has no caller.
fn push_branch<S: ConfigOps + RefsOps + ?Sized>(service: &S, branch: &str) -> Option<String> {
    let remote = service
        .config_string(&format!("branch.{branch}.pushRemote"))
        .or_else(|| service.config_string("remote.pushDefault"))?;
    let target = format!("{remote}/{branch}");
    service.rev_verify(&target).then_some(target)
}

/// `magit-get-upstream-branch branch`, which is `magit-ref-abbrev` of
/// `<branch>@{upstream}` - so it answers for a branch other than the
/// checked-out one, which is what the detached and mid-rebase cases need.
fn upstream_of<S: RefsOps + ?Sized>(service: &S, branch: &str) -> Option<String> {
    service.abbrev_ref(&format!("{branch}@{{upstream}}"))
}

/// `magit-local-branch-p`, which is `git show-ref --quiet --branches
/// <name>` - asked here of an *upstream*, so the common answer is no: a
/// remote-tracking upstream like `origin/main` has no `refs/heads/` entry
/// and stops the walk one step short.
fn is_local_branch<S: RefsOps + ?Sized>(service: &S, name: &str) -> bool {
    service.rev_verify(&format!("refs/heads/{name}"))
}

/// The limit a key puts back on a log that had none - magit's own
/// hardcoded 256 inside `magit-log-set-commit-limit`.
///
/// **A third 256, kept as its own constant**, for the reason already
/// recorded for `COLOR_GRAPH_LIMIT` and `SIGNATURE_LIMIT`: magit writes
/// this one as a literal in the function body where the other two are
/// defcustoms and [`LogArgs::default`](crate::types::LogArgs)'s is a
/// `-n256` in the mode's default arguments. Four independent values that
/// happen to agree, any of which could move alone.
const FALLBACK_LIMIT: usize = 256;

/// Which of `-`, `+` and `=` was pressed - magit's three
/// `magit-log-set-commit-limit` callers, which differ only in the `FN`
/// they pass (`'/`, `'*` and `(lambda (&rest _) nil)`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LimitChange {
    /// `-`, `magit-log-half-commit-limit`.
    Half,
    /// `+`, `magit-log-double-commit-limit`.
    Double,
    /// `=`, `magit-log-toggle-commit-limit`.
    Toggle,
}

/// `magit-log-set-commit-limit` (magit-log.el:916): the log buffer's new
/// `-n`, where [`None`] is an unlimited log - no `-n` argument at all.
pub fn commit_limit_after(limit: Option<usize>, change: LimitChange) -> Option<usize> {
    // `(num (if num (funcall fn num 2) 256))` - the fallback replaces the
    // call rather than feeding it, so an unlimited log becomes 256 through
    // every one of the three keys. Halving one is **not** 128.
    let Some(num) = limit else {
        return Some(FALLBACK_LIMIT);
    };
    match change {
        LimitChange::Half => Some(num / 2),
        // Saturating because Emacs' `(* num 2)` is a bignum and this is
        // not: `-n` takes free text, so a limit one press from overflowing
        // can be typed, and both of Rust's own answers are wrong there - a
        // debug build panics and a release build wraps to a *smaller*
        // number. Neither count is reachable by any repository.
        LimitChange::Double => Some(num.saturating_mul(2)),
        LimitChange::Toggle => None,
    }
    // `(if (and num (> num 0)) (cons (format "-n%d" num) val) val)`: a
    // count that lands on zero **removes** the argument, so the log goes
    // unlimited rather than showing nothing. Halving 1 is the ordinary
    // way in; `-n0` reaches it through `+` as well.
    .filter(|num| *num > 0)
}

/// `magit-rev-fixup-target`'s regexp half: the subject a `squash!`,
/// `fixup!` or `amend!` commit names as its target, or [`None`] when the
/// summary is an ordinary one.
///
/// magit's pattern is `` \`\(squash!\|fixup!\|amend!\) \(.+\)`` -
/// **anchored at the start**, so a commit merely *mentioning* `fixup!` is
/// not one, and the space is required. The `.+` means an empty target
/// subject does not match either.
pub fn fixup_target_subject(summary: &str) -> Option<&str> {
    let rest = ["squash! ", "fixup! ", "amend! "]
        .into_iter()
        .find_map(|prefix| summary.strip_prefix(prefix))?;
    (!rest.is_empty()).then_some(rest)
}

/// `magit--ext-regexp-quote` (magit-base.el:1200) - escape a literal for
/// git's **extended** regular expressions, which is what
/// `<rev>^{/^<subject>}` searches with.
///
/// magit's own special set, copied rather than widened: `[ * . \ ? + ^ $
/// ( {`. What it leaves alone matters too - `)`, `}`, `]` and `|` are not
/// escaped, a lone closing bracket being literal in ERE. Widening the set
/// would be wagit inventing a rule, and the result goes to git rather
/// than to a Rust regex engine.
pub fn ext_regexp_quote(literal: &str) -> String {
    let mut quoted = String::with_capacity(literal.len());
    for ch in literal.chars() {
        if matches!(
            ch,
            '[' | '*' | '.' | '\\' | '?' | '+' | '^' | '$' | '(' | '{'
        ) {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pattern is **anchored**, so a commit that merely mentions one
    /// of the words is not a fixup - the same rule #122 records for
    /// `magit-log-select`'s own initial position, and the reason that
    /// ticket pinned the anchor with its own test.
    #[test]
    fn a_fixup_commit_names_its_target_and_an_ordinary_one_does_not() {
        assert_eq!(
            fixup_target_subject("fixup! Add the widget"),
            Some("Add the widget")
        );
        assert_eq!(
            fixup_target_subject("squash! Add the widget"),
            Some("Add the widget")
        );
        assert_eq!(
            fixup_target_subject("amend! Add the widget"),
            Some("Add the widget")
        );

        assert_eq!(fixup_target_subject("Add the widget"), None);
        assert_eq!(
            fixup_target_subject("Revert \"fixup! Add the widget\""),
            None,
            "anchored - mentioning it is not being it"
        );
        assert_eq!(
            fixup_target_subject("fixup!Add the widget"),
            None,
            "the space is part of the pattern"
        );
        assert_eq!(
            fixup_target_subject("fixup! "),
            None,
            "`.+` - an empty target subject is no target"
        );
    }

    /// The set is magit's, and what it leaves alone matters as much as
    /// what it escapes: a closing bracket or brace is literal in ERE, and
    /// magit does not escape `|` either.
    #[test]
    fn the_quoter_escapes_magits_set_and_leaves_the_rest() {
        assert_eq!(ext_regexp_quote("Add the widget"), "Add the widget");
        assert_eq!(
            ext_regexp_quote("fix [*.?+^$({"),
            "fix \\[\\*\\.\\?\\+\\^\\$\\(\\{"
        );
        assert_eq!(
            ext_regexp_quote("a)b}c]d|e"),
            "a)b}c]d|e",
            "not in magit's set, so left alone"
        );
    }

    #[test]
    fn the_three_keys_differ_on_an_ordinary_limit() {
        assert_eq!(commit_limit_after(Some(256), LimitChange::Half), Some(128));
        assert_eq!(
            commit_limit_after(Some(256), LimitChange::Double),
            Some(512)
        );
        assert_eq!(commit_limit_after(Some(256), LimitChange::Toggle), None);
    }

    /// The 256 is a **fallback, not a base**: `num` is nil before `FN` is
    /// ever called, so an unlimited log becomes 256 through all three
    /// keys. Halving one does not give 128 and doubling one does not give
    /// 512 - probed against the real `magit-log-set-commit-limit` rather
    /// than read off the excerpt, which reads as though `FN` runs.
    #[test]
    fn every_key_relimits_an_unlimited_log_to_the_same_256() {
        for change in [LimitChange::Half, LimitChange::Double, LimitChange::Toggle] {
            assert_eq!(commit_limit_after(None, change), Some(256), "{change:?}");
        }
    }

    /// `(if (and num (> num 0)) ...)` **drops** the argument rather than
    /// clamping it, so halving a log limited to one commit makes it
    /// unlimited - the opposite of what "half" suggests, and reachable by
    /// pressing `-` twice from `-n3`. Emacs' `(/ 3 2)` truncates to 1, so
    /// that is the step before it.
    #[test]
    fn halving_the_last_commit_off_removes_the_limit_rather_than_clamping() {
        assert_eq!(commit_limit_after(Some(3), LimitChange::Half), Some(1));
        assert_eq!(commit_limit_after(Some(1), LimitChange::Half), None);
    }

    /// The same guard catches `-n0`, which the popup's own value option
    /// can be typed into: **doubling** it is 0 too, so every one of the
    /// three keys unlimits it. Without the guard `+` would sit on `-n0`
    /// for ever.
    #[test]
    fn a_zero_limit_is_unlimited_through_every_key_including_double() {
        for change in [LimitChange::Half, LimitChange::Double, LimitChange::Toggle] {
            assert_eq!(commit_limit_after(Some(0), change), None, "{change:?}");
        }
    }

    /// Emacs does this in bignums and `usize` does not. `-n` is a free-text
    /// value option, so a limit one press away from overflowing is typeable
    /// - and the two things Rust does by itself are both wrong: a debug
    ///   build panics, and a release build *wraps* to an even larger-looking
    ///   but smaller number, silently. Saturating is the divergence, stated
    ///   rather than discovered: git is handed a count no repository reaches
    ///   either way.
    #[test]
    fn doubling_saturates_rather_than_panicking_or_wrapping() {
        assert_eq!(
            commit_limit_after(Some(usize::MAX), LimitChange::Double),
            Some(usize::MAX)
        );
    }
}
