//! Runs a [`Plan`] against the two folders. Every copy follows spec 6.4: it is
//! written to a temporary file and verified, the old version moves into the
//! restore folder, and only then is the copy renamed into place. Nothing is
//! overwritten or deleted outright, and one item's problem never stops another's.
//! Copies run on several workers; the user can pause and cancel, and a lost
//! connection is waited out.

use crate::fs::{Extent, Fs, ProblemKind, tmp_name};
use crate::model::{Kind, Meta, PerSide, Side, TIME_TOLERANCE_NS};
use crate::paths::{Key, RelPath};
use crate::plan::{Op, OpKind, Plan};
use crate::platform::{self, classify};
use crate::restore::RestoreBin;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// The longest a waiting worker goes without looking at the [`Control`] flags.
const TICK: Duration = Duration::from_millis(100);

/// The shortest interval between two checks of a lost connection.
const MIN_RETRY: Duration = Duration::from_millis(10);

/// Files from this size on count as large: copying them is a matter of the
/// drives' speed, and more at once would only make a hard disk jump about.
/// Smaller ones are read at one go, and most of the time goes into waiting
/// for answers, such as that a file is safely on the drive.
pub(crate) const LARGE: u64 = 1024 * 1024;

/// See [`ExecOptions::parallel_copies`].
pub const SMALL_AT_ONCE: usize = 8;

/// How many large files are copied at the same time, unless told otherwise.
pub const LARGE_AT_ONCE: usize = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecOptions {
    /// How many large files are copied at the same time; 0 counts as 1. Up
    /// to [`SMALL_AT_ONCE`] times as many small files and steps that copy
    /// nothing run at once, except that with 1 nothing does.
    pub parallel_copies: usize,
    /// How often a lost connection is checked again. Less than 10 ms counts
    /// as 10 ms.
    pub retry_every: Duration,
    /// Read every copy back from its drive and compare it with the source
    /// before it takes its place.
    pub check_copies: bool,
    /// Keep what is replaced or removed in the restore folder. Without it
    /// such a file is gone for good, if it is still the one the comparison
    /// saw ([`Op::old`]); any other is kept all the same.
    pub keep_old: bool,
    /// Keep the screen on as well, not only the computer. For
    /// [`Engine::sync`](crate::Engine::sync).
    pub keep_screen_on: bool,
}

impl Default for ExecOptions {
    fn default() -> ExecOptions {
        ExecOptions {
            parallel_copies: LARGE_AT_ONCE,
            retry_every: Duration::from_secs(5),
            check_copies: false,
            keep_old: true,
            keep_screen_on: false,
        }
    }
}

/// The user's controls over a running sync, shared with the interface. Only
/// flags and a count: workers waiting in the executor look at them at least
/// every 100 ms.
#[derive(Debug, Default)]
pub struct Control {
    paused: AtomicBool,
    cancelled: AtomicBool,
    retry: AtomicBool,
    /// How many times `resume` was called.
    resumes: AtomicU64,
}

impl Control {
    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
    }

    /// Counted before the pause ends, so a worker that no longer sees the
    /// pause always sees the count.
    pub fn resume(&self) {
        self.resumes.fetch_add(1, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst);
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
    }

    /// Checks a lost connection again now instead of after `retry_every`.
    pub fn retry_now(&self) {
        self.retry.store(true, Ordering::SeqCst);
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::SeqCst)
    }

    fn resumes(&self) -> u64 {
        self.resumes.load(Ordering::SeqCst)
    }

    /// Whether `retry_now` was called since the last look. Clears it.
    fn take_retry(&self) -> bool {
        self.retry.swap(false, Ordering::SeqCst)
    }
}

/// What a run reports while it works. Copies run in parallel, so the events
/// of different ops interleave; each kind below is sent in order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    /// The first event. Every op that starts is followed by its own
    /// `OpFinished`. An op held back because an earlier op of its item was
    /// skipped (ruling R9) sends only `OpFinished` with `NotRun`. Ops that
    /// never start because the run stopped (cancel or a full disk) send
    /// nothing: `Finished` closes them.
    Started {
        ops: usize,
        bytes_total: u64,
        /// The bytes to compare in full ([`ExecOptions::check_copies`]): all
        /// that is copied or moved, or 0.
        check_total: u64,
    },
    /// `path` is the op's path; for a rename, the old name.
    OpStarted {
        op: usize,
        path: RelPath,
    },
    /// `op_done` is the most bytes any attempt of `op` has written, up to
    /// the file's size, and `done` the sum of that over the whole run. A copy
    /// that runs again after a lost connection counts from 0 without lowering
    /// them, so both only grow and `done` never passes `bytes_total`. Bytes
    /// of a copy that ends skipped stay counted.
    Bytes {
        op: usize,
        op_done: u64,
        done: u64,
    },
    /// The file of `op` is compared with its source in full
    /// ([`ExecOptions::check_copies`]): a copy once all of it is written, a
    /// file to move before it is moved. `done` bytes are compared so far; the
    /// first event has 0.
    Checking {
        op: usize,
        done: u64,
    },
    /// The move `op` copies its file after all ([`RunReport::copied_instead`]).
    CopiesInstead {
        op: usize,
    },
    /// Closes an op: one that started, or one held back by ruling R9. A copy
    /// stopped by cancel or a full disk ends `NotRun`.
    OpFinished {
        op: usize,
        outcome: OpOutcome,
    },
    /// `side`'s folder is unreachable: an op failed and found it so, or the
    /// check after a wait did. Every worker waits until `ConnectionBack`.
    /// Sent once per loss, not once per worker.
    ConnectionLost {
        side: Side,
    },
    /// The folder is reachable again. Both folders are checked again before
    /// any op runs; one that can't be reached gets its own `ConnectionLost`.
    /// Then the ops that failed run again.
    ConnectionBack {
        side: Side,
    },
    /// Sent once when a worker first sees the pause; the others wait silently.
    Paused,
    /// Sent once when a worker first sees the resume. Both folders are
    /// checked before any op runs again, since a drive may have been swapped
    /// during the pause; one that can't be reached gets `ConnectionLost`.
    Resumed,
    Finished {
        end: RunEnd,
    },
}

/// Receives the run's events.
pub trait EventSink: Send + Sync {
    /// The plan the run is about to follow, whose op ids the events carry.
    /// [`crate::Engine::sync`] calls it once, before the first event.
    fn planned(&self, _plan: &Arc<Plan>) {}

    fn emit(&self, e: Event);
}

/// Ignores every event.
#[derive(Debug, Clone, Copy, Default)]
pub struct NullSink;

impl EventSink for NullSink {
    fn emit(&self, _e: Event) {}
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OpOutcome {
    Done,
    /// The op did not finish; `detail` says why.
    Skipped {
        kind: ProblemKind,
        detail: String,
    },
    /// The op did not run: the run stopped before it started or while it was
    /// copying, or an earlier op of the same item was skipped (see [`execute`]).
    NotRun,
}

impl OpOutcome {
    /// Whether the user should hear about it: any skip except a `NotEmpty`
    /// that held nothing back. That folder is kept only because it still
    /// holds something, such as files that are always left out (ruling R9a).
    pub fn is_problem(&self) -> bool {
        match self {
            OpOutcome::Skipped { kind, detail } => {
                *kind != ProblemKind::NotEmpty || detail == NOT_EMPTY_HOLDS_BACK
            }
            OpOutcome::Done | OpOutcome::NotRun => false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RunEnd {
    Completed,
    Cancelled,
    /// The run stopped because `side`'s disk is full.
    DiskFull {
        side: Side,
    },
}

/// What a run did, for the Done screen.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DoneCounts {
    /// Files copied where there was none.
    pub copied: u64,
    /// Files that replaced an older version.
    pub replaced: u64,
    /// Files moved into the restore folder. Like the removal warning and the
    /// guard rails, this counts files only.
    pub removed: u64,
    /// Empty folders moved into the restore folder.
    pub removed_folders: u64,
    pub renamed: u64,
    /// Files that only got another path.
    pub moved: u64,
    pub created_folders: u64,
    /// Ops skipped for a problem, as in [`RunReport::problems`].
    pub skipped: u64,
}

/// One op that was skipped for a problem the user should hear about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Problem {
    /// The op's path; for a rename, the old name. For a move whose file was
    /// copied, but whose old file stays, that old file.
    pub path: RelPath,
    pub kind: ProblemKind,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    /// One per op, indexed by op id.
    pub outcomes: Vec<OpOutcome>,
    pub end: RunEnd,
    /// What the run did, counted from the plan it ran.
    pub counts: DoneCounts,
    /// The skipped ops' paths and reasons, in plan order. A `NotEmpty` skip
    /// is left out unless it held back later ops of its item: a folder kept
    /// only because it still holds something, such as files that are always
    /// left out, is no problem (ruling R9a).
    pub problems: Vec<Problem>,
    /// The total size of the copies that ended `Done`.
    pub bytes_copied: u64,
    /// Each side's run folder in its restore folder, once anything moved there.
    pub restore_dirs: PerSide<Option<PathBuf>>,
    /// Ruling R14: the copies that moved the file at their target into the
    /// restore folder (step 6, or the step-7 retry) but did not end `Done`,
    /// by op id. Their target may now have no file at all, so the item's
    /// stored state must not be kept (see [`crate::state::next_state`]). A
    /// copy that a later attempt finished is not listed.
    pub moved_aside: BTreeSet<usize>,
    /// The moves that ended `Done` by copying the file after all, by op id:
    /// what looked like the same file was not, or something had taken the
    /// new name.
    pub copied_instead: BTreeSet<usize>,
    /// The ops of moves that a copy took the place of, but whose old file
    /// could not be removed. They end `Skipped`, though the copy is there.
    pub old_stays: BTreeSet<usize>,
    /// How many of the files copied or moved were compared with their source
    /// in full ([`ExecOptions::check_copies`]).
    pub checked: u64,
    /// How many files went into the restore folder although old versions
    /// aren't kept, as the comparison hadn't seen them, or as they were the
    /// old files of moves.
    pub kept_anyway: u64,
    pub started: DateTime<Local>,
    pub finished: DateTime<Local>,
    /// The run log, once it is written.
    pub log_path: Option<PathBuf>,
    /// Why the pair's state could not be saved after the run. `None` when it
    /// was saved, or when no state applies, as in Mirror. The previous state
    /// stays in place, so the next compare may show changes this run made.
    pub state_error: Option<String>,
}

/// What the ops of `plan` that ended `Done` did, and how many problems there were.
fn done_counts(
    plan: &Plan,
    outcomes: &[OpOutcome],
    problems: &[Problem],
    copied_instead: &BTreeSet<usize>,
    old_stays: &BTreeSet<usize>,
) -> DoneCounts {
    let mut c = DoneCounts {
        skipped: problems.len() as u64,
        copied: old_stays.len() as u64,
        ..DoneCounts::default()
    };
    for op in plan
        .ops
        .iter()
        .filter(|op| outcomes[op.id] == OpOutcome::Done)
    {
        match &op.kind {
            OpKind::Copy { replace: None, .. } => c.copied += 1,
            OpKind::Copy {
                replace: Some(_), ..
            } => c.replaced += 1,
            OpKind::Remove {
                kind: Kind::File, ..
            } => c.removed += 1,
            OpKind::Remove {
                kind: Kind::Dir, ..
            } => c.removed_folders += 1,
            OpKind::Rename { .. } => c.renamed += 1,
            OpKind::Move { remove_old, .. } if copied_instead.contains(&op.id) => {
                c.copied += 1;
                c.removed += u64::from(*remove_old);
            }
            OpKind::Move { .. } => c.moved += 1,
            OpKind::CreateDir { .. } => c.created_folders += 1,
        }
    }
    c
}

/// The skipped ops the user should hear about (see [`OpOutcome::is_problem`]).
fn problems(plan: &Plan, outcomes: &[OpOutcome], old_stays: &BTreeSet<usize>) -> Vec<Problem> {
    plan.ops
        .iter()
        .filter_map(|op| match &outcomes[op.id] {
            outcome @ OpOutcome::Skipped { kind, detail } if outcome.is_problem() => {
                let path = match &op.kind {
                    OpKind::Move { from, .. } if old_stays.contains(&op.id) => from,
                    kind => kind.path(),
                };
                Some(Problem {
                    path: path.clone(),
                    kind: *kind,
                    detail: detail.clone(),
                })
            }
            _ => None,
        })
        .collect()
}

/// How many bytes [`ExecOptions::check_copies`] compares for an op.
fn checked_size(kind: &OpKind) -> u64 {
    match kind {
        OpKind::Copy { expect, .. } | OpKind::Move { expect, .. } => expect.size,
        _ => 0,
    }
}

/// Runs the plan's ops. `bins` must have the same roots as `roots`.
///
/// The ops run in groups, in plan order: a group ends before the next begins.
/// The ops of one group don't depend on each other (see
/// [`OpKind::runs_with`]), so several workers share them; the copies are the
/// last group. See [`ExecOptions::parallel_copies`] for how many.
///
/// The ops of one comparison item (same `Op::key`) depend on each other
/// (ruling R9). Once one of them is skipped, the item's later ops end
/// `NotRun` without touching the filesystem, so the skipped op's problem is
/// the item's only one. For example, when a keep-both rename fails, neither
/// copy runs. So a worker takes all copies of one item together and runs
/// them in plan order; the plan keeps them next to each other.
///
/// `control` can pause the run, before the next op or between a copy's
/// chunks, and cancel it. A full disk stops the run the same way as a cancel:
/// copies in progress stop and remove their temporary files, and ops not
/// started end `NotRun`.
///
/// An op that fails with anything but `SourceChanged` or `DiskFull` checks
/// that its folders are reachable, the target's first. If one isn't, every
/// worker waits while one of them checks again every `opts.retry_every`, or
/// at once on [`Control::retry_now`]. When it is back, the op runs again from
/// the start, with a new temporary name. A copy that an earlier attempt
/// already put in place only gets its attributes set (ruling R12).
///
/// Whenever a wait ends, with `Resumed` or `ConnectionBack`, the worker that
/// ends it checks that both folders are reachable, the right one first,
/// before any op runs again; the others wait. A folder that isn't is waited
/// for in the same way. The check must have begun after the latest
/// [`Control::resume`], so one that another pause and resume overtook is made
/// again, and a pause and resume that no worker saw is checked too. So when
/// `fs` reports a swapped drive as unreachable, as the engine's does, a drive
/// swapped during a pause is never written to.
pub fn execute(
    plan: &Plan,
    roots: &PerSide<PathBuf>,
    fs: &dyn Fs,
    bins: &PerSide<RestoreBin>,
    opts: &ExecOptions,
    control: &Control,
    sink: &dyn EventSink,
) -> RunReport {
    let started = Local::now();
    let ctx = Ctx {
        roots,
        fs,
        bins,
        retry_every: opts.retry_every.max(MIN_RETRY),
        control,
        sink,
        // Ops are in id order, so each key ends up with its last op's id.
        last_op: plan.ops.iter().map(|op| (&op.key, op.id)).collect(),
        failed: FailedItems::default(),
        gate: Gate::default(),
        bytes_done: Mutex::new(0),
        moved_aside: Mutex::default(),
        check_copies: opts.check_copies,
        keep_old: opts.keep_old,
        kept_anyway: AtomicU64::new(0),
        copied_instead: Mutex::default(),
        old_stays: Mutex::default(),
        turns: PerSide::new(turns_on(&roots.left), turns_on(&roots.right)),
    };
    sink.emit(Event::Started {
        ops: plan.ops.len(),
        bytes_total: plan.bytes_total,
        check_total: match opts.check_copies {
            true => plan.ops.iter().map(|op| checked_size(&op.kind)).sum(),
            false => 0,
        },
    });
    let mut outcomes = vec![OpOutcome::NotRun; plan.ops.len()];
    let groups = plan
        .ops
        .chunk_by(|a, b| a.key == b.key || a.kind.runs_with(&b.kind));
    for group in groups {
        if ctx.gate.lock().stop.is_some() {
            break;
        }
        for (id, outcome) in ctx.run_group(group, opts.parallel_copies.max(1)) {
            outcomes[id] = outcome;
        }
    }
    let end = ctx.gate.lock().stop.unwrap_or(RunEnd::Completed);
    sink.emit(Event::Finished { end });
    let taken = |set: &Mutex<BTreeSet<usize>>| {
        std::mem::take(&mut *set.lock().unwrap_or_else(|e| e.into_inner()))
    };
    let moved_aside = taken(&ctx.moved_aside);
    let mut copied_instead = taken(&ctx.copied_instead);
    copied_instead.retain(|&id| outcomes[id] == OpOutcome::Done);
    let mut old_stays = taken(&ctx.old_stays);
    old_stays.retain(|&id| matches!(outcomes[id], OpOutcome::Skipped { .. }));
    let problems = problems(plan, &outcomes, &old_stays);
    let counts = done_counts(plan, &outcomes, &problems, &copied_instead, &old_stays);
    RunReport {
        bytes_copied: copied_bytes(plan, &outcomes, &copied_instead, &old_stays),
        checked: if opts.check_copies {
            counts.copied + counts.replaced + counts.moved
        } else {
            0
        },
        counts,
        problems,
        outcomes,
        end,
        kept_anyway: ctx.kept_anyway.into_inner(),
        restore_dirs: PerSide::new(bins.left.run_dir(), bins.right.run_dir()),
        moved_aside,
        copied_instead,
        old_stays,
        started,
        finished: Local::now(),
        log_path: None,
        state_error: None,
    }
}

fn copied_bytes(
    plan: &Plan,
    outcomes: &[OpOutcome],
    copied_instead: &BTreeSet<usize>,
    old_stays: &BTreeSet<usize>,
) -> u64 {
    plan.ops
        .iter()
        .map(|op| match &op.kind {
            OpKind::Copy { expect, .. } if outcomes[op.id] == OpOutcome::Done => expect.size,
            OpKind::Move { expect, .. }
                if copied_instead.contains(&op.id) || old_stays.contains(&op.id) =>
            {
                expect.size
            }
            _ => 0,
        })
        .sum()
}

/// What every op needs, shared by all workers.
struct Ctx<'a> {
    roots: &'a PerSide<PathBuf>,
    fs: &'a dyn Fs,
    bins: &'a PerSide<RestoreBin>,
    /// `opts.retry_every`, at least [`MIN_RETRY`].
    retry_every: Duration,
    control: &'a Control,
    sink: &'a dyn EventSink,
    /// The id of each item's last op.
    last_op: HashMap<&'a Key, usize>,
    failed: FailedItems,
    gate: Gate,
    /// The `done` of the last `Bytes` event. Locked while the event is sent,
    /// so the events stay in order.
    bytes_done: Mutex<u64>,
    /// [`RunReport::moved_aside`], filled as copies end.
    moved_aside: Mutex<BTreeSet<usize>>,
    /// [`ExecOptions::check_copies`].
    check_copies: bool,
    /// [`ExecOptions::keep_old`].
    keep_old: bool,
    /// [`RunReport::kept_anyway`].
    kept_anyway: AtomicU64,
    /// Moves that a copy took the place of, whatever became of it.
    copied_instead: Mutex<BTreeSet<usize>>,
    /// See [`RunReport::old_stays`].
    old_stays: Mutex<BTreeSet<usize>>,
    turns: PerSide<Option<Mutex<()>>>,
}

/// See [`Ctx::turn`].
fn turns_on(root: &Path) -> Option<Mutex<()>> {
    (!platform::is_network(root)).then(Mutex::default)
}

impl Ctx<'_> {
    /// Held while a file is moved on `side`, or set aside in the restore
    /// folder. Windows takes about ten times longer for renames between
    /// folders of one drive that overlap than for the same ones in turn. On a
    /// NAS most of the time is waiting for its answer, so there they go out
    /// together. A copy getting its name takes no turn: it was slower so.
    fn turn(&self, side: Side) -> Option<MutexGuard<'_, ()>> {
        let turn = self.turns.get(side).as_ref()?;
        Some(turn.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Where workers wait while the run is paused or the connection is lost.
/// [`Control`] only holds flags, so waiters wake at least every [`TICK`] to
/// look at them.
#[derive(Default)]
struct Gate {
    state: Mutex<GateState>,
    changed: Condvar,
}

#[derive(Default)]
struct GateState {
    /// `Paused` was sent, and `Resumed` not yet.
    paused: bool,
    /// The side whose connection is lost, while one worker waits for it.
    lost: Option<Side>,
    /// A worker is checking whether folders are reachable: its op's, after
    /// the op failed, or both, after a wait ended.
    checking: bool,
    /// A lost connection came back, and both folders must be found reachable
    /// before any op runs again (see [`Ctx::check_folders`]). Every worker
    /// holds until then.
    recheck: bool,
    /// The count of [`Control::resume`] calls when the last check that found
    /// both folders reachable began. A drive may have been swapped during
    /// any later pause, so every worker holds while the count is higher.
    checked_resumes: u64,
    /// How many times a lost connection came back.
    reconnects: u64,
    /// Why the run stops early, once it does.
    stop: Option<RunEnd>,
}

impl Gate {
    fn lock(&self) -> MutexGuard<'_, GateState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Waits until another worker changes the state, or `timeout` passes.
    fn wait<'g>(
        &self,
        state: MutexGuard<'g, GateState>,
        timeout: Duration,
    ) -> MutexGuard<'g, GateState> {
        self.changed
            .wait_timeout(state, timeout)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }
}

/// The ops of one item each, taken one after the other by the workers.
struct Units<'p>(Vec<&'p [Op]>, AtomicUsize);

impl<'p> Units<'p> {
    fn new(units: Vec<&'p [Op]>) -> Units<'p> {
        Units(units, AtomicUsize::new(0))
    }

    fn next(&self) -> Option<&'p [Op]> {
        self.0.get(self.1.fetch_add(1, Ordering::SeqCst)).copied()
    }
}

/// Stops the run when a worker panics, so the others don't wait at the gate
/// for it forever. The panic then reaches the caller of [`execute`].
struct StopOnPanic<'c, 'a>(&'c Ctx<'a>);

impl Drop for StopOnPanic<'_, '_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.stop(RunEnd::Cancelled);
        }
    }
}

impl Ctx<'_> {
    /// Whether ops of `op`'s item come after it in the plan.
    fn has_later_ops(&self, op: &Op) -> bool {
        self.last_op.get(&op.key).is_some_and(|&last| last > op.id)
    }

    /// Whether the run is stopping. A cancel counts once a worker sees it.
    fn stopping(&self, state: &mut GateState) -> bool {
        if state.stop.is_none() && self.control.is_cancelled() {
            state.stop = Some(RunEnd::Cancelled);
            self.gate.changed.notify_all();
        }
        state.stop.is_some()
    }

    /// Stops the run, unless it is already stopping.
    fn stop(&self, end: RunEnd) {
        self.gate.lock().stop.get_or_insert(end);
        self.gate.changed.notify_all();
    }

    /// Waits while the run is paused, a connection is lost, or the folders
    /// are checked after a wait, and sends `Paused` or `Resumed` when this
    /// worker is the first to see the change. The worker that sends `Resumed`
    /// checks the folders itself, unless another worker is already checking
    /// or waiting for one; then the first worker free to do it does it.
    /// False once the run is stopping.
    fn hold(&self) -> bool {
        let mut state = self.gate.lock();
        loop {
            if self.stopping(&mut state) {
                return false;
            }
            // The pause is read before the count of resumes: once the pause
            // is over, the count includes the resume that ended it.
            let paused = self.control.is_paused();
            if paused != state.paused {
                state.paused = paused;
                if paused {
                    self.sink.emit(Event::Paused);
                } else {
                    self.sink.emit(Event::Resumed);
                }
            }
            if !paused && state.lost.is_none() {
                if !state.recheck && state.checked_resumes == self.control.resumes() {
                    return true;
                }
                if !state.checking {
                    state = match self.check_folders(state) {
                        Some(state) => state,
                        None => return false,
                    };
                    continue;
                }
            }
            state = self.gate.wait(state, TICK);
        }
    }

    /// Whether a move that failed with `e` may copy its file instead: not
    /// when it was stopped, or when a folder is out of reach. Then `e` stands.
    /// Otherwise false, for "not the same file".
    fn copy_despite(&self, e: io::Error) -> io::Result<bool> {
        let there = |side| self.fs.reachable(self.roots.get(side));
        if e.kind() == io::ErrorKind::Interrupted || !there(Side::Left) || !there(Side::Right) {
            return Err(e);
        }
        Ok(false)
    }

    /// Notes that the move `op` copies its file after all.
    fn copies_instead(&self, op: usize) {
        self.copied_instead
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(op);
        self.sink.emit(Event::CopiesInstead { op });
    }

    /// Adds `n` bytes of `op`, which has now written `op_done`, to the run's
    /// total and sends both.
    fn add_bytes(&self, op: usize, op_done: u64, n: u64) {
        let mut done = self.bytes_done.lock().unwrap_or_else(|e| e.into_inner());
        *done += n;
        self.sink.emit(Event::Bytes {
            op,
            op_done,
            done: *done,
        });
    }

    /// Runs ops that don't depend on each other, except that a unit, all ops
    /// of one item, runs in plan order (ruling R9). `large` workers start
    /// with the large files, and the others take only small ones, so there
    /// are never more large files at once. Returns the outcomes of the ops
    /// that ran.
    fn run_group(&self, ops: &[Op], large: usize) -> Vec<(usize, OpOutcome)> {
        let all = Units::new(ops.chunk_by(|a, b| a.key == b.key).collect());
        if large == 1 || all.0.len() == 1 {
            return self.work(&[&all]);
        }
        let is_large = |unit: &&&[Op]| unit.iter().any(|op| self.reads(&op.kind) >= LARGE);
        let (big, small) = all.0.iter().partition::<Vec<&[Op]>, _>(is_large);
        let (big, small) = (Units::new(big), Units::new(small));
        let any = large.min(all.0.len());
        let only_small = (large * SMALL_AT_ONCE - large).min(small.0.len());
        let (big, small) = (&big, &small);
        thread::scope(|s| {
            let handles: Vec<_> = (0..any + only_small)
                .map(|n| {
                    s.spawn(move || match n < any {
                        true => self.work(&[big, small]),
                        false => self.work(&[small]),
                    })
                })
                .collect();
            handles
                .into_iter()
                .flat_map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
                .collect()
        })
    }

    /// Whether the file that is there `now` may be deleted for good: old
    /// versions aren't kept, and it is the one the comparison saw.
    fn may_go(&self, seen: Option<&Meta>, now: &Meta) -> bool {
        !self.keep_old
            && seen.is_some_and(|seen| seen.size == now.size && seen.mtime_ns == now.mtime_ns)
    }

    /// How many bytes an op reads, about.
    fn reads(&self, kind: &OpKind) -> u64 {
        match kind {
            OpKind::Copy { expect, .. } => expect.size,
            OpKind::Move { expect, .. } if self.check_copies => expect.size,
            _ => 0,
        }
    }

    /// One worker: takes units from the first of `queues`, then from the
    /// next, until none are left or the run stops. Returns the outcomes of
    /// the ops it ran.
    fn work(&self, queues: &[&Units]) -> Vec<(usize, OpOutcome)> {
        let _guard = StopOnPanic(self);
        let mut outcomes = Vec::new();
        for unit in queues.iter().flat_map(|q| std::iter::from_fn(|| q.next())) {
            for op in unit {
                if !self.hold() {
                    return outcomes;
                }
                outcomes.push((op.id, self.dispatch(op)));
            }
        }
        outcomes
    }

    /// Runs one op with its `OpStarted` and `OpFinished` events. An op whose
    /// item already has a skipped op is held back: no filesystem calls, only
    /// `OpFinished` with `NotRun` (ruling R9). A `NotEmpty` skip that holds
    /// back the rest of its item gets a detail saying why, since it is then
    /// reported as a problem.
    fn dispatch(&self, op: &Op) -> OpOutcome {
        if self.failed.contains(&op.key) {
            self.sink.emit(Event::OpFinished {
                op: op.id,
                outcome: OpOutcome::NotRun,
            });
            return OpOutcome::NotRun;
        }
        self.sink.emit(Event::OpStarted {
            op: op.id,
            path: op.kind.path().clone(),
        });
        let mut outcome = self.attempt(op);
        if let OpOutcome::Skipped { kind, detail } = &mut outcome {
            if *kind == ProblemKind::NotEmpty && self.has_later_ops(op) {
                *detail = NOT_EMPTY_HOLDS_BACK.to_string();
            }
            self.failed.insert(&op.key);
        }
        self.sink.emit(Event::OpFinished {
            op: op.id,
            outcome: outcome.clone(),
        });
        outcome
    }

    /// Runs `op` (see [`Ctx::attempts`]). A copy that moved its target into
    /// the restore folder in any attempt, but did not end `Done`, is listed
    /// in [`RunReport::moved_aside`] (ruling R14).
    fn attempt(&self, op: &Op) -> OpOutcome {
        let mut moved_aside = false;
        let outcome = self.attempts(op, &mut moved_aside);
        if moved_aside && outcome != OpOutcome::Done {
            self.moved_aside
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(op.id);
        }
        outcome
    }

    /// Runs `op`, and again from the start each time a lost connection comes
    /// back, unless an earlier attempt already put the copy in place (ruling
    /// R12, see [`finish_placed`]). A copy stopped by cancel or a full disk
    /// ends `NotRun`. A full disk stops the run. `moved_aside` is set once an
    /// attempt moves the file at the copy's target into the restore folder.
    fn attempts(&self, op: &Op, moved_aside: &mut bool) -> OpOutcome {
        let size = match &op.kind {
            OpKind::Copy { expect, .. } => expect.size,
            _ => 0,
        };
        // The most bytes any attempt of this op has written, up to its size.
        let mut high = 0;
        let mut rerun = false;
        loop {
            let reconnects = self.gate.lock().reconnects;
            let mut written = 0;
            let mut stopped = false;
            let placed = if rerun { finish_placed(self, op) } else { None };
            let result = match placed {
                Some(result) => result,
                None => run_op(self, op, moved_aside, &mut |n| {
                    written += n;
                    let mark = written.min(size);
                    if mark > high {
                        self.add_bytes(op.id, mark, mark - high);
                        high = mark;
                    }
                    stopped = !self.hold();
                    !stopped
                }),
            };
            let skip = match result {
                Ok(()) => return OpOutcome::Done,
                // Stopped through `on_bytes`; `copy` removed its temporary file.
                Err(_) if stopped => return OpOutcome::NotRun,
                Err(skip) => skip,
            };
            match skip.kind {
                ProblemKind::DiskFull => self.stop(RunEnd::DiskFull {
                    side: op.kind.target_side(),
                }),
                ProblemKind::SourceChanged => {}
                _ if self.reconnected(op, reconnects, skip.unreachable) => {
                    if let Some(tmp) = &skip.leftover {
                        discard(self.fs, tmp);
                    }
                    if self.hold() {
                        rerun = true;
                        continue;
                    }
                }
                _ => {}
            }
            return OpOutcome::Skipped {
                kind: skip.kind,
                detail: skip.detail,
            };
        }
    }

    /// Called after `op` failed with an error a lost connection could explain.
    /// True when the op should run again: the connection was lost and has come
    /// back since the attempt started (`reconnects` was then the count). False
    /// when the op's folders are reachable, so the error is the op's own, or
    /// when the run is stopping.
    ///
    /// The worker that finds a folder unreachable waits for it (see
    /// [`Ctx::wait_for_connection`]) and then checks both folders (see
    /// [`Ctx::check_folders`]); the others wait for it. `unreachable` is a
    /// side the op already found unreachable (ruling R13), so it is not
    /// checked twice.
    fn reconnected(&self, op: &Op, reconnects: u64, unreachable: Option<Side>) -> bool {
        let mut state = self.gate.lock();
        loop {
            if self.stopping(&mut state) {
                return false;
            }
            if state.reconnects != reconnects {
                return true;
            }
            if state.lost.is_none() && !state.checking {
                break;
            }
            state = self.gate.wait(state, TICK);
        }
        let side = match unreachable {
            Some(side) => side,
            None => {
                let sides = std::iter::once(op.kind.target_side()).chain(op.kind.source_side());
                let lost;
                (state, lost) = self.find_unreachable(state, sides);
                match lost {
                    Some(side) => side,
                    None => return false,
                }
            }
        };
        self.wait_for_connection(state, side)
            .and_then(|state| self.check_folders(state))
            .is_some()
    }

    /// The first of `sides` whose folder can't be reached. Sets `checking`
    /// while it looks, without holding the gate's lock: a folder that has
    /// gone can take long to answer. Called while no other worker checks.
    fn find_unreachable<'s>(
        &'s self,
        mut state: MutexGuard<'s, GateState>,
        sides: impl IntoIterator<Item = Side>,
    ) -> (MutexGuard<'s, GateState>, Option<Side>) {
        state.checking = true;
        drop(state);
        let lost = sides
            .into_iter()
            .find(|&side| !self.fs.reachable(self.roots.get(side)));
        let mut state = self.gate.lock();
        state.checking = false;
        self.gate.changed.notify_all();
        (state, lost)
    }

    /// Waits out a lost connection to `side`'s folder, which this worker
    /// found unreachable: sends `ConnectionLost`, checks again every
    /// `retry_every` or at once on [`Control::retry_now`], and sends
    /// `ConnectionBack` once it answers. Every worker holds meanwhile, and
    /// after it until [`Ctx::check_folders`] has run: this worker must call
    /// it next. `None` once the run is stopping.
    fn wait_for_connection<'s>(
        &'s self,
        mut state: MutexGuard<'s, GateState>,
        side: Side,
    ) -> Option<MutexGuard<'s, GateState>> {
        if self.stopping(&mut state) {
            return None;
        }
        state.lost = Some(side);
        // Cleared before the event, so a retry asked for once the user sees
        // the loss is never lost.
        self.control.take_retry();
        self.sink.emit(Event::ConnectionLost { side });
        let mut checked = Instant::now();
        loop {
            if self.stopping(&mut state) {
                return None;
            }
            if checked.elapsed() >= self.retry_every || self.control.take_retry() {
                drop(state);
                let back = self.fs.reachable(self.roots.get(side));
                state = self.gate.lock();
                if back {
                    state.lost = None;
                    state.recheck = true;
                    state.reconnects += 1;
                    self.sink.emit(Event::ConnectionBack { side });
                    self.gate.changed.notify_all();
                    return Some(state);
                }
                checked = Instant::now();
                continue;
            }
            let until_check = self.retry_every.saturating_sub(checked.elapsed());
            state = self.gate.wait(state, until_check.min(TICK));
        }
    }

    /// The check after a wait ends: both folders must be reachable, the
    /// right one first, before any op runs again. One that isn't is waited
    /// for as a lost connection, and then both are checked again. Clears
    /// `recheck`. A resume during the check leaves `checked_resumes` behind,
    /// so [`Ctx::hold`] checks again before it lets an op run. Called while no
    /// other worker checks or waits for a folder. `None` once the run is
    /// stopping.
    fn check_folders<'s>(
        &'s self,
        mut state: MutexGuard<'s, GateState>,
    ) -> Option<MutexGuard<'s, GateState>> {
        loop {
            let resumes = self.control.resumes();
            let lost;
            (state, lost) = self.find_unreachable(state, [Side::Right, Side::Left]);
            match lost {
                Some(side) => state = self.wait_for_connection(state, side)?,
                None => {
                    state.recheck = false;
                    state.checked_resumes = resumes;
                    self.gate.changed.notify_all();
                    return Some(state);
                }
            }
        }
    }
}

/// The detail of a `NotEmpty` skip that holds back the rest of its item.
const NOT_EMPTY_HOLDS_BACK: &str = "the folder still holds files, such as ones that are always left out, \
     so the file could not be put in its place";

/// The keys of items with a skipped op (ruling R9). Behind a mutex, so copy
/// workers can share it; it is checked when an op is dispatched.
#[derive(Default)]
struct FailedItems(Mutex<HashSet<Key>>);

impl FailedItems {
    fn contains(&self, key: &Key) -> bool {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(key)
    }

    fn insert(&self, key: &Key) {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key.clone());
    }
}

/// Why an op was skipped.
struct Skip {
    kind: ProblemKind,
    detail: String,
    /// A temporary file that could not be removed, for one more try once a
    /// lost connection is back.
    leftover: Option<PathBuf>,
    /// The side whose folder the op found unreachable (ruling R13).
    unreachable: Option<Side>,
}

impl Skip {
    fn new(kind: ProblemKind, detail: &str) -> Skip {
        Skip {
            kind,
            detail: detail.to_string(),
            leftover: None,
            unreachable: None,
        }
    }

    /// `side`'s sync folder can't be reached.
    fn unreachable(side: Side) -> Skip {
        Skip {
            unreachable: Some(side),
            ..Skip::new(ProblemKind::Other, "the sync folder could not be reached")
        }
    }
}

impl From<io::Error> for Skip {
    fn from(e: io::Error) -> Skip {
        Skip {
            kind: classify(&e),
            detail: e.to_string(),
            leftover: None,
            unreachable: None,
        }
    }
}

/// Runs one op. A copy passes each chunk's length to `on_bytes`; returning
/// false stops the copy and removes its temporary file. A copy sets
/// `moved_aside` once it has moved the file at its target into the restore
/// folder.
fn run_op(
    ctx: &Ctx,
    op: &Op,
    moved_aside: &mut bool,
    on_bytes: &mut dyn FnMut(u64) -> bool,
) -> Result<(), Skip> {
    let side = op.kind.target_side();
    let root = ctx.roots.get(side);
    match &op.kind {
        OpKind::Rename { from, to, .. } => ctx
            .fs
            .rename(&from.to_os(root), &to.to_os(root))
            .map_err(Skip::from),
        OpKind::Remove { path, .. } => remove(ctx, side, path, op.old.as_ref(), true),
        OpKind::CreateDir { path, .. } => {
            ctx.fs.create_dir_all(&path.to_os(root)).map_err(Skip::from)
        }
        OpKind::Move { .. } => move_file(ctx, op, moved_aside, on_bytes),
        OpKind::Copy {
            from,
            path,
            replace,
            expect,
        } => copy(
            ctx,
            op.id,
            *from,
            path,
            replace.as_ref().map(|path| (path, op.old.as_ref())),
            expect,
            moved_aside,
            on_bytes,
        ),
    }
}

/// Renames the target's own copy of a file to its new path, in this order:
/// 1. the source must still be the file the comparison saw;
/// 2. so must the file to move, and its contents must be the source's, as
///    far as [`Extent`] goes;
/// 3. create the new folder and rename the file, never over another one;
/// 4. set the read-only and hidden attributes.
///
/// When step 2 finds another file or none, or step 3 finds the new name
/// taken, the source is copied like any other file. So it is when the old
/// file can't be read or renamed, for example because it is open: that must
/// not keep the source from being backed up. Only then, and only with
/// `remove_old`, does the old file go into the restore folder.
fn move_file(
    ctx: &Ctx,
    op: &Op,
    moved_aside: &mut bool,
    on_bytes: &mut dyn FnMut(u64) -> bool,
) -> Result<(), Skip> {
    let OpKind::Move {
        on,
        from,
        path,
        expect,
        remove_old,
    } = &op.kind
    else {
        unreachable!("only called for moves");
    };
    let (fs, source_side) = (ctx.fs, on.other());
    let src = path.to_os(ctx.roots.get(source_side));
    let old = from.to_os(ctx.roots.get(*on));
    let dest = path.to_os(ctx.roots.get(*on));
    check_source(ctx, source_side, &src, expect, CHANGED_SINCE)?;
    let alike = match stat_expected(ctx, *on, &old)? {
        Some((Kind::File, m)) if m.same_content(expect) => {
            let extent = if ctx.check_copies {
                Extent::Everything
            } else {
                Extent::Samples
            };
            let whole = extent == Extent::Everything;
            if whole {
                ctx.sink.emit(Event::Checking { op: op.id, done: 0 });
            }
            fs.same_bytes(&src, &old, extent, &mut |done| {
                if whole && done > 0 {
                    ctx.sink.emit(Event::Checking { op: op.id, done });
                }
                on_bytes(0)
            })
            .or_else(|e| ctx.copy_despite(e))?
        }
        _ => false,
    };
    if alike {
        let turn = ctx.turn(*on);
        let moved = in_folder(fs, &dest, &mut || fs.rename(&old, &dest));
        drop(turn);
        match moved {
            Ok(()) => return set_attributes(fs, &dest, expect),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => {
                ctx.copy_despite(e)?;
            }
        }
    }
    ctx.copies_instead(op.id);
    // Its bytes are in no total, so they are not reported.
    copy(
        ctx,
        op.id,
        source_side,
        path,
        None,
        expect,
        moved_aside,
        &mut |_| on_bytes(0),
    )?;
    match remove_old {
        true => remove_moved(ctx, op.id, *on, from, expect),
        false => Ok(()),
    }
}

/// Runs `make`, which makes `dest`. The folder is there almost always: the
/// plan makes folders before it copies files into them, and asking for each
/// file would take a NAS a while. So only when `make` finds something missing
/// is the folder created, and `make` run once more.
fn in_folder<T>(
    fs: &dyn Fs,
    dest: &Path,
    make: &mut dyn FnMut() -> io::Result<T>,
) -> io::Result<T> {
    match make() {
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            fs.create_dir_all(dest.parent().expect("a file is never the sync root"))?;
            make()
        }
        other => other,
    }
}

/// Removes the old file of a move, once its source was copied. The user was
/// told that it moves, not that it goes, so it is always kept.
fn remove_moved(
    ctx: &Ctx,
    op: usize,
    side: Side,
    from: &RelPath,
    expect: &Meta,
) -> Result<(), Skip> {
    remove(ctx, side, from, Some(expect), false).map_err(|mut skip| {
        ctx.old_stays
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(op);
        skip.detail = format!(
            "copied to its new place, but the old file could not be removed: {}",
            skip.detail
        );
        skip
    })
}

const CHANGED_SINCE: &str = "it changed after the comparison";
const CHANGED_DURING: &str = "it changed while it was being copied";
const OLD_CHANGED: &str = "the file it would replace changed after the comparison";

/// Whether the file that is there `now` isn't the one the comparison saw.
fn other_since(seen: Option<&Meta>, now: &Meta) -> bool {
    seen.is_some_and(|seen| !seen.same_content(now))
}

/// Moves the file or empty folder at `path` into the restore folder, or
/// deletes it when old versions aren't kept and it `may_go`. A file that
/// isn't the `seen` one any more stays: someone has worked on it since. A
/// folder that still holds something gives `NotEmpty`. Already gone is done,
/// as long as the side's folder is reachable (ruling R13).
fn remove(
    ctx: &Ctx,
    side: Side,
    path: &RelPath,
    seen: Option<&Meta>,
    may_go: bool,
) -> Result<(), Skip> {
    let (fs, bin) = (ctx.fs, ctx.bins.get(side));
    let there = path.to_os(ctx.roots.get(side));
    match stat_expected(ctx, side, &there)? {
        None => Ok(()),
        Some((Kind::File, now)) if other_since(seen, &now) => {
            Err(Skip::new(ProblemKind::SourceChanged, CHANGED_SINCE))
        }
        Some((Kind::File, now)) if may_go && ctx.may_go(seen, &now) => {
            Ok(writable(fs, &there, &now, || fs.remove_file(&there))?)
        }
        Some((Kind::File, _)) => Ok(set_aside(ctx, side, path)?),
        Some((Kind::Dir, _)) if !ctx.keep_old => Ok(fs.remove_empty_dir(&there)?),
        Some((Kind::Dir, _)) => Ok(bin.stash_empty_dir(fs, path)?),
    }
}

/// Runs `f`, which does away with the file at `path`. Windows refuses that
/// for a read-only file, so it isn't one meanwhile; if `f` fails it is again.
fn writable(
    fs: &dyn Fs,
    path: &Path,
    now: &Meta,
    f: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    if !now.readonly {
        return f();
    }
    fs.set_attributes(path, false, now.hidden)?;
    f().inspect_err(|_| {
        let _ = fs.set_attributes(path, true, now.hidden);
    })
}

/// Moves the file at `path` into the restore folder.
fn set_aside(ctx: &Ctx, side: Side, path: &RelPath) -> io::Result<()> {
    let _turn = ctx.turn(side);
    ctx.bins.get(side).stash_file(ctx.fs, path)?;
    if !ctx.keep_old {
        ctx.kept_anyway.fetch_add(1, Ordering::Relaxed);
    }
    Ok(())
}

/// Spec 6.4, in this order:
/// 1. the source must still be the file the comparison saw;
/// 2. create the target's folder, if it is missing;
/// 3. copy into a temporary file next to the target;
/// 4. the source must not have changed during the copy;
/// 5. the temporary file must have the source's size and time, and with
///    [`ExecOptions::check_copies`] the contents that were read in step 3;
/// 6. move the file at the target, if any, into the restore folder;
/// 7. rename the temporary file into place, which is over the file at the
///    target, without step 6, when old versions aren't kept;
/// 8. set the read-only and hidden attributes, unless they are surely right.
///
/// Every failure from step 3 to step 7 removes the temporary file, except
/// when step 3 finds its name already taken (ruling R10). If that removal
/// fails, the skip carries the file as its `leftover`. `moved_aside` is set
/// once step 6 or the step-7 retry has moved a file into the restore folder.
#[allow(clippy::too_many_arguments)]
fn copy(
    ctx: &Ctx,
    op: usize,
    from: Side,
    path: &RelPath,
    replace: Option<(&RelPath, Option<&Meta>)>,
    expect: &Meta,
    moved_aside: &mut bool,
    on_bytes: &mut dyn FnMut(u64) -> bool,
) -> Result<(), Skip> {
    let (fs, to) = (ctx.fs, from.other());
    let src = path.to_os(ctx.roots.get(from));
    let dest = path.to_os(ctx.roots.get(to));
    check_source(ctx, from, &src, expect, CHANGED_SINCE)?;
    let mut tmp = dest.with_file_name(tmp_name());
    let mut again = false;
    let copied = in_folder(fs, &dest, &mut || {
        // A lost share can look like a missing folder, with a part of the
        // file written already.
        if std::mem::replace(&mut again, true) {
            discard(fs, &tmp);
            tmp = dest.with_file_name(tmp_name());
        }
        fs.copy_to_tmp(&src, &tmp, ctx.check_copies, on_bytes)
    });
    let hash = match copied {
        Ok(hash) => hash,
        Err(e) => {
            // R10: `AlreadyExists` means the name was already taken, so that file isn't ours.
            let ours = e.kind() != io::ErrorKind::AlreadyExists;
            let mut skip = Skip::from(e);
            if ours {
                skip.leftover = discard(fs, &tmp);
            }
            return Err(skip);
        }
    };
    let source_unchanged = || check_source(ctx, from, &src, expect, CHANGED_DURING);
    let placed = source_unchanged()
        .and_then(|()| verify_copy(fs, &tmp, expect))
        .and_then(|made| {
            let Some(hash) = &hash else {
                return Ok(made);
            };
            ctx.sink.emit(Event::Checking { op, done: 0 });
            let same = fs.holds(&tmp, hash, &mut |done| {
                if done > 0 {
                    ctx.sink.emit(Event::Checking { op, done });
                }
                on_bytes(0)
            })?;
            if same {
                return Ok(made);
            }
            source_unchanged()?;
            Err(Skip::new(
                ProblemKind::VerifyFailed,
                "the copy was read back and is not the same as the source",
            ))
        })
        .and_then(|made| put_in_place(ctx, to, &tmp, path, replace, moved_aside).map(|()| made));
    match placed {
        // A NAS can show the temporary file as hidden for the dot in its name,
        // which says nothing about the file under its own name.
        Ok(made) if !expect.hidden && !made.hidden && made.readonly == expect.readonly => Ok(()),
        Ok(_) => set_attributes(fs, &dest, expect),
        Err(mut skip) => {
            skip.leftover = discard(fs, &tmp);
            Err(skip)
        }
    }
}

/// Ruling R12, for a copy that runs again after a lost connection: an earlier
/// attempt may already have put the file in place, when the connection
/// dropped at step 8 or the reply to the step-7 rename was lost. If the
/// target at `path` has `expect`'s content, only step 8 is left, so it does
/// that. `None` when the copy must run from step 1. Never used on a first
/// attempt: the comparison found the target different.
///
/// The same goes for a move. When its old file is still there, the new one
/// came from a copy, and the old one is left to deal with.
fn finish_placed(ctx: &Ctx, op: &Op) -> Option<Result<(), Skip>> {
    let (path, expect) = match &op.kind {
        OpKind::Copy { path, expect, .. } | OpKind::Move { path, expect, .. } => (path, expect),
        _ => return None,
    };
    let dest = path.to_os(ctx.roots.get(op.kind.target_side()));
    match ctx.fs.stat(&dest) {
        Ok(Some((Kind::File, m))) if m.same_content(expect) => Some(
            set_attributes(ctx.fs, &dest, expect).and_then(|()| match &op.kind {
                OpKind::Move {
                    on,
                    from,
                    remove_old: true,
                    ..
                } => remove_moved(ctx, op.id, *on, from, expect),
                _ => Ok(()),
            }),
        ),
        Ok(_) => None,
        Err(e) => Some(Err(e.into())),
    }
}

/// Step 8: gives the copy at `dest` the source's read-only and hidden attributes.
fn set_attributes(fs: &dyn Fs, dest: &Path, expect: &Meta) -> Result<(), Skip> {
    fs.set_attributes(dest, expect.readonly, expect.hidden)
        .map_err(|e| Skip {
            kind: classify(&e),
            detail: format!("copied, but its attributes could not be set: {e}"),
            leftover: None,
            unreachable: None,
        })
}

/// Steps 1 and 4: the source must have exactly the size and time in `expect`.
/// A missing source counts as changed only while its folder is reachable
/// (ruling R13).
fn check_source(
    ctx: &Ctx,
    from: Side,
    src: &Path,
    expect: &Meta,
    detail: &str,
) -> Result<(), Skip> {
    match stat_expected(ctx, from, src)? {
        Some((Kind::File, m)) if m.size == expect.size && m.mtime_ns == expect.mtime_ns => Ok(()),
        _ => Err(Skip::new(ProblemKind::SourceChanged, detail)),
    }
}

/// `stat` of `p` on `side`, for something the plan expects to exist (ruling
/// R13). On an unplugged drive or a dropped share everything looks missing,
/// so "missing" counts only while the side's folder is reachable; otherwise
/// this fails as unreachable, and the run waits for the folder. The second
/// look covers a folder that came back between the first look and the check.
fn stat_expected(ctx: &Ctx, side: Side, p: &Path) -> Result<Option<(Kind, Meta)>, Skip> {
    if let Some(found) = ctx.fs.stat(p)? {
        return Ok(Some(found));
    }
    if !ctx.fs.reachable(ctx.roots.get(side)) {
        return Err(Skip::unreachable(side));
    }
    Ok(ctx.fs.stat(p)?)
}

/// Step 5: the copy has the source's size, and its time is within the
/// tolerance. Returns what it has.
fn verify_copy(fs: &dyn Fs, tmp: &Path, expect: &Meta) -> Result<Meta, Skip> {
    match fs.stat(tmp)? {
        Some((Kind::File, m))
            if m.size == expect.size
                && m.mtime_ns.abs_diff(expect.mtime_ns) <= TIME_TOLERANCE_NS as u64 =>
        {
            Ok(m)
        }
        _ => Err(Skip::new(
            ProblemKind::VerifyFailed,
            "the copy's size or time does not match the source",
        )),
    }
}

/// Steps 6 and 7: moves the file at `replace` (or `path`) into the restore
/// folder, then renames `tmp` to `path`. Without `replace` nothing should be
/// there, so it is looked at only when the name turns out to be taken. A file that appears at `path` in the
/// meantime is moved into the restore folder too, and the rename tried once more.
/// Each move into the restore folder sets `moved_aside` (ruling R14).
///
/// When old versions aren't kept, `tmp` takes the place of the file at
/// `replace` in one go. If that isn't the file the comparison saw any more,
/// it stays as it is: someone has worked on it since.
fn put_in_place(
    ctx: &Ctx,
    side: Side,
    tmp: &Path,
    path: &RelPath,
    replace: Option<(&RelPath, Option<&Meta>)>,
    moved_aside: &mut bool,
) -> Result<(), Skip> {
    let (fs, root) = (ctx.fs, ctx.roots.get(side));
    let (old, seen) = replace.unwrap_or((path, None));
    let dest = path.to_os(root);
    if replace.is_none() {
        match fs.rename(tmp, &dest) {
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            other => return Ok(other?),
        }
    }
    match fs.stat(&old.to_os(root))? {
        None => {}
        Some((Kind::Dir, _)) => {
            return Err(Skip::new(
                ProblemKind::InTheWay,
                "a folder with this name is in the way",
            ));
        }
        Some((Kind::File, now)) if other_since(seen, &now) => {
            return Err(Skip::new(ProblemKind::SourceChanged, OLD_CHANGED));
        }
        Some((Kind::File, now)) if ctx.may_go(seen, &now) => {
            // The new name may be written in other capitals. They come first:
            // should they fail, the old file is still whole.
            let there = old.to_os(root);
            if there != dest {
                fs.rename(&there, &dest)?;
            }
            return Ok(writable(fs, &dest, &now, || fs.replace(tmp, &dest))?);
        }
        Some((Kind::File, _)) => {
            set_aside(ctx, side, old)?;
            *moved_aside = true;
        }
    }
    match fs.rename(tmp, &dest) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            set_aside(ctx, side, path)?;
            *moved_aside = true;
            fs.rename(tmp, &dest)?;
        }
        other => other?,
    }
    Ok(())
}

/// Removes a temporary file, best effort: one left behind is found by the
/// next scan. Returns its path when it is still there.
fn discard(fs: &dyn Fs, tmp: &Path) -> Option<PathBuf> {
    match fs.remove_file(tmp) {
        Ok(()) => None,
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Err(_) => Some(tmp.to_path_buf()),
    }
}
