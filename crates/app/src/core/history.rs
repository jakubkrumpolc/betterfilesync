//! Past transfers: recording one, and what the History view asks for.

use super::{AppCore, QUERY_LIMIT_MAX, lock, now_ms};
use crate::history::{PastRun, PastSide, log_page, log_rows};
use crate::recent::{SideMemo, memo};
use crate::views::{AppError, HistoryView, LogPage, LogQuery, Sides, display_path};
use filesync_engine::{Compared, LoggedRun, PerSide, RunReport, Side};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn name_of(path: &Path) -> Option<String> {
    path.file_name().map(|n| n.to_string_lossy().into_owned())
}

impl AppCore {
    /// The first start of 0.3.0 makes a history of the logs there are.
    pub fn take_over_logs(&self) {
        // Not held any longer than this: reading many logs takes a while.
        let known: Vec<SideMemo> = lock(&self.recent)
            .entries()
            .iter()
            .flat_map(|e| [e.left.clone(), e.right.clone()])
            .collect();
        lock(&self.history).take_over_logs(&known);
    }

    /// Adds a run. One that can't be saved is only there until FastFileSync
    /// closes; its log is still kept.
    pub(super) fn record(&self, c: &Compared, report: &RunReport, seconds: f64, scheduled: bool) {
        let side = |side: Side| PastSide::Known(memo(c.sides.get(side)));
        let restore = |side: Side| report.restore_dirs.get(side).as_deref().and_then(name_of);
        let run = PastRun {
            id: String::new(),
            sides: PerSide::new(side(Side::Left), side(Side::Right)),
            mode: c.mode,
            started_ms: report.started.timestamp_millis(),
            seconds: Some(seconds),
            end: report.end,
            counts: report.counts,
            bytes_copied: Some(report.bytes_copied),
            checked: report.checked,
            log: report.log_path.as_deref().and_then(name_of),
            restore: PerSide::new(restore(Side::Left), restore(Side::Right)),
            scheduled,
        };
        if let Err(e) = lock(&self.history).add(run) {
            eprintln!("FastFileSync: can't save the history: {e}");
        }
    }

    /// Newest first. Touches no drive.
    pub fn history(&self) -> Vec<HistoryView> {
        self.take_over_logs();
        lock(&self.history).views(now_ms())
    }

    /// Where the folders of a past transfer are now; `None` for one whose
    /// drive isn't connected. Never touches the network.
    pub fn history_folders(&self, id: &str) -> Result<Sides<Option<String>>, AppError> {
        let sides = self.past(id)?.sides;
        let shown = |side| self.whereabouts(side).map(|p| display_path(&p));
        Ok(Sides {
            left: shown(&sides.left),
            right: shown(&sides.right),
        })
    }

    fn past(&self, id: &str) -> Result<PastRun, AppError> {
        lock(&self.history)
            .find(id)
            .cloned()
            .ok_or(AppError::NotApplicable)
    }

    fn whereabouts(&self, side: &PastSide) -> Option<PathBuf> {
        match side {
            PastSide::Known(memo) => self.engine.platform().locate(&memo.location),
            PastSide::PathOnly { path, .. } => Some(path.clone()),
        }
    }

    /// The log of a past transfer. `None` when it has none.
    pub fn history_log_path(&self, id: &str) -> Option<PathBuf> {
        lock(&self.history).log_path(id)
    }

    /// The old files a past transfer kept on `side`. `None` when they are
    /// gone or the drive isn't connected. May wait for a NAS to wake.
    pub fn history_restore_dir(&self, id: &str, side: Side) -> Result<Option<PathBuf>, AppError> {
        let run = self.past(id)?;
        let root = self.whereabouts(run.sides.get(side));
        Ok(root
            .and_then(|root| run.restore_dir(side, &root))
            .filter(|dir| dir.is_dir()))
    }

    /// A page of a past transfer's log, at most [`QUERY_LIMIT_MAX`] rows.
    /// The log is read once, without holding the lock.
    pub fn history_log(&self, id: &str, query: &LogQuery) -> Result<LogPage, AppError> {
        let opened = lock(&self.history).opened(id);
        let rows = match opened {
            Some(rows) => rows,
            None => {
                let path = self.history_log_path(id).ok_or(AppError::NotApplicable)?;
                let log = LoggedRun::read(&path).map_err(|e| AppError::Io {
                    detail: e.to_string(),
                })?;
                let rows = Arc::new(log_rows(&log));
                lock(&self.history).keep_opened(id, &rows);
                rows
            }
        };
        let limit = query.limit.min(QUERY_LIMIT_MAX);
        Ok(log_page(
            &rows,
            &LogQuery {
                limit,
                ..query.clone()
            },
        ))
    }
}
