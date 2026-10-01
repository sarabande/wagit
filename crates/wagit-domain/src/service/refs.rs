use crate::types::{CherryCommit, CherryListing, RefArgs, RefCounts, RefListing};

/// The refs buffer (`y`) and the cherry reads it and `Y` share.
pub trait RefsOps {
    /// Every refname a magit prompt completes over - magit's
    /// `magit-list-refnames` with no arguments: `refs/heads`,
    /// `refs/remotes` and `refs/tags`, short names, symbolic refs
    /// excluded. Deliberately *not* the special refnames (`HEAD`,
    /// `ORIG_HEAD`, ...): `magit-list-refnames`' INCLUDE-SPECIAL argument
    /// is nil at every call site that matters here, so one of those is a
    /// prompt's DEFAULT without ever being a candidate.
    fn list_refnames(&self) -> Result<Vec<String>, crate::GitError>;
    /// Full refnames under `refs/remotes/<remote>` - magit's
    /// `magit-list-remote-branches`, which is `magit-list-refs` over that
    /// namespace. Full rather than short (`origin/main`) because `M P`
    /// matches them against a refspec's destination, which is written
    /// `refs/remotes/origin/*`.
    fn remote_tracking_refs(&self, remote: &str) -> Result<Vec<String>, crate::GitError>;
    /// `git update-ref -d <ref>` - how `M P` removes a tracking ref that
    /// only existed because of a refspec that has just gone.
    fn delete_ref(&self, refname: &str) -> Result<(), crate::GitError>;
    /// `git update-ref -m <reason> <ref> <new>` - moving a ref *and*
    /// saying why in its reflog.
    ///
    /// The reason is not decoration: it is what the reflog buffer shows in
    /// its action column, so `git branch --force` (which writes its own
    /// "branch: Reset to ...") would be a different observable outcome
    /// from magit's `reset: moving to ...`.
    ///
    /// `old` is git's compare-and-swap: the ref moves only if it still
    /// points where the caller last saw it. `magit--cherry-move` passes it
    /// (`update-ref -m ... <ref> <keep> <tip>`) because it moves a branch
    /// it is *not* standing on, after a command that may have taken time;
    /// `magit--branch-spinoff` does not, and passes `None`.
    fn update_ref(
        &self,
        refname: &str,
        new: &str,
        reason: &str,
        old: Option<&str>,
    ) -> Result<(), crate::GitError>;
    /// The git directory's `*_HEAD` files, which
    /// `magit-read-starting-point` lists after the refnames. A listing by
    /// filename, so it reports what is actually there - `ORIG_HEAD`,
    /// `FETCH_HEAD`, `MERGE_HEAD` - rather than a fixed set. Plain `HEAD`
    /// is not among them: it does not end in `_HEAD`.
    fn head_pseudo_refs(&self) -> Vec<String>;
    /// `magit-list-special-refnames` - the closed list `HEAD`,
    /// `ORIG_HEAD`, `FETCH_HEAD`, `MERGE_HEAD`, `CHERRY_PICK_HEAD`,
    /// filtered to those that exist.
    ///
    /// **A different reader from [`RefsOps::head_pseudo_refs`]**, which is
    /// a `_HEAD` filename glob: that one cannot report plain `HEAD` and
    /// does report anything else on disk. This is what
    /// `magit-list-refnames`' `include-special` argument appends.
    fn special_refnames(&self) -> Vec<String>;
    /// `(magit-rev-format "%s" rev)` - a commit's subject.
    fn rev_subject(&self, rev: &str) -> Option<String>;
    /// `magit-rev-abbrev` - `(magit-rev-format "%h" rev)`, git's own
    /// choice of abbreviation length.
    fn rev_abbrev(&self, rev: &str) -> Option<String>;
    /// Whether a revision resolves - magit's `magit-rev-verify`, which it
    /// uses to decide whether `ORIG_HEAD` is worth offering as a default.
    fn rev_verify(&self, rev: &str) -> bool;
    /// `git rev-parse <rev>` - the resolved object name. `magit-rev-parse`,
    /// which `magit-merge-dissolve` calls on `HEAD` *before* checking the
    /// target out, since afterwards HEAD names something else.
    fn rev_parse(&self, rev: &str) -> Result<String, crate::GitError>;
    /// `magit-ref-abbrev` - `git rev-parse --verify --abbrev-ref <rev>`,
    /// the *short* name a revision resolves to. `magit-get-upstream-branch`
    /// is this applied to `<branch>@{upstream}`, which is how the upstream
    /// of a branch other than the checked-out one is asked for.
    fn abbrev_ref(&self, rev: &str) -> Option<String>;
    /// `magit-ref-fullname` - `git rev-parse --verify --symbolic-full-name`.
    /// `magit-get-tracked` matches this against each fetch refspec's
    /// destination, so it has to be the `refs/...` form rather than the
    /// short one.
    fn ref_fullname(&self, rev: &str) -> Option<String>;
    /// `magit-rev-branch` - the *local branch* a revision names, or `None`
    /// when it names none. `magit-rev-name rev "refs/heads/*"` under the
    /// hood (`git name-rev`), with magit's own `[~^]` filter on top: a
    /// result like `main~3` describes a commit *behind* a branch, which is
    /// not the same as being that branch.
    fn rev_branch(&self, rev: &str) -> Option<String>;
    /// `magit-rev-ancestor-p` - `git merge-base --is-ancestor`.
    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> bool;
    /// `magit-rev-equal` - `git diff --quiet A B`, which compares the two
    /// commits' **trees**. Deliberately not id equality: magit has
    /// `magit-rev-eq` for that and calls this one where a commit that
    /// merely *looks* like another counts, as in
    /// `magit-rebase-interactive-assert`'s "you stopped at a published
    /// commit only to add commits after it".
    fn rev_equal(&self, a: &str, b: &str) -> bool;
    /// `git rev-list --merges <since>..HEAD` finding anything -
    /// `magit-rebase-interactive-assert`'s second question. The range's
    /// far end is always HEAD, as magit's own `(concat since "..HEAD")`
    /// is, so there is no range to pass.
    fn merges_since(&self, since: &str) -> bool;
    /// `git merge-base <a> <b>` - the commit a `...` range diffs *from*.
    /// `magit-split-range` calls it for exactly that, and nothing else in
    /// wagit needs it yet.
    fn merge_base(&self, a: &str, b: &str) -> Result<String, crate::GitError>;
    /// Everything the refs buffer (`y`) lists: local branches with their
    /// upstream and its ahead/behind counts, then one section per remote,
    /// then tags. One read rather than three, because magit inserts all
    /// three from one buffer refresh and the primary column's width is
    /// computed across them.
    ///
    /// `focus` is the ref every row is compared against, and `counts`
    /// which rows are actually compared - magit computes a count only when
    /// it will show one, each being its own `rev-list --count`. A `focus`
    /// that does not resolve turns counts off entirely, as
    /// `magit-refs-refresh-buffer` does.
    ///
    /// `margin` is whether the buffer's margin is currently visible -
    /// `magit-refs--maybe-format-margin`'s own `(when (magit--right-
    /// margin-active) ...)` gate, reproduced here rather than always
    /// paying for a commit lookup per ref (#167).
    fn list_refs(
        &self,
        focus: &str,
        counts: RefCounts,
        args: &RefArgs,
        margin: bool,
    ) -> Result<RefListing, crate::GitError>;
    /// `git cherry -v <focus> <ref>` - the commits `reference` has that
    /// `focus` does not, which is the body of a ref row in the refs
    /// buffer. Newest first: git lists them oldest-first and magit
    /// `reverse-region`s the lot.
    ///
    /// A probe, so `READ_ONLY` keeps it out of the `$` buffer.
    fn cherries(&self, focus: &str, reference: &str) -> Result<Vec<CherryCommit>, crate::GitError>;
    /// `Y` - magit's `magit-cherry`, which is `cherries` plus the two
    /// header lines its buffer opens with. One read rather than three,
    /// because magit builds the whole buffer from one refresh.
    fn cherry_listing(&self, head: &str, upstream: &str) -> Result<CherryListing, crate::GitError>;
}
