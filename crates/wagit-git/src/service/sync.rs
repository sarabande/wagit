use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::{
    FetchOptions as DomainFetchOptions, FetchTarget, PullOptions as DomainPullOptions, PullTarget,
    PushOptions as DomainPushOptions, PushTarget, SyncOps,
};

impl SyncOps for Repository {
    fn push(&self, options: &DomainPushOptions) -> Result<(), GitError> {
        // Translating "what to push" into actual argv is infra's job, not
        // the domain's - see `wagit_domain::service::PushTarget`'s doc
        // comment for why.
        let remote_args: Vec<&str> = match options.target {
            PushTarget::Configured => vec![],
            PushTarget::SetUpstream => vec!["-u", "origin", "HEAD"],
            PushTarget::Explicit(target) => target.split_whitespace().collect(),
            PushTarget::Tag { tag, remote } => vec![remote, tag],
            // Magit's `magit-push-matching` pushes the bare `:` refspec.
            PushTarget::Matching { remote } => vec!["-v", remote, ":"],
            PushTarget::Refspecs { remote, refspecs } => {
                let mut args = vec!["-v", remote];
                args.extend(refspecs.iter().map(String::as_str));
                args
            }
        };
        crate::commands::push(
            self.workdir(),
            &crate::commands::PushOptions {
                force_with_lease: options.force_with_lease,
                force: options.force,
                no_verify: options.no_verify,
                dry_run: options.dry_run,
                tags: options.tags,
                follow_tags: options.follow_tags,
                remote_args: &remote_args,
            },
        )
    }
    /// Translating "which remote" into argv is infra's job - see
    /// `wagit_domain::service::FetchTarget`. `Upstream` needs no argument at
    /// all: plain `git fetch` already resolves `branch.<name>.remote`. Only
    /// the push-remote has to be looked up, and it falls back to the same
    /// bare fetch when unconfigured, exactly as git does.
    fn fetch(&self, options: &DomainFetchOptions) -> Result<(), GitError> {
        let push_remote = match options.target {
            FetchTarget::PushRemote => crate::refs::push_remote_name(self.gix()),
            _ => None,
        };
        let remote_args: Vec<&str> = match &options.target {
            FetchTarget::Upstream => vec![],
            FetchTarget::PushRemote => push_remote.as_deref().into_iter().collect(),
            FetchTarget::Explicit(remote) => remote.split_whitespace().collect(),
            // Magit `cons`es the ref ahead of the switches, so it lands
            // right after the remote - `git fetch <remote> <refspec>`.
            FetchTarget::Ref { remote, refspec } => vec![remote, refspec],
            FetchTarget::AllRemotes => vec!["--all"],
        };
        crate::commands::fetch(
            self.workdir(),
            &crate::commands::FetchOptions {
                prune: options.prune,
                tags: options.tags,
                force: options.force,
                remote_args: &remote_args,
            },
        )
    }

    fn pull(&self, options: &DomainPullOptions) -> Result<(), GitError> {
        let push_remote = match options.target {
            PullTarget::PushRemote => crate::refs::push_remote_name(self.gix()),
            _ => None,
        };
        let remote_args: Vec<&str> = match &options.target {
            PullTarget::Upstream => vec![],
            PullTarget::PushRemote => push_remote.as_deref().into_iter().collect(),
            PullTarget::Explicit(target) => target.split_whitespace().collect(),
        };
        crate::commands::pull(
            self.workdir(),
            &crate::commands::PullOptions {
                ff_only: options.ff_only,
                rebase: options.rebase,
                force: options.force,
                remote_args: &remote_args,
            },
        )
    }
}
