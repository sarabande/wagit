//! The cherry buffer: magit's `magit-cherry-mode`, opened by `Y`.
//!
//! Two header lines and one section, which is
//! `magit-cherry-sections-hook`'s whole default
//! (`magit-insert-cherry-headers` then `magit-insert-cherry-commits`).
//! The commits are `git cherry -v --abbrev <upstream> <head>`, the same
//! read a ref row's body uses in the refs buffer - and reversed the same
//! way, `magit-log-wash-log` calling `reverse-region` for the `cherry`
//! style.
//!
//! The two buffers differ on the margin, and it is configuration rather
//! than choice: `magit-cherry-margin` is `(t age … t 18)` - shown, with
//! the author - while `magit-refs-margin`'s INIT is nil. So a cherry row
//! carries an author and a date that only this buffer draws.

use wagit_domain::types::CherryListing;
use wagit_view::node::{Node, SectionKind};

use crate::outline::{Context, FoldState, Outline};

pub struct CherryBuffer {
    /// The two branches the buffer was opened on, and what they point at -
    /// magit's `magit-buffer-refname` and `magit-buffer-cherry-upstream`,
    /// which are the query as much as the header.
    pub listing: CherryListing,
    /// `magit--right-margin-config` for this buffer.
    ///
    /// `magit-cherry-margin`, `(t age ... t 18)` - the only non-log buffer
    /// that shows the author.
    pub margin: crate::margin::MarginState,
    pub outline: Outline,
}

impl CherryBuffer {
    pub fn open(listing: CherryListing) -> Self {
        let mut buffer = CherryBuffer {
            listing,
            margin: crate::margin::MarginState::cherry(),
            outline: Outline::empty(),
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn rebuild(&mut self) {
        let CherryBuffer {
            listing, outline, ..
        } = self;
        outline.rebuild(&Context::Cherry { listing });
    }
}

/// One section, headed with its own count. The cherries are flush left:
/// `magit-log-wash-rev` indents them only in a refs buffer showing commit
/// counts, and this is neither.
pub fn build_cherry_nodes(listing: &CherryListing, fold: &FoldState) -> Vec<Node> {
    let mut nodes = vec![Node::SectionHeader {
        title: format!("Cherry commits ({})", listing.commits.len()),
        kind: SectionKind::CherryCommits,
    }];
    if !fold
        .collapsed_sections
        .contains(&SectionKind::CherryCommits)
    {
        nodes.extend(listing.commits.iter().map(|cherry| Node::Cherry {
            equivalent: cherry.equivalent,
            sha: cherry.sha.clone(),
            summary: cherry.summary.clone(),
            indent: 0,
            author: cherry.author.clone(),
            date: cherry.date,
        }));
    }
    nodes
}
