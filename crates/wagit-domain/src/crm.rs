//! `crm-separator`: how Emacs' `completing-read-multiple` turns one typed
//! line into several answers.
//!
//! Magit reaches this reader from several places that have nothing to do
//! with each other - `magit-sparse-checkout-set`/`-add`'s directories,
//! `magit-read-files`' pathspec behind the diff popup's `--`, and
//! `magit-push-refspecs`' refspecs - so the rule lives here rather than
//! beside any one of them.

/// Split one typed line the way `completing-read-multiple` splits its
/// input, which is what magit reads both directory prompts with.
///
/// The rule is `(split-string input crm-separator t)` where
/// `crm-separator` is `"[ \t]*,[ \t]*"` - measured in a live Emacs, not
/// recalled, because two halves of it are easy to get backwards:
///
/// - the trailing `t` is `omit-nulls`, so `a,,b` and a trailing comma
///   drop their empty entries rather than passing `""` down to git;
/// - only whitespace *adjacent to a comma* is consumed, so a lone
///   `"  a  "` keeps its outer spaces and names a directory spelled with
///   them. Trimming the ends would be wagit inventing a rule magit hasn't
///   got.
pub fn split(input: &str) -> Vec<String> {
    let parts: Vec<&str> = input.split(',').collect();
    let last = parts.len().saturating_sub(1);
    parts
        .iter()
        .enumerate()
        .map(|(index, part)| {
            // The separator eats whitespace on both of *its* sides - so a
            // part's leading run goes only when a comma precedes it, and
            // its trailing run only when one follows.
            let part = if index == 0 {
                *part
            } else {
                part.trim_start_matches([' ', '\t'])
            };
            if index == last {
                part
            } else {
                part.trim_end_matches([' ', '\t'])
            }
        })
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::split;

    /// Every case measured against a live `(split-string s crm-separator t)`.
    #[test]
    fn the_split_matches_completing_read_multiples_own() {
        assert_eq!(split("a,,b"), vec!["a", "b"]);
        assert_eq!(split("a, b , "), vec!["a", "b"]);
        assert_eq!(split("a ,b"), vec!["a", "b"]);
        assert_eq!(split("x/y , z/"), vec!["x/y", "z/"]);
        assert!(split("").is_empty());
        assert!(split(" , ").is_empty());
    }

    /// The quirk that makes this a real rule rather than "split and trim":
    /// with no comma anywhere, the separator never matches, so nothing is
    /// trimmed off either end.
    #[test]
    fn a_lone_entrys_outer_whitespace_survives() {
        assert_eq!(split("  a  "), vec!["  a  "]);
    }
}
