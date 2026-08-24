use crate::Repository;
use wagit_domain::GitError;
use wagit_domain::service::RefsOps;

impl RefsOps for Repository {
    fn list_refs(
        &self,
        focus: &str,
        counts: wagit_domain::types::RefCounts,
        args: &wagit_domain::types::RefArgs,
    ) -> Result<wagit_domain::types::RefListing, GitError> {
        crate::show_refs::list_refs(self, focus, counts, args)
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
