//! Scheduled transfers: the list, and running one without anyone looking.

use super::{AppCore, lock, now_ms, queue::rand_id};
use crate::recent::{RecentStore, memo};
use crate::schedules::Schedule;
use crate::views::{
    AppError, CompareOutcome, CompareView, GuardView, NotRun, ProgressView, ReviewView, RunEndView,
    RunStateView, ScheduleError, ScheduleResult, ScheduleStart, ScheduleView, ScheduledEnd,
    SettingsProblem, Sides, SyncOutcome, TransferOptions, When,
};
use chrono::Local;
use filesync_engine::platform::overlaps;
use filesync_engine::summary::summarize;
use filesync_engine::{BlockReason, Mode, ScanProgress, Side};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

/// How long a scheduled transfer waits for a lost connection. Someone who
/// looks at it can decide to wait longer; here nobody does.
pub(super) const PATIENCE: Duration = Duration::from_secs(15 * 60);

type Progress = Box<dyn Fn(ProgressView) + Send + Sync>;

/// Why it must not start, from what stops or asks a user.
fn not_run(guards: &[GuardView]) -> Option<NotRun> {
    guards.first().map(|guard| match *guard {
        GuardView::EmptySourceMirror => NotRun::EmptySource,
        GuardView::NotEnoughSpace { side, need, free } => NotRun::NoRoom { side, need, free },
        GuardView::LargeRemoval { side, count, of } => NotRun::ManyRemovals { side, count, of },
    })
}

/// Whether a sync would change anything.
fn has_work(r: &ReviewView) -> bool {
    let sides = [
        &r.write_files,
        &r.remove_files,
        &r.new_folders,
        &r.remove_folders,
    ];
    r.totals.moved.files + r.rename_files + r.rename_folders > 0
        || sides.iter().any(|n| n.left + n.right > 0)
}

/// Follows a sync's states until it ends. Once the connection was lost for
/// `patience`, calls `give_up` and returns the side.
fn watch(states: &Receiver<RunStateView>, patience: Duration, give_up: impl Fn()) -> Option<Side> {
    let mut lost: Option<(Side, Instant)> = None;
    loop {
        let state = match lost {
            None => states.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some((_, since)) => states.recv_timeout(patience.saturating_sub(since.elapsed())),
        };
        lost = match state {
            Ok(RunStateView::Waiting { side }) => {
                Some((side, lost.map_or_else(Instant::now, |(_, since)| since)))
            }
            Ok(_) => None,
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {
                give_up();
                return lost.map(|(side, _)| side);
            }
        };
    }
}

impl AppCore {
    pub fn schedules(&self) -> Vec<ScheduleView> {
        lock(&self.schedules).views(self.engine.platform(), Local::now())
    }

    fn schedules_saved(&self, saved: Result<(), ScheduleError>) -> ScheduleResult {
        match saved {
            Ok(()) => ScheduleResult::Saved {
                list: self.schedules(),
            },
            Err(error) => ScheduleResult::Rejected { error },
        }
    }

    /// Tells the system when to start the app for `schedule`, or no longer.
    fn hand_over(&self, schedule: &Schedule) -> Result<(), ScheduleError> {
        let next = schedule
            .on
            .then(|| schedule.when.next_after(Local::now().naive_local()))
            .flatten();
        match next {
            Some(first) => self.tasks.set(&schedule.id, &schedule.when, first),
            None => self.tasks.remove(&schedule.id),
        }
        .map_err(|e| ScheduleError::System {
            detail: e.to_string(),
        })
    }

    /// Schedules a transfer between the two folders, which must be there now.
    /// It leaves out what was left out for them last. May wait for a NAS.
    pub fn schedule_add(
        &self,
        left: &str,
        right: &str,
        mode: Mode,
        check_copies: bool,
        when: When,
    ) -> ScheduleResult {
        let add = || {
            let when = when.checked().ok_or(ScheduleError::NoDays)?;
            let resolve = |side: Side, path: &str| {
                let folder = self.engine.platform().resolve(Path::new(path));
                folder.map_err(|_| ScheduleError::Unreachable { side })
            };
            let left = resolve(Side::Left, left)?;
            let right = resolve(Side::Right, right)?;
            if overlaps(&left.location, &right.location) {
                return Err(ScheduleError::Overlap);
            }
            let pair = RecentStore::pair_id(&left.location, &right.location);
            let known = {
                let recent = lock(&self.recent);
                match recent.find(&pair) {
                    Some(entry) => Some(entry.left_out.clone()),
                    // Then what was left out can't be known.
                    None => recent
                        .can_save()
                        .map(|()| None)
                        .map_err(|e| could_not_save(&e))?,
                }
            };
            // Recent may have forgotten a pair that has a schedule already.
            let known = known.or_else(|| {
                let schedules = lock(&self.schedules);
                schedules.left_out(&pair).map(<[_]>::to_vec)
            });
            let schedule = Schedule {
                id: format!("{:016x}", rand_id()),
                left: memo(&left),
                right: memo(&right),
                mode,
                check_copies,
                left_out: known.unwrap_or_default(),
                when,
                on: true,
                due_ms: None,
                last: None,
            };
            self.hand_over(&schedule)?;
            let id = schedule.id.clone();
            lock(&self.schedules).add(schedule).map_err(|e| {
                let _ = self.tasks.remove(&id);
                could_not_save(&e)
            })
        };
        let saved = add();
        self.schedules_saved(saved)
    }

    /// Changes one, and what the system knows about it. If either doesn't
    /// work, both stay as they were.
    fn change_schedule(&self, id: &str, edit: impl Fn(&mut Schedule)) -> ScheduleResult {
        let before = lock(&self.schedules).find(id).cloned();
        let change = || {
            // It was removed meanwhile; the list shows that.
            let Some(before) = &before else { return Ok(()) };
            let mut after = before.clone();
            edit(&mut after);
            self.hand_over(&after)?;
            lock(&self.schedules).change(id, &edit).map_err(|e| {
                let _ = self.hand_over(before);
                could_not_save(&e)
            })
        };
        let saved = change();
        self.schedules_saved(saved)
    }

    pub fn schedule_set_when(&self, id: &str, when: When) -> ScheduleResult {
        match when.checked() {
            // One that waits for its old time doesn't run then either.
            Some(when) => self.change_schedule(id, |s| {
                s.when = when.clone();
                s.due_ms = None;
            }),
            None => ScheduleResult::Rejected {
                error: ScheduleError::NoDays,
            },
        }
    }

    pub fn schedule_set_on(&self, id: &str, on: bool) -> ScheduleResult {
        self.change_schedule(id, |s| {
            s.on = on;
            s.due_ms = None;
        })
    }

    pub fn schedule_remove(&self, id: &str) -> ScheduleResult {
        let before = lock(&self.schedules).find(id).cloned();
        let remove = || {
            self.tasks.remove(id).map_err(|e| ScheduleError::System {
                detail: e.to_string(),
            })?;
            lock(&self.schedules).remove(id).map_err(|e| {
                if let Some(before) = &before {
                    let _ = self.hand_over(before);
                }
                could_not_save(&e)
            })
        };
        let saved = remove();
        self.schedules_saved(saved)
    }

    /// Why schedules are missing, if their file was damaged or can't be read.
    pub fn schedules_problem(&self) -> Option<SettingsProblem> {
        lock(&self.schedules).problem()
    }

    /// The user has read how each ended, and that some are missing.
    pub fn schedules_seen(&self) {
        let mut schedules = lock(&self.schedules);
        if let Err(e) = schedules.seen().and_then(|()| schedules.accept_problem()) {
            eprintln!("FastFileSync: can't save the schedules: {e}");
        }
    }

    /// Tells the system again about those it lost, or that would start an
    /// app that has moved.
    pub fn refresh_tasks(&self) {
        let on: Vec<Schedule> = lock(&self.schedules)
            .all()
            .iter()
            .filter(|s| s.on)
            .cloned()
            .collect();
        for schedule in on {
            let set = self.tasks.is_set(&schedule.id);
            if matches!(set, Ok(false))
                && let Err(e) = self.hand_over(&schedule)
            {
                eprintln!("FastFileSync: can't schedule {}: {e:?}", schedule.id);
            }
        }
    }

    /// Those that were due when the app was closed, or were running, say so.
    /// For the start of the app: nothing is due yet.
    pub fn say_what_was_missed(&self) {
        let missed: Vec<(String, i64)> = lock(&self.schedules)
            .all()
            .iter()
            .filter_map(|s| Some((s.id.clone(), s.due_ms?)))
            .collect();
        for (id, at_ms) in missed {
            let why = NotRun::Closed;
            self.keep_end(&id, at_ms, ScheduledEnd::NotRun { why });
        }
    }

    /// The system has started the app for `id`. Whether there is such a
    /// schedule and it is on; it is due then. The system is told to forget
    /// any other.
    pub fn is_due(&self, id: &str) -> bool {
        let (on, complete) = {
            let mut schedules = lock(&self.schedules);
            let on = schedules.find(id).is_some_and(|s| s.on);
            if on && let Err(e) = schedules.due(id, now_ms()) {
                eprintln!("FastFileSync: can't save that a schedule is due: {e}");
            }
            (on, schedules.problem().is_none())
        };
        if !on && complete {
            let _ = self.tasks.remove(id);
        }
        on
    }

    /// Compares for a schedule. The sync is up to the caller; what comes of
    /// it is kept with the schedule either way. There is no session after
    /// one that ended here.
    pub fn schedule_start(
        &self,
        id: &str,
        progress: &(dyn Fn(ScanProgress) + Sync),
    ) -> Result<ScheduleStart, AppError> {
        let schedule = lock(&self.schedules).find(id).cloned();
        let schedule = schedule.ok_or(AppError::NotApplicable)?;
        // Before anything that takes a while: the user can cancel it already.
        let cancel = self.new_compare()?;
        let end = match self.prepare(&schedule, &cancel, progress)? {
            Ok(view) => {
                return Ok(ScheduleStart::Ready {
                    view: Box::new(view),
                });
            }
            Err(end) => end,
        };
        {
            let mut slot = lock(&self.session);
            if slot.as_ref().is_some_and(|s| s.schedule.is_some()) {
                *slot = None;
            }
        }
        self.schedule_ended(id, end.clone());
        Ok(ScheduleStart::Ended { end })
    }

    /// The compare, or how it ended without a sync.
    fn prepare(
        &self,
        schedule: &Schedule,
        cancel: &Arc<AtomicBool>,
        progress: &(dyn Fn(ScanProgress) + Sync),
    ) -> Result<Result<CompareView, ScheduledEnd>, AppError> {
        let not = |why| Ok(Err(ScheduledEnd::NotRun { why }));
        let platform = self.engine.platform();
        let locate = |side: Side| {
            let memo = match side {
                Side::Left => &schedule.left,
                Side::Right => &schedule.right,
            };
            platform.locate(&memo.location).ok_or(side)
        };
        let (left, right) = match (locate(Side::Left), locate(Side::Right)) {
            (Ok(left), Ok(right)) => (left, right),
            (Err(side), _) | (_, Err(side)) => return not(NotRun::FolderGone { side }),
        };
        let places = Sides {
            left: schedule.left.location.id(),
            right: schedule.right.location.id(),
        };
        let options = TransferOptions {
            keep_old: true,
            check_copies: schedule.check_copies,
        };
        let outcome = self.compare_for(
            &left.to_string_lossy(),
            &right.to_string_lossy(),
            Some(&places),
            schedule.mode,
            options,
            Some(schedule),
            cancel,
            progress,
        )?;
        let view = match outcome {
            CompareOutcome::Compared { view } => view,
            CompareOutcome::Cancelled => return Ok(Err(ScheduledEnd::Stopped)),
            CompareOutcome::Unreachable { side, .. } => return not(NotRun::FolderGone { side }),
            CompareOutcome::OtherDrive { side } => return not(NotRun::OtherDrive { side }),
            CompareOutcome::Overlap => {
                return not(NotRun::Failed {
                    detail: "One of the folders is inside the other.".into(),
                });
            }
        };
        // Names the user always leaves out could be copied, or removed.
        if view.settings_problem.is_some() {
            return not(NotRun::SettingsUnreadable);
        }
        if let Some(why) = not_run(&view.review.guards) {
            return not(why);
        }
        if !has_work(&view.review) {
            let (conflicts, unread) = self.left_alone();
            return Ok(Err(ScheduledEnd::NothingToDo { conflicts, unread }));
        }
        Ok(Ok(view))
    }

    /// The conflicts nobody decided, and what couldn't be compared.
    fn left_alone(&self) -> (u64, u64) {
        let slot = lock(&self.session);
        slot.as_ref().map_or((0, 0), |s| {
            let sum = summarize(&s.compared.comparison, &s.selection);
            let unread = sum
                .skipped
                .iter()
                .filter(|b| b.reason != BlockReason::Link)
                .count();
            (sum.totals.conflicts, unread as u64)
        })
    }

    fn schedule_ended(&self, id: &str, end: ScheduledEnd) {
        self.keep_end(id, now_ms(), end);
    }

    fn keep_end(&self, id: &str, at_ms: i64, end: ScheduledEnd) {
        if let Err(e) = lock(&self.schedules).ended(id, at_ms, end) {
            eprintln!("FastFileSync: can't save how a schedule ended: {e}");
        }
    }

    /// Runs `sync` for the schedule `id`: gives up on a connection that stays
    /// lost for `patience`, and keeps how it ended.
    pub(super) fn sync_unwatched(
        &self,
        id: &str,
        patience: Duration,
        progress: Progress,
        sync: impl FnOnce(Progress) -> Result<SyncOutcome, AppError>,
    ) -> Result<SyncOutcome, AppError> {
        let (tell, states) = channel();
        let progress: Progress = Box::new(move |view| {
            let _ = tell.send(view.state.clone());
            progress(view);
        });
        let (result, lost) = std::thread::scope(|scope| {
            let watcher = scope.spawn(move || watch(&states, patience, || self.cancel_sync()));
            // Drops `progress` when it is done, which ends the watcher.
            let result = sync(progress);
            (result, watcher.join().unwrap_or_default())
        });
        match result {
            Err(AppError::Busy) if self.updating.load(Ordering::Relaxed) => {
                let why = NotRun::Closed;
                self.schedule_ended(id, ScheduledEnd::NotRun { why });
            }
            // One that is busy with something else says nothing about this one.
            Err(AppError::Busy | AppError::NoSession) => {}
            _ => self.schedule_ended(id, self.end_of(&result, lost)),
        }
        result
    }

    fn end_of(&self, result: &Result<SyncOutcome, AppError>, lost: Option<Side>) -> ScheduledEnd {
        let not = |why| ScheduledEnd::NotRun { why };
        let report = match result {
            Ok(SyncOutcome::Done { report }) => report,
            Ok(SyncOutcome::Blocked { guards } | SyncOutcome::NeedsConfirmation { guards }) => {
                return not(not_run(guards).unwrap_or(NotRun::EmptySource));
            }
            Ok(SyncOutcome::FolderGone { side }) => return not(NotRun::FolderGone { side: *side }),
            Ok(SyncOutcome::FolderChanged { side }) => {
                return not(NotRun::OtherDrive { side: *side });
            }
            Ok(SyncOutcome::CancelledBeforeStart) => return ScheduledEnd::Stopped,
            Err(e) => {
                return not(NotRun::Failed {
                    detail: format!("{e:?}"),
                });
            }
        };
        match (&report.end, lost) {
            (RunEndView::Cancelled, Some(side)) => ScheduledEnd::LostConnection { side },
            (RunEndView::Cancelled, None) => ScheduledEnd::Stopped,
            (RunEndView::DiskFull { side }, _) => ScheduledEnd::DiskFull { side: *side },
            (RunEndView::Completed, _) => {
                let (conflicts, unread) = self.left_alone();
                ScheduledEnd::Done {
                    copied: report.counts.copied + report.counts.replaced,
                    moved: report.counts.moved,
                    removed: report.counts.removed,
                    problems: report.problems.len() as u64,
                    conflicts,
                    unread,
                }
            }
        }
    }
}

fn could_not_save(e: &std::io::Error) -> ScheduleError {
    ScheduleError::CouldNotSave {
        detail: e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    const LOST: RunStateView = RunStateView::Waiting { side: Side::Right };

    #[test]
    fn a_connection_lost_for_long_is_given_up() {
        let (tell, states) = channel();
        let stopped = AtomicBool::new(false);
        tell.send(RunStateView::Running).unwrap();
        tell.send(LOST).unwrap();
        tell.send(LOST).unwrap();
        let give_up = || stopped.store(true, Ordering::Relaxed);
        let lost = watch(&states, Duration::from_millis(20), give_up);
        assert_eq!(lost, Some(Side::Right));
        assert!(stopped.load(Ordering::Relaxed));
    }

    #[test]
    fn one_that_comes_back_goes_on() {
        let (tell, states) = channel();
        for state in [LOST, RunStateView::Running, RunStateView::Finished] {
            tell.send(state).unwrap();
        }
        drop(tell);
        let lost = watch(&states, Duration::from_secs(60), || panic!("gave up"));
        assert_eq!(lost, None);
    }
}
