//! The right-hand margin magit prints beside a commit row: the author's
//! name and how long ago the commit was made - or, under the log
//! buffer's shortstat style (`L x`), that commit's changed-line counts
//! instead of both.
//!
//! This is `magit-margin.el`'s `magit--age` plus
//! `magit-log-format-author-margin` and
//! `magit-log-format-shortstat-margin`, ported.
//! `magit-log-format-margin` is the `if` between the last two, and it
//! tests the shortstat flag *before* the style - see
//! [`wagit_view::Margin::shortstat`]. It is presentation - nothing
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

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
use wagit_domain::types::ShortStat;
use wagit_view::{Margin, MarginStyle};

/// `magit-log-margin-width`, which magit calls to turn the WIDTH field into
/// a number: the author column plus its separating space, then two digits,
/// a trailing space, and either one character or the longest unit name.
///
/// A free function rather than a method because [`Margin`] is the
/// app-render contract's type, and computing a *rendered* width is this
/// layer's business.
pub fn width(margin: Margin) -> usize {
    // `magit-log-margin-width`'s own first clause: with the shortstat
    // style on it returns a bare 16 and never looks at the AUTHOR or
    // STYLE fields at all. Reproduced as the same early return rather
    // than folded into the arithmetic below, because it is not a term of
    // that sum - it replaces it.
    //
    // 16 is one column wider than the 15 columns `"%5s %5s%4s"` actually
    // fills. That is magit's own inconsistency,
    // the same kind already recorded for `"%2d%-4c"` being 6 columns
    // where the width said 4 - except in this direction Emacs leaves the
    // spare column blank rather than clipping. See `render`.
    if margin.shortstat {
        return SHORTSTAT_WIDTH;
    }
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
        // `magit-log-margin-width`'s own STYLE branch for a string style
        // is `(length (format-time-string style))` - measured, not a
        // literal in magit's source. See `DATE_WIDTH`.
        MarginStyle::Date => DATE_WIDTH,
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
    // Measured in display columns throughout - a char count undercounts an
    // author name holding CJK or emoji, both letting a too-wide name
    // through the `<= width` check and, in the pad branch, padding on
    // Rust's own char-counted `width$` rather than the columns actually
    // used.
    let used = text.width();
    if used <= width {
        let mut out = text.to_string();
        out.push_str(&" ".repeat(width - used));
        return out;
    }
    if width == 0 {
        return String::new();
    }
    let ellipsis_width = UnicodeWidthChar::width('…').unwrap_or(1);
    let budget = width.saturating_sub(ellipsis_width);
    let mut consumed = 0usize;
    let kept: String = text
        .chars()
        .take_while(|c| {
            let cw = UnicodeWidthChar::width(*c).unwrap_or(0);
            if consumed + cw > budget {
                false
            } else {
                consumed += cw;
                true
            }
        })
        .collect();
    // A wide character straddling the budget boundary is dropped whole
    // (never split), which can leave `consumed` one column under `budget`
    // - pad that back so the ellipsised result still fills exactly
    // `width` columns, matching the pad branch above.
    let mut out = format!("{kept}…");
    out.push_str(&" ".repeat(width.saturating_sub(consumed + ellipsis_width)));
    out
}

/// One commit row's margin: the author fitted to its column, a space, then
/// either the age right-aligned in two digits followed by its unit, or -
/// under [`MarginStyle::Date`] - an absolute date.
///
/// `now` and `date` are both seconds since the epoch, `utc_offset_seconds`
/// is the *viewer's* current UTC offset (only read under `Date`; every
/// other style is a relative age and needs no time zone at all). A commit
/// dated in the future (a skewed clock, a rebased date) reads as an age
/// rather than a negative one under `Age`/`Abbreviated`, because
/// `magit--age` takes the absolute difference. The result is always
/// exactly [`width`] columns.
///
/// Magit's own format string is *wider* than the width it computes -
/// `"%2d%-4c"` is 6 columns where `magit-log-margin-width` budgeted 4 - and
/// it gets away with that because an Emacs margin simply clips whatever
/// does not fit. A TUI has no separate margin area to clip against, so wagit
/// produces the visible result directly rather than reproducing the
/// overhang and cutting it again.
pub fn render(
    margin: Margin,
    author: &str,
    date: i64,
    now: i64,
    utc_offset_seconds: i32,
    shortstat: Option<Option<ShortStat>>,
) -> Vec<Segment> {
    // `magit-log-format-margin` asks this *before* it looks at the style,
    // so the shortstat replaces the author and the age rather than
    // joining them.
    if margin.shortstat {
        return render_shortstat(shortstat.flatten());
    }
    vec![Segment {
        text: render_age(margin, author, date, now, utc_offset_seconds),
        face: Face::Plain,
    }]
}

/// One run of the margin, and the face magit paints it in.
///
/// The margin was a bare `String` until the shortstat style landed, since
/// every other style is drawn in one colour. Magit faces this one's two
/// counts with `magit-diffstat-added`/`magit-diffstat-removed` - the same
/// pair a diffstat row's own `+`/`-` marks already use here - and the
/// colouring is most of what makes the column readable at a glance, so it
/// is reproduced rather than flattened to the surrounding dim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub face: Face,
}

/// Which colour a [`Segment`] takes. Resolved against the theme by the
/// caller, so this module stays free of one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// The margin's own dim - every non-shortstat style, and the
    /// shortstat's unfaced file count.
    Plain,
    /// `magit-diffstat-added`.
    Added,
    /// `magit-diffstat-removed`.
    Removed,
}

/// `magit-log-format-shortstat-margin`'s `(format "%5s %5s%4s" ...)`.
///
/// The three fields are the insertion count with a `+`, the deletion count
/// with a `-`, and the bare file count - and **an absent count renders as
/// the empty string rather than a zero**, which is why the two counts are
/// `Option`s all the way from the parse: a commit that only changes a
/// file's mode really does print `0+`/`0-`, and one that only adds lines
/// prints nothing at all in the deletions field.
///
/// `None` - git reported no shortstat, or reported something that is not
/// one - is magit's `""`, a blank margin. It is still padded to
/// [`SHORTSTAT_WIDTH`], because every caller reserves that many columns.
fn render_shortstat(stat: Option<ShortStat>) -> Vec<Segment> {
    let Some(stat) = stat else {
        return vec![Segment {
            text: " ".repeat(SHORTSTAT_WIDTH),
            face: Face::Plain,
        }];
    };
    let added = stat.insertions.map(|n| format!("{n}+")).unwrap_or_default();
    let removed = stat.deletions.map(|n| format!("{n}-")).unwrap_or_default();
    // `%5s` right-aligns, so the pad belongs to the *left* of each count -
    // which is why the padding is its own Plain segment rather than part
    // of the faced one. Magit's own `magit--propertize-face` wraps the
    // count alone for the same reason.
    let mut segments = vec![
        Segment {
            text: " ".repeat(SHORTSTAT_FIELD.saturating_sub(added.chars().count())),
            face: Face::Plain,
        },
        Segment {
            text: added,
            face: Face::Added,
        },
        Segment {
            // The literal space between the two `%5s` fields.
            text: format!(
                " {}",
                " ".repeat(SHORTSTAT_FIELD.saturating_sub(removed.chars().count()))
            ),
            face: Face::Plain,
        },
        Segment {
            text: removed,
            face: Face::Removed,
        },
    ];
    // `%4s`, unfaced in magit - the file count is context for the two
    // numbers beside it rather than a third measurement.
    let files = stat.files.to_string();
    segments.push(Segment {
        text: format!(
            "{}{files}",
            " ".repeat(SHORTSTAT_FILES.saturating_sub(files.chars().count()))
        ),
        face: Face::Plain,
    });
    // `magit-log-margin-width` budgets one column more than `"%5s
    // %5s%4s"` fills, so the ordinary case pads; but a count of five
    // digits or more overflows its own `%5s` field and the format runs
    // *past* the budget instead. Emacs draws the margin in a real window
    // margin and clips whatever does not fit; wagit has one grid and
    // `append_margin` has already reserved exactly `width` columns for
    // this, so it has to produce that many itself - the same resolution
    // this module already applies in the other direction to magit's
    // over-wide `"%2d%-4c"`.
    //
    // **Not a theoretical case, and not merely cosmetic.** A commit
    // touching 10 000+ lines - an initial import, a vendored tree, a
    // regenerated lockfile - would otherwise draw a row one column wider
    // than the frame, and `view::hscroll_for_selection` measures the
    // selected row against the frame width: selecting that one commit
    // would pan *every* row in the buffer a column left.
    fit_exactly(segments, SHORTSTAT_WIDTH)
}

/// Pads or truncates `segments` so their texts total exactly `width`
/// display columns, dropping whole segments once the budget is spent.
///
/// Truncation is from the right, which is the end an Emacs window margin
/// clips: the margin's text is laid out from its left edge, so what runs
/// past the far edge is what disappears.
fn fit_exactly(segments: Vec<Segment>, width: usize) -> Vec<Segment> {
    let mut used = 0usize;
    let mut out: Vec<Segment> = Vec::with_capacity(segments.len() + 1);
    for segment in segments {
        if used >= width {
            break;
        }
        let room = width - used;
        let columns = segment.text.width();
        if columns <= room {
            used += columns;
            out.push(segment);
        } else {
            // A wide character straddling the boundary is dropped whole
            // rather than split, exactly as `fit` above does - so this
            // can land under `room` and the pad below makes it up.
            let mut taken = 0usize;
            let text: String = segment
                .text
                .chars()
                .take_while(|c| {
                    let cw = UnicodeWidthChar::width(*c).unwrap_or(0);
                    (taken + cw <= room).then(|| taken += cw).is_some()
                })
                .collect();
            used += taken;
            out.push(Segment {
                text,
                face: segment.face,
            });
        }
    }
    if used < width {
        out.push(Segment {
            text: " ".repeat(width - used),
            face: Face::Plain,
        });
    }
    out
}

/// `magit-log-margin-width`'s shortstat clause, verbatim.
const SHORTSTAT_WIDTH: usize = 16;
/// The `%5s` the two counts are each right-aligned in.
const SHORTSTAT_FIELD: usize = 5;
/// The `%4s` the file count is right-aligned in.
const SHORTSTAT_FILES: usize = 4;

/// `magit-log-format-author-margin` - the author fitted to its column, a
/// space, then the age or an absolute date.
fn render_age(
    margin: Margin,
    author: &str,
    date: i64,
    now: i64,
    utc_offset_seconds: i32,
) -> String {
    let author_columns = if margin.details {
        margin.author_width + 1
    } else {
        0
    };
    let value_width = width(margin) - author_columns;
    let value = if margin.style == MarginStyle::Date {
        format_date(date, utc_offset_seconds)
    } else {
        let abbreviated = margin.style == MarginStyle::Abbreviated;
        let (count, unit) = age(now - date, abbreviated);
        // Magit's two format strings differ by one space: `"%2d%-Nc"` runs
        // the abbreviation straight onto the digits (`" 3d"`), `"%2d %-Ns"`
        // puts a gap before a spelled-out unit (`" 3 days"`).
        let gap = if abbreviated { "" } else { " " };
        let unit_width = value_width - 2 - gap.len();
        format!("{count:>2}{gap}{unit:<unit_width$}")
    };
    if !margin.details {
        return value;
    }
    format!("{} {value}", fit(author, margin.author_width))
}

/// `format-time-string`'s own fallback for `magit-cycle-margin-style`'s
/// third position - see [`MarginStyle::Date`]. `date` is an absolute
/// instant; `utc_offset_seconds` is resolved once per frame from the
/// viewer's *current* time zone (`jiff::tz::TimeZone::system`, read where
/// the frame's own clock already is - see `render::render`) and applied
/// here as a fixed offset, which is what keeps this function itself pure
/// and testable with an explicit offset rather than the live system zone.
/// That mirrors `format-time-string`'s own behaviour without a ZONE
/// argument: it converts an absolute TIME using the *current* zone rule,
/// not whatever rule was in force back when the commit was made.
///
/// A `date`/`utc_offset_seconds` pair jiff cannot represent (git in
/// principle allows a commit timestamp jiff's supported range does not -
/// see `Timestamp::from_second`'s own bounds) falls back to
/// [`DATE_WIDTH`] spaces rather than an empty string, keeping [`render`]'s
/// "always exactly `width` columns" invariant even on input no real `git`
/// history will ever actually produce.
fn format_date(epoch_seconds: i64, utc_offset_seconds: i32) -> String {
    let offset =
        jiff::tz::Offset::from_seconds(utc_offset_seconds).unwrap_or(jiff::tz::Offset::UTC);
    let Ok(timestamp) = jiff::Timestamp::from_second(epoch_seconds) else {
        return " ".repeat(DATE_WIDTH);
    };
    timestamp
        .to_zoned(jiff::tz::TimeZone::fixed(offset))
        .strftime("%Y-%m-%d %H:%M ")
        .to_string()
}

/// `"%Y-%m-%d %H:%M "` formats to 17 columns for any year magit or wagit
/// will ever render a commit date in (`YYYY-MM-DD HH:MM ` - 10 + 1 + 5 +
/// 1) - measured once rather than repeated at each of its two call sites.
const DATE_WIDTH: usize = 17;

#[cfg(test)]
mod tests {
    use super::*;

    /// The margin as one string. Every style but the shortstat one
    /// produces a single `Plain` segment, so these tests - which are
    /// about the author-and-age half - read it back the way they did
    /// before the shortstat style needed per-run faces.
    fn rendered(margin: Margin, author: &str, date: i64, now: i64, offset: i32) -> String {
        render(margin, author, date, now, offset, None)
            .into_iter()
            .map(|segment| segment.text)
            .collect()
    }

    const STATUS: Margin = Margin {
        style: MarginStyle::Abbreviated,
        details: true,
        author_width: 18,
        shortstat: false,
    };
    const LOG: Margin = Margin {
        style: MarginStyle::Age,
        details: true,
        author_width: 18,
        shortstat: false,
    };

    const LOG_NO_DETAILS: Margin = Margin {
        style: MarginStyle::Age,
        details: false,
        author_width: 18,
        shortstat: false,
    };

    const DATE: Margin = Margin {
        style: MarginStyle::Date,
        details: true,
        author_width: 18,
        shortstat: false,
    };

    /// A worked example against a fact independent of this code: the UNIX
    /// epoch is 1970-01-01 00:00:00 UTC, so a two-hour offset reads
    /// 02:00 the same calendar day - not derived from `format_date` the
    /// way a tautological test would be.
    #[test]
    fn a_date_style_margin_reads_the_commits_moment_in_the_given_offset() {
        let utc = rendered(DATE, "developer", 0, 0, 0);
        assert!(
            utc.starts_with("developer") && utc.trim_end().ends_with("1970-01-01 00:00"),
            "{utc}"
        );

        let two_hours_east = rendered(DATE, "developer", 0, 0, 2 * 3600);
        assert!(
            two_hours_east.trim_end().ends_with("1970-01-01 02:00"),
            "{two_hours_east}"
        );

        // `render`'s `now` is only ever consulted for a relative age -
        // under `Date` the commit's own instant is what is formatted, so
        // moving `now` changes nothing.
        let later_now = rendered(DATE, "developer", 0, 86_400 * 400, 0);
        assert_eq!(utc, later_now, "Date does not read `now` at all");
    }

    /// A timestamp outside jiff's supported range - unreachable through any
    /// real `git` history, but `render`'s "always exactly `width` columns"
    /// invariant has to hold on it anyway.
    #[test]
    fn a_date_style_margin_pads_rather_than_shrinks_on_an_unrepresentable_timestamp() {
        let line = rendered(DATE, "developer", i64::MAX, 0, 0);
        assert_eq!(line.chars().count(), width(DATE), "{line:?}");
    }

    /// `magit-toggle-margin-details` drops the author, and the columns it
    /// occupied go with it - AUTHOR is what decides whether that half of
    /// the margin exists, not just whether it is blank.
    #[test]
    fn details_off_drops_the_author_column_and_its_width() {
        let now = 86_400 * 3;

        let with = rendered(LOG, "developer", 0, now, 0);
        let without = rendered(LOG_NO_DETAILS, "developer", 0, now, 0);

        assert!(with.contains("developer"));
        assert!(!without.contains("developer"), "{without:?}");
        assert_eq!(with.chars().count(), width(LOG));
        assert_eq!(without.chars().count(), width(LOG_NO_DETAILS));
        assert_eq!(width(LOG) - width(LOG_NO_DETAILS), 19, "18 + its space");
    }

    /// `render`'s own doc comment promises the result "is always exactly
    /// `[width]` columns" - a real invariant, since the margin is drawn at
    /// the row's right edge and a row that runs long or short there throws
    /// off every row below it. `fit` measures both the decision to
    /// truncate and how much text survives in *characters*, not display
    /// columns, so an author name holding CJK - developer names routinely
    /// do - can overshoot the column it is meant to fit into while
    /// satisfying the character check.
    #[test]
    fn a_wide_character_author_name_still_fills_exactly_its_column() {
        let name = "开发者".repeat(4); // 12 characters, 24 display columns

        let with_details = rendered(LOG, &name, 0, 0, 0);

        assert_eq!(
            with_details.width(),
            width(LOG),
            "{with_details:?} is not exactly {} columns wide",
            width(LOG)
        );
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
        let line = rendered(STATUS, "Jun Chen", 1_000_000, 1_000_000 + 86_400 * 3, 0);
        assert_eq!(line, "Jun Chen            3d ");
        assert_eq!(line.chars().count(), width(STATUS));
    }

    /// A spelled-out unit gets a space before it, as `"%2d %-11s"` does -
    /// `" 3 days"`, not `" 3days"`.
    #[test]
    fn the_log_margin_spells_the_unit_out_after_a_space() {
        let line = rendered(LOG, "Jun Chen", 1_000_000, 1_000_000 + 86_400 * 3, 0);
        assert_eq!(line, "Jun Chen            3 days    ");
        assert_eq!(line.chars().count(), width(LOG));
    }

    #[test]
    fn a_long_author_is_truncated_into_its_column() {
        let line = rendered(STATUS, "A Very Long Contributor Name", 0, 0, 0);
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
        for margin in [STATUS, LOG, DATE] {
            for author in ["", "x", "A Very Long Contributor Name"] {
                for ago in [0, 59, 3600, 86_400 * 400] {
                    assert_eq!(
                        rendered(margin, author, 0, ago, 0).chars().count(),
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
        let line = rendered(STATUS, "x", 1_000_000 + 3600, 1_000_000, 0);
        assert!(line.trim_end().ends_with(" 1h"), "{line:?}");
    }

    const SHORTSTAT: Margin = Margin {
        // Both of these are ignored under the shortstat style, and the
        // tests below are what says so: `magit-log-margin-width`'s
        // shortstat clause returns before it reads either.
        style: MarginStyle::Age,
        details: true,
        author_width: 18,
        shortstat: true,
    };

    fn shortstat_text(stat: Option<ShortStat>) -> String {
        render(SHORTSTAT, "developer", 0, 0, 0, Some(stat))
            .into_iter()
            .map(|segment| segment.text)
            .collect()
    }

    /// `(format "%5s %5s%4s" "12+" "4-" "3")`, padded out to the 16
    /// columns `magit-log-margin-width` budgets for it.
    #[test]
    fn a_shortstat_margin_is_magits_own_three_fields() {
        assert_eq!(
            shortstat_text(Some(ShortStat {
                files: 3,
                insertions: Some(12),
                deletions: Some(4),
            })),
            "  12+    4-   3 "
        );
    }

    /// An absent count is `""`, not `"0"` - magit's `(if add (format
    /// "%s+" add) "")` over a match group that did not participate. The
    /// zero case beside it is a real commit (a mode-only change), so the
    /// two must not collapse.
    #[test]
    fn an_absent_count_is_blank_where_a_zero_count_is_printed() {
        let absent = shortstat_text(Some(ShortStat {
            files: 1,
            insertions: Some(1),
            deletions: None,
        }));
        let zero = shortstat_text(Some(ShortStat {
            files: 1,
            insertions: Some(0),
            deletions: Some(0),
        }));
        assert_eq!(absent, "   1+         1 ");
        assert_eq!(zero, "   0+    0-   1 ");
        assert_ne!(absent, zero);
    }

    /// git prints nothing for an empty commit, which magit's own `if-let`
    /// turns into an empty margin rather than an error. It still occupies
    /// its columns, because the row reserved them.
    #[test]
    fn a_commit_git_reported_nothing_for_gets_a_blank_margin() {
        let blank = shortstat_text(None);
        assert!(blank.chars().all(|c| c == ' '), "{blank:?}");
        assert_eq!(blank.chars().count(), width(SHORTSTAT));
    }

    /// `magit-log-margin-width`'s shortstat clause is a bare `16` that
    /// never reaches the AUTHOR or STYLE fields - so neither toggling
    /// details nor cycling the style moves the column.
    #[test]
    fn the_shortstat_width_ignores_the_author_and_style_fields() {
        assert_eq!(width(SHORTSTAT), 16);
        for details in [true, false] {
            for style in [
                MarginStyle::Age,
                MarginStyle::Abbreviated,
                MarginStyle::Date,
            ] {
                let margin = Margin {
                    style,
                    details,
                    author_width: 18,
                    shortstat: true,
                };
                assert_eq!(width(margin), 16, "{margin:?}");
            }
        }
    }

    /// The invariant every other style already keeps: exactly `width`
    /// columns, whatever the numbers are.
    #[test]
    fn a_shortstat_margin_is_always_exactly_its_own_width() {
        for stat in [
            None,
            Some(ShortStat {
                files: 1,
                insertions: None,
                deletions: None,
            }),
            Some(ShortStat {
                files: 9999,
                insertions: Some(99_999),
                deletions: Some(99_999),
            }),
        ] {
            let text = shortstat_text(stat);
            assert_eq!(text.width(), width(SHORTSTAT), "{stat:?} rendered {text:?}");
        }
    }

    /// A count of five digits or more overflows its own `%5s` field, so
    /// the format runs past the 16 columns `magit-log-margin-width`
    /// budgets. Emacs clips that at the margin's edge; wagit must too,
    /// because `append_margin` has already reserved exactly 16 columns
    /// and truncated the summary to fit around them.
    ///
    /// Left unclipped the row is wider than the frame, and
    /// `view::hscroll_for_selection` measures the *selected* row against
    /// the frame width - so selecting a commit that touched 10 000+ lines
    /// pans every other row in the buffer one column left.
    ///
    /// **Both counts have to be five digits.** The fields are
    /// `max(5, add) + 1 + max(5, del) + max(4, files)`, so one six-column
    /// count still totals exactly 16 and the unclipped version passes -
    /// the first cut of this test used `12345`/none and proved nothing.
    #[test]
    fn a_five_digit_count_is_clipped_rather_than_widening_the_row() {
        let text = shortstat_text(Some(ShortStat {
            files: 1,
            insertions: Some(99_999),
            deletions: Some(99_999),
        }));
        assert_eq!(text.width(), width(SHORTSTAT), "{text:?}");
        // The overflowing counts still lead, as magit's left-aligned
        // margin text does - it is the far end that is lost.
        assert!(text.starts_with("99999+ 99999-"), "{text:?}");
    }

    /// The counts are faced and the file count is not - magit wraps only
    /// the two numbers in `magit--propertize-face`. Asserting the joined
    /// text alone would pass with every segment `Plain`.
    #[test]
    fn only_the_two_counts_carry_a_face() {
        let segments = render(
            SHORTSTAT,
            "developer",
            0,
            0,
            0,
            Some(Some(ShortStat {
                files: 3,
                insertions: Some(12),
                deletions: Some(4),
            })),
        );
        let faced: Vec<(&str, Face)> = segments
            .iter()
            .filter(|s| s.face != Face::Plain)
            .map(|s| (s.text.as_str(), s.face))
            .collect();
        assert_eq!(faced, vec![("12+", Face::Added), ("4-", Face::Removed)]);
    }

    /// With the style off the margin is one unfaced run, exactly as it
    /// was before the shortstat style needed segments at all.
    #[test]
    fn every_other_style_is_a_single_plain_segment() {
        let segments = render(LOG, "developer", 0, 86_400 * 3, 0, None);
        assert_eq!(segments.len(), 1);
        assert_eq!(segments[0].face, Face::Plain);
    }
}
