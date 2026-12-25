//! Which worktree line an index line has become (#181) - magit's
//! `magit-diff-visit--offset`, as a pure function over an index-to-worktree
//! diff's hunks.

use wagit_domain::types::{DiffLine, Hunk};
use wagit_domain::visit::through_edits;

fn ctx(old: u32, new: u32) -> DiffLine {
    DiffLine::Context {
        text: String::new(),
        old_lineno: old,
        new_lineno: new,
    }
}
fn add(new: u32) -> DiffLine {
    DiffLine::Add {
        text: String::new(),
        new_lineno: new,
    }
}
fn del(old: u32) -> DiffLine {
    DiffLine::Del {
        text: String::new(),
        old_lineno: old,
    }
}
fn hunk(old: (u32, u32), new: (u32, u32), lines: Vec<DiffLine>) -> Hunk {
    Hunk {
        old_start: old.0,
        old_count: old.1,
        new_start: new.0,
        new_count: new.1,
        lines,
    }
}

/// Two lines inserted after old line 5, so old 6.. are new 8..
fn insertion() -> Vec<Hunk> {
    vec![hunk((6, 0), (6, 2), vec![add(6), add(7)])]
}

#[test]
fn no_edits_leave_the_line_where_it_is() {
    assert_eq!(through_edits(&[], 12), 12);
}

#[test]
fn a_line_above_an_insertion_does_not_move_and_one_below_shifts_by_its_size() {
    assert_eq!(through_edits(&insertion(), 5), 5, "above: control");
    assert_eq!(through_edits(&insertion(), 6), 8);
    assert_eq!(through_edits(&insertion(), 20), 22);
}

#[test]
fn a_context_line_inside_a_hunk_maps_to_its_own_new_number() {
    // old 4..=6 became new 4,5(added),6,7: context 4, add 5, context 5->6, context 6->7.
    let h = hunk(
        (4, 3),
        (4, 4),
        vec![ctx(4, 4), add(5), ctx(5, 6), ctx(6, 7)],
    );
    assert_eq!(through_edits(std::slice::from_ref(&h), 5), 6);
    assert_eq!(through_edits(&[h], 6), 7);
}

#[test]
fn a_deleted_line_lands_on_the_line_that_followed_it() {
    // old 3 removed: old 4 is new 3.
    let h = hunk((2, 3), (2, 2), vec![ctx(2, 2), del(3), ctx(4, 3)]);
    assert_eq!(through_edits(&[h], 3), 3);
}

#[test]
fn edits_before_a_later_hunk_accumulate() {
    let hunks = vec![
        hunk((6, 0), (6, 2), vec![add(6), add(7)]),
        hunk((20, 2), (22, 1), vec![ctx(20, 22), del(21)]),
    ];
    // Past both: +2 then -1.
    assert_eq!(through_edits(&hunks, 30), 31);
    // Between them: only the first applies.
    assert_eq!(through_edits(&hunks, 10), 12);
}

#[test]
fn a_deleted_line_after_an_earlier_insertion_lands_shifted() {
    // +2 lines near the top, then old 21 deleted: it sat at new 23, so the
    // line that now follows it is 23 - not the unshifted 21.
    let hunks = vec![
        hunk((6, 0), (6, 2), vec![add(6), add(7)]),
        hunk((20, 3), (22, 2), vec![ctx(20, 22), del(21), ctx(22, 23)]),
    ];
    assert_eq!(through_edits(&hunks, 21), 23);
}
