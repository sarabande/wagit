/// What to push to - a domain-shaped intent rather than raw CLI argv;
/// translating this into actual `git push` arguments is an infra concern
/// (`wagit-git`'s job, not the domain's).
pub enum PushTarget<'a> {
    /// Plain `git push` - resolves the branch's configured `@{push}` target.
    Configured,
    /// No upstream configured yet - set it (to `origin/<branch>`) and push.
    SetUpstream,
    /// User-typed remote/refspec text, e.g. "origin my-branch".
    Explicit(&'a str),
    /// `m`: every matching branch - magit's `magit-push-matching`, whose
    /// refspec is the bare `:`.
    Matching { remote: &'a str },
    /// `r`: refspecs the user typed - magit's `magit-push-refspecs`.
    /// Several, because its reader is `magit-completing-read-multiple`.
    Refspecs {
        remote: &'a str,
        refspecs: &'a [String],
    },
    /// One tag, to one remote - magit's `magit-push-tag`. Kept apart from
    /// `Explicit` because the two are named things the popup collected in
    /// two steps, not a refspec the user wrote; joining them into argv is
    /// infra's job, as ever.
    Tag { tag: &'a str, remote: &'a str },
}

pub struct PushOptions<'a> {
    pub force_with_lease: bool,
    /// `--force`, magit's `-F` - the unsafe sibling of
    /// `--force-with-lease`.
    pub force: bool,
    pub no_verify: bool,
    /// `--dry-run`, magit's `-n`.
    pub dry_run: bool,
    /// `--tags`: every tag, alongside whatever else is being pushed.
    pub tags: bool,
    /// `--follow-tags`: only annotated tags reachable from what is pushed.
    pub follow_tags: bool,
    pub target: PushTarget<'a>,
}

/// Which remote to fetch from - a domain-shaped intent, like `PushTarget`.
///
/// Resolving `PushRemote`/`Upstream` into an actual remote name is infra's
/// job: that means reading `branch.<name>.pushRemote`/`remote.pushDefault`
/// and `branch.<name>.remote`, which the domain has no business knowing.
pub enum FetchTarget<'a> {
    /// Magit's `magit-fetch-from-pushremote`.
    PushRemote,
    /// Magit's `magit-fetch-from-upstream`. Plain `git fetch` already
    /// resolves this, so infra has nothing to look up for it.
    Upstream,
    /// A remote the user typed.
    Explicit(&'a str),
    /// One ref from a named remote - magit's `magit-fetch-branch` and
    /// `magit-fetch-refspec`, which are one `magit-git-fetch` call apiece
    /// and differ only in what their `interactive` specs read. Both end up
    /// `cons`ed ahead of the switches, so both are this one target.
    Ref { remote: &'a str, refspec: &'a str },
    /// `--all`.
    AllRemotes,
}

pub struct FetchOptions<'a> {
    pub prune: bool,
    pub tags: bool,
    pub force: bool,
    pub target: FetchTarget<'a>,
}

/// Where to pull from. No `AllRemotes`: pulling merges into the current
/// branch, so "all remotes" has no meaning - which is why magit's pull
/// popup offers `--all` only under its *Fetch from* group.
pub enum PullTarget<'a> {
    PushRemote,
    Upstream,
    Explicit(&'a str),
}

pub struct PullOptions<'a> {
    pub ff_only: bool,
    pub rebase: bool,
    pub force: bool,
    pub target: PullTarget<'a>,
}

/// Push/fetch/pull - three small operations sharing one port because
/// they're the three ways history moves between here and a remote. Remote
/// CRUD lives in [`super::remote::RemoteOps`] instead: managing what a
/// remote *is* is a different concern from syncing against it.
pub trait SyncOps {
    fn push(&self, options: &PushOptions) -> Result<(), crate::GitError>;
    fn fetch(&self, options: &FetchOptions) -> Result<(), crate::GitError>;
    fn pull(&self, options: &PullOptions) -> Result<(), crate::GitError>;
}
