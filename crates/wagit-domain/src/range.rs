//! A diff range as magit parses one - `magit-range-re` and
//! `magit-split-range`.
//!
//! Two of `D`'s rows are pure rewrites of this: `r`
//! (`magit-diff-switch-range-type`) swaps the separator and `f`
//! (`magit-diff-flip-revs`) swaps the ends, and both then re-read.

use crate::GitError;
use crate::service::RefsOps;

/// Which of git's two range forms. `..` is "what `end` has that `beg`
/// does not"; `...` is the symmetric form, which diffs from the merge
/// base rather than from `beg` itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Separator {
    DotDot,
    DotDotDot,
}

impl Separator {
    pub fn text(self) -> &'static str {
        match self {
            Separator::DotDot => "..",
            Separator::DotDotDot => "...",
        }
    }

    /// `magit-diff-switch-range-type`: `..` becomes `...` and back.
    pub fn switched(self) -> Self {
        match self {
            Separator::DotDot => Separator::DotDotDot,
            Separator::DotDotDot => Separator::DotDot,
        }
    }
}

/// Either side may be absent, which is what `revA..` and `..revB` mean -
/// `magit--split-range-raw` requires only that *one* of them is there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Range {
    pub beg: Option<String>,
    pub separator: Separator,
    pub end: Option<String>,
}

/// `magit-range-re`: `\`\([^ \t]*[^.]\)?\(\.\.\.?\)\([^.][^ \t]*\)?\'`.
///
/// Written out rather than run as a regex because the character classes
/// make the separator unambiguous: the left side cannot end in a dot and
/// the right side cannot begin with one, so the dots between them are
/// exactly one maximal run, of length two or three. A run of four or more
/// matches nothing, as the regex matches nothing.
pub fn parse(spec: &str) -> Option<Range> {
    if spec.contains(' ') || spec.contains('\t') {
        return None;
    }
    let start = spec.find("..")?;
    let dots = spec[start..].chars().take_while(|c| *c == '.').count();
    let separator = match dots {
        2 => Separator::DotDot,
        3 => Separator::DotDotDot,
        _ => return None,
    };
    let beg = &spec[..start];
    let end = &spec[start + dots..];
    // A second dot run means the first was not the separator after all -
    // `a..b..c` matches neither, since `end` may not contain one.
    if end.contains('.') && end.starts_with('.') {
        return None;
    }
    let range = Range {
        beg: (!beg.is_empty()).then(|| beg.to_string()),
        separator,
        end: (!end.is_empty()).then(|| end.to_string()),
    };
    // `magit--split-range-raw`'s `(and (or beg end) ...)`: a bare `..` is
    // not a range.
    (range.beg.is_some() || range.end.is_some()).then_some(range)
}

impl Range {
    /// The spec as it would be typed, which is also the buffer's heading.
    pub fn text(&self) -> String {
        format!(
            "{}{}{}",
            self.beg.as_deref().unwrap_or(""),
            self.separator.text(),
            self.end.as_deref().unwrap_or("")
        )
    }

    /// `magit-diff-switch-range-type`.
    pub fn switched(&self) -> Range {
        Range {
            separator: self.separator.switched(),
            ..self.clone()
        }
    }

    /// `magit-diff-flip-revs`. An absent side stays absent on the other
    /// end, which is what magit's `concat` of possibly-nil match strings
    /// does: `a..` flips to `..a`.
    pub fn flipped(&self) -> Range {
        Range {
            beg: self.end.clone(),
            separator: self.separator,
            end: self.beg.clone(),
        }
    }

    /// `magit-split-range`: the two revisions to diff. An omitted side is
    /// `HEAD`, and `...` diffs from the merge base rather than from `beg`.
    pub fn resolve<S: RefsOps + ?Sized>(&self, service: &S) -> Result<(String, String), GitError> {
        let beg = self.beg.clone().unwrap_or_else(|| "HEAD".to_string());
        let end = self.end.clone().unwrap_or_else(|| "HEAD".to_string());
        match self.separator {
            Separator::DotDot => Ok((beg, end)),
            // Argument order is immaterial here and deliberately not
            // tested: `git merge-base A B` and `B A` return the same
            // commit, so swapping them is an equivalent mutation rather
            // than an uncovered one.
            Separator::DotDotDot => Ok((service.merge_base(&beg, &end)?, end)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Separator, parse};

    fn round(spec: &str) -> Option<String> {
        parse(spec).map(|r| r.text())
    }

    #[test]
    fn both_range_forms_parse_and_round_trip() {
        assert_eq!(parse("a..b").unwrap().separator, Separator::DotDot);
        assert_eq!(parse("a...b").unwrap().separator, Separator::DotDotDot);
        assert_eq!(round("a..b").as_deref(), Some("a..b"));
        assert_eq!(round("a...b").as_deref(), Some("a...b"));
    }

    /// Either side may be omitted - `magit--split-range-raw` needs only one.
    #[test]
    fn one_side_may_be_omitted() {
        assert_eq!(parse("a..").unwrap().end, None);
        assert_eq!(parse("..b").unwrap().beg, None);
        assert_eq!(round("a..").as_deref(), Some("a.."));
        assert_eq!(round("..b").as_deref(), Some("..b"));
    }

    #[test]
    fn what_is_not_a_range() {
        assert!(parse("abc").is_none(), "a bare revision");
        assert!(parse("..").is_none(), "neither side given");
        assert!(parse("a....b").is_none(), "four dots match nothing");
        assert!(parse("a..b c").is_none(), "whitespace is excluded");
    }

    #[test]
    fn switching_and_flipping_are_magits_own_rewrites() {
        assert_eq!(parse("a..b").unwrap().switched().text(), "a...b");
        assert_eq!(parse("a...b").unwrap().switched().text(), "a..b");
        assert_eq!(parse("a..b").unwrap().flipped().text(), "b..a");
        assert_eq!(
            parse("a...b").unwrap().flipped().text(),
            "b...a",
            "flipping keeps the separator"
        );
    }

    /// An absent side survives the flip on the other end, as magit's
    /// concat of possibly-nil match strings does.
    #[test]
    fn flipping_moves_an_absent_side_across() {
        assert_eq!(parse("a..").unwrap().flipped().text(), "..a");
        assert_eq!(parse("..b").unwrap().flipped().text(), "b..");
    }
}
