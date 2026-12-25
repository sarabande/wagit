//! Parsing `git show --show-signature`'s `gpg:`-prefixed verification
//! block into a `SignatureBlock`, for the revision buffer's `=g` switch
//! (#74).
//!
//! Ported from `magit-diff-wash-signature` (`magit-diff.el:2577`), which
//! scans every `^gpg: ` line and hoists whichever one starts "Good
//! signature from" or "Can't check signature" to the section's heading -
//! inserted a second time at the top, verbatim including its own "gpg: "
//! prefix, while the original run of lines stays put as the section's
//! (folded) body. When neither pattern matches, real Magit's title stays
//! nil and the section renders with no heading emphasis at all; `parse`
//! falls back to the first line instead, so the section stays foldable in
//! a row model with no "headerless section" shape of its own - a
//! presentation divergence, not a behavioural one, since folding here
//! runs no git command either way.
//!
//! git 2.55 prints nothing at all under `--show-signature` for an
//! unsigned commit (checked by hand, not assumed - real Magit's own
//! `(looking-at "^No signature") (delete-line)` branch looks like it
//! guards against an older git that did), so "no `gpg: ` line anywhere in
//! the text" and "no signature" are the same fact here.

use wagit_domain::types::SignatureBlock;

pub fn parse(text: &str) -> Option<SignatureBlock> {
    let lines: Vec<String> = text
        .lines()
        .filter(|line| line.starts_with("gpg: "))
        .map(str::to_string)
        .collect();
    if lines.is_empty() {
        return None;
    }
    let good = lines
        .iter()
        .find(|line| line.starts_with("gpg: Good signature from"));
    let heading = good
        .or_else(|| {
            lines
                .iter()
                .find(|line| line.starts_with("gpg: Can't check signature"))
        })
        .cloned()
        .unwrap_or_else(|| lines[0].clone());
    Some(SignatureBlock {
        good: good.is_some(),
        heading,
        lines,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_gpg_lines_at_all_is_no_signature() {
        assert_eq!(
            parse("commit abc123\nAuthor: a <a@b.c>\n\n    message\n"),
            None
        );
    }

    #[test]
    fn a_good_signature_is_hoisted_to_the_heading() {
        let text = "commit abc123\n\
                     gpg: Signature made Mon 31 Aug 2026\n\
                     gpg:                using EDDSA key ABCD\n\
                     gpg: Good signature from \"Wagit Test <t@example.com>\" [ultimate]\n\
                     Author: a <a@b.c>\n";
        let block = parse(text).expect("a signature block");
        assert_eq!(
            block.heading,
            "gpg: Good signature from \"Wagit Test <t@example.com>\" [ultimate]"
        );
        assert!(block.good);
        assert_eq!(
            block.lines,
            vec![
                "gpg: Signature made Mon 31 Aug 2026",
                "gpg:                using EDDSA key ABCD",
                "gpg: Good signature from \"Wagit Test <t@example.com>\" [ultimate]",
            ]
        );
    }

    /// A missing public key still gets a heading - the *other* branch
    /// `magit-diff-wash-signature` names explicitly, and one this repo's
    /// own scratch tooling produces every time it verifies a signature it
    /// just made with a throwaway key. Not `good`: real Magit gives this
    /// heading `(italic bold)`, not `magit-signature-good`.
    #[test]
    fn cant_check_signature_is_hoisted_too_but_is_not_good() {
        let text = "commit abc123\n\
                     gpg: Signature made Mon 31 Aug 2026\n\
                     gpg:                using EDDSA key ABCD\n\
                     gpg: Can't check signature: No public key\n";
        let block = parse(text).expect("a signature block");
        assert_eq!(block.heading, "gpg: Can't check signature: No public key");
        assert!(!block.good);
    }

    /// Neither of magit's two patterns matches (a bad/expired/revoked
    /// signature, say) - real Magit shows no heading at all here; `parse`
    /// falls back to the first `gpg:` line so the section stays
    /// foldable, which is the one place this reader's shape diverges from
    /// the function it ports. Not `good` either, obviously.
    #[test]
    fn an_unrecognised_gpg_message_falls_back_to_the_first_line_and_is_not_good() {
        let text = "commit abc123\n\
                     gpg: BAD signature from \"Wagit Test <t@example.com>\"\n";
        let block = parse(text).expect("a signature block");
        assert_eq!(
            block.heading,
            "gpg: BAD signature from \"Wagit Test <t@example.com>\""
        );
        assert!(!block.good);
    }

    /// The heading is the exact matching line, not whichever line came
    /// first - "Signature made" precedes "Good signature from" in git's
    /// own output order, and picking the first line unconditionally would
    /// have passed every fixture above by accident (each one's `Good`/
    /// `Can't check` line is not first). This fixture puts the matching
    /// line in the *middle* on purpose, so the "first line" mutant fails
    /// it specifically.
    #[test]
    fn the_heading_is_the_matching_line_not_merely_the_first_one() {
        let text = "commit abc123\n\
                     gpg: Signature made Mon 31 Aug 2026\n\
                     gpg: Good signature from \"Wagit Test <t@example.com>\" [ultimate]\n\
                     gpg:                using EDDSA key ABCD\n";
        let block = parse(text).expect("a signature block");
        assert_eq!(
            block.heading,
            "gpg: Good signature from \"Wagit Test <t@example.com>\" [ultimate]"
        );
    }
}
