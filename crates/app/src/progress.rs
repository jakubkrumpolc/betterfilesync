//! Sync progress for the interface. [`ProgressSink`] keeps a [`LiveRun`] up to
//! date with the engine's run events and sends [`ProgressView`]s of it: a state change is sent at once, and
//! progress alone at most every [`PROGRESS_EVERY`]. [`taskbar`] maps a view
//! to the taskbar button.

use crate::live::{LiveRun, Run};
use crate::views::{ProgressView, RunStateView};
use filesync_engine::{Event, EventSink, Plan};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The shortest interval between two progress-only sends.
pub const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// A panic in one worker's callback must not stop the others' progress.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Lets something through at most once per `every`.
pub struct Throttle {
    every: Duration,
    last: Mutex<Option<Instant>>,
}

impl Throttle {
    pub fn new(every: Duration) -> Throttle {
        Throttle {
            every,
            last: Mutex::new(None),
        }
    }

    /// True when nothing went through in the `every` before `now`; `now`
    /// then counts as the last time something did.
    pub fn ready(&self, now: Instant) -> bool {
        let mut last = lock(&self.last);
        let ready = last.is_none_or(|t| now.saturating_duration_since(t) >= self.every);
        if ready {
            *last = Some(now);
        }
        ready
    }

    /// Counts something sent at `now` without asking, such as a state
    /// change, so the next [`Throttle::ready`] waits a full `every` after it.
    pub fn mark(&self, now: Instant) {
        let mut last = lock(&self.last);
        *last = Some(last.map_or(now, |t| t.max(now)));
    }
}

/// An [`EventSink`] that sends [`ProgressView`]s to `emit`: a state change
/// at once, progress alone at most every [`PROGRESS_EVERY`]. Events arrive
/// from several copy workers at once. A view is made under a short lock and
/// sent under another one, so views go out one at a time; one overtaken by a
/// newer view is dropped, and the interface never goes back in time. `emit`
/// must not send events to this sink.
pub struct ProgressSink {
    live: Arc<LiveRun>,
    /// How many views have been made to send; numbers them. Counted while
    /// `live` is locked, so the numbers follow the changes.
    made: AtomicU64,
    throttle: Throttle,
    /// The number of the last view sent; held while `emit` runs.
    sent: Mutex<u64>,
    emit: Box<dyn Fn(ProgressView) + Send + Sync>,
    clock: Box<dyn Fn() -> Instant + Send + Sync>,
}

impl ProgressSink {
    /// Keeps `live` up to date and sends views of it.
    pub fn new(live: Arc<LiveRun>, emit: Box<dyn Fn(ProgressView) + Send + Sync>) -> ProgressSink {
        ProgressSink::with_clock(live, emit, Box::new(Instant::now))
    }

    /// With `clock` in place of [`Instant::now`], for tests.
    pub fn with_clock(
        live: Arc<LiveRun>,
        emit: Box<dyn Fn(ProgressView) + Send + Sync>,
        clock: Box<dyn Fn() -> Instant + Send + Sync>,
    ) -> ProgressSink {
        ProgressSink {
            live,
            made: AtomicU64::new(0),
            throttle: Throttle::new(PROGRESS_EVERY),
            sent: Mutex::new(0),
            emit,
            clock,
        }
    }

    /// The state `Connecting`, sent at once: the sync waits for both folders.
    pub fn connecting(&self) {
        self.update(|run, _| {
            run.connecting();
            true
        });
    }

    /// Applies `change`, which returns whether to send at once, and sends
    /// the view if so or if the throttle lets it through.
    fn update(&self, change: impl FnOnce(&mut Run, Instant) -> bool) {
        let made = {
            let mut run = self.live.lock();
            // Read under the lock, so the run's time never goes back.
            let now = (self.clock)();
            let send = if change(&mut run, now) {
                self.throttle.mark(now);
                true
            } else {
                self.throttle.ready(now)
            };
            send.then(|| {
                let number = self.made.fetch_add(1, Ordering::Relaxed) + 1;
                (number, run.view(now))
            })
        };
        if let Some((number, view)) = made {
            let mut sent = lock(&self.sent);
            if number > *sent {
                *sent = number;
                (self.emit)(view);
            }
        }
    }
}

impl EventSink for ProgressSink {
    fn planned(&self, plan: &Arc<Plan>) {
        self.live.planned(plan);
    }

    fn emit(&self, e: Event) {
        self.update(|run, now| run.apply(e, now));
    }
}

/// The taskbar button's progress: none, normal, or paused (yellow, also
/// while a connection is lost).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskbarStatus {
    None,
    Normal,
    Paused,
}

/// The taskbar button for `p`: its status and percent (0 to 100).
pub fn taskbar(p: &ProgressView) -> (TaskbarStatus, Option<u64>) {
    match p.state {
        RunStateView::Connecting => (TaskbarStatus::Normal, None),
        RunStateView::Running => (TaskbarStatus::Normal, Some(percent(p))),
        RunStateView::Paused | RunStateView::Waiting { .. } => {
            (TaskbarStatus::Paused, Some(percent(p)))
        }
        RunStateView::Finished => (TaskbarStatus::None, None),
    }
}

/// What one item counts for besides its bytes. The same as `OP_WORK` in
/// `ui/lib/rate.ts`, so that the taskbar and the window agree.
const OP_WORK: u128 = 1_000_000;

/// How far the run is, rounded down, like `fractionDone` in `SyncScreen.tsx`.
/// 0 when there is nothing to do.
fn percent(p: &ProgressView) -> u64 {
    let work = |bytes: u64, checked: u64, ops: u32| {
        u128::from(bytes) + u128::from(checked) + u128::from(ops) * OP_WORK
    };
    let total = work(p.bytes_total, p.check_total, p.ops_total);
    if total == 0 {
        return 0;
    }
    // What a skipped file didn't write won't come, so it counts as done.
    let done = work(
        p.bytes_total.saturating_sub(p.bytes_left),
        p.check_total.saturating_sub(p.check_left),
        p.ops_done,
    );
    let pct = done.min(total) * 100 / total;
    u64::try_from(pct).unwrap_or(100)
}

#[cfg(test)]
mod tests {
    use super::*;
    use filesync_engine::{OpOutcome, RunEnd, Side};

    /// A sink on a manual clock that collects what it sends.
    struct Probe {
        sink: ProgressSink,
        sent: Arc<Mutex<Vec<ProgressView>>>,
        now: Arc<Mutex<Instant>>,
    }

    impl Probe {
        fn new() -> Probe {
            let sent = Arc::new(Mutex::new(Vec::new()));
            let now = Arc::new(Mutex::new(Instant::now()));
            let (collect, clock) = (Arc::clone(&sent), Arc::clone(&now));
            let sink = ProgressSink::with_clock(
                Arc::default(),
                Box::new(move |v| collect.lock().unwrap().push(v)),
                Box::new(move || *clock.lock().unwrap()),
            );
            Probe { sink, sent, now }
        }

        fn send(&self, e: Event) {
            self.sink.emit(e);
        }

        fn advance(&self, by: Duration) {
            *self.now.lock().unwrap() += by;
        }

        fn sent(&self) -> Vec<ProgressView> {
            self.sent.lock().unwrap().clone()
        }

        fn last(&self) -> ProgressView {
            self.sent().pop().expect("nothing was sent")
        }

        fn states(&self) -> Vec<RunStateView> {
            self.sent().into_iter().map(|v| v.state).collect()
        }
    }

    fn started(ops: usize, bytes_total: u64) -> Event {
        Event::Started {
            ops,
            bytes_total,
            check_total: 0,
        }
    }

    fn bytes(done: u64) -> Event {
        Event::Bytes {
            op: 0,
            op_done: done,
            done,
        }
    }

    fn op_finished(op: usize) -> Event {
        Event::OpFinished {
            op,
            outcome: OpOutcome::Done,
        }
    }

    /// Started (4 ops, 1,000 bytes), then half of it done: 500 bytes and
    /// 2 ops.
    fn half_done() -> Probe {
        let p = Probe::new();
        p.send(started(4, 1_000));
        p.send(bytes(500));
        p.send(op_finished(0));
        p.send(op_finished(1));
        p
    }

    #[test]
    fn throttle_is_ready_once_per_interval() {
        let t = Throttle::new(PROGRESS_EVERY);
        let t0 = Instant::now();
        assert!(t.ready(t0));
        assert!(!t.ready(t0));
        assert!(!t.ready(t0 + Duration::from_millis(99)));
        assert!(t.ready(t0 + Duration::from_millis(100)));
        assert!(!t.ready(t0 + Duration::from_millis(150)));
        assert!(t.ready(t0 + Duration::from_millis(200)));
    }

    #[test]
    fn started_and_state_changes_emit_at_once() {
        let p = Probe::new();
        p.sink.connecting();
        p.send(started(3, 30));
        p.send(Event::Paused);
        p.send(Event::Resumed);
        p.send(Event::ConnectionLost { side: Side::Left });
        p.send(Event::ConnectionBack { side: Side::Left });
        p.send(Event::Finished {
            end: RunEnd::Completed,
        });
        assert_eq!(
            p.states(),
            [
                RunStateView::Connecting,
                RunStateView::Running,
                RunStateView::Paused,
                RunStateView::Running,
                RunStateView::Waiting { side: Side::Left },
                RunStateView::Running,
                RunStateView::Finished,
            ]
        );
        let first_running = &p.sent()[1];
        assert_eq!(
            (first_running.ops_total, first_running.bytes_total),
            (3, 30)
        );
    }

    #[test]
    fn bytes_events_are_throttled() {
        let p = Probe::new();
        p.send(started(1, 1_000_000));
        for done in 1..=1_000 {
            p.send(bytes(done));
        }
        assert_eq!(p.sent().len(), 1);
        assert_eq!(p.last().bytes_done, 0);
        p.advance(PROGRESS_EVERY);
        p.send(bytes(1_001));
        assert_eq!(p.sent().len(), 2);
        assert_eq!(p.last().bytes_done, 1_001);
        assert_eq!(p.last().state, RunStateView::Running);
    }

    #[test]
    fn progress_waits_a_full_interval_after_a_state_change() {
        let p = Probe::new();
        p.send(started(1, 100));
        p.advance(PROGRESS_EVERY / 2);
        p.send(Event::Paused);
        // A full interval after Started, but only half of one after Paused.
        p.advance(PROGRESS_EVERY / 2);
        p.send(bytes(10));
        assert_eq!(p.sent().len(), 2);
        p.advance(PROGRESS_EVERY / 2);
        p.send(bytes(20));
        assert_eq!(p.sent().len(), 3);
        assert_eq!(p.last().bytes_done, 20);
        assert_eq!(p.last().state, RunStateView::Paused);
    }

    #[test]
    fn finished_completed_is_100_percent() {
        let p = half_done();
        p.send(Event::Finished {
            end: RunEnd::Completed,
        });
        let last = p.last();
        assert_eq!(last.state, RunStateView::Finished);
        assert_eq!((last.bytes_done, last.bytes_total), (1_000, 1_000));
        assert_eq!((last.ops_done, last.ops_total), (4, 4));
    }

    #[test]
    fn finished_cancelled_keeps_counts() {
        for end in [RunEnd::Cancelled, RunEnd::DiskFull { side: Side::Right }] {
            let p = half_done();
            p.send(Event::Finished { end });
            let last = p.last();
            assert_eq!(last.state, RunStateView::Finished);
            assert_eq!((last.bytes_done, last.bytes_total), (500, 1_000));
            assert_eq!((last.ops_done, last.ops_total), (2, 4));
        }
    }

    #[test]
    fn connection_lost_sets_waiting() {
        let p = half_done();
        p.send(Event::ConnectionLost { side: Side::Right });
        let last = p.last();
        assert_eq!(last.state, RunStateView::Waiting { side: Side::Right });
        assert_eq!(last.bytes_done, 500);
    }

    #[test]
    fn the_end_of_a_pause_or_wait_shows_what_still_holds() {
        let p = Probe::new();
        p.send(started(1, 10));
        // Paused while waiting: resuming shows the wait again.
        p.send(Event::ConnectionLost { side: Side::Left });
        p.send(Event::Paused);
        p.send(Event::Resumed);
        assert_eq!(p.last().state, RunStateView::Waiting { side: Side::Left });
        // The connection back while paused: still paused.
        p.send(Event::Paused);
        p.send(Event::ConnectionBack { side: Side::Left });
        assert_eq!(p.last().state, RunStateView::Paused);
        p.send(Event::Resumed);
        assert_eq!(p.last().state, RunStateView::Running);
    }

    fn view(state: RunStateView) -> ProgressView {
        ProgressView {
            state,
            bytes_done: 250,
            bytes_total: 1_000,
            ops_done: 1,
            ops_total: 4,
            bytes_left: 750,
            check_total: 0,
            check_done: 0,
            check_left: 0,
            files_done: 1,
            files_total: 4,
            problems: 0,
            seconds: 1.0,
            active: Vec::new(),
        }
    }

    #[test]
    fn taskbar_states() {
        use TaskbarStatus as T;
        assert_eq!(taskbar(&view(RunStateView::Connecting)), (T::Normal, None));
        assert_eq!(taskbar(&view(RunStateView::Running)), (T::Normal, Some(25)));
        assert_eq!(taskbar(&view(RunStateView::Paused)), (T::Paused, Some(25)));
        let waiting = RunStateView::Waiting { side: Side::Right };
        assert_eq!(taskbar(&view(waiting)), (T::Paused, Some(25)));
        assert_eq!(taskbar(&view(RunStateView::Finished)), (T::None, None));
    }

    /// The same as `fractionDone` in `SyncScreen.tsx`.
    #[test]
    fn taskbar_percent_counts_items_like_the_window() {
        const MB: u64 = 1_000_000;
        // 1,000 tiny files are through, a file of 1 GB is left.
        let p = ProgressView {
            bytes_done: 0,
            bytes_total: 1000 * MB,
            bytes_left: 1000 * MB,
            ops_done: 1000,
            ops_total: 1001,
            ..view(RunStateView::Running)
        };
        assert_eq!(taskbar(&p).1, Some(49));
        // What a skipped file didn't write won't come.
        let skipped = ProgressView {
            bytes_left: 0,
            ops_done: 1001,
            ..p
        };
        assert_eq!(taskbar(&skipped).1, Some(100));
        // All is written, half of it is read back.
        let checking = ProgressView {
            check_total: 1000 * MB,
            check_left: 500 * MB,
            ops_done: 0,
            ops_total: 0,
            ..skipped
        };
        assert_eq!(taskbar(&checking).1, Some(75));
    }

    #[test]
    fn taskbar_percent_uses_ops_without_bytes() {
        let ops_only = ProgressView {
            bytes_done: 0,
            bytes_total: 0,
            bytes_left: 0,
            ops_done: 3,
            ..view(RunStateView::Running)
        };
        assert_eq!(taskbar(&ops_only).1, Some(75));
        let empty = ProgressView {
            ops_done: 0,
            ops_total: 0,
            ..ops_only
        };
        assert_eq!(taskbar(&empty).1, Some(0));
        let huge = ProgressView {
            bytes_done: u64::MAX / 2,
            bytes_total: u64::MAX,
            bytes_left: u64::MAX / 2 + 1,
            ..view(RunStateView::Running)
        };
        assert_eq!(taskbar(&huge).1, Some(49));
    }
}
