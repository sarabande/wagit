//! The reflog buffer: magit's `magit-reflog-mode`, opened by the log
//! popup's `r`, `O` and `H`.
//!
//! One section with no heading (`magit-reflog-refresh-buffer` inserts
//! `(reflogbuf)` and washes straight into it), so the rows sit at the
//! root. That is why they are siblings at `SiblingScope::Root` rather than
//! under a header, unlike every status-buffer commit.
//!
//! The margin is on and the author is *not* shown: `magit-reflog-margin`
//! is built from `magit-log-margin` with its AUTHOR field replaced by nil.
//! So a reflog row carries an author it never draws, which is the mirror
//! image of the refs buffer carrying a date it never draws.

use wagit_domain::types::ReflogEntry;
use wagit_view::node::Node;

use crate::outline::{Context, Outline};

pub struct ReflogBuffer {
    /// Magit's `magit-buffer-refname`: the ref whose log this is, and the
    /// query `g` re-runs.
    pub refname: String,
    /// `"Reflog for <ref>"`, magit's own header line, kept built so the
    /// view can borrow it like the log buffer's subject.
    pub subject: String,
    pub entries: Vec<ReflogEntry>,
    /// `magit-buffer-log-args`' `-n`, seeded from `magit-reflog-limit`
    /// (256) - `magit-reflog-setup-buffer` sets it fresh on every open,
    /// so unlike the log buffer's own limit this is never carried over
    /// from a previous buffer. `None` is `=`'s unlimited: `git reflog
    /// show` with no `-n` at all (#165).
    pub limit: Option<usize>,
    /// `magit--right-margin-config` for this buffer.
    ///
    /// `magit-reflog-margin`: shown, ages, **no author**. So a reflog row
    /// carries an author it never draws until `d` asks for one.
    pub margin: crate::margin::MarginState,
    pub outline: Outline,
}

impl ReflogBuffer {
    pub fn open(refname: String, entries: Vec<ReflogEntry>) -> Self {
        let mut buffer = ReflogBuffer {
            subject: format!("Reflog for {refname}"),
            refname,
            entries,
            limit: Some(crate::log_actions::REFLOG_LIMIT),
            margin: crate::margin::MarginState::reflog(),
            outline: Outline::empty(),
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn rebuild(&mut self) {
        let ReflogBuffer {
            entries,
            outline,
            limit,
            ..
        } = self;
        outline.rebuild(&Context::Reflog {
            entries,
            limit: *limit,
        });
    }
}

/// One row per entry, numbered from zero - magit prints that number where
/// git's own `HEAD@{N}` selector would go.
///
/// `limit` is `-n`'s current value: `magit--insert-log` appends the same
/// "Type + to show more history" row here as it does for the log buffer
/// (#164), since every reflog entry is a real move of the ref - unlike
/// the log's `--graph` fork/join lines, there is nothing here that isn't
/// a "commit" for `magit-log-count`'s purposes.
pub fn build_reflog_nodes(entries: &[ReflogEntry], limit: Option<usize>) -> Vec<Node> {
    let mut nodes: Vec<Node> = entries
        .iter()
        .enumerate()
        .map(|(index, entry)| Node::Reflog {
            sha: entry.sha.clone(),
            index,
            action: entry.action.clone(),
            summary: entry.summary.clone(),
            author: entry.author.clone(),
            date: entry.date,
        })
        .collect();
    if limit == Some(entries.len()) {
        nodes.push(Node::LogLimitReached);
    }
    nodes
}
