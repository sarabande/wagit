//! Parsing `git log -p`'s embedded per-commit diff text into structured
//! `FileEntry`/`Hunk`s, for the `--graph` **off** case (#88).
//!
//! With `--graph` on, `#87`'s own rendering leaves this text exactly as
//! git printed it - flat body rows under a leaf commit, because
//! `magit-log-wash-rev`'s washing branch (`(looking-at
//! "^\\(---\\|\n\\s\\|\ndiff\\)")`) never fires there: the graph's lane
//! columns push every line off column 0, so `^diff` never matches. Turn
//! the graph off and the identical regex *does* fire, and
//! `magit-diff-wash-diffs` turns the same raw text into real `file`/`hunk`
//! sections - which is what makes a log commit **foldable** in exactly
//! this one configuration, checked against a real Doom Magit log buffer
//! (`magit-log-setup-buffer` with `("-n3" "--decorate" "--patch")`,
//! `hidden`/`children` read off every section): `children: 1, child
//! types: (file)`, every section `hidden: nil` (expanded) by default -
//! matching the "everything expanded but Stashes" convention this
//! repository already uses everywhere else.
//!
//! This is a *second* pass over [`crate::graph::parse`]'s own flat,
//! per-line output, not a rewrite of it: `graph::parse` is what #87's
//! `--graph`-on rendering still depends on, unchanged, and grouping a
//! commit's trailing body lines back into one block is a different shape
//! of work from parsing one line at a time. [`structure`] walks the flat
//! `LogEntry` list, reconstitutes each commit's raw diff text from its
//! run of [`LogEntry::Header`] lines (their `text` fields, joined with
//! `\n` - the graph half is empty here, since `--graph` is off, so
//! nothing is lost), hands that text to [`parse`], and drops the `Header`
//! entries once consumed: they are now carried structurally on the
//! commit instead.
//!
//! **`-s`'s own `--graph`-off rendering lands here too (#89)**, as a
//! `(diffstat)` section sibling to `-p`'s own file sections, diffstat
//! first - checked against a real Doom Magit log buffer the same way as
//! above, with `("-n3" "--decorate" "--stat")` and again with `("--patch"
//! "--stat")` both on: `commit -> diffstat -> file` (no counts of its
//! own beyond the bar), and with `-p` also on, `diffstat` and the `-p`
//! file sections sit as *siblings* under the commit, diffstat drawn
//! first. [`parse_numstat`] reads that data, not `parse` below: `parse`
//! still simply skips any `--stat`/`--numstat` lines it meets ahead of
//! the first `diff --git` - see its own doc comment.

use wagit_domain::types::{ChangeKind, DiffLine, EntryMode, FileEntry, Hunk, LogEntry};

fn strip_ab_prefix(path: &str) -> &str {
    path.strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
}

fn mode_from_str(text: &str) -> Option<EntryMode> {
    Some(match text {
        "100644" => EntryMode::Regular,
        "100755" => EntryMode::Executable,
        "120000" => EntryMode::Symlink,
        "160000" => EntryMode::Gitlink,
        _ => return None,
    })
}

/// A rough, best-effort split of `diff --git a/OLD b/NEW` into its two
/// paths - git's own line, genuinely ambiguous when a path contains
/// `" b/"`, which is why every other reader here prefers `---`/`+++`/
/// `rename from`/`rename to`/`copy from`/`copy to` instead. This exists
/// only as the *fallback* for a binary file, whose block carries none of
/// those: `Binary files a/x and b/x differ` is the only other line such a
/// block has, and even that is not parsed - the path has to come from
/// here or not at all.
fn diff_git_paths(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix("diff --git a/")?;
    let at = rest.find(" b/")?;
    Some((&rest[..at], &rest[at + 3..]))
}

/// One commit's worth of `git log -p`'s raw diff text - everything after
/// its heading line, up to (but not including) the next commit's heading
/// - parsed into the files it touched.
///
/// A file entry is pushed onto the result as soon as its `diff --git`
/// line arrives, with an empty path filled in as soon as something
/// unambiguous names it - `---`/`+++`, or `rename to`/`copy to` for a
/// rename or a copy - so every later line (mode, hunks, body) has exactly
/// one place to land: `files.last_mut()`. An entry whose path was never
/// filled in (nothing recognisable followed its `diff --git` line at
/// all, which real git does not produce) is dropped rather than shown
/// with a blank name.
pub fn parse(text: &str) -> Vec<FileEntry> {
    let mut files: Vec<FileEntry> = Vec::new();

    for line in text.lines() {
        if let Some((old, new)) = line
            .starts_with("diff --git ")
            .then(|| diff_git_paths(line))
            .flatten()
        {
            files.push(FileEntry {
                // The fallback described above - overwritten the moment a
                // `---`/`+++`/rename/copy line gives an unambiguous
                // answer, which every non-binary block has.
                path: new.to_string(),
                old_path: (old != new).then(|| old.to_string()),
                kind: ChangeKind::Modified,
                mode: EntryMode::Regular,
                hunks: Vec::new(),
            });
            continue;
        }
        let Some(file) = files.last_mut() else {
            // Nothing but files has been announced yet - a `--stat`/
            // `--numstat` block ahead of the patch, or anything else this
            // parser doesn't need. Skipped, not an error: [`parse_numstat`]
            // is what reads the diffstat data instead.
            continue;
        };
        if let Some(rest) = line.strip_prefix("new file mode ") {
            file.kind = ChangeKind::Added;
            file.old_path = None;
            if let Some(mode) = mode_from_str(rest) {
                file.mode = mode;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("deleted file mode ") {
            file.kind = ChangeKind::Deleted;
            if let Some(mode) = mode_from_str(rest) {
                file.mode = mode;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("new mode ") {
            if let Some(mode) = mode_from_str(rest) {
                file.mode = mode;
            }
            continue;
        }
        if let Some(from) = line.strip_prefix("rename from ") {
            file.kind = ChangeKind::Renamed;
            file.old_path = Some(from.to_string());
            continue;
        }
        if let Some(to) = line.strip_prefix("rename to ") {
            file.path = to.to_string();
            continue;
        }
        if let Some(from) = line.strip_prefix("copy from ") {
            file.kind = ChangeKind::Copied;
            file.old_path = Some(from.to_string());
            continue;
        }
        if let Some(to) = line.strip_prefix("copy to ") {
            file.path = to.to_string();
            continue;
        }
        // `index <old>..<new>[ <mode>]` - the mode is present only when
        // it is the *same* on both sides (git's own rule: a mode change
        // gets its own `old mode`/`new mode` pair instead, which a real
        // `new file`/`deleted file`/plain-modify block never combines
        // with a mode-bearing `index` line - checked against real git
        // output, not assumed, which is why this can apply unconditionally
        // rather than only when nothing more specific has answered yet).
        if let Some(rest) = line.strip_prefix("index ") {
            if let Some(mode) = rest.split_whitespace().nth(1).and_then(mode_from_str) {
                file.mode = mode;
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("--- ") {
            if rest != "/dev/null" {
                file.path = strip_ab_prefix(rest).to_string();
            }
            continue;
        }
        if let Some(rest) = line.strip_prefix("+++ ") {
            if rest != "/dev/null" {
                file.path = strip_ab_prefix(rest).to_string();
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
    files
}

/// git's numstat third field is a rename's whole spelling - either a bare
/// `"old => new"` or, for a rename sharing a path prefix/suffix, git's own
/// shorthand `"prefix{old => new}suffix"` (checked against real `git log
/// --numstat` output, not assumed). Only the *new* half is kept, matching
/// `diffstat_nodes`'s own convention of showing a diffstat row's new path
/// alone rather than the rename arrow. A field with neither shape (the
/// ordinary, non-renamed case) is returned unchanged.
fn numstat_new_path(field: &str) -> String {
    if let Some(open) = field.find('{') {
        if let Some(close_rel) = field[open..].find('}') {
            let close = open + close_rel;
            if let Some(arrow) = field[open..close].find(" => ") {
                let new = &field[open + arrow + 4..close];
                return format!("{}{new}{}", &field[..open], &field[close + 1..]);
            }
        }
    }
    match field.find(" => ") {
        Some(arrow) => field[arrow + 4..].to_string(),
        None => field.to_string(),
    }
}

/// One commit's worth of `git log --numstat`'s raw diffstat text into
/// `(path, added, removed)` triples - the data behind the `(diffstat)`
/// section `-s` draws (#89), a much smaller reader than [`parse`] since
/// `--numstat`'s own shape is one tab-separated line per file rather than
/// `diff --git` blocks.
///
/// Stops at the first `diff --git` line: everything from there on is
/// `-p`'s own patch text, which never looks like a numstat line (its
/// first two fields are always non-negative integers or a literal `-` for
/// a binary file - checked against real `git log --numstat` output on a
/// binary change - so nothing in a hunk's body can be mistaken for one
/// even without the early stop, but stopping there is also what a
/// `-s`-alone read needs: there is no `diff --git` line to stop *at*, so
/// the loop simply runs to the end of the text).
///
/// A binary file's counts are `-\t-\tpath` rather than numbers; read as
/// `(0, 0)` here since `Node::DiffStatFile` has no way to say "unknown" -
/// a narrower divergence than trying to reproduce git's own "Bin N -> M
/// bytes" wording would be worth, and unreachable by this ticket's own
/// acceptance criteria.
pub fn parse_numstat(text: &str) -> Vec<(String, usize, usize)> {
    let mut stats = Vec::new();
    for line in text.lines() {
        if line.starts_with("diff --git ") {
            break;
        }
        let mut fields = line.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        let count = |s: &str| s.parse::<usize>().unwrap_or(0);
        stats.push((numstat_new_path(path), count(added), count(removed)));
    }
    stats
}

/// `@@ -a,b +c,d @@`, a count of 1 may be omitted - the same shape
/// `merge_preview::header` and `Hunk::header` both already read/write.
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

/// One body line, numbered from the hunk header - `merge_preview::body`'s
/// own shape, reused rather than shared: the two differ in write target
/// (a `Hunk` reached through `files.last_mut()` here, versus one field
/// away there).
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
        // Not hunk body - a blank line between files, most likely. Not
        // numbered as one.
        _ => return,
    });
}

fn count(hunk: &Hunk, of: impl Fn(&DiffLine) -> bool) -> u32 {
    hunk.lines.iter().filter(|line| of(line)).count() as u32
}

/// Groups a flat, per-line `LogEntry` list's trailing `Header` runs back
/// into the commit they belong to, structuring each one via [`parse`] and
/// [`parse_numstat`]. See this module's own doc comment for why this is a
/// second pass over `graph::parse`'s output rather than a change to it.
///
/// Both parsers run unconditionally on the same joined text rather than
/// being gated on `args.patch`/`args.stat` separately: each naturally
/// produces an empty result when its own data isn't present (no `diff
/// --git` block for `parse`, no tab-separated lines for `parse_numstat`),
/// so there is no need for this function to know which switches were
/// actually asked for.
///
/// The `Header` entries a run of body lines came from are dropped once
/// consumed - the commit's `diff`/`diffstat` fields are where they live
/// now, not the flat list.
pub fn structure(entries: Vec<LogEntry>) -> Vec<LogEntry> {
    let mut out: Vec<LogEntry> = Vec::with_capacity(entries.len());
    let mut body_lines: Vec<String> = Vec::new();

    fn flush(out: &mut [LogEntry], body_lines: &mut Vec<String>) {
        if !body_lines.is_empty() {
            if let Some(LogEntry::Commit { diff, diffstat, .. }) = out.last_mut() {
                let text = body_lines.join("\n");
                *diff = parse(&text);
                *diffstat = parse_numstat(&text);
            }
        }
        body_lines.clear();
    }

    for entry in entries {
        match entry {
            LogEntry::Commit { .. } => {
                flush(&mut out, &mut body_lines);
                out.push(entry);
            }
            LogEntry::Header { text, .. } => body_lines.push(text),
            // **A real, reachable case, not the "never happens without
            // --graph" this comment first claimed** - caught by running
            // this against actual `git log -p` output rather than trusting
            // that reasoning. `graph::parse_line` classifies *any* line
            // whose graph-character prefix and remainder are both empty
            // as a commit-less fork/join line, and a blank separator
            // between a diff's file blocks (there are several per commit)
            // is exactly that: an empty prefix, an empty remainder. Since
            // `structure` is only ever invoked with `--graph` off (see
            // `log::entries`), there is no *real* fork/join line it could
            // ever see - every `Graph` entry reaching this function is
            // one of those misclassified blanks, so it is folded back
            // into the body as an empty line rather than treated as a
            // boundary. A first cut of this function got this backwards
            // and lost every commit's diff after its first blank line.
            LogEntry::Graph(_) => body_lines.push(String::new()),
        }
    }
    flush(&mut out, &mut body_lines);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Real `git log -p`'s own shape for a new file - dumped alongside the
    /// washed Magit buffer this exists to match (see the module doc
    /// comment), not merely recalled.
    const ADDED: &str = "\
diff --git a/g b/g
new file mode 100644
index 0000000..7898192
--- /dev/null
+++ b/g
@@ -0,0 +1,2 @@
+a
+b
";

    #[test]
    fn an_added_file_has_no_old_side() {
        let files = parse(ADDED);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "g");
        assert_eq!(files[0].old_path, None);
        assert_eq!(files[0].kind, ChangeKind::Added);
        assert_eq!(files[0].mode, EntryMode::Regular);
        assert_eq!(files[0].hunks[0].lines.len(), 2);
    }

    const DELETED: &str = "\
diff --git a/g b/g
deleted file mode 100755
index 7898192..0000000
--- a/g
+++ /dev/null
@@ -1,2 +0,0 @@
-a
-b
";

    #[test]
    fn a_deleted_file_reads_its_mode_off_the_deleted_file_mode_line() {
        let files = parse(DELETED);
        assert_eq!(files[0].kind, ChangeKind::Deleted);
        assert_eq!(files[0].mode, EntryMode::Executable);
    }

    /// **The sign survives, and a context line keeps its leading space** -
    /// the identical hazard `graph::body_line` exists to avoid for the
    /// `--graph`-on case (#87), checked again here because this is a
    /// wholly separate parser reading the same kind of text.
    const MODIFIED: &str = "\
diff --git a/f b/f
index d498ffc..a484ea0 100644
--- a/f
+++ b/f
@@ -1,2 +1,2 @@
 keep
-old
+new
";

    #[test]
    fn a_modified_files_hunk_keeps_every_signs_line_intact() {
        let files = parse(MODIFIED);
        assert_eq!(files[0].kind, ChangeKind::Modified);
        assert_eq!(files[0].mode, EntryMode::Regular, "read off the index line");
        assert_eq!(
            files[0].hunks[0]
                .lines
                .iter()
                .map(|line| match line {
                    DiffLine::Context { text, .. } => format!(" {text}"),
                    DiffLine::Add { text, .. } => format!("+{text}"),
                    DiffLine::Del { text, .. } => format!("-{text}"),
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>(),
            vec![" keep", "-old", "+new"]
        );
    }

    /// **A mode read off a plain `index` line that isn't the default
    /// `Regular`** - every other mode-bearing fixture above (`ADDED`,
    /// `DELETED`, `MODIFIED`, `RENAMED`) happens to read `100644` or
    /// `100755` off a line that also carries its own kind, so a mutation
    /// breaking the `index` line's own mode-field parsing (an off-by-one
    /// into the sha instead of the mode, say) survived every one of them
    /// - the default `Regular` coincidentally matched what each expected.
    ///   Confirmed by mutating `rest.split_whitespace().nth(1)` to
    ///   `.nth(0)` and re-running the suite before this test existed: every
    ///   other test here still passed. An executable file modified with no
    ///   mode change (`index ..`, no `new file`/`deleted file`/`new mode`
    ///   line) is the one shape that actually exercises this line.
    #[test]
    fn a_plain_index_lines_mode_is_read_correctly() {
        let text = "\
diff --git a/run.sh b/run.sh
index d498ffc..a484ea0 100755
--- a/run.sh
+++ b/run.sh
@@ -1 +1 @@
-old
+new
";
        let files = parse(text);
        assert_eq!(files[0].mode, EntryMode::Executable);
    }

    #[test]
    fn line_numbers_are_counted_from_the_hunk_header() {
        let files = parse(MODIFIED);
        let hunk = &files[0].hunks[0];
        assert_eq!(
            hunk.lines
                .iter()
                .map(|line| match line {
                    DiffLine::Context {
                        old_lineno,
                        new_lineno,
                        ..
                    } => format!("{old_lineno}/{new_lineno}"),
                    DiffLine::Del { old_lineno, .. } => format!("-{old_lineno}"),
                    DiffLine::Add { new_lineno, .. } => format!("+{new_lineno}"),
                    other => format!("{other:?}"),
                })
                .collect::<Vec<_>>(),
            vec!["1/1", "-2", "+2"]
        );
    }

    const RENAMED: &str = "\
diff --git a/old.txt b/new.txt
similarity index 90%
rename from old.txt
rename to new.txt
index d498ffc..a484ea0 100644
--- a/old.txt
+++ b/new.txt
@@ -1,2 +1,2 @@
 keep
-old
+new
";

    #[test]
    fn a_rename_keeps_both_names() {
        let files = parse(RENAMED);
        assert_eq!(files[0].kind, ChangeKind::Renamed);
        assert_eq!(files[0].path, "new.txt");
        assert_eq!(files[0].old_path.as_deref(), Some("old.txt"));
    }

    /// **Multiple files in one commit are multiple entries**, each with
    /// its own hunks - the case this parser exists for, since a single
    /// commit routinely touches more than one file.
    #[test]
    fn several_files_in_one_commit_are_separate_entries() {
        let text = format!("{ADDED}{MODIFIED}");
        let files = parse(&text);
        assert_eq!(
            files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            vec!["g", "f"]
        );
        assert_eq!(files[0].hunks.len(), 1);
        assert_eq!(files[1].hunks.len(), 1);
    }

    /// **A multi-hunk file keeps every hunk** - the case a first cut of
    /// this parser lost: once the first `@@` had been seen, a second one
    /// for the *same* file was mistaken for a new file's preamble and its
    /// hunk silently dropped. Caught before this ever shipped by writing
    /// this test against that first cut.
    #[test]
    fn a_file_with_two_hunks_keeps_both() {
        let text = "\
diff --git a/f b/f
index d498ffc..a484ea0 100644
--- a/f
+++ b/f
@@ -1,2 +1,2 @@
-old1
+new1
 keep
@@ -10,2 +10,2 @@
-old2
+new2
 keep
";
        let files = parse(text);
        assert_eq!(files.len(), 1, "still one file: {files:?}");
        assert_eq!(files[0].hunks.len(), 2);
        assert_eq!(files[0].hunks[0].old_start, 1);
        assert_eq!(files[0].hunks[1].old_start, 10);
    }

    /// A file with no hunks at all - a pure rename with unchanged content,
    /// which git shows as a heading only.
    #[test]
    fn a_hunkless_file_is_a_heading_on_its_own() {
        let text = "\
diff --git a/old.txt b/new.txt
similarity index 100%
rename from old.txt
rename to new.txt
";
        let files = parse(text);
        assert_eq!(files.len(), 1);
        assert!(files[0].hunks.is_empty());
    }

    /// A binary file has neither `---`/`+++` nor `rename to`/`copy to` to
    /// name it - the `diff --git` line's own (ambiguous, best-effort)
    /// paths are the only source left, and this is what falls back to
    /// them rather than dropping the file.
    #[test]
    fn a_binary_file_falls_back_to_the_diff_git_lines_own_path() {
        let text = "\
diff --git a/image.png b/image.png
index 1234567..89abcde 100644
Binary files a/image.png and b/image.png differ
";
        let files = parse(text);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "image.png");
        assert!(files[0].hunks.is_empty());
    }

    /// Text this parser doesn't recognise - a `--stat`/`--numstat` block
    /// ahead of the patch, when both switches are on - is skipped rather
    /// than misread as a file. [`parse_numstat`] is what reads the
    /// diffstat data instead; `parse` only ever needs to get out of its
    /// way.
    #[test]
    fn stat_lines_ahead_of_the_patch_are_skipped_not_misread() {
        let text = format!(
            "2\t0\tg\n\
             1 file changed, 2 insertions(+)\n\
             g | 2 ++\n\
             \n\
             {ADDED}"
        );
        let files = parse(&text);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "g");
    }

    #[test]
    fn empty_text_yields_no_files() {
        assert!(parse("").is_empty());
    }

    mod numstat_tests {
        use super::*;

        #[test]
        fn a_plain_modification_reads_its_added_and_removed_counts() {
            let stats = parse_numstat("3\t1\tf\n");
            assert_eq!(stats, vec![("f".to_string(), 3, 1)]);
        }

        #[test]
        fn several_files_are_separate_entries_in_order() {
            let stats = parse_numstat("2\t0\tf\n1\t1\tg\n");
            assert_eq!(
                stats,
                vec![("f".to_string(), 2, 0), ("g".to_string(), 1, 1)]
            );
        }

        /// git's own dash spelling for a binary file's counts - read as
        /// `(0, 0)` since `Node::DiffStatFile` has no "unknown" to carry.
        /// See `parse_numstat`'s own doc comment for why this narrower
        /// divergence is worth it.
        #[test]
        fn a_binary_files_dash_counts_read_as_zero() {
            let stats = parse_numstat("-\t-\timage.png\n");
            assert_eq!(stats, vec![("image.png".to_string(), 0, 0)]);
        }

        /// A bare rename - `"old => new"`, one tab-separated field - keeps
        /// only the new name, matching `diffstat_nodes`'s own convention.
        #[test]
        fn a_bare_renames_new_name_is_kept() {
            let stats = parse_numstat("1\t0\tf => f2\n");
            assert_eq!(stats, vec![("f2".to_string(), 1, 0)]);
        }

        /// git's shorthand for a rename sharing a path prefix/suffix -
        /// `"prefix{old => new}suffix"` - reassembles to the new path
        /// alone, prefix and suffix kept.
        #[test]
        fn a_common_prefix_renames_new_path_is_reassembled() {
            let stats = parse_numstat("0\t0\tsrc/dir/{old.txt => new.txt}\n");
            assert_eq!(stats, vec![("src/dir/new.txt".to_string(), 0, 0)]);
        }

        /// Everything from the first `diff --git` line on is `-p`'s own
        /// patch text, not more numstat data - stopping there is what lets
        /// `-p`+`-s` together read both without one parser tripping over
        /// the other's text.
        ///
        /// **A patch body line can itself look like a numstat line**, and
        /// that's the case that actually proves the early stop matters:
        /// an ordinary `diff --git` fixture (`ADDED`) has no literal tabs
        /// in its body at all, so removing the `break` wouldn't change
        /// that fixture's result - a vacuous test caught before it
        /// shipped. This one's added line is itself two tab characters
        /// (`"+a\tb\tc"`), which - without the stop - would be misread as
        /// a *second* numstat entry, `("c", 0, 0)`, since `"+a"`/`"b"`
        /// don't parse as counts.
        #[test]
        fn parsing_stops_at_the_first_diff_git_line() {
            let text = "3\t0\tt\n\
                         diff --git a/t b/t\n\
                         new file mode 100644\n\
                         index 0000000..1234567\n\
                         --- /dev/null\n\
                         +++ b/t\n\
                         @@ -0,0 +1,1 @@\n\
                         +a\tb\tc\n";
            let stats = parse_numstat(text);
            assert_eq!(stats, vec![("t".to_string(), 3, 0)]);
        }

        /// The human-readable `--stat` block sitting beside `--numstat`'s
        /// own lines (both flags on) has no tabs, so it never matches -
        /// only the tab-separated lines are read.
        #[test]
        fn the_human_readable_stat_block_is_not_mistaken_for_numstat() {
            let text = "3\t0\tf\n f | 3 +++\n 1 file changed, 3 insertions(+)\n";
            let stats = parse_numstat(text);
            assert_eq!(stats, vec![("f".to_string(), 3, 0)]);
        }

        #[test]
        fn empty_text_yields_no_stats() {
            assert!(parse_numstat("").is_empty());
        }
    }

    mod structure_tests {
        use super::*;
        use wagit_domain::types::{Commit, GraphArt};

        fn commit(sha: &str) -> LogEntry {
            LogEntry::Commit {
                commit: Commit {
                    sha: sha.to_string(),
                    summary: "s".into(),
                    signature: None,
                    decoration: None,
                    author: "a".into(),
                    date: 0,
                    shortstat: None,
                },
                graph: GraphArt::default(),
                diff: Vec::new(),
                diffstat: Vec::new(),
            }
        }

        fn header_lines(text: &str) -> Vec<LogEntry> {
            text.lines()
                .map(|line| LogEntry::Header {
                    graph: GraphArt::default(),
                    text: line.to_string(),
                })
                .collect()
        }

        /// The `Header` lines under a commit become that commit's `diff`,
        /// and are removed from the flat list - they're carried
        /// structurally now, not as separate rows.
        #[test]
        fn a_commits_body_lines_become_its_structured_diff() {
            let mut entries = vec![commit("aaa")];
            entries.extend(header_lines(ADDED));
            let out = structure(entries);

            assert_eq!(out.len(), 1, "the header lines were absorbed: {out:?}");
            let LogEntry::Commit { diff, .. } = &out[0] else {
                panic!("expected a commit")
            };
            assert_eq!(diff.len(), 1);
            assert_eq!(diff[0].path, "g");
        }

        /// Two commits' bodies don't bleed into each other - the second
        /// commit's heading is what ends the first one's run.
        #[test]
        fn each_commits_body_is_scoped_to_that_commit_alone() {
            let mut entries = vec![commit("aaa")];
            entries.extend(header_lines(ADDED));
            entries.push(commit("bbb"));
            entries.extend(header_lines(MODIFIED));
            let out = structure(entries);

            assert_eq!(out.len(), 2);
            let LogEntry::Commit { diff: first, .. } = &out[0] else {
                panic!()
            };
            let LogEntry::Commit { diff: second, .. } = &out[1] else {
                panic!()
            };
            assert_eq!(first[0].path, "g");
            assert_eq!(second[0].path, "f");
        }

        /// A commit with an empty diff (a merge, say) keeps its `diff`
        /// empty rather than gaining a spurious entry from nothing.
        #[test]
        fn a_commit_with_no_body_lines_gets_an_empty_diff() {
            let out = structure(vec![commit("aaa")]);
            let LogEntry::Commit { diff, diffstat, .. } = &out[0] else {
                panic!()
            };
            assert!(diff.is_empty());
            assert!(diffstat.is_empty());
        }

        /// **`-s` alone (#89)**: numstat lines with no `diff --git` block
        /// at all become the commit's `diffstat`, and `diff` stays empty -
        /// there is no patch text to structure into files/hunks.
        #[test]
        fn a_commits_body_lines_become_its_diffstat_with_no_patch_present() {
            let mut entries = vec![commit("aaa")];
            entries.extend(header_lines("2\t0\tg\n1 file changed, 2 insertions(+)"));
            let out = structure(entries);

            let LogEntry::Commit { diff, diffstat, .. } = &out[0] else {
                panic!()
            };
            assert!(diff.is_empty(), "no diff --git block to structure");
            assert_eq!(diffstat, &vec![("g".to_string(), 2, 0)]);
        }

        /// **`-p` and `-s` together (#89)**: both fields populate from the
        /// same body-line run, independently - the diffstat from the
        /// numstat lines ahead of the patch, the diff from the patch
        /// itself.
        #[test]
        fn a_commits_body_lines_populate_both_diff_and_diffstat_together() {
            let mut entries = vec![commit("aaa")];
            entries.extend(header_lines(&format!(
                "2\t0\tg\n1 file changed, 2 insertions(+)\ng | 2 ++\n\n{ADDED}"
            )));
            let out = structure(entries);

            let LogEntry::Commit { diff, diffstat, .. } = &out[0] else {
                panic!()
            };
            assert_eq!(diff.len(), 1, "the -p file section: {diff:?}");
            assert_eq!(diff[0].path, "g");
            assert_eq!(diffstat, &vec![("g".to_string(), 2, 0)]);
        }

        /// **A blank line mid-diff does not truncate the commit's body -
        /// the bug a first cut of this function shipped with.**
        /// `graph::parse_line` classifies any line whose graph prefix and
        /// remainder are both empty as a commit-less fork/join line
        /// (`LogEntry::Graph`), and a blank separator between a diff's
        /// file blocks - there are several per commit, real `git log -p`
        /// output confirmed it - is exactly that: nothing before the
        /// line, nothing after it. A first cut treated any `Graph` entry
        /// as ending the current commit's body, which lost every line
        /// after the first blank one; this fixture reproduces that shape
        /// with two files, a blank line genuinely between them.
        #[test]
        fn a_blank_line_between_two_files_diffs_does_not_truncate_the_commit() {
            let mut entries = vec![commit("aaa")];
            entries.extend(header_lines(ADDED));
            entries.push(LogEntry::Graph(GraphArt::default()));
            entries.extend(header_lines(MODIFIED));
            let out = structure(entries);

            assert_eq!(
                out.len(),
                1,
                "the blank line did not start a new row: {out:?}"
            );
            let LogEntry::Commit { diff, .. } = &out[0] else {
                panic!()
            };
            assert_eq!(
                diff.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
                vec!["g", "f"],
                "both files survived the blank line between them"
            );
        }
    }
}
