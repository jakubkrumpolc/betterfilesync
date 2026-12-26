//! `AppCore::sync`, the controls of a running sync, and the paths of the
//! last run's report.

use super::{AppCore, QUERY_LIMIT_MAX, checked_rel, lock, schedule::PATIENCE};
use crate::live::LiveRun;
use crate::progress::ProgressSink;
use crate::views::{
    AppError, EjectOutcome, LiveFolderPage, LogPage, LogQuery, ProgressView, SpeedView,
    SyncOutcome, guard_view, report_view,
};
use filesync_engine::{
    CompareError, Control, DeviceKind, EjectError, ExecOptions, FolderRef, PerSide, Side,
    SyncError, wait_until_reachable,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

/// The running sync's controls, shared between `AppCore::running` and the
/// sync itself.
#[derive(Clone, Default)]
pub(super) struct Running {
    control: Arc<Control>,
    /// Stops the wait for the folders before the run.
    wait_cancel: Arc<AtomicBool>,
}

/// Ends the sync on every way out of [`AppCore::sync`], a panic included:
/// the session can change again, and the controls do nothing.
struct EndSync<'a>(&'a AppCore);

impl Drop for EndSync<'_> {
    fn drop(&mut self) {
        let mut slot = lock(&self.0.session);
        if let Some(session) = slot.as_mut() {
            session.syncing = false;
        }
        *lock(&self.0.running) = None;
    }
}

impl AppCore {
    /// Syncs the session's compare with its selection, sending progress to
    /// `progress`.
    ///
    /// First it waits for both folders to answer (state `Connecting`, up to
    /// the engine's wake timeout); `cancel_sync` stops the wait. Then the
    /// engine checks that they are the folders compared and checks the guard
    /// rails again; `confirmed` accepts the ones that need confirmation. A
    /// finished run's report is kept for [`AppCore::log_path`] and
    /// [`AppCore::restore_dir`]. While the sync runs, `compare`, the
    /// selection methods and another `sync` return `Busy`. No lock is held
    /// while it waits or runs, nor while `progress` is called, so `progress`
    /// may use the core.
    ///
    /// What was confirmed when the compare went into the queue counts as well.
    /// For a schedule, see [`AppCore::sync_unwatched`].
    pub fn sync(
        &self,
        confirmed: bool,
        progress: Box<dyn Fn(ProgressView) + Send + Sync>,
    ) -> Result<SyncOutcome, AppError> {
        let schedule = lock(&self.session)
            .as_ref()
            .and_then(|s| s.schedule.clone());
        match schedule {
            Some(id) => self.sync_unwatched(&id, PATIENCE, progress, |progress| {
                self.run_sync(confirmed, progress)
            }),
            None => self.run_sync(confirmed, progress),
        }
    }

    fn run_sync(
        &self,
        confirmed: bool,
        progress: Box<dyn Fn(ProgressView) + Send + Sync>,
    ) -> Result<SyncOutcome, AppError> {
        let running = Running::default();
        let (compared, selection, check_copies, confirmed, scheduled) = {
            let mut slot = lock(&self.session);
            let session = slot.as_mut().ok_or(AppError::NoSession)?;
            if session.syncing || self.updating.load(Ordering::Relaxed) {
                return Err(AppError::Busy);
            }
            session.syncing = true;
            // Here, as no new test starts once it is marked.
            self.stop_speed_test();
            *lock(&self.running) = Some(running.clone());
            (
                Arc::clone(&session.compared),
                session.selection.clone(),
                session.check_copies,
                confirmed || session.confirmed,
                session.schedule.is_some(),
            )
        };
        let _end = EndSync(self);
        let live = Arc::new(LiveRun::default());
        *lock(&self.live) = Arc::clone(&live);
        let sink = ProgressSink::new(Arc::clone(&live), progress);
        sink.connecting();
        // Before this run has a log, or it would be taken over as well.
        self.take_over_logs();
        let sides = &compared.sides;
        let paths = PerSide::new(sides.left.path.clone(), sides.right.path.clone());
        match wait_until_reachable(&paths, &running.wait_cancel) {
            Ok(()) => {}
            Err(CompareError::Cancelled) => return Ok(SyncOutcome::CancelledBeforeStart),
            Err(CompareError::Unreachable { side, .. }) => {
                return Ok(SyncOutcome::FolderGone { side });
            }
            // The wait reports nothing else.
            Err(e @ CompareError::Overlap) => {
                return Err(AppError::Io {
                    detail: e.to_string(),
                });
            }
        }
        // A cancel that came just as the wait ended: nothing has started.
        if running.wait_cancel.load(Ordering::SeqCst) {
            return Ok(SyncOutcome::CancelledBeforeStart);
        }
        let opts = ExecOptions {
            check_copies,
            keep_screen_on: lock(&self.settings).choices().keep_screen_on,
            ..ExecOptions::default()
        };
        let result = self.engine.sync(
            &compared,
            &selection,
            confirmed,
            &opts,
            &running.control,
            &sink,
        );
        // Whatever the checks found, a cancel before the run comes first.
        if result.is_err() && running.wait_cancel.load(Ordering::SeqCst) {
            return Ok(SyncOutcome::CancelledBeforeStart);
        }
        Ok(match result {
            Ok(report) => {
                let seconds = live.seconds(Instant::now());
                let view = report_view(&report, seconds, &compared.sides);
                self.record(&compared, &report, seconds, scheduled);
                // `compare` does not replace a syncing session, so this is
                // still the one synced.
                if let Some(session) = lock(&self.session).as_mut() {
                    session.last_report = Some(report);
                    session.confirmed = false;
                    self.outdate_queue(session);
                }
                SyncOutcome::Done { report: view }
            }
            Err(SyncError::Blocked(guards)) => SyncOutcome::Blocked {
                guards: guards.iter().map(guard_view).collect(),
            },
            Err(SyncError::NeedsConfirmation(guards)) => SyncOutcome::NeedsConfirmation {
                guards: guards.iter().map(guard_view).collect(),
            },
            Err(SyncError::FolderGone { side }) => SyncOutcome::FolderGone { side },
            Err(SyncError::FolderChanged { side }) => SyncOutcome::FolderChanged { side },
        })
    }

    /// Makes `side`'s external drive safe to unplug. Not while a sync runs,
    /// and only if it is still the drive that was compared.
    pub fn eject(&self, side: Side) -> Result<EjectOutcome, AppError> {
        let folder = {
            let slot = lock(&self.session);
            let session = slot.as_ref().ok_or(AppError::NoSession)?;
            if session.syncing {
                return Err(AppError::Busy);
            }
            session.compared.sides.get(side).clone()
        };
        if folder.device.kind != DeviceKind::External {
            return Ok(EjectOutcome::NotRemovable);
        }
        let platform = self.engine.platform();
        let same = |now: FolderRef| now.location.id() == folder.location.id();
        if !platform.resolve(&folder.path).is_ok_and(same) {
            return Ok(EjectOutcome::Gone);
        }
        Ok(match platform.eject(&folder.path) {
            Ok(()) => EjectOutcome::Removed,
            Err(EjectError::InUse) => EjectOutcome::InUse,
            Err(EjectError::NotRemovable) => EjectOutcome::NotRemovable,
            Err(EjectError::Other(detail)) => EjectOutcome::Failed { detail },
        })
    }

    /// Runs `f` on the running sync's controls; does nothing without one.
    fn with_running(&self, f: impl FnOnce(&Running)) {
        if let Some(running) = lock(&self.running).as_ref() {
            f(running);
        }
    }

    /// Pauses the running sync once its workers see it.
    pub fn pause_sync(&self) {
        self.with_running(|r| r.control.pause());
    }

    pub fn resume_sync(&self) {
        self.with_running(|r| r.control.resume());
    }

    /// Stops the running sync: the wait for the folders, which then gives
    /// `CancelledBeforeStart`, or the run, which then ends `Cancelled`.
    pub fn cancel_sync(&self) {
        self.with_running(|r| {
            r.wait_cancel.store(true, Ordering::SeqCst);
            r.control.cancel();
        });
    }

    /// Checks a lost connection again now instead of at the next retry.
    pub fn retry_sync_now(&self) {
        self.with_running(|r| r.control.retry_now());
    }

    /// The rows `offset..offset + limit` of the sync's folders, with those in
    /// `expanded` (rows' paths) opened. At most [`QUERY_LIMIT_MAX`].
    pub fn sync_folders(
        &self,
        expanded: &[String],
        offset: u32,
        limit: u32,
    ) -> Result<LiveFolderPage, AppError> {
        let open = expanded
            .iter()
            .map(|p| checked_rel(p))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(self
            .live()
            .folders(&open, offset, limit.min(QUERY_LIMIT_MAX)))
    }

    /// A page of the sync's log, at most [`QUERY_LIMIT_MAX`] rows.
    pub fn sync_log(&self, query: &LogQuery) -> LogPage {
        self.live().log(&LogQuery {
            limit: query.limit.min(QUERY_LIMIT_MAX),
            ..query.clone()
        })
    }

    pub fn sync_speed(&self) -> SpeedView {
        self.live().speed(Instant::now())
    }

    fn live(&self) -> Arc<LiveRun> {
        Arc::clone(&lock(&self.live))
    }

    pub fn is_syncing(&self) -> bool {
        self.syncing()
    }

    /// The last run's log, if it was written.
    pub fn log_path(&self) -> Option<PathBuf> {
        let slot = lock(&self.session);
        slot.as_ref()?.last_report.as_ref()?.log_path.clone()
    }

    /// `side`'s run folder in its restore folder, if the last run moved
    /// anything there.
    pub fn restore_dir(&self, side: Side) -> Option<PathBuf> {
        let slot = lock(&self.session);
        slot.as_ref()?
            .last_report
            .as_ref()?
            .restore_dirs
            .get(side)
            .clone()
    }
}
