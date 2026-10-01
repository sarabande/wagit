//! `magit--gitignore-patterns` and the default `magit-gitignore-read-pattern`
//! reads with - the candidate list every `i` row completes over, and the
//! three-step fall-through that picks one of them to open holding.

use crate::service::GitignoreOps;

/// `magit--gitignore-patterns`: what the prompt completes over, built from
/// what is *untracked* rather than from what exists.
///
/// Four shapes, in magit's own assembly order before the sort:
///
/// * `*.<ext>` for every extension among the untracked files, unprefixed;
/// * `/<path>` for every untracked file;
/// * `/<dir>/` for every directory holding only untracked files;
/// * `/<dir>/*.<ext>` for each directory-and-extension pair.
///
/// Only the last three take the leading slash - the bare globs are meant
/// to match anywhere, and prefixing them would anchor them to the root.
pub fn patterns(files: &[String], directories: &[String]) -> Vec<String> {
    let mut globs: Vec<String> = Vec::new();
    let mut dirglobs: Vec<String> = Vec::new();
    for file in files {
        let Some(ext) = extension(file) else {
            continue;
        };
        push_new(&mut globs, format!("*.{ext}"));
        if let Some(dir) = directory_of(file) {
            push_new(&mut dirglobs, format!("{dir}*.{ext}"));
        }
    }
    let mut out = globs;
    out.extend(
        files
            .iter()
            .chain(directories)
            .chain(dirglobs.iter())
            .map(|path| format!("/{path}")),
    );
    out.sort();
    out
}

/// `magit-gitignore-read-pattern`'s DEF, which is **not** simply the file
/// at point.
///
/// `/<path>` is offered only when it is among `choices`; failing that
/// `*.<ext>`; failing that nothing. Since the choices come from untracked
/// files, a *tracked* file under point never gets its own path - you do
/// not usually gitignore something git is already tracking - and gets the
/// extension glob only if some untracked file put one there.
///
/// `directory` is stripped off the front first, so a rule going into
/// `src/.gitignore` reads `/junk.log` rather than `/src/junk.log`.
pub fn default_pattern(at_point: Option<&str>, directory: &str, choices: &[String]) -> String {
    let Some(path) = at_point else {
        return String::new();
    };
    let relative = match directory.trim_end_matches('/') {
        "" => path,
        dir => match path.strip_prefix(dir).and_then(|r| r.strip_prefix('/')) {
            Some(rest) => rest,
            // Point is outside the directory chosen, so nothing it names
            // is a pattern for the file being written.
            None => return String::new(),
        },
    };
    let slashed = format!("/{relative}");
    if choices.contains(&slashed) {
        return slashed;
    }
    if let Some(ext) = extension(&slashed) {
        let glob = format!("*.{ext}");
        if choices.contains(&glob) {
            return glob;
        }
    }
    String::new()
}

/// Both listings plus the assembly, for a caller that has a service rather
/// than two vectors.
pub fn patterns_for<S: GitignoreOps + ?Sized>(service: &S, directory: &str) -> Vec<String> {
    let strip = |entries: Vec<String>| -> Vec<String> {
        let prefix = match directory.trim_end_matches('/') {
            "" => return entries,
            dir => format!("{dir}/"),
        };
        entries
            .into_iter()
            .filter_map(|e| e.strip_prefix(&prefix).map(str::to_string))
            .collect()
    };
    let files = strip(service.untracked_files(directory).unwrap_or_default());
    let dirs = strip(service.untracked_directories(directory).unwrap_or_default());
    patterns(&files, &dirs)
}

fn push_new(into: &mut Vec<String>, value: String) {
    if !into.contains(&value) {
        into.push(value);
    }
}

/// Elisp's `file-name-extension`: what follows the last dot of the
/// *basename*, and nothing when there is no dot, when the name is all
/// suffix (`.hidden`), or when the dot is last.
fn extension(path: &str) -> Option<&str> {
    let name = path.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    (!stem.is_empty() && !ext.is_empty()).then_some(ext)
}

/// Elisp's `file-name-directory`: everything up to and including the last
/// slash, or nothing when there isn't one.
fn directory_of(path: &str) -> Option<&str> {
    path.rfind('/').map(|at| &path[..=at])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_matches_elisps_file_name_extension() {
        assert_eq!(extension("junk.log"), Some("log"));
        assert_eq!(extension("sub/junk.log"), Some("log"));
        assert_eq!(extension("plain"), None);
        assert_eq!(extension(".hidden"), None, "all suffix, no stem");
        assert_eq!(extension("trailing."), None);
        assert_eq!(extension("a.b.c"), Some("c"), "the *last* dot");
    }

    #[test]
    fn patterns_carry_the_slash_on_everything_but_the_bare_globs() {
        let files = vec!["junk.log".to_string(), "build/out.o".to_string()];
        let dirs = vec!["build/".to_string()];
        assert_eq!(
            patterns(&files, &dirs),
            vec![
                "*.log".to_string(),
                "*.o".to_string(),
                "/build/".to_string(),
                "/build/*.o".to_string(),
                "/build/out.o".to_string(),
                "/junk.log".to_string(),
            ]
        );
    }

    #[test]
    fn the_default_falls_through_choice_then_glob_then_nothing() {
        let choices = patterns(&["other.log".to_string()], &[]);
        assert_eq!(
            default_pattern(Some("other.log"), "", &choices),
            "/other.log",
            "its own path, being among the choices"
        );
        assert_eq!(
            default_pattern(Some("notes.log"), "", &choices),
            "*.log",
            "not among them, but the extension glob is"
        );
        assert_eq!(
            default_pattern(Some("notes.txt"), "", &choices),
            "",
            "neither, so magit proposes nothing at all"
        );
        assert_eq!(default_pattern(None, "", &choices), "");
    }

    #[test]
    fn the_default_is_relative_to_the_directory_the_rule_goes_into() {
        let choices = patterns(&["junk.log".to_string()], &[]);
        assert_eq!(
            default_pattern(Some("src/junk.log"), "src", &choices),
            "/junk.log"
        );
        assert_eq!(
            default_pattern(Some("elsewhere/junk.log"), "src", &choices),
            "",
            "point is outside the directory chosen"
        );
    }
}
