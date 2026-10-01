//! `m p`, `magit-merge-preview`: what merging a revision into the current
//! branch *would* produce, read with the **old-style** three-argument `git
//! merge-tree`.
//!
//! ```text
//! git merge-tree $(git merge-base <head> <rev>) <head> <rev>
//! ```
//!
//! That form is deprecated in favour of `merge-tree --write-tree`, and
//! magit uses it anyway - so wagit does too. Its output is not a patch:
//!
//! ```text
//! changed in both
//!   base   100644 de98044… f.txt
//!   our    100644 8d93904… f.txt
//!   their  100644 8948000… f.txt
//! @@ -1,3 +1,11 @@
//!  a
//! +<<<<<<< .our
//! ```
//!
//! No `diff --git` header, no `---`/`+++`, a status line with three
//! mode+sha triples under it, and the conflict markers as ordinary *added*
//! lines inside the hunk - magit paints them no differently here, which a
//! dump of a real `magit-merge-preview-mode` buffer confirms.

use wagit_domain::GitError;
use wagit_domain::types::{DiffLine, Hunk, MergePreviewFile, MergeStatus};

/// The read, in magit's own order: the merge base first, then the tree
/// merge against it.
pub fn preview(
    cwd: &std::path::Path,
    head: &str,
    rev: &str,
) -> Result<Vec<MergePreviewFile>, GitError> {
    let base = crate::commands::merge_base(cwd, head, rev)?;
    Ok(parse(&crate::commands::merge_tree(cwd, &base, head, rev)?))
}

/// merge-tree's output as wagit's rows.
///
/// The side names are magit's `pcase`: `result` and `their` name the file,
/// `our` names where it came from, `base` is the fallback when nothing
/// else did. Written out rather than run as a regex, like the reflog and
/// range parsers.
pub fn parse(text: &str) -> Vec<MergePreviewFile> {
    let mut files: Vec<MergePreviewFile> = Vec::new();
    for line in text.lines() {
        if let Some(status) = MergeStatus::from_line(line) {
            files.push(MergePreviewFile {
                status,
                path: String::new(),
                old_path: None,
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            // Output before any status line, which merge-tree does not
            // produce - skipped rather than guessed at.
            continue;
        };
        if let Some((side, name)) = triple(line) {
            match side {
                "result" | "their" => file.path = name.to_string(),
                "our" => file.old_path = Some(name.to_string()),
                "base" if file.path.is_empty() => file.path = name.to_string(),
                _ => {}
            }
            continue;
        }
        if line.starts_with("@@") {
            if let Some(hunk) = header(line) {
                file.hunks.push(hunk);
            }
            continue;
        }
        if let Some(hunk) = file.hunks.last_mut() {
            body(hunk, line);
        }
    }
    for file in &mut files {
        // magit keeps `orig` separate from `file` and its heading only
        // shows an arrow when they differ - which for merge-tree is a
        // rename conflict rather than the ordinary case.
        if file.old_path.as_deref() == Some(file.path.as_str()) {
            file.old_path = None;
        }
        if file.path.is_empty() {
            file.path = file.old_path.take().unwrap_or_default();
        }
    }
    files
}

/// `  <side> <mode> <sha> <name>`, magit's
/// `^  \([^ ]+\) +[0-9]\{6\} \([a-z0-9]\{40,\}\) \(.+\)$`.
///
/// The name is everything after *one* space following the sha, as that
/// regexp reads it - a path with a space in it is one field, and
/// `split_whitespace` would have cut it in two.
fn triple(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("  ")?;
    let (side, rest) = field(rest)?;
    let (mode, rest) = field(rest)?;
    let (sha, name) = rest.split_once(' ')?;
    let sane = mode.len() == 6
        && mode.bytes().all(|byte| byte.is_ascii_digit())
        && sha.len() >= 40
        && sha.bytes().all(|byte| byte.is_ascii_hexdigit());
    sane.then_some((side, name))
}

/// One space-delimited field and the rest, with the run of spaces between
/// them consumed - magit's ` +` between the side and the mode.
fn field(text: &str) -> Option<(&str, &str)> {
    let end = text.find(' ')?;
    Some((&text[..end], text[end..].trim_start_matches(' ')))
}

/// `@@ -a,b +c,d @@`, where a count of 1 may be omitted.
fn header(line: &str) -> Option<Hunk> {
    fn range(text: &str) -> Option<(u32, u32)> {
        let mut parts = text.split(',');
        let start = parts.next()?.parse().ok()?;
        Some((
            start,
            parts.next().map_or(1, |count| count.parse().unwrap_or(1)),
        ))
    }
    let body = line.trim_start_matches('@');
    let body = body.split('@').next()?.trim();
    let mut old = None;
    let mut new = None;
    for part in body.split_whitespace() {
        if let Some(rest) = part.strip_prefix('-') {
            old = range(rest);
        } else if let Some(rest) = part.strip_prefix('+') {
            new = range(rest);
        }
    }
    let ((old_start, old_count), (new_start, new_count)) = (old?, new?);
    Some(Hunk {
        old_start,
        old_count,
        new_start,
        new_count,
        lines: Vec::new(),
    })
}

/// One body line, numbered from the hunk header as an ordinary diff is.
///
/// The conflict markers arrive as `+<<<<<<< .our` and are kept as plain
/// additions: magit's washer gives them no special treatment here, unlike
/// the combined diff of an actually-conflicted file.
fn body(hunk: &mut Hunk, line: &str) {
    let old_lineno = hunk.old_start
        + count(hunk, |line| {
            matches!(line, DiffLine::Del { .. } | DiffLine::Context { .. })
        });
    let new_lineno = hunk.new_start
        + count(hunk, |line| {
            matches!(line, DiffLine::Add { .. } | DiffLine::Context { .. })
        });
    let (sign, text) = line.split_at(line.chars().next().map_or(0, char::len_utf8));
    let text = text.to_string();
    hunk.lines.push(match sign {
        "+" => DiffLine::Add { text, new_lineno },
        "-" => DiffLine::Del { text, old_lineno },
        " " => DiffLine::Context {
            text,
            old_lineno,
            new_lineno,
        },
        "\\" => DiffLine::NoNewline,
        // Anything else is not hunk body - merge-tree emits none, but a
        // line that is neither is not silently numbered as one.
        _ => return,
    });
}

fn count(hunk: &Hunk, of: impl Fn(&DiffLine) -> bool) -> u32 {
    hunk.lines.iter().filter(|line| of(line)).count() as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The dumped output of a real `git merge-tree`, against the buffer a
    /// real `magit-merge-preview-mode` renders from it:
    ///
    /// ```text
    /// new file   added.txt (added in remote)
    /// @@ -0,0 +1 @@
    /// +new on topic
    /// changed    f.txt (changed in both)
    /// @@ -1,4 +1,8 @@
    /// ```
    const DUMPED: &str = "\
added in remote
  their  100644 65b6f837e731e04fd83ce2101b129b01012aeff2 added.txt
@@ -0,0 +1 @@
+new on topic
changed in both
  base   100644 de980441c3ab03a8c07dda1ad27b8a11f39deb1e f.txt
  our    100644 1beb055dbaf0cda2ec0d8ae42ea7d6c1c3f5c749 f.txt
  their  100644 84ec588a3e741d97f854a2efff73dfb3d40300b0 f.txt
@@ -1,4 +1,8 @@
 a
 b
+<<<<<<< .our
 OURS
+=======
+THEIRS
+>>>>>>> .their
 c
";

    #[test]
    fn each_status_line_starts_a_file() {
        let files = parse(DUMPED);

        assert_eq!(
            files
                .iter()
                .map(|file| (file.status, file.path.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (MergeStatus::AddedInRemote, "added.txt"),
                (MergeStatus::ChangedInBoth, "f.txt"),
            ]
        );
    }

    /// magit's heading words, three of which no ordinary diff uses.
    #[test]
    fn the_status_words_are_magits_own() {
        assert_eq!(MergeStatus::AddedInRemote.word(), "new file");
        assert_eq!(MergeStatus::ChangedInBoth.word(), "changed");
        assert_eq!(MergeStatus::RemovedInLocal.word(), "removed");
        assert_eq!(MergeStatus::Merged.word(), "merged");
        assert_eq!(
            MergeStatus::ChangedInBoth.long(),
            Some("changed in both"),
            "repeated after the path"
        );
        assert_eq!(
            MergeStatus::Merged.long(),
            None,
            "magit sets long-status to nil for this one alone"
        );
    }

    /// The `our` name is where the file came *from*, and is dropped when
    /// it is the same path - which it is unless the merge renames.
    #[test]
    fn an_unchanged_name_is_not_an_arrow() {
        let files = parse(DUMPED);

        assert_eq!(files[1].old_path, None);
    }

    #[test]
    fn a_renamed_side_keeps_both_names() {
        let files = parse(
            "changed in both\n\
             \x20 base   100644 de980441c3ab03a8c07dda1ad27b8a11f39deb1e old.txt\n\
             \x20 our    100644 1beb055dbaf0cda2ec0d8ae42ea7d6c1c3f5c749 old.txt\n\
             \x20 their  100644 84ec588a3e741d97f854a2efff73dfb3d40300b0 new.txt\n",
        );

        assert_eq!(files[0].path, "new.txt");
        assert_eq!(files[0].old_path.as_deref(), Some("old.txt"));
    }

    /// The conflict markers are ordinary added lines here, and the body is
    /// numbered from the header as any hunk is.
    #[test]
    fn the_hunk_body_is_an_ordinary_one() {
        let files = parse(DUMPED);
        let hunk = &files[1].hunks[0];

        assert_eq!(
            (
                hunk.old_start,
                hunk.old_count,
                hunk.new_start,
                hunk.new_count
            ),
            (1, 4, 1, 8)
        );
        assert_eq!(
            hunk.lines
                .iter()
                .map(|line| match line {
                    DiffLine::Add { text, new_lineno } => format!("+{new_lineno} {text}"),
                    DiffLine::Context {
                        text,
                        old_lineno,
                        new_lineno,
                    } => format!(" {old_lineno}/{new_lineno} {text}"),
                    DiffLine::Del { text, old_lineno } => format!("-{old_lineno} {text}"),
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>(),
            vec![
                " 1/1 a",
                " 2/2 b",
                "+3 <<<<<<< .our",
                " 3/4 OURS",
                "+5 =======",
                "+6 THEIRS",
                "+7 >>>>>>> .their",
                " 4/8 c",
            ]
        );
    }

    /// A file with no hunk at all - `merged`, which merge-tree reports
    /// with a `result` line and nothing else.
    #[test]
    fn a_merged_file_is_a_heading_on_its_own() {
        let files = parse(
            "merged\n\
             \x20 result 100644 65b6f837e731e04fd83ce2101b129b01012aeff2 clean.txt\n",
        );

        assert_eq!(files[0].status, MergeStatus::Merged);
        assert_eq!(files[0].path, "clean.txt");
        assert!(files[0].hunks.is_empty());
    }

    /// A path with a space in it: the name is the rest of the line, not
    /// the fourth whitespace-separated field.
    #[test]
    fn a_path_with_a_space_survives() {
        let files = parse(
            "added in remote\n\
             \x20 their  100644 65b6f837e731e04fd83ce2101b129b01012aeff2 two words.txt\n",
        );

        assert_eq!(files[0].path, "two words.txt");
    }
}
