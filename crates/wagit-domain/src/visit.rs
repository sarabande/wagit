//! Which line of the worktree file a diff row stands for (#181).
//!
//! A diff line's number is in *its own diff's* new side. For a row in an
//! Unstaged section that is the worktree file already; for a Staged row it
//! is the index, which the file on disk has moved away from if it was edited
//! after staging. Magit corrects for that with a second diff
//! (`magit-diff-visit--offset`, magit-diff.el:2010): the index-to-worktree
//! edits say where each index line went. This is that walk, as a pure
//! function so it can be tested without a repository.

use crate::types::{DiffLine, Hunk};

/// The worktree line that index line `line` has become, given the
/// index-to-worktree `edits`.
///
/// A line inside a hunk maps through its own context row; a deleted line
/// lands on the line that followed it; a line outside every hunk moves by
/// the net size of the hunks above it. Never below 1.
pub fn through_edits(edits: &[Hunk], line: u32) -> u32 {
    let mut delta: i64 = 0;
    for hunk in edits {
        // `old_start` is the first old line the hunk covers, or - for a pure
        // insertion - the line after the gap (`Hunk::header` documents the
        // decrement), so "before it" is the same test either way.
        if line < hunk.old_start {
            break;
        }
        for row in &hunk.lines {
            match row {
                DiffLine::Context {
                    old_lineno,
                    new_lineno,
                    ..
                } => {
                    if *old_lineno == line {
                        return *new_lineno;
                    }
                    delta = i64::from(*new_lineno) - i64::from(*old_lineno);
                }
                DiffLine::Del { old_lineno, .. } => {
                    if *old_lineno == line {
                        // The next new line: a deletion consumes no new number.
                        return shifted(*old_lineno, delta);
                    }
                    delta -= 1;
                }
                DiffLine::Add { .. } => delta += 1,
                DiffLine::Conflict { .. } | DiffLine::NoNewline => {}
            }
        }
    }
    shifted(line, delta)
}

fn shifted(line: u32, delta: i64) -> u32 {
    u32::try_from((i64::from(line) + delta).max(1)).unwrap_or(1)
}
