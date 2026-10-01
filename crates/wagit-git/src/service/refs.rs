use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::RefsOps;

impl RefsOps for Repository {
    fn list_refnames(&self) -> Result<Vec<String>, GitError> {
        crate::commands::list_refnames(self.workdir())
    }
    fn remote_tracking_refs(&self, remote: &str) -> Result<Vec<String>, GitError> {
        crate::commands::remote_tracking_refs(self.workdir(), remote)
    }
    fn delete_ref(&self, refname: &str) -> Result<(), GitError> {
        crate::commands::delete_ref(self.workdir(), refname)
    }
    fn update_ref(
        &self,
        refname: &str,
        new: &str,
        reason: &str,
        old: Option<&str>,
    ) -> Result<(), GitError> {
        crate::commands::update_ref(self.workdir(), refname, new, reason, old)
    }
    fn rev_branch(&self, rev: &str) -> Option<String> {
        crate::commands::rev_branch(self.workdir(), rev)
    }
    fn head_pseudo_refs(&self) -> Vec<String> {
        crate::commands::head_pseudo_refs(self.gix().path())
    }
    fn special_refnames(&self) -> Vec<String> {
        crate::commands::special_refnames(self.gix().path())
    }
    fn rev_subject(&self, rev: &str) -> Option<String> {
        crate::commands::rev_subject(self.workdir(), rev)
    }
    fn rev_abbrev(&self, rev: &str) -> Option<String> {
        crate::commands::rev_abbrev(self.workdir(), rev)
    }
    fn rev_verify(&self, rev: &str) -> bool {
        crate::commands::rev_verify(self.workdir(), rev)
    }
    fn rev_parse(&self, rev: &str) -> Result<String, GitError> {
        crate::commands::rev_parse(self.workdir(), rev)
    }
    fn abbrev_ref(&self, rev: &str) -> Option<String> {
        crate::commands::abbrev_ref(self.workdir(), rev)
    }
    fn ref_fullname(&self, rev: &str) -> Option<String> {
        crate::commands::ref_fullname(self.workdir(), rev)
    }
    fn is_ancestor(&self, ancestor: &str, descendant: &str) -> bool {
        crate::commands::is_ancestor(self.workdir(), ancestor, descendant)
    }
    fn rev_equal(&self, a: &str, b: &str) -> bool {
        crate::commands::rev_equal(self.workdir(), a, b)
    }
    fn merges_since(&self, since: &str) -> bool {
        crate::commands::merges_since(self.workdir(), since)
    }
    fn merge_base(&self, a: &str, b: &str) -> Result<String, GitError> {
        crate::commands::merge_base(self.workdir(), a, b)
    }
    fn list_refs(
        &self,
        focus: &str,
        counts: wagit_domain::types::RefCounts,
        args: &wagit_domain::types::RefArgs,
        margin: bool,
    ) -> Result<wagit_domain::types::RefListing, GitError> {
        crate::show_refs::list_refs(self, focus, counts, args, margin)
    }
    fn cherries(
        &self,
        focus: &str,
        reference: &str,
    ) -> Result<Vec<wagit_domain::types::CherryCommit>, GitError> {
        let mut out = crate::commands::cherry(self.workdir(), focus, reference)?;
        // The author and date the cherry buffer's margin needs. Magit asks
        // per commit too (`magit-rev-format "%aN%x00%ct"`), and only when
        // the margin is on; wagit resolves them with the read, a commit
        // lookup being what either way costs.
        for cherry in &mut out {
            let Some((author, date)) = crate::log::author_of(self, &cherry.sha) else {
                continue;
            };
            cherry.author = author;
            cherry.date = date;
        }
        Ok(out)
    }
    fn cherry_listing(
        &self,
        head: &str,
        upstream: &str,
    ) -> Result<wagit_domain::types::CherryListing, GitError> {
        let summary = |rev: &str| {
            self.gix()
                .rev_parse_single(rev)
                .ok()
                .and_then(|id| crate::refs::commit_summary(self.gix(), id.detach()).ok())
                .unwrap_or_default()
        };
        Ok(wagit_domain::types::CherryListing {
            head: head.to_string(),
            head_summary: summary(head),
            upstream: upstream.to_string(),
            upstream_summary: summary(upstream),
            commits: self.cherries(upstream, head)?,
        })
    }
}
