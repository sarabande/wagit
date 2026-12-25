//! The log buffer: magit's `magit-log-mode` as a second view over the same
//! outline machinery the status buffer uses.
//!
//! In magit the log is a *buffer*, not a popup - it carries the whole
//! command set, and `n`/`p`/`TAB`/`M-n` behave there exactly as they do in
//! the status buffer, because both inherit `magit-section-mode-map`. wagit
//! has one pane rather than windows, so "buffer" becomes "which outline is
//! on screen"; everything else follows, including that its rows are the
//! same `Node` vocabulary and so get the same diff rendering.
//!
//! This owns no git access, and no diffs: a commit is a leaf here as it is
//! in magit, so the log lists commits and nothing else. `RET`
//! (`magit-show-commit`) opens a commit in the revision buffer.

use wagit_domain::types::{LogArgs, LogEntry};

use crate::outline::{Context, Outline};

pub struct LogBuffer {
    /// One entry per *line*, not per commit: `--graph` emits commit-less
    /// lines where lanes fork and join, and magit keeps them. See
    /// [`LogEntry`].
    pub entries: Vec<LogEntry>,
    /// The arguments these rows were read with, kept so `g` can re-read
    /// them and `L` can edit them - magit's buffer-local
    /// `magit-buffer-log-args`. Without this the switches would only ever
    /// affect the *next* log opened, never the one on screen.
    pub args: LogArgs,
    /// `magit--right-margin-config` - whether the margin is shown, whether
    /// it carries the author, and which style ages are spelled in.
    /// Buffer-local in magit, and here too: hiding the log's margin leaves
    /// the status buffer's alone.
    pub margin: crate::margin::MarginState,
    /// `magit-log-margin-show-shortstat` (`L x`), which replaces the
    /// author and age with `git show --shortstat`'s three numbers.
    ///
    /// Buffer-local in magit (`defvar-local`) and here too, and it starts
    /// off on every newly opened log for the same reason: a `defvar-local`
    /// begins at its global default, which is nil. It is not part of
    /// [`Self::args`] - magit keeps it in a variable of its own, because
    /// it is margin state rather than a git argument - but it *does* reach
    /// the read, since the numbers are one `git show` per commit and wagit
    /// rebuilds every row every frame.
    pub margin_shortstat: bool,
    pub outline: Outline,
    /// The heading line, e.g. `Commits in main` - magit's own wording for
    /// the log buffer's header.
    pub subject: String,
}

/// `magit-log-header-line-sentence`, the default
/// `magit-log-header-line-function`: `"Commits in "`, the revs, then three
/// clauses for arguments that change what the buffer *is* rather than how
/// it is drawn.
///
/// ```elisp
/// (concat "Commits in "
///         (string-join revs " ")
///         (and (member "--reverse" args) " in reverse")
///         (and files (concat " touching " (string-join files " ")))
///         (seq-some (##and (string-prefix-p "-L" %) (concat " " %)) args))
/// ```
///
/// `current` stands in for magit's revs when there are none, since an
/// empty `revs` is `l`'s own "git's default, `HEAD`" - and magit's `l`
/// passes the checked-out branch by name, so the sentence reads the same
/// either way.
///
/// **The third clause prints the whole `-L` argument, `-L` prefix
/// included** - `(concat " " %)` over the argument as magit stored it,
/// which is `"-L<trace>:<file>"`. wagit keeps the value without that
/// prefix (`LogArgs::line_trace` is what follows `-L`), so it is put back
/// here rather than the sentence quietly reading `" 2,3:f.txt"`.
pub fn header_line_sentence(args: &LogArgs, current: &str) -> String {
    let revs = if args.revs.is_empty() {
        current.to_string()
    } else {
        args.revs.join(" ")
    };
    let reverse = if args.reverse { " in reverse" } else { "" };
    let touching = if args.paths.is_empty() {
        String::new()
    } else {
        format!(" touching {}", args.paths.join(" "))
    };
    let traced = match &args.line_trace {
        Some(trace) => format!(" -L{trace}"),
        None => String::new(),
    };
    format!("Commits in {revs}{reverse}{touching}{traced}")
}

impl LogBuffer {
    pub fn open(entries: Vec<LogEntry>, args: LogArgs, subject: String) -> Self {
        let mut buffer = LogBuffer {
            entries,
            args,
            // `magit-log-margin`, `(t age magit-log-margin-width t 18)` -
            // shown, unabbreviated ages, with the author. The Doom
            // configuration wagit is calibrated against leaves it alone.
            margin: crate::margin::MarginState::log(),
            // A `defvar-local` starts at its global default, and
            // `magit-log-margin-show-shortstat`'s is nil - so a freshly
            // opened log never carries a previous one's shortstat.
            margin_shortstat: false,
            outline: Outline::empty(),
            subject,
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn context(&self) -> Context<'_> {
        Context::Log {
            entries: &self.entries,
            limit: self.args.limit,
        }
    }

    pub fn rebuild(&mut self) {
        let LogBuffer {
            entries,
            outline,
            args,
            ..
        } = self;
        outline.rebuild(&Context::Log {
            entries,
            limit: args.limit,
        });
    }
}

/// `l s`'s output buffer - what `git shortlog` printed, verbatim.
///
/// **Not a section outline**, unlike every other buffer here.
/// `magit-git-shortlog` erases `*magit-shortlog*`, inserts the command's
/// raw output and switches to it - a read-only text buffer with no
/// sections, no washer and no keymap of magit's own. So this holds lines
/// and nothing else, and they render as `Node::Output`, the row a process
/// entry's output already uses.
pub struct ShortlogBuffer {
    pub lines: Vec<String>,
    pub outline: Outline,
    /// The heading line: `git shortlog`'s own arguments, the way the log
    /// buffer's subject names its revs.
    pub subject: String,
}

impl Default for ShortlogBuffer {
    fn default() -> Self {
        ShortlogBuffer {
            lines: Vec::new(),
            outline: Outline::empty(),
            subject: String::new(),
        }
    }
}

impl ShortlogBuffer {
    pub fn open(text: &str, subject: String) -> Self {
        let mut buffer = ShortlogBuffer {
            lines: text.lines().map(str::to_string).collect(),
            outline: Outline::empty(),
            subject,
        };
        buffer.rebuild();
        buffer.outline.select(0);
        buffer
    }

    pub fn rebuild(&mut self) {
        let ShortlogBuffer { lines, outline, .. } = self;
        outline.rebuild(&Context::Shortlog { lines });
    }
}

/// The `$` process buffer: every `git` wagit ran, with its output.
///
/// Lives beside `LogBuffer` because it is the same idea - a third view over
/// the one outline - and holds no more than its rows and where they came
/// from.
pub struct ProcessBuffer {
    pub entries: Vec<wagit_domain::types::ProcessEntry>,
    pub outline: Outline,
}

impl Default for ProcessBuffer {
    fn default() -> Self {
        ProcessBuffer {
            entries: Vec::new(),
            outline: Outline::empty(),
        }
    }
}

impl ProcessBuffer {
    pub fn open(entries: Vec<wagit_domain::types::ProcessEntry>) -> Self {
        let mut buffer = ProcessBuffer {
            entries,
            outline: Outline::empty(),
        };
        buffer.rebuild();
        // Magit's process buffer is something you read the end of.
        let last = buffer.outline.nodes().len().saturating_sub(1);
        buffer.outline.select(last);
        buffer
    }

    pub fn rebuild(&mut self) {
        let ProcessBuffer { entries, outline } = self;
        outline.rebuild(&Context::Process { entries });
    }

    /// Which log entry the row at `selected` belongs to - its position among
    /// the `Process` rows, which is its position in the log.
    pub fn entry_at(&self, selected: Option<usize>) -> Option<usize> {
        let index = selected?;
        let node = self.outline.nodes().get(index)?;
        if !matches!(node, wagit_view::node::Node::Process { .. }) {
            return None;
        }
        Some(
            self.outline.nodes()[..index]
                .iter()
                .filter(|n| matches!(n, wagit_view::node::Node::Process { .. }))
                .count(),
        )
    }
}

/// `magit-log-select-mode`'s buffer, opened when a row needs a commit
/// chosen from history - the eleventh buffer (#121).
///
/// **It is a log buffer, not a modal, and that is the whole point.**
/// `magit-log-select-mode` is `(define-derived-mode … magit-log-mode)` and
/// its keymap `:parent`s `magit-log-mode-map`, so every log binding stays
/// live while you choose: `RET` opens a candidate's revision buffer
/// *before* you pick it, `TAB` folds, `n`/`p` step, the margin and graph
/// are drawn. A modal cannot host that, which is why the single-select
/// picker this replaces was a divergence rather than a rendering
/// difference (#113). Probed in a live magit rather than read off the
/// elisp - `key-binding` inside the buffer reports `magit-show-commit`,
/// `magit-section-toggle`, `magit-section-forward` and the rest.
///
/// The rows are therefore [`LogBuffer`]'s, held whole rather than
/// reimplemented: `magit-log-select-refresh-buffer` calls the same
/// `magit--insert-log`, and `magit-log-select-mode`'s own
/// `magit-log-default-arguments` is `("--graph" "-n256" "--decorate")` -
/// byte-identical to `magit-log-mode`'s, which is
/// [`LogArgs::default`](wagit_domain::types::LogArgs::default).
pub struct LogSelectBuffer {
    /// The candidates, as a log buffer draws them.
    pub log: LogBuffer,
    /// Which command asked, handed back with the chosen commit when the
    /// pick is made.
    ///
    /// Magit keeps the pick as a buffer-local *closure*
    /// (`magit-log-select-pick-function`); wagit keeps a dispatch tag, the
    /// way `Modal::Prompt` carries one (ADR 0006). Same idea - the
    /// question knows who asked it - without putting a boxed closure on a
    /// buffer that `App` has to own.
    pub tag: u8,
    /// The header-line usage message, built by [`usage_message`] when the
    /// selection opened.
    ///
    /// Held rather than recomputed per frame because it is **per caller**:
    /// `magit-log-select`'s MSG argument differs by row, and `r k`'s
    /// wording is its own.
    pub usage: String,
    /// The switches the popup was holding when it opened this.
    ///
    /// Magit reads them in the row's *interactive spec* -
    /// `(magit-rebase-arguments)` - which runs **before**
    /// `magit-log-select` does, so the transient is still up. wagit's
    /// popup is closed by the time a commit is picked, so they ride here,
    /// exactly as `PromptCtx::WorktreeArgs` carries them across a prompt
    /// (ADR 0006). Without this the pick re-reads a popup that is gone.
    pub options: crate::transient::Options,
    /// Which buffer `q` and a completed pick return to.
    ///
    /// `magit-mode-bury-buffer` restores the *previous* buffer rather than
    /// a fixed one, and `r` is bound globally here - so `r k` pressed in
    /// the log buffer must come back to the log, not to status. The same
    /// varies-by-origin reason [`crate::diff_buffer::DiffBuffer`] carries
    /// one.
    pub(crate) return_to: crate::app::Buffer,
}

impl LogSelectBuffer {
    pub(crate) fn open(
        log: LogBuffer,
        tag: u8,
        usage: String,
        options: crate::transient::Options,
        return_to: crate::app::Buffer,
    ) -> Self {
        LogSelectBuffer {
            log,
            tag,
            usage,
            options,
            return_to,
        }
    }
}

/// Where point starts in a selection - `magit-log-select`'s own two
/// rules (magit-log.el:1808).
///
/// ```elisp
/// (if initial
///     (magit-log-goto-commit-section initial)
///   (while-let* ((rev (magit-section-value-if 'commit))
///                (_ (string-match-p "\\`\\(squash!\\|fixup!\\|amend!\\)"
///                                   (magit-rev-format "%s" rev)))
///                (section (magit-current-section))
///                (next (car (magit-section-siblings section 'next))))
///     (magit-section-goto next)))
/// ```
///
/// `initial` is `magit-commit-at-point` read in the *originating* buffer,
/// before the selection is set up - so it is the commit the popup was
/// opened on, not anything about the log being listed.
///
/// **The walk is the affordance the rebase rows want.** With no commit at
/// point it steps forward over `squash!`/`fixup!`/`amend!` commits to the
/// first real one, because those are exactly the commits you do not mean
/// to rebase onto. It stops at the first non-autosquash commit, or when
/// there is no next one.
///
/// Two details are easy to get wrong and are pinned by tests. The match
/// is **anchored** (`\\``), so a summary merely mentioning `fixup!` is not
/// one; and it tests the **summary** (`%s`), not the full message.
pub fn initial_row(entries: &[LogEntry], initial: Option<&str>) -> usize {
    let commits = || {
        entries.iter().enumerate().filter_map(|(i, e)| match e {
            LogEntry::Commit { commit, .. } => Some((i, commit)),
            _ => None,
        })
    };
    if let Some(rev) = initial {
        // **Prefix either way, where magit compares two `%h`s for
        // equality** - a stated divergence rather than an accident.
        // `magit-log-goto-commit-section` formats the initial with `%h`
        // and matches it against section values that are also `%h`, so
        // both sides are git's abbreviation and `equal` suffices. wagit's
        // two sides come from different places: entries carry git's
        // `%h`, while `Rebasing::commit` carries gix's own shortening,
        // which need not pick the same length. Comparing for equality
        // would silently fail to find the row whenever they differ, which
        // is the "point quietly starts in the wrong place" failure this
        // rule exists to avoid.
        if let Some((index, _)) =
            commits().find(|(_, c)| c.sha.starts_with(rev) || rev.starts_with(c.sha.as_str()))
        {
            return index;
        }
        // **Not found does not fall through to the walk.** Magit's
        // `when-let` (magit-log.el:1658) simply does not move point, and
        // the walk is the *else* of `(if initial ...)` - so a commit that
        // is not listed leaves point where the buffer opened it.
        return 0;
    }
    // **Running out of commits leaves point on the *last* one**, not back
    // at the top. magit's `while-let*` moves point as it goes and stops
    // when `next` is nil, so a log of nothing but autosquash commits ends
    // on the oldest - the opposite end from where a `unwrap_or(0)` would
    // put it. Caught by review; the ordinary fixtures cannot tell the two
    // apart, having a real commit to stop on.
    commits()
        .find(|(_, c)| !is_autosquash(&c.summary))
        .or_else(|| commits().next_back())
        .map(|(index, _)| index)
        .unwrap_or(0)
}

/// `"\\`\\(squash!\\|fixup!\\|amend!\\)"` - anchored at the start of the
/// summary, which is what makes a commit *mentioning* one not a match.
fn is_autosquash(summary: &str) -> bool {
    ["squash!", "fixup!", "amend!"]
        .iter()
        .any(|prefix| summary.starts_with(prefix))
}

/// The header-line usage message, `magit-log-select`'s own.
///
/// Magit's default is `"Type %p to select commit at point, or %q to
/// abort"`; a caller may pass its own, and **one ending in a comma gets
/// `" or %q to abort"` appended** rather than replacing the whole
/// sentence (magit-log.el:1826). `r k` passes `"Type %p on a commit to
/// remove it,"`, so it takes that branch.
///
/// **`%p`/`%q` are magit's *advertised* bindings** - `(put
/// 'magit-log-select-pick :advertised-binding [?\C-c ?\C-c])` - so a real
/// magit reads `Type C-c C-c to select commit at point, or C-c C-k to
/// abort`, confirmed by probe. wagit cannot bind either: top-level
/// chording does not exist, which #142 settled and declined to build. So
/// the message names `.` and `q`, the keys that do work. Naming a key that
/// does nothing is the "reads as bound, behaves as unbound" failure the
/// standing parity rule exists to prevent - the wording is magit's, and
/// the keys in it have to be wagit's.
///
/// **`magit-log-select-show-usage` is not modelled, and its default is
/// why.** It ships `'both` (magit-log.el:276), meaning header line *and*
/// echo area, so showing the message unconditionally is what the
/// reference configuration does - wagit reads no configuration of its own
/// (#10), and a knob whose only purpose is to hide this would be one to
/// invent. The echo-area half is the piece genuinely absent: magit also
/// `message`s it, where wagit's status row would be cleared by the next
/// keypress anyway, and the header line persists for as long as the
/// selection does.
pub fn usage_message(msg: Option<&str>) -> String {
    match msg {
        Some(msg) if msg.ends_with(',') => format!("{msg} or q to abort"),
        Some(msg) => msg.to_string(),
        None => "Type . to select commit at point, or q to abort".to_string(),
    }
    .replace("%p", ".")
    .replace("%q", "q")
}

#[cfg(test)]
mod log_select_tests {
    use super::{initial_row, usage_message};
    use wagit_domain::types::{Commit, GraphArt, LogEntry};

    fn commit(sha: &str, summary: &str) -> LogEntry {
        LogEntry::Commit {
            commit: Commit {
                signature: None,
                sha: sha.into(),
                summary: summary.into(),
                decoration: None,
                author: "T".into(),
                shortstat: None,
                date: 0,
            },
            graph: GraphArt::from("* "),
            diff: Vec::new(),
            diffstat: Vec::new(),
        }
    }

    /// A commit-less line, which `--graph` emits where lanes fork. Magit
    /// walks *siblings* and these are not sections, so they must not be
    /// candidates for point either.
    fn lane() -> LogEntry {
        LogEntry::Graph(GraphArt::from("|\\"))
    }

    /// `magit-log-goto-commit-section` - point starts on the commit the
    /// popup was opened on.
    #[test]
    fn an_initial_commit_is_where_point_starts() {
        let entries = vec![commit("aaa1", "newest"), commit("bbb2", "older")];
        assert_eq!(initial_row(&entries, Some("bbb2")), 1);
    }

    /// **Not found does not fall through to the walk.** Magit's `when-let`
    /// simply does not move point, and the walk is the *else* of
    /// `(if initial ...)` - so an initial that was given rules it out
    /// however it turns out. The fixture leads with a `fixup!`, which a
    /// fall-through would visibly skip.
    #[test]
    fn an_initial_that_is_not_listed_leaves_point_at_the_top() {
        let entries = vec![commit("aaa1", "fixup! x"), commit("bbb2", "real")];
        assert_eq!(initial_row(&entries, Some("zzz9")), 0);
    }

    /// With no initial, the walk steps over autosquash commits.
    #[test]
    fn the_walk_stops_on_the_first_real_commit() {
        let entries = vec![
            commit("aaa1", "fixup! x"),
            commit("bbb2", "squash! y"),
            commit("ccc3", "amend! z"),
            commit("ddd4", "real"),
        ];
        assert_eq!(initial_row(&entries, None), 3);
    }

    /// **All autosquash ends on the oldest**, not back at the top: magit's
    /// `while-let*` moves point as it goes and stops when there is no next
    /// sibling.
    #[test]
    fn a_walk_that_runs_out_ends_on_the_last_commit() {
        let entries = vec![commit("aaa1", "fixup! x"), commit("bbb2", "squash! y")];
        assert_eq!(initial_row(&entries, None), 1);
    }

    /// The match is anchored, so a summary that merely mentions one is a
    /// real commit and stops the walk.
    #[test]
    fn a_mention_is_not_an_autosquash_marker() {
        let entries = vec![commit("aaa1", "about the fixup! convention")];
        assert_eq!(initial_row(&entries, None), 0);
    }

    /// Graph-only lines are not sections in magit, so the walk skips them
    /// rather than landing on one - they are not siblings.
    #[test]
    fn a_lane_line_is_never_where_point_lands() {
        let entries = vec![commit("aaa1", "fixup! x"), lane(), commit("ccc3", "real")];
        assert_eq!(initial_row(&entries, None), 2);
    }

    /// The comma branch appends rather than replacing - `r k`'s own case.
    #[test]
    fn a_message_ending_in_a_comma_gains_the_abort_clause() {
        assert_eq!(
            usage_message(Some("Type %p on a commit to remove it,")),
            "Type . on a commit to remove it, or q to abort"
        );
    }

    /// One that does not end in a comma is taken whole - magit appends
    /// nothing to it. `magit-rebase-subset`'s message is this shape.
    #[test]
    fn a_message_without_a_comma_is_used_as_it_stands() {
        assert_eq!(
            usage_message(Some("Type %p on a commit to rebase it onto main")),
            "Type . on a commit to rebase it onto main"
        );
    }

    /// No message at all is magit's own default sentence.
    #[test]
    fn no_message_falls_back_to_magits_default() {
        assert_eq!(
            usage_message(None),
            "Type . to select commit at point, or q to abort"
        );
    }
}
