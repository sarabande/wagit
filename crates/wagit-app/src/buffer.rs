//! What every buffer can do: re-read itself.
//!
//! Most buffers hold data read from the repository, and `G`
//! (`magit-refresh-all`) re-reads every one that exists. **The live set is
//! `buffers!` in `app.rs`, not a number here** - this sentence said "nine"
//! and was ten within the month, which is the counting habit the same
//! standards doc records going stale four times elsewhere. That used to be
//! eight near-identical methods on `App` and a **hand-written array**
//! naming them - the one place in `app/dispatch`-shaped code where leaving
//! a buffer out was silent rather than a compile error, since an array is
//! not a match. Two of its eight entries had nothing asserting them.
//!
//! An architecture review in 2026-08-22 considered unifying `App`'s buffer
//! handling and rejected it, on the reasoning that every buffer-keyed site
//! is an exhaustive `enum` match the compiler already checks. That
//! reasoning was right, and still is, for `active_outline`, `bury`, and
//! `view`'s header and margin - which is why this touches none of them.
//! It was the *refresh* path that grew an array beside those matches, and
//! that is the whole of what moves here. See `docs/adr/0007`.
//!
//! Each buffer's re-read is the same shape: take the query it holds, ask
//! the service, write the answer back, rebuild the rows. As `App` methods
//! each had to clone the query, drop the borrow, and re-borrow the buffer
//! mutably; as a method on the buffer itself, holding `&mut self` with the
//! service arriving separately, that dance disappears.

use wagit_domain::GitError;
use wagit_domain::service::prelude::*;
use wagit_domain::types::RepoSnapshot;

/// A buffer that can re-read itself.
///
/// **`snapshot` is used by exactly one implementor** - a diff buffer whose
/// query is `d u`/`d s`, which magit serves from what the status buffer is
/// already showing rather than a second read. The others ignore it. That
/// is a shared context with one real reader rather than generality on
/// spec: without it the diff buffer would be the single exception, and a
/// single exception is what this refactor exists to remove.
pub(crate) trait Refresh {
    fn refresh(
        &mut self,
        service: &dyn GitService,
        snapshot: &RepoSnapshot,
    ) -> Result<(), GitError>;
}

impl Refresh for crate::log_buffer::LogBuffer {
    fn refresh(&mut self, service: &dyn GitService, _: &RepoSnapshot) -> Result<(), GitError> {
        // `g`/`G` are `magit-refresh`, which re-runs no mode: the
        // shortstat margin is still whatever `L x` last left it.
        self.entries = service.log_entries(&self.args.clone(), self.margin_shortstat)?;
        Ok(())
    }
}

impl Refresh for crate::log_buffer::LogSelectBuffer {
    fn refresh(
        &mut self,
        service: &dyn GitService,
        snapshot: &RepoSnapshot,
    ) -> Result<(), GitError> {
        // `magit-log-select-refresh-buffer` re-runs the same
        // `magit--insert-log` the log buffer does, so this is the log
        // buffer's own re-read against the arguments the selection holds -
        // delegated rather than repeated, since they are the same call.
        //
        // **The rebuild is load-bearing, and it is not a double.** It
        // looks like one next to `LogBuffer`'s impl above, which omits it
        // - but that omission works only because `App::rebuild` rebuilds
        // the status outline *and the log buffer* by name, a hardcoded
        // pair that does not include this buffer. Nothing else would
        // rebuild a parked selection, so `G` would update its entries and
        // leave its rows stale. Caught by
        // `refresh_all::refresh_all_updates_a_log_select_buffer_that_is_not_showing`
        // after a review suggested removing it; `RefsBuffer`,
        // `CherryBuffer` and `ReflogBuffer` all rebuild here for the same
        // reason, so the log buffer is the exception rather than this.
        self.log.refresh(service, snapshot)?;
        self.log.rebuild();
        Ok(())
    }
}

impl Refresh for crate::refs_buffer::RefsBuffer {
    fn refresh(&mut self, service: &dyn GitService, _: &RepoSnapshot) -> Result<(), GitError> {
        // Against the focus the buffer already holds, which is why that
        // focus lives on the buffer rather than being a parameter of the
        // open. `self.margin.visible` is what decides whether this read
        // pays for a per-ref commit lookup at all (#167).
        self.listing = service.list_refs(
            &self.focus.clone(),
            self.counts,
            &self.args.clone(),
            self.margin.visible,
        )?;
        self.rebuild();
        Ok(())
    }
}

impl Refresh for crate::cherry_buffer::CherryBuffer {
    fn refresh(&mut self, service: &dyn GitService, _: &RepoSnapshot) -> Result<(), GitError> {
        let (head, upstream) = (self.listing.head.clone(), self.listing.upstream.clone());
        self.listing = service.cherry_listing(&head, &upstream)?;
        self.rebuild();
        Ok(())
    }
}

impl Refresh for crate::reflog_buffer::ReflogBuffer {
    fn refresh(&mut self, service: &dyn GitService, _: &RepoSnapshot) -> Result<(), GitError> {
        // Against the ref *and the limit* the buffer holds, not the
        // constant it was seeded from - `-`/`+`/`=` mutate `self.limit`
        // and this is the read they spend it on (#165).
        self.entries = service.reflog_entries(&self.refname.clone(), self.limit)?;
        self.rebuild();
        Ok(())
    }
}

impl Refresh for crate::stashes_buffer::StashesBuffer {
    fn refresh(&mut self, service: &dyn GitService, _: &RepoSnapshot) -> Result<(), GitError> {
        // In place, leaving the cursor where it is - `StashesBuffer::open`
        // would jump it back to the first row.
        self.stashes = service.list_stashes()?;
        self.rebuild();
        Ok(())
    }
}

impl Refresh for crate::submodule_list_buffer::SubmoduleListBuffer {
    fn refresh(&mut self, service: &dyn GitService, _: &RepoSnapshot) -> Result<(), GitError> {
        self.entries = service.submodule_list_entries()?;
        self.rebuild();
        Ok(())
    }
}

impl Refresh for crate::log_buffer::ProcessBuffer {
    /// **Magit refreshes this buffer not at all** - `magit-refresh-buffer`
    /// looks up a `magit-process-refresh-buffer` that does not exist, so
    /// it is a no-op there. That is not a divergence to copy but a
    /// difference in mechanism: magit's process buffer is appended to as
    /// commands run and so is never stale, while wagit's is a snapshot
    /// taken when `$` opens. Re-reading is what reproduces the state
    /// magit's buffer is already in.
    ///
    /// In place rather than via `ProcessBuffer::open`, which builds a
    /// fresh outline and jumps point to the last row - refreshing the
    /// buffer you are standing in would move point and re-expand
    /// everything you had folded.
    fn refresh(&mut self, service: &dyn GitService, _: &RepoSnapshot) -> Result<(), GitError> {
        self.entries = service.process_log();
        self.rebuild();
        Ok(())
    }
}

impl Refresh for crate::diff_buffer::DiffBuffer {
    /// Re-runs the buffer's own query - the point of holding a `DiffQuery`
    /// beside the answer it produced. The one implementor that needs the
    /// snapshot: `d u`/`d s` are served from what the status buffer is
    /// already showing.
    fn refresh(
        &mut self,
        service: &dyn GitService,
        snapshot: &RepoSnapshot,
    ) -> Result<(), GitError> {
        self.subject = crate::diff_buffer::resolve(
            service,
            snapshot,
            &self.query.clone(),
            &self.args.clone(),
        )?;
        self.rebuild();
        Ok(())
    }
}
