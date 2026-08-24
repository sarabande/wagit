use wagit_domain::GitError;
use wagit_domain::service::prelude::*;

use wagit_view::node::Node;

use crate::keymap::{Keymap, default_keymap};
use crate::log_buffer::LogBuffer;
use crate::modal::Modal;
use crate::transient::Flow;

/// What the bottom row has to say. Cleared by the next keypress, the way
/// Emacs' echo area is - a message stays put until you do something else,
/// rather than timing out or needing dismissal.
///
/// Crate-internal, like `Modal`: it reaches the outside as
/// `wagit_view::StatusLine`, through `view()`.
#[derive(Default)]
pub(crate) enum Status {
    #[default]
    Idle,
    Message(String),
    Error(String),
}
use crate::outline::{self, Outline};

/// Which buffer is on screen. Magit's status and log are separate buffers
/// you switch between; wagit has one pane, so "which buffer" is this.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Buffer {
    Status,
    Log,
    /// Magit's `$`: every `git` wagit ran, with its output.
    Process,
    /// A diff - magit's `magit-diff-mode`, and its `magit-revision-mode`
    /// subtype for a commit in full. `RET` on a commit row opens the
    /// latter.
    Diff,
    /// Magit's `magit-cherry-mode`, opened by `Y`: the commits one branch
    /// has that another does not.
    Cherry,
    /// Magit's `magit-refs-mode`, opened by `y`: branches and tags, each
    /// compared against one focus ref.
    Refs,
}

mod context;
mod dispatch;
mod git_actions;
mod view;

pub struct App {
    service: Box<dyn GitService>,
    snapshot: wagit_domain::types::RepoSnapshot,
    /// Rows, cursor and fold state. Owns no git access of its own - see
    /// `crate::outline`.
    outline: Outline,
    /// The log view, held once opened whether or not it is showing, so
    /// that switching back is a field read rather than a re-read. Opening
    /// the log rebuilds it from a fresh `git log`, which is what magit's
    /// `l l` does too - it refreshes rather than restoring the buffer you
    /// last had.
    ///
    /// `None` until first opened, like `diff` and for a sharper reason
    /// than symmetry: `G` (`magit-refresh-all`) refreshes every buffer
    /// that *exists*, and magit has no buffer here at all until `l`. Held
    /// as a value with an `empty()` default, "never opened" would be a
    /// flag somebody has to remember to set - and a buffer whose refresh
    /// was silently skipped is exactly the failure this codebase keeps
    /// finding. `Option` makes it unforgettable: there is nothing to
    /// refresh because there is nothing there.
    log: Option<LogBuffer>,
    /// The refs buffer's rows, held once opened. It has a query of its own
    /// (which ref everything is compared against) that `g` re-runs -
    /// which is also why a never-opened one must not be refreshed: its
    /// focus would be the empty string.
    refs: Option<crate::refs_buffer::RefsBuffer>,
    /// The cherry buffer's rows, held once opened - it too has a query of
    /// its own (head and upstream) that `g` re-runs, and that a
    /// never-opened buffer has no answer for.
    cherry: Option<crate::cherry_buffer::CherryBuffer>,
    active: Buffer,
    /// The `$` buffer's rows. Entries are re-read from the service each
    /// time it opens, since anything you do adds to them.
    process: crate::log_buffer::ProcessBuffer,
    /// The diff buffer, present only while one is open - unlike the log
    /// and process buffers, which are held whether showing or not. There
    /// is nothing to hold onto: it is built from one read and discarded
    /// when `q` buries it.
    diff: Option<crate::diff_buffer::DiffBuffer>,
    /// `magit-diff-refine-hunk`, which `D t` flips. Session-wide rather
    /// than per buffer: magit's is a global option, and its
    /// `magit-diff-toggle-refine-hunk` setq's that variable rather than a
    /// buffer-local one - unlike the margin settings, which are per buffer.
    refine_hunks: bool,
    modal: Option<Modal>,
    keymap: Keymap,
    /// What the renderer measured on the last frame - the page size for
    /// outline and modal paging alike.
    metrics: wagit_view::Metrics,
    status: Status,
    /// A row chosen but not yet run, with the popup's name for the message
    /// it will produce. The composition root takes it, dispatches it, and
    /// hands back the result - see `take_job`/`job_finished`.
    /// A worktree the session should re-open at, for the composition root
    /// to act on. Parked rather than acted on here for the same reason
    /// `pending_job` is: opening a `Repository` belongs to the root, and
    /// `wagit-app` names only a path.
    pending_reopen: Option<std::path::PathBuf>,
    /// The source path `R` resolved from point, parked while its bare
    /// prompt asks for a destination - the only piece of "what's at
    /// point" the answer needs, since `Modal::Prompt`'s only channel back
    /// is the destination text itself.
    pending_rename: Option<String>,
    /// `u`'s "set" half: which branch and which of the two popups
    /// (`b` itself, or `C`'s `magit-branch-configure`) to return to once
    /// the bare upstream-picking prompt answers - `Modal::Prompt` carries
    /// neither, being `Ctx`-less by design.
    pending_upstream: Option<(String, bool)>,
    /// `?`'s own `q` row (`magit-mode-bury-buffer`) burying the *status*
    /// buffer, which ends the session.
    ///
    /// **Not the same shape as the three `pending_*` fields above**, despite
    /// the name: those cross a boundary with no return path at all -
    /// `pending_reopen`/`pending_job` into the composition root (`wagit-app`
    /// cannot name a `Repository`), `pending_rename`/`pending_upstream`
    /// across *keypresses*, one action parking a value for a later prompt
    /// submission to consume. This one is set and taken inside a single
    /// `handle_key`, purely because the modal path is `Result<(), GitError>`
    /// and so has nowhere to put a `Flow`. Threading `Result<Flow, _>` out
    /// instead would touch all sixteen `app/dispatch/*` signatures and the
    /// router's ~35 arms for the sake of one row, which is why it doesn't.
    ///
    /// Consumed in `dispatch_key`, deliberately *before* its `?` - see the
    /// note there.
    pending_quit: bool,
    pending_job: Option<(
        crate::transient::Job<dyn GitService, GitError>,
        &'static str,
    )>,
}

impl App {
    /// Uses the built-in default keymap - real usage loads the user's config
    /// file instead via `with_keymap`.
    pub fn new(service: Box<dyn GitService>) -> Result<Self, GitError> {
        Self::with_keymap(service, default_keymap())
    }

    /// No repo path parameter: `service` is already scoped to one repo (see
    /// `GitService`'s doc comment), so `App` has nothing to do with a path.
    pub fn with_keymap(service: Box<dyn GitService>, keymap: Keymap) -> Result<Self, GitError> {
        let snapshot = crate::snapshot::build_snapshot(service.as_ref())?;
        let outline = Outline::new(&snapshot);
        Ok(App {
            service,
            snapshot,
            outline,
            log: None,
            refs: None,
            cherry: None,
            active: Buffer::Status,
            process: crate::log_buffer::ProcessBuffer::default(),
            diff: None,
            refine_hunks: true,
            modal: None,
            keymap,
            metrics: Default::default(),
            status: Status::default(),
            pending_reopen: None,
            pending_rename: None,
            pending_upstream: None,
            pending_quit: false,
            pending_job: None,
        })
    }

    /// Re-points the session at another worktree's repository.
    ///
    /// Swaps the service in place rather than rebuilding `App`, so the
    /// keymap (moved in at construction) survives without the composition
    /// root having to clone it back out. Every buffer resets: the log, the
    /// `$` log and any open diff all describe the *old* repository, and
    /// magit likewise gives you a fresh status buffer for the worktree you
    /// visit rather than carrying the previous one's views across.
    pub fn reopen(&mut self, service: Box<dyn GitService>) -> Result<(), GitError> {
        let snapshot = crate::snapshot::build_snapshot(service.as_ref())?;
        self.outline = Outline::new(&snapshot);
        self.snapshot = snapshot;
        self.service = service;
        self.log = None;
        self.refs = None;
        self.cherry = None;
        self.process = crate::log_buffer::ProcessBuffer::default();
        self.diff = None;
        self.modal = None;
        self.active = Buffer::Status;
        Ok(())
    }

    /// The buffer currently on screen. Every cursor, fold and dispatch
    /// operation goes through this rather than naming `self.outline`, which
    /// is what lets the whole `KEYMAP_ACTIONS` table work unchanged in the
    /// log buffer - magit's log carries the full command set for the same
    /// reason: it is not a special mode, just another section buffer.
    pub(crate) fn active_outline(&self) -> &Outline {
        match self.active {
            Buffer::Status => &self.outline,
            Buffer::Log => &self.log().outline,
            Buffer::Refs => &self.refs().outline,
            Buffer::Cherry => &self.cherry().outline,
            Buffer::Process => &self.process.outline,
            Buffer::Diff => &self.diff().outline,
        }
    }

    /// The log, refs and cherry buffers, each present once opened. Same
    /// invariant as `diff` below and enforced the same way: whatever
    /// switches `active` to one of them builds it first, so reaching for
    /// it while it is showing cannot fail. Callers that run *without* a
    /// buffer showing - `G`, which refreshes whatever exists - go through
    /// the `Option` directly instead.
    pub(crate) fn log(&self) -> &LogBuffer {
        self.log.as_ref().expect("the log buffer is open")
    }

    pub(crate) fn log_mut(&mut self) -> &mut LogBuffer {
        self.log.as_mut().expect("the log buffer is open")
    }

    pub(crate) fn refs(&self) -> &crate::refs_buffer::RefsBuffer {
        self.refs.as_ref().expect("the refs buffer is open")
    }

    pub(crate) fn refs_mut(&mut self) -> &mut crate::refs_buffer::RefsBuffer {
        self.refs.as_mut().expect("the refs buffer is open")
    }

    pub(crate) fn cherry(&self) -> &crate::cherry_buffer::CherryBuffer {
        self.cherry.as_ref().expect("the cherry buffer is open")
    }

    pub(crate) fn cherry_mut(&mut self) -> &mut crate::cherry_buffer::CherryBuffer {
        self.cherry.as_mut().expect("the cherry buffer is open")
    }

    /// The open diff buffer. `active` is only ever `Diff` while one
    /// exists - whatever opens it builds it before switching - so this is
    /// an invariant rather than a case to handle.
    pub(crate) fn diff(&self) -> &crate::diff_buffer::DiffBuffer {
        self.diff
            .as_ref()
            .expect("the diff buffer is only active once opened")
    }

    fn active_outline_mut(&mut self) -> &mut Outline {
        match self.active {
            Buffer::Status => &mut self.outline,
            Buffer::Log => &mut self.log_mut().outline,
            Buffer::Refs => &mut self.refs_mut().outline,
            Buffer::Cherry => &mut self.cherry_mut().outline,
            Buffer::Process => &mut self.process.outline,
            Buffer::Diff => {
                &mut self
                    .diff
                    .as_mut()
                    .expect("the diff buffer is only active once opened")
                    .outline
            }
        }
    }

    pub(crate) fn buffer(&self) -> Buffer {
        self.active
    }

    pub fn nodes(&self) -> &[Node] {
        self.active_outline().nodes()
    }

    /// The current branch/upstream state, for the status buffer's own
    /// `Head:`/`Merge:`/`Push:`/`Tag:` header lines - the only part of
    /// `self.snapshot` presentation code needs, so this exposes just that
    /// rather than the whole `RepoSnapshot`.
    pub fn branch(&self) -> &wagit_domain::types::Branch {
        &self.snapshot.branch
    }

    pub fn focused_node(&self) -> Option<&Node> {
        self.active_outline().focused_node()
    }

    /// Magit's `q` is `magit-mode-bury-buffer` in every buffer: in the log
    /// it returns to status, and in status it leaves magit. One key, one
    /// concept, different depth in the stack.
    pub fn bury(&mut self) -> Flow {
        match self.active {
            Buffer::Log | Buffer::Process | Buffer::Refs | Buffer::Cherry => {
                self.active = Buffer::Status;
                Flow::Continue
            }
            // A diff can be opened from the status buffer or from the log,
            // and magit's bury returns you where you came from rather than
            // to a fixed place.
            Buffer::Diff => {
                self.active = self.diff().return_to;
                self.diff = None;
                Flow::Continue
            }
            Buffer::Status => Flow::Quit,
        }
    }

    /// What one of the diff popup's rows asked for. `u`/`s` are served
    /// from the snapshot wagit already holds - magit re-runs `git diff`
    /// for them, but the answer is the same one the status buffer is
    /// showing, and a second read could only disagree with what is on
    /// screen.
    fn diff_query(
        &mut self,
        tag: u8,
        answers: &[String],
    ) -> Result<crate::diff_buffer::DiffQuery, GitError> {
        use crate::diff_actions::{
            DIFF_RANGE, DIFF_STAGED, DIFF_UNSTAGED, DIFF_WORKTREE, SHOW_COMMIT, SHOW_STASH,
        };
        use crate::diff_buffer::DiffQuery;
        Ok(match tag {
            DIFF_UNSTAGED => DiffQuery::SnapshotUnstaged,
            DIFF_STAGED => DiffQuery::SnapshotStaged,
            DIFF_WORKTREE => DiffQuery::Worktree,
            DIFF_RANGE => {
                let spec = answers.first().cloned().unwrap_or_default();
                // Magit reads one range spec. `a..b` is the common form;
                // for a bare revision magit diffs it against the worktree,
                // while wagit diffs it against HEAD - the path set for
                // "some other revision against the worktree" isn't one
                // wagit's status-derived read can answer.
                let (from, to) = match spec.split_once("..") {
                    Some((from, to)) => (from.to_string(), to.to_string()),
                    None => (spec.clone(), "HEAD".to_string()),
                };
                DiffQuery::Range { spec, from, to }
            }
            SHOW_COMMIT => DiffQuery::Revision(answers.first().cloned().unwrap_or_default()),
            SHOW_STASH => {
                let stash = answers.first().cloned().unwrap_or_default();
                DiffQuery::CommitFiles {
                    title: stash.clone(),
                    rev: stash,
                }
            }
            _ => DiffQuery::CommitFiles {
                title: String::new(),
                rev: String::new(),
            },
        })
    }

    /// Runs a query and returns what it produced. The one place that knows
    /// how each kind of diff is actually read, so `g` and the entry points
    /// cannot drift apart.
    pub(crate) fn resolve_diff(
        &self,
        query: &crate::diff_buffer::DiffQuery,
        args: &wagit_domain::types::DiffArgs,
    ) -> Result<crate::diff_buffer::DiffSubject, GitError> {
        use crate::diff_buffer::{DiffQuery, DiffSubject};
        let plain = |title: &str, files| DiffSubject::Plain {
            title: title.to_string(),
            files,
        };
        Ok(match query {
            DiffQuery::SnapshotUnstaged => {
                plain("Unstaged changes", self.snapshot.unstaged.clone())
            }
            DiffQuery::SnapshotStaged => plain("Staged changes", self.snapshot.staged.clone()),
            DiffQuery::Unstaged => plain("Unstaged changes", self.service.diff_unstaged(args)?),
            DiffQuery::Staged => plain("Staged changes", self.service.diff_staged(args)?),
            DiffQuery::Worktree => plain("Worktree", self.service.diff_worktree(args)?),
            DiffQuery::Range { spec, from, to } => {
                plain(spec, self.service.diff_range(from, to, args)?)
            }
            DiffQuery::Revision(rev) => {
                DiffSubject::Revision(self.service.commit_detail(rev, args)?)
            }
            DiffQuery::CommitFiles { title, rev } => {
                plain(title, self.service.commit_diff(rev, args)?)
            }
            DiffQuery::Stash(index) => DiffSubject::Stash {
                title: format!("stash@{{{index}}}"),
                diff: self.service.stash_diff(*index, args)?,
            },
        })
    }

    /// Shows `subject` in the diff buffer, remembering the buffer to bury
    /// back to. Every diff entry point goes through here - `RET` on a
    /// commit, and (once it exists) each row of the diff popup - so there
    /// is one place that knows what "open a diff" means.
    pub(crate) fn open_diff_buffer(
        &mut self,
        query: crate::diff_buffer::DiffQuery,
    ) -> Result<(), GitError> {
        self.open_diff_buffer_with(query, wagit_domain::types::DiffArgs::default())
    }

    /// The same, with the arguments to read it under - `d`'s `-U` on the
    /// way in, and `D`'s on a re-read.
    pub(crate) fn open_diff_buffer_with(
        &mut self,
        query: crate::diff_buffer::DiffQuery,
        args: wagit_domain::types::DiffArgs,
    ) -> Result<(), GitError> {
        let subject = self.resolve_diff(&query, &args)?;
        // `return_to` is where `q` buries back to, so a re-read of a diff
        // that is already showing must not record the diff buffer itself.
        let return_to = match &self.diff {
            Some(diff) if self.active == Buffer::Diff => diff.return_to,
            _ => self.active,
        };
        self.diff = Some(crate::diff_buffer::DiffBuffer::open(
            subject, query, args, return_to,
        ));
        self.active = Buffer::Diff;
        Ok(())
    }

    /// Magit's `y`, `magit-show-refs`.
    /// Magit's `Y`, `magit-cherry` - a plain command, so it reads its two
    /// branches through a bare prompt rather than a popup.
    pub fn open_cherry_prompt(&mut self) {
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::cherry_actions::CHERRY_STEPS,
            crate::dispatch_actions::OPEN_CHERRY,
        ));
    }

    /// Opens the cherry buffer for one branch against another.
    pub fn open_cherry_buffer(&mut self, head: &str, upstream: &str) -> Result<(), GitError> {
        let listing = self.service.cherry_listing(head, upstream)?;
        self.cherry = Some(crate::cherry_buffer::CherryBuffer::open(listing));
        self.active = Buffer::Cherry;
        Ok(())
    }

    /// Magit's `W`, `magit-patch`.
    pub fn open_patch_transient(&mut self) {
        self.modal = Some(Modal::patch(self.active == Buffer::Diff));
    }

    /// Magit's `w`, `magit-am`.
    pub fn open_am_transient(&mut self) {
        self.modal = Some(Modal::am(self.service.am_in_progress()));
    }

    /// Magit's `O`, `magit-subtree`.
    pub fn open_subtree_transient(&mut self) {
        self.modal = Some(Modal::subtree());
    }

    /// Magit's `o`, `magit-submodule`.
    pub fn open_submodule_transient(&mut self) {
        self.modal = Some(Modal::submodule());
    }

    /// Magit's `T`, `magit-notes`.
    pub fn open_notes_transient(&mut self) {
        self.modal = Some(Modal::notes(self.service.notes_merging()));
    }

    /// Magit's `C`, `magit-clone`.
    pub fn open_clone_transient(&mut self) {
        self.modal = Some(Modal::clone());
    }

    /// Magit's `I`, `magit-init` - a plain command rather than a
    /// transient, so it opens a bare prompt rather than a popup.
    pub fn open_init_prompt(&mut self) {
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::cherry_actions::INIT_STEPS,
            crate::dispatch_actions::OPEN_INIT,
        ));
    }

    /// Magit's `x`, `magit-reset-quickly` - a plain command, so it reads
    /// its target through a bare prompt rather than the `X` popup.
    pub fn open_reset_quickly_prompt(&mut self) {
        self.modal = Some(Modal::prompt(
            self.service.as_ref(),
            crate::reset_actions::QUICK_STEPS,
            crate::dispatch_actions::RESET_QUICKLY,
        ));
    }

    /// Magit's `R`, `magit-file-rename`. The source is resolved from
    /// point here, the same directness `K` already has, and parked in
    /// `pending_rename` for `dispatch_from_modal` to pick back up once
    /// the destination is answered - the prompt's own wording names it,
    /// which is what `Modal::prompt_with` exists for.
    pub fn open_rename_prompt(&mut self) {
        let Some(path) = self.context().current_file_to_rename() else {
            return;
        };
        self.pending_rename = Some(path.clone());
        self.modal = Some(Modal::prompt_with(
            self.service.as_ref(),
            crate::cherry_actions::RENAME_STEPS,
            crate::dispatch_actions::RENAME_FILE,
            format!("Move {path} to destination (enter to confirm, esc to cancel):"),
        ));
    }

    pub fn open_show_refs_transient(&mut self) {
        // Magit's `magit-show-refs-arguments` returns the *showing*
        // buffer's own arguments when the major mode is `magit-refs-mode`,
        // so reopening the popup there arrives holding them rather than
        // resetting to the defaults.
        let in_refs = self.active == Buffer::Refs;
        let options = if in_refs {
            crate::show_refs_actions::options_from(&self.refs().args)
        } else {
            crate::transient::Options::new()
        };
        self.modal = Some(Modal::show_refs(in_refs, options));
    }

    /// Opens the refs buffer comparing everything against `focus` -
    /// magit's `magit-refs-setup-buffer`, which its three `y` rows all end
    /// in with a different ref.
    ///
    /// The verbosity carries over from whatever the last refs buffer was
    /// showing, as magit's buffer-local `magit-refs-show-commit-count`
    /// does when `magit-refs-setup-buffer` reuses the same buffer.
    pub fn open_refs_buffer(
        &mut self,
        focus: String,
        args: wagit_domain::types::RefArgs,
    ) -> Result<(), GitError> {
        // Carried over from the last refs buffer, as magit's buffer-local
        // `magit-refs-show-commit-count` is when `magit-refs-setup-buffer`
        // reuses the buffer - and `RefCounts::default()` (Off) on a first
        // open, which is the value `RefsBuffer::empty` used to hold.
        let counts = self
            .refs
            .as_ref()
            .map_or_else(Default::default, |refs| refs.counts);
        let listing = self.service.list_refs(&focus, counts, &args)?;
        self.refs = Some(crate::refs_buffer::RefsBuffer::open(
            focus, counts, args, listing,
        ));
        self.active = Buffer::Refs;
        Ok(())
    }

    /// `r` in the `y` popup - `magit-refs-set-show-commit-count`, which
    /// `setq-local`s the verbosity and then refreshes. Re-reads rather
    /// than rebuilding: the counts are something the read computes, and
    /// only when it will show them.
    pub fn set_ref_counts(
        &mut self,
        counts: wagit_domain::types::RefCounts,
    ) -> Result<(), GitError> {
        self.refs_mut().counts = counts;
        let listing = self
            .service
            .list_refs(&self.refs().focus, counts, &self.refs().args)?;
        self.refs_mut().listing = listing;
        self.refs_mut().rebuild();
        Ok(())
    }

    /// `git init <directory>`, then re-point the session there - magit's
    /// `magit-init`, whose last act is `magit-status-setup-buffer`.
    ///
    /// Magit asks first when the directory is already inside a repository,
    /// with two different questions: one for re-initialising a repository
    /// root and one for creating a repository *inside* another. Both are
    /// its own wording.
    fn init_repository(&mut self, directory: String) -> Result<(), GitError> {
        if let Some(toplevel) = self.service.toplevel_of(&directory) {
            let same = std::path::Path::new(&toplevel) == std::path::Path::new(&directory);
            let prompt = if same {
                format!("Reinitialize existing repository {directory}? (y or n)")
            } else {
                format!("{toplevel} is a repository.  Create another in {directory}? (y or n)")
            };
            self.modal = Some(Modal::confirm_tagged(
                prompt,
                crate::dispatch_actions::CONFIRM_INIT,
                vec![directory],
            ));
            return Ok(());
        }
        self.service.init_repository(&directory)?;
        self.pending_reopen = Some(std::path::PathBuf::from(directory));
        Ok(())
    }

    /// What the showing diff buffer is a diff *of*, for `W s` to re-run
    /// as `git diff`. `None` when no diff buffer is open, which is the
    /// case magit refuses outright.
    fn patch_source(&self) -> Option<wagit_domain::types::PatchSource> {
        use crate::diff_buffer::DiffQuery;
        use wagit_domain::types::PatchSource;
        let query = self.diff.as_ref().map(|d| &d.query)?;
        Some(match query {
            // `d t` shows a commit's files as a plain diff; the patch is
            // that commit's own either way.
            DiffQuery::Revision(sha) => PatchSource::Commit(sha.clone()),
            DiffQuery::CommitFiles { rev, .. } => PatchSource::Commit(rev.clone()),
            DiffQuery::Stash(index) => PatchSource::Stash(*index),
            DiffQuery::Range { from, to, .. } => PatchSource::Range {
                from: from.clone(),
                to: to.clone(),
            },
            DiffQuery::Worktree => PatchSource::Worktree,
            DiffQuery::Unstaged | DiffQuery::SnapshotUnstaged => PatchSource::Unstaged,
            DiffQuery::Staged | DiffQuery::SnapshotStaged => PatchSource::Staged,
        })
    }

    /// `o k`'s tail: magit stashes a dirty module before removing it, so
    /// the work is recoverable, and then runs its three commands.
    fn remove_submodule(
        &mut self,
        module: &str,
        args: &wagit_domain::types::SubmoduleArgs,
        stash_first: bool,
    ) -> Result<(), GitError> {
        if stash_first {
            self.service.submodule_stash(module)?;
        }
        self.service.submodule_remove(module, args)
    }

    /// Magit's `$`. Re-read on every open: anything you did since last time
    /// added to it.
    pub fn open_process_buffer(&mut self) {
        self.process = crate::log_buffer::ProcessBuffer::open(self.service.process_log());
        self.active = Buffer::Process;
    }

    pub fn open_commit_transient(&mut self) {
        self.modal = Some(Modal::commit_transient(self.context().current_commit()));
    }

    pub fn open_stash_transient(&mut self) {
        self.modal = Some(Modal::stash_transient(self.context().current_stash()));
    }

    pub fn open_push_transient(&mut self) {
        self.modal = Some(Modal::push_transient(&self.snapshot.branch.name));
    }

    pub fn open_fetch_transient(&mut self) {
        self.modal = Some(Modal::fetch_transient());
    }

    pub fn open_pull_transient(&mut self) {
        self.modal = Some(Modal::pull_transient(&self.snapshot.branch.name));
    }

    pub fn open_merge_transient(&mut self) {
        self.modal = Some(Modal::merge_transient(self.service.merge_in_progress()));
    }

    pub fn open_diff_transient(&mut self) {
        self.modal = Some(Modal::diff_transient());
    }

    /// Magit's `Z`. No context: every question the popup asks is answered
    /// by a fresh `list_worktrees` when the picker opens, since a row can
    /// create or delete one while the popup is still up.
    pub fn open_worktree_transient(&mut self) {
        self.modal = Some(Modal::worktree_transient());
    }

    /// Magit's `j`, and only in the status buffer - `magit-status-jump`
    /// lives in `magit-status-mode-map`, while the log buffer binds `j` to
    /// something else entirely. Elsewhere this does nothing, rather than
    /// offering a popup whose every row names a section that buffer hasn't
    /// got.
    /// Magit's `L`, `magit-log-refresh`.
    ///
    /// Log buffer only. Magit binds `L` in `magit-mode-map`, but gates its
    /// full argument groups on `(eq major-mode 'magit-log-mode)`
    /// (`magit-log-infix-arguments--show-p`); elsewhere it offers a reduced
    /// set that edits the *status* buffer's log sections, which wagit does
    /// not parameterise. So this does nothing there rather than opening a
    /// popup whose every row would be inert.
    pub fn open_log_refresh(&mut self) {
        if self.active != Buffer::Log {
            return;
        }
        self.modal = Some(Modal::log_refresh(crate::log_actions::options_from(
            &self.log().args,
        )));
    }

    /// Magit's `D`, `magit-diff-refresh`. Diff buffer only - see
    /// `diff_refresh_actions`' module comment for why the status half is
    /// absent.
    pub fn open_diff_refresh(&mut self) {
        let Some(diff) = &self.diff else { return };
        if self.active != Buffer::Diff {
            return;
        }
        let plain = matches!(diff.subject, crate::diff_buffer::DiffSubject::Plain { .. });
        let options = crate::diff_actions::options_from(&diff.args);
        self.modal = Some(Modal::diff_refresh(plain, options));
    }

    /// Magit's `B`, `magit-bisect`.
    pub fn open_bisect_transient(&mut self) {
        self.modal = Some(Modal::bisect(self.service.bisect_in_progress()));
    }

    /// Magit's `i`, `magit-gitignore`. The pattern is prefilled from the
    /// file at point, as `magit-gitignore-read-pattern` does.
    pub fn open_gitignore_transient(&mut self) {
        let path = self.context().current_file_path();
        self.modal = Some(Modal::gitignore(path));
    }

    pub fn open_jump_transient(&mut self) {
        if self.active != Buffer::Status {
            return;
        }
        self.modal = Some(Modal::jump_transient(crate::jump_actions::Sections {
            present: self.outline.section_kinds(),
            unpushed: crate::snapshot::shows_unpushed(&self.snapshot.branch),
        }));
    }

    /// Magit's `!`.
    pub fn open_run_transient(&mut self) {
        self.modal = Some(Modal::run_transient());
    }

    /// Magit's `r`.
    pub fn open_rebase_transient(&mut self) {
        self.modal = Some(Modal::rebase_transient(
            self.service.rebase_in_progress(),
            &self.snapshot.branch.name,
        ));
    }

    /// Magit's `A` and `V`. Both resolve the same context when they open:
    /// whether a sequence is half-finished, and the commit at point.
    pub fn open_cherry_pick_transient(&mut self) {
        self.modal = Some(Modal::cherry_pick_transient(self.sequencing()));
    }

    pub fn open_revert_transient(&mut self) {
        self.modal = Some(Modal::revert_transient(self.sequencing()));
    }

    fn sequencing(&self) -> crate::sequence_actions::Sequencing {
        crate::sequence_actions::Sequencing {
            in_progress: self.service.sequencer_in_progress(),
            target: self.context().current_commit(),
        }
    }

    /// Magit's `M`. The current remote is read now rather than per
    /// keypress, as magit resolves the transient's scope when it opens.
    pub fn open_remote_transient(&mut self) {
        self.modal = Some(Modal::remote_transient(self.service.current_remote()));
    }

    /// Magit's `t`.
    pub fn open_tag_transient(&mut self) {
        self.modal = Some(Modal::tag_transient());
    }

    pub fn open_reset_transient(&mut self) {
        self.modal = Some(Modal::reset_transient(&self.snapshot.branch.name));
    }

    pub fn open_branch_transient(&mut self) {
        self.modal = Some(Modal::branch_transient(&self.snapshot.branch.name));
    }

    pub fn open_help(&mut self) {
        self.modal = Some(Modal::dispatch_transient(self.active == Buffer::Status));
    }

    pub fn open_log_menu(&mut self) {
        self.modal = Some(Modal::log_menu());
    }

    /// Routes a keypress: to the open popup if there is one, otherwise
    /// through the keymap to a top-level action.
    ///
    /// This is the whole input contract. The composition root reads
    /// terminal events and hands them here; it doesn't need to know whether
    /// a popup is open, what the keymap says, or which action table exists -
    /// all of which live in this crate, and used to be reachable only by
    /// exposing `modal()` and `keymap()` so the binary could re-implement
    /// the routing itself.
    pub fn handle_key(&mut self, key: crate::transient::Key) -> Flow {
        // Anything you type clears the previous message first, so the row
        // always describes the *current* command rather than a stale one.
        self.status = Status::Idle;
        match self.dispatch_key(key) {
            Ok(flow) => flow,
            // A git command failing is a normal outcome, not a reason to end
            // the session - nor to block on. It goes to the status row and
            // you carry on, which is what magit does by tinting the mode
            // line rather than opening anything.
            Err(error) => {
                // A command can change the worktree and *still* fail: a
                // conflicting merge is exactly that - git exits non-zero
                // having left conflict markers and MERGE_HEAD behind. The
                // buffer has to be rebuilt before the failure is reported,
                // or it keeps showing the pre-command state until the next
                // manual `g`, which is how a conflict used to become
                // invisible at the moment it happened.
                let _ = self.refresh();
                self.status = Status::Error(error.to_string());
                Flow::Continue
            }
        }
    }

    /// The work a popup chose, for the composition root to dispatch. `None`
    /// unless a row was just selected.
    pub fn take_job(
        &mut self,
    ) -> Option<(
        crate::transient::Job<dyn GitService, GitError>,
        &'static str,
    )> {
        self.pending_job.take()
    }

    /// The worktree the session should re-open at - magit's `Z g`
    /// (`magit-worktree-status`), and the tail of `Z b`/`Z c`, both of
    /// which end in `magit-diff-visit-directory`.
    ///
    /// Magit gets this free because another repository is just another
    /// buffer. wagit has one session over one `Repository`, so re-pointing
    /// it means rebuilding at the root - the same hand-back shape as
    /// `take_job`, and for the same reason: `wagit-app` cannot name a
    /// `Repository`.
    pub fn take_reopen(&mut self) -> Option<std::path::PathBuf> {
        self.pending_reopen.take()
    }

    /// A failure the composition root hit doing work the session asked
    /// for - opening the repository `take_reopen` named, say.
    ///
    /// Widens the session's contract for the same reason `job_finished`
    /// does: the root performs work on the session's behalf and has to be
    /// able to say it went wrong. It lands in the status row, like every
    /// other failed command - not a modal.
    pub fn report_error(&mut self, message: &str) {
        self.status = Status::Error(message.to_string());
    }

    /// A dispatched job's result, applied. Refreshes either way: a command
    /// can change the worktree and still fail - a conflicting merge does
    /// exactly that.
    pub fn job_finished(&mut self, label: &str, result: Result<(), GitError>) {
        let _ = self.refresh();
        self.status = match result {
            // Fetch and pull can succeed while changing nothing the outline
            // shows, so silence would be indistinguishable from "nothing
            // happened".
            Ok(()) => Status::Message(format!("{label} finished.")),
            Err(error) => Status::Error(error.to_string()),
        };
    }

    pub(crate) fn status(&self) -> &Status {
        &self.status
    }

    fn dispatch_key(&mut self, key: crate::transient::Key) -> Result<Flow, GitError> {
        if self.modal.is_some() {
            let result = self.handle_modal_key(key);
            // Taken *before* `?`, not after: an error propagating out of a
            // row that had already set the flag would otherwise leave it
            // set for good - nothing else clears it - and the next modal
            // keypress in any popup would end the session with that popup
            // still on screen. Not reachable today (`bury` is infallible
            // and the `RUN_BURY` arm sets the flag last), but it is the
            // same "fallible work after the state was set" shape the
            // `pending_upstream` review already caught once.
            let quit = std::mem::take(&mut self.pending_quit);
            result?;
            // `?`'s `q` row is the one modal row that can end the session.
            return Ok(if quit { Flow::Quit } else { Flow::Continue });
        }
        let Some(name) =
            crate::keymap::resolve_action(&crate::keymap::key_string(key), &self.keymap)
        else {
            return Ok(Flow::Continue);
        };
        let Some(action) = crate::keymap_actions::KEYMAP_ACTIONS
            .iter()
            .find(|a| a.name == name)
        else {
            return Ok(Flow::Continue);
        };
        (action.handler)(self)
    }

    /// Routes a keypress to the open modal, dispatches whatever git action
    /// it decides on, and refreshes on success. A failed command
    /// propagates via `?` - same behavior as `stage`/`unstage`/`discard`
    /// already have, so popup and non-popup actions fail the same way.
    fn handle_modal_key(&mut self, key: crate::transient::Key) -> Result<(), GitError> {
        let Some(modal) = self.modal.as_mut() else {
            return Ok(());
        };
        let title = modal.title();
        match modal.handle_key(self.service.as_ref(), key, self.metrics) {
            crate::transient::Outcome::None => Ok(()),
            crate::transient::Outcome::Close => {
                self.modal = None;
                Ok(())
            }
            crate::transient::Outcome::Done(result) => {
                self.modal = None;
                result?;
                self.refresh()
            }
            crate::transient::Outcome::Run(job) => {
                self.modal = None;
                // Handed out rather than run: a popup's row is the slow
                // kind - fetch, pull, push, merge - and running it here
                // would block the loop that has to keep painting.
                self.status = Status::Message(format!("Running {}...", title.to_lowercase()));
                self.pending_job = Some((job, title));
                Ok(())
            }
            crate::transient::Outcome::Dispatch { tag, answers } => {
                self.dispatch_from_modal(tag, answers)
            }
        }
    }

    /// Re-runs the log buffer's own arguments. A no-op when there is no
    /// log buffer: `magit-refresh-all` iterates the repository's *live*
    /// buffers, and one that was never opened is not among them - which
    /// is the whole reason these are `Option`s rather than values with an
    /// `empty()` state.
    fn refresh_log(&mut self) -> Result<(), GitError> {
        let Some(args) = self.log.as_ref().map(|log| log.args.clone()) else {
            return Ok(());
        };
        self.log_mut().entries = self.service.log_entries(&args)?;
        Ok(())
    }

    /// Re-runs the cherry buffer's own head/upstream pair. Never opened
    /// means never asked: `cherry_listing("", "")` is a real `git cherry`
    /// invocation against two empty refs.
    fn refresh_cherry(&mut self) -> Result<(), GitError> {
        let Some(cherry) = self.cherry.as_ref() else {
            return Ok(());
        };
        let (head, upstream) = (cherry.listing.head.clone(), cherry.listing.upstream.clone());
        let listing = self.service.cherry_listing(&head, &upstream)?;
        let cherry = self.cherry_mut();
        cherry.listing = listing;
        cherry.rebuild();
        Ok(())
    }

    /// Re-runs the refs read against the focus the buffer already holds,
    /// which is why that focus lives on the buffer rather than being a
    /// parameter of the open.
    fn refresh_refs(&mut self) -> Result<(), GitError> {
        let Some(refs) = self.refs.as_ref() else {
            return Ok(());
        };
        let (focus, counts, args) = (refs.focus.clone(), refs.counts, refs.args.clone());
        let listing = self.service.list_refs(&focus, counts, &args)?;
        let refs = self.refs_mut();
        refs.listing = listing;
        refs.rebuild();
        Ok(())
    }

    /// Re-takes the process log. In place, not `ProcessBuffer::open`:
    /// that builds a fresh outline and jumps the cursor to the last row,
    /// so refreshing the buffer you are standing in would move point and
    /// re-expand everything you had folded. The other helpers all mutate
    /// and let `Outline::rebuild` carry the selection through.
    ///
    /// **Magit refreshes this buffer not at all** - `magit-refresh-buffer`
    /// looks up a `magit-process-refresh-buffer` that does not exist, so
    /// it is a no-op there. That is not a divergence to copy but a
    /// difference in mechanism: magit's process buffer is appended to as
    /// commands run and so is never stale, while wagit's is a snapshot
    /// taken when `$` opens. Re-reading is what reproduces the state
    /// magit's buffer is already in.
    fn refresh_process(&mut self) -> Result<(), GitError> {
        self.process.entries = self.service.process_log();
        self.process.rebuild();
        Ok(())
    }

    /// Re-runs the open diff's own query - the point of holding a
    /// `DiffQuery` beside the answer it produced.
    fn refresh_diff(&mut self) -> Result<(), GitError> {
        let Some((query, args)) = self
            .diff
            .as_ref()
            .map(|diff| (diff.query.clone(), diff.args.clone()))
        else {
            return Ok(());
        };
        let subject = self.resolve_diff(&query, &args)?;
        let diff = self.diff.as_mut().expect("checked just above");
        diff.subject = subject;
        diff.rebuild();
        Ok(())
    }

    /// `g` - magit's `magit-refresh`: the buffer point is in, plus the
    /// status buffer, which it refreshes as well
    /// (`magit-refresh-status-buffer`). Everything else keeps whatever it
    /// last read, which is what `G` exists to fix.
    pub fn refresh(&mut self) -> Result<(), GitError> {
        self.snapshot = crate::snapshot::build_snapshot(self.service.as_ref())?;
        match self.active {
            Buffer::Log => self.refresh_log()?,
            Buffer::Cherry => self.refresh_cherry()?,
            Buffer::Refs => self.refresh_refs()?,
            // `magit-refresh` is `(cond ((derived-mode-p 'magit-mode)
            // (magit-refresh-buffer)))` - *whatever* buffer point is in -
            // and `magit-diff-refresh-buffer`/`magit-revision-refresh-buffer`
            // both exist, so real `g` in a diff re-reads it. wagit did
            // not, which was an omission rather than a design; it costs
            // one arm now that `G` needs the helper anyway.
            Buffer::Diff => self.refresh_diff()?,
            // And the process buffer for the reason given on
            // `refresh_process`: magit's is appended to live, so `g`
            // there has nothing to do, while wagit's is a snapshot that
            // has to be re-taken to be in the same state.
            Buffer::Process => self.refresh_process()?,
            // Nothing beyond the snapshot above, which is the status
            // buffer's own content.
            Buffer::Status => {}
        }
        self.rebuild();
        Ok(())
    }

    /// `G` - `magit-refresh-all`, which is
    /// `(dolist (buffer (magit-mode-get-buffers)) … (magit-refresh-buffer))`:
    /// every buffer of this repository, not just the one showing.
    ///
    /// The distinction is real here, not a formality. `App::refresh`
    /// re-reads only the active buffer, and `bury` gives a read-free path
    /// back onto a stale one - `l`, `RET`, `q` lands on the log's captured
    /// entries. Rows rebuilding every frame does not help: they rebuild
    /// from held *data*, and the data is what goes stale.
    ///
    /// A buffer that was never opened is not refreshed, because in magit
    /// it does not exist. That is `Option::is_none` here rather than a
    /// flag, so it cannot be forgotten.
    pub fn refresh_all(&mut self) -> Result<(), GitError> {
        self.snapshot = crate::snapshot::build_snapshot(self.service.as_ref())?;
        // **Every buffer is refreshed even if an earlier one fails**, which
        // is why these are collected rather than `?`-chained. A parked
        // buffer can become unreadable while you are elsewhere - open `Y`
        // against a branch, `q` back to status, delete the branch - and
        // `bury` does not drop it, so a chain of `?` here would make `G`
        // fail on that buffer *forever*, from any buffer, refreshing
        // nothing else on the way. Verified by hand before this shape was
        // chosen.
        //
        // Magit reaches the same place differently: `magit--git-insert`
        // ignores git's exit code unless `magit-git-debug` is set, so a
        // stale buffer's washer inserts nothing and the `dolist` carries
        // on. wagit reports the failure instead of swallowing it - the
        // status row is where a failed command goes here - but it reports
        // it *after* doing all the work, not instead of it.
        let outcomes = [
            self.refresh_log(),
            self.refresh_cherry(),
            self.refresh_refs(),
            self.refresh_diff(),
            self.refresh_process(),
        ];
        self.rebuild();
        match outcomes.into_iter().find_map(Result::err) {
            Some(err) => Err(err),
            None => Ok(()),
        }
    }

    pub fn selected(&self) -> Option<usize> {
        self.active_outline().selected()
    }

    pub fn select(&mut self, index: usize) {
        self.active_outline_mut().select(index);
    }

    pub fn set_list_height(&mut self, height: u16) {
        self.active_outline_mut().set_list_height(height);
    }

    /// Feeds back what the last frame measured. Called by the composition
    /// root after each draw.
    pub fn observe(&mut self, metrics: wagit_view::Metrics) {
        self.metrics = metrics;
        self.active_outline_mut()
            .set_list_height(metrics.list_height);
    }

    /// Runs `f` against the outline plus the context it needs. Destructures
    /// `self` so the outline is borrowed mutably while the snapshot and
    /// visited-diff cache are borrowed immutably - the compiler can't see
    /// those are disjoint through a `&mut self` method call.
    fn with_outline<R>(&mut self, f: impl FnOnce(&mut Outline, &outline::Context) -> R) -> R {
        let App {
            active,
            outline,
            log,
            refs,
            cherry,
            process,
            diff,
            snapshot,
            ..
        } = self;
        match active {
            Buffer::Status => f(outline, &outline::Context::Status { snapshot }),
            Buffer::Refs => {
                let crate::refs_buffer::RefsBuffer {
                    focus,
                    counts,
                    listing,
                    cherries,
                    outline,
                    ..
                } = refs.as_mut().expect("the refs buffer is open");
                f(
                    outline,
                    &outline::Context::Refs {
                        listing,
                        focus,
                        counts: *counts,
                        cherries,
                    },
                )
            }
            Buffer::Cherry => {
                let crate::cherry_buffer::CherryBuffer { listing, outline } =
                    cherry.as_mut().expect("the cherry buffer is open");
                f(outline, &outline::Context::Cherry { listing })
            }
            Buffer::Log => {
                let LogBuffer {
                    entries, outline, ..
                } = log.as_mut().expect("the log buffer is open");
                f(outline, &outline::Context::Log { entries })
            }
            Buffer::Process => {
                let crate::log_buffer::ProcessBuffer { entries, outline } = process;
                f(outline, &outline::Context::Process { entries })
            }
            Buffer::Diff => {
                let diff = diff
                    .as_mut()
                    .expect("the diff buffer is only active once opened");
                f(
                    &mut diff.outline,
                    &outline::Context::Diff {
                        subject: &diff.subject,
                    },
                )
            }
        }
    }

    // Cursor motion and folding live on `Outline`; `App` forwards so the
    // keymap table and `wagit-render` keep a single entry point.
    pub fn move_next(&mut self) {
        self.active_outline_mut().move_next();
    }
    pub fn move_prev(&mut self) {
        self.active_outline_mut().move_prev();
    }
    pub fn move_line(&mut self, forward: bool) {
        self.active_outline_mut().move_line(forward);
    }
    pub fn move_page(&mut self, forward: bool) {
        self.active_outline_mut().move_page(forward);
    }
    pub fn move_sibling(&mut self, forward: bool) {
        self.with_outline(|outline, ctx| outline.move_sibling(ctx, forward));
    }
    /// `^`, `magit-section-up`.
    pub fn move_parent(&mut self) {
        self.active_outline_mut().move_parent();
    }
    /// `TAB`. In the log buffer a commit row folds its own diff open, which
    /// means fetching it the first time - the one fold that needs git, and
    /// the reason this returns a `Result` where the others don't.
    pub fn toggle(&mut self) -> Result<(), GitError> {
        // A ref row's body is its cherry commits, and reading them is one
        // `git cherry` per ref - so it happens here, once, on the way in.
        // Magit's own washer runs once per section for the same reason.
        if self.active == Buffer::Refs {
            if let Some(Node::Ref { id, .. }) = self.focused_node() {
                let id = id.clone();
                // Refs open collapsed, so a row with nothing cached is
                // always on its way open - there is no wasted read here.
                if !id.is_empty() && !self.refs().cherries.contains_key(&id) {
                    let cherries = self.service.cherries(&self.refs().focus, &id)?;
                    self.refs_mut().cherries.insert(id, cherries);
                }
            }
        }
        if self.active == Buffer::Process {
            if let Some(index) = self.process.entry_at(self.selected()) {
                let crate::log_buffer::ProcessBuffer { entries, outline } = &mut self.process;
                outline.toggle_process(index, &outline::Context::Process { entries });
            }
            return Ok(());
        }
        // A commit is a leaf, as in magit: `magit-section-toggle` on a
        // commit section reports `children: 0` and changes nothing, in the
        // log and the status buffer alike. `RET` (`magit-show-commit`,
        // `visit`) is the only route to a commit's diff. `Node::Commit`
        // offers no `ActionId::Fold`, so `Outline::toggle`'s own gate is
        // what makes this inert - there is no case for it here.
        self.with_outline(|outline, ctx| outline.toggle(ctx));
        Ok(())
    }
    pub fn toggle_all(&mut self) {
        self.with_outline(|outline, ctx| outline.toggle_all(ctx));
    }

    /// `M-1`..`M-4`. Status buffer only for now - a diff/revision
    /// buffer's files sit at a different depth than the status buffer's
    /// own (root-level siblings of the diffstat, not nested under a
    /// section header), and the log/refs/cherry buffers' shapes each need
    /// their own mapping - the same buffer-by-buffer rollout `L`/`D` and
    /// `a`/`v` already followed, rather than one mapping approximated
    /// across shapes it doesn't actually fit.
    pub fn show_level(&mut self, level: u8) {
        if self.active != Buffer::Status {
            return;
        }
        self.with_outline(|outline, ctx| outline.show_level(ctx, level));
    }

    /// Both buffers, not just the visible one: an action taken from the log
    /// buffer still changes the working tree the status buffer is showing.
    fn rebuild(&mut self) {
        let App {
            outline,
            snapshot,
            log,
            ..
        } = self;
        outline.rebuild(&outline::Context::Status { snapshot });
        if let Some(log) = log {
            log.rebuild();
        }
    }
}
