//! The right-hand margin magit prints beside a commit row: the author's
//! name, then how long ago the commit was made.
//!
//! This is `magit-margin.el`'s `magit--age` plus
//! `magit-log-format-author-margin`, ported. It is presentation - nothing
//! above the renderer knows a commit has an *age*, only a date - which is
//! why the "now" it measures against is supplied by the caller rather than
//! read here: that keeps every function in this module pure and testable
//! without freezing a clock.
//!
//! **The margin is off in a stock magit's status buffer.** `magit-status-margin`
//! defaults to `(nil age magit-log-margin-width t 18)` - INIT nil, hidden.
//! wagit shows it because the Doom configuration wagit is calibrated
//! against sets
//! `(t age-abbreviated magit-log-margin-width author 18)`. The log buffer
//! is the other way round: `magit-log-margin` defaults to
//! `(t age magit-log-margin-width t 18)`, on and *unabbreviated*, and that
//! config leaves it alone. So the two buffers deliberately differ - see
//! `Style`.

use wagit_view::{Margin, MarginStyle};

/// `magit-log-margin-width`, which magit calls to turn the WIDTH field into
/// a number: the author column plus its separating space, then two digits,
/// a trailing space, and either one character or the longest unit name.
///
/// A free function rather than a method because [`Margin`] is the
/// app-render contract's type, and computing a *rendered* width is this
/// layer's business.
pub fn width(margin: Margin) -> usize {
    // With details off there is no author column, and no space after it
    // either - magit's AUTHOR field decides whether that half exists at all.
    let details = if margin.details {
        margin.author_width + 1
    } else {
        0
    };
    let age = match margin.style {
        // 2 digits + trailing space + single character.
        MarginStyle::Abbreviated => 2 + 1 + 1,
        // 2 digits + trailing space + gap + the longest unit ("minutes"
        // and "seconds", both 7).
        MarginStyle::Age => 2 + 1 + 1 + LONGEST_UNIT,
    };
    details + age
}

/// The longest plural in [`AGE_SPEC`], which is what magit measures the
/// unabbreviated column by (`(apply #'max ...)` over the spec).
const LONGEST_UNIT: usize = 7; // "minutes" / "seconds"

/// `magit--age-spec`: (abbreviation, singular, plural, seconds), longest
/// unit first. The year and month weights are magit's own - the average
/// Gregorian year and month, not 365 and 30 days.
const AGE_SPEC: &[(char, &str, &str, i64)] = &[
    ('Y', "year", "years", 31_556_952),  // round(60*60*24*365.2425)
    ('M', "month", "months", 2_629_746), // round(60*60*24*30.436875)
    ('w', "week", "weeks", 604_800),
    ('d', "day", "days", 86_400),
    ('h', "hour", "hours", 3_600),
    ('m', "minute", "minutes", 60),
    ('s', "second", "seconds", 1),
];

/// `magit--age`: the largest unit that fits, and how many of it.
///
/// Magit walks the spec longest-first and stops at the first unit the age
/// is at least one of; the *last* entry (seconds) is taken whether it fits
/// or not, which is what keeps a commit made this instant from falling off
/// the end. The count is rounded, not truncated - 25 hours is "1d", and 40
/// hours is "2d".
fn age(seconds: i64, abbreviated: bool) -> (i64, String) {
    let seconds = seconds.abs();
    for (index, (abbrev, unit, units, weight)) in AGE_SPEC.iter().enumerate() {
        let last = index == AGE_SPEC.len() - 1;
        if !last && seconds / weight < 1 {
            continue;
        }
        let count = (seconds as f64 / *weight as f64).round() as i64;
        let label = if abbreviated {
            abbrev.to_string()
        } else if count == 1 {
            unit.to_string()
        } else {
            units.to_string()
        };
        return (count, label);
    }
    unreachable!("the spec's last entry is taken unconditionally")
}

/// Truncates to `width` display columns, padding with spaces when short.
///
/// Magit's `truncate-string-to-width` with an ellipsis; wagit uses the same
/// single character rather than three dots, since the column is only 18
/// wide and three of them is a sixth of it.
fn fit(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        return format!("{text:<width$}");
    }
    if width == 0 {
        return String::new();
    }
    let kept: String = text.chars().take(width - 1).collect();
    format!("{kept}…")
}

/// One commit row's margin: the author fitted to its column, a space, then
/// the age right-aligned in two digits followed by its unit.
///
/// `now` and `date` are both seconds since the epoch. A commit dated in the
/// future (a skewed clock, a rebased date) reads as an age rather than a
/// negative one, because `magit--age` takes the absolute difference.
/// The result is always exactly [`width`] columns.
///
/// Magit's own format string is *wider* than the width it computes -
/// `"%2d%-4c"` is 6 columns where `magit-log-margin-width` budgeted 4 - and
/// it gets away with that because an Emacs margin simply clips whatever
/// does not fit. A TUI has no separate margin area to clip against, so wagit
/// produces the visible result directly rather than reproducing the
/// overhang and cutting it again.
pub fn render(margin: Margin, author: &str, date: i64, now: i64) -> String {
    let abbreviated = margin.style == MarginStyle::Abbreviated;
    let (count, unit) = age(now - date, abbreviated);
    // Magit's two format strings differ by one space: `"%2d%-Nc"` runs the
    // abbreviation straight onto the digits (`" 3d"`), `"%2d %-Ns"` puts a
    // gap before a spelled-out unit (`" 3 days"`).
    let gap = if abbreviated { "" } else { " " };
    let author_columns = if margin.details {
        margin.author_width + 1
    } else {
        0
    };
    let unit_width = width(margin) - author_columns - 2 - gap.len();
    let age = format!("{count:>2}{gap}{unit:<unit_width$}");
    if !margin.details {
        return age;
    }
    format!("{} {age}", fit(author, margin.author_width))
}

#[cfg(test)]
mod tests {
    use super::*;

    const STATUS: Margin = Margin {
        style: MarginStyle::Abbreviated,
        details: true,
        author_width: 18,
    };
    const LOG: Margin = Margin {
        style: MarginStyle::Age,
        details: true,
        author_width: 18,
    };

    const LOG_NO_DETAILS: Margin = Margin {
        style: MarginStyle::Age,
        details: false,
        author_width: 18,
    };

    /// `magit-toggle-margin-details` drops the author, and the columns it
    /// occupied go with it - AUTHOR is what decides whether that half of
    /// the margin exists, not just whether it is blank.
    #[test]
    fn details_off_drops_the_author_column_and_its_width() {
        let now = 86_400 * 3;

        let with = render(LOG, "developer", 0, now);
        let without = render(LOG_NO_DETAILS, "developer", 0, now);

        assert!(with.contains("developer"));
        assert!(!without.contains("developer"), "{without:?}");
        assert_eq!(with.chars().count(), width(LOG));
        assert_eq!(without.chars().count(), width(LOG_NO_DETAILS));
        assert_eq!(width(LOG) - width(LOG_NO_DETAILS), 19, "18 + its space");
    }

    #[test]
    fn the_two_widths_are_the_ones_magit_computes() {
        // (1+ 18) + 2 + 1 + 1
        assert_eq!(width(STATUS), 23);
        // (1+ 18) + 2 + 1 + 1 + 7
        assert_eq!(width(LOG), 30);
    }

    #[test]
    fn the_largest_unit_that_fits_is_the_one_used() {
        assert_eq!(age(30, true), (30, "s".into()));
        assert_eq!(age(60 * 3, true), (3, "m".into()));
        assert_eq!(age(3600 * 5, true), (5, "h".into()));
        assert_eq!(age(86_400 * 3, true), (3, "d".into()));
        assert_eq!(age(604_800 * 2, true), (2, "w".into()));
        assert_eq!(age(2_629_746 * 4, true), (4, "M".into()));
        assert_eq!(age(31_556_952 * 2, true), (2, "Y".into()));
    }

    /// Magit rounds rather than truncating, so 25 hours is a day old and
    /// 40 hours is two - not one and one.
    #[test]
    fn the_count_is_rounded_not_truncated() {
        assert_eq!(age(3600 * 25, true), (1, "d".into()));
        assert_eq!(age(3600 * 40, true), (2, "d".into()));
    }

    /// The unabbreviated style agrees with the count, which the abbreviated
    /// one has no room to do.
    #[test]
    fn unabbreviated_units_are_singular_for_one() {
        assert_eq!(age(86_400, false), (1, "day".into()));
        assert_eq!(age(86_400 * 2, false), (2, "days".into()));
    }

    #[test]
    fn a_commit_made_this_instant_still_has_an_age() {
        assert_eq!(age(0, true), (0, "s".into()));
    }

    /// The abbreviation runs straight onto the digits, as `"%2d%-4c"` does.
    #[test]
    fn the_status_margin_is_author_then_abbreviated_age() {
        let line = render(STATUS, "Jun Chen", 1_000_000, 1_000_000 + 86_400 * 3);
        assert_eq!(line, "Jun Chen            3d ");
        assert_eq!(line.chars().count(), width(STATUS));
    }

    /// A spelled-out unit gets a space before it, as `"%2d %-11s"` does -
    /// `" 3 days"`, not `" 3days"`.
    #[test]
    fn the_log_margin_spells_the_unit_out_after_a_space() {
        let line = render(LOG, "Jun Chen", 1_000_000, 1_000_000 + 86_400 * 3);
        assert_eq!(line, "Jun Chen            3 days    ");
        assert_eq!(line.chars().count(), width(LOG));
    }

    #[test]
    fn a_long_author_is_truncated_into_its_column() {
        let line = render(STATUS, "A Very Long Contributor Name", 0, 0);
        assert!(line.starts_with("A Very Long Contr…"), "{line:?}");
        assert_eq!(
            line.chars().count(),
            width(STATUS),
            "and the whole margin stays its declared width"
        );
    }

    /// Whatever the author or the age, the margin is exactly as wide as
    /// `width` says - which is what lets a commit row reserve its columns
    /// before knowing what goes in them.
    #[test]
    fn the_margin_is_always_exactly_its_declared_width() {
        for margin in [STATUS, LOG] {
            for author in ["", "x", "A Very Long Contributor Name"] {
                for ago in [0, 59, 3600, 86_400 * 400] {
                    assert_eq!(
                        render(margin, author, 0, ago).chars().count(),
                        width(margin),
                        "{margin:?} {author:?} {ago}"
                    );
                }
            }
        }
    }

    /// A skewed clock puts a commit in the future; magit takes the absolute
    /// difference rather than printing a negative age.
    #[test]
    fn a_future_commit_reads_as_an_age_not_a_negative_one() {
        let line = render(STATUS, "x", 1_000_000 + 3600, 1_000_000);
        assert!(line.trim_end().ends_with(" 1h"), "{line:?}");
    }
}
