//! A sync as the interface shows it: what each file is doing, how far each
//! folder is, the log and the speed so far.
//!
//! [`LiveRun`] is shared by the running sync, whose copy workers update it,
//! and the interface's requests, which come during the run and after it.
//! Everything is behind one lock that is only held for short, bounded work:
//! the workers wait for it. Searching the log happens without it.

mod folders;
mod log;
mod speed;
#[cfg(test)]
mod tests;

use crate::core::lock;
use crate::views::{
    ActiveFileView, LiveFolderPage, LogAction, LogResult, ProgressView, RunStateView, SpeedView,
    rel_display,
};
use filesync_engine::{Event, Kind, OpKind, OpOutcome, Plan, ProblemKind, RelPath, RunEnd, Side};
use folders::{Change, Folders};
use log::Hits;
pub(crate) use log::fold;
use speed::Speed;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct LiveRun {
    run: Mutex<Run>,
    /// The last search of the log, continued by the next one like it.
    /// Locked before `run`, never while holding it.
    hits: Mutex<Hits>,
}

/// Where one op stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OpState {
    Waiting,
    Active,
    Done,
    /// A folder left where it is because it still holds something. That is
    /// no problem.
    Kept,
    Skipped,
    /// It was stopped or never ran.
    NotDone,
}

struct OpProgress {
    /// The most bytes any attempt has written.
    done: u64,
    state: OpState,
    /// It is now compared in full.
    checking: bool,
    /// The most bytes any attempt has compared.
    checked: u64,
    /// A move that copies its file after all.
    copies_instead: bool,
}

/// How many files are shown as being worked on. Many more small ones can be,
/// but they come and go too fast to read.
const SHOWN: usize = 4;

pub(crate) struct Run {
    state: RunStateView,
    /// Between `Paused` and `Resumed`.
    paused: bool,
    /// Between `ConnectionLost` and `ConnectionBack`.
    lost: Option<Side>,
    bytes_done: u64,
    bytes_total: u64,
    /// Bytes still to copy: those of a file that ended early don't count.
    bytes_left: u64,
    /// The same for comparing in full, which "Check copies" does.
    check_total: u64,
    check_done: u64,
    check_left: u64,
    ops_done: usize,
    ops_total: usize,
    files_done: u32,
    files_total: u32,
    problems: u32,
    not_done: u32,
    /// How long the run was `Running` before `running_since`.
    active_time: Duration,
    running_since: Option<Instant>,

    plan: Option<Arc<Plan>>,
    /// By op id; empty without a plan.
    ops: Vec<OpProgress>,
    /// Why ops were skipped, by op id.
    skips: HashMap<usize, (ProblemKind, String)>,
    /// The ids of the ops that ended, in that order. It only grows.
    ended: Vec<u32>,
    /// The ops shown as being worked on. Each keeps its place until it ends.
    slots: [Option<u32>; SHOWN],
    /// The others being worked on.
    not_shown: Vec<u32>,
    folders: Folders,
    speed: Speed,
}

impl Default for Run {
    fn default() -> Run {
        Run {
            state: RunStateView::Connecting,
            paused: false,
            lost: None,
            bytes_done: 0,
            bytes_total: 0,
            bytes_left: 0,
            check_total: 0,
            check_done: 0,
            check_left: 0,
            ops_done: 0,
            ops_total: 0,
            files_done: 0,
            files_total: 0,
            problems: 0,
            not_done: 0,
            active_time: Duration::ZERO,
            running_since: None,
            plan: None,
            ops: Vec::new(),
            skips: HashMap::new(),
            ended: Vec::new(),
            slots: [None; SHOWN],
            not_shown: Vec::new(),
            folders: Folders::default(),
            speed: Speed::default(),
        }
    }
}

/// Whether an op is about a file, as the file counts mean it: copied, moved
/// and removed files, not folders and renames.
fn is_file(kind: &OpKind) -> bool {
    matches!(
        kind,
        OpKind::Copy { .. }
            | OpKind::Move { .. }
            | OpKind::Remove {
                kind: Kind::File,
                ..
            }
    )
}

/// The bytes an op is planned to copy.
fn copy_size(kind: &OpKind) -> Option<u64> {
    match kind {
        OpKind::Copy { expect, .. } => Some(expect.size),
        _ => None,
    }
}

/// The size of the file an op copies or moves.
fn size_of(kind: &OpKind) -> Option<u64> {
    match kind {
        OpKind::Copy { expect, .. } | OpKind::Move { expect, .. } => Some(expect.size),
        _ => None,
    }
}

fn action_of(kind: &OpKind) -> LogAction {
    match kind {
        OpKind::Copy { replace: None, .. } => LogAction::Copy,
        OpKind::Copy {
            replace: Some(_), ..
        } => LogAction::Replace,
        OpKind::Remove {
            kind: Kind::File, ..
        } => LogAction::Remove,
        OpKind::Remove {
            kind: Kind::Dir, ..
        } => LogAction::RemoveFolder,
        OpKind::CreateDir { .. } => LogAction::CreateFolder,
        OpKind::Rename { .. } => LogAction::Rename,
        OpKind::Move { .. } => LogAction::Move,
    }
}

/// Never truncates in practice: the interface can't count past it either.
fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

impl LiveRun {
    pub(crate) fn lock(&self) -> MutexGuard<'_, Run> {
        lock(&self.run)
    }

    /// Takes the plan the run is about to follow. The folders are worked out
    /// before the lock is taken.
    pub(crate) fn planned(&self, plan: &Arc<Plan>) {
        let folders = Folders::new(plan);
        let files = plan.ops.iter().filter(|op| is_file(&op.kind)).count();
        let ops = plan
            .ops
            .iter()
            .map(|_| OpProgress {
                done: 0,
                state: OpState::Waiting,
                checking: false,
                checked: 0,
                copies_instead: false,
            })
            .collect();
        let mut run = self.lock();
        run.plan = Some(Arc::clone(plan));
        run.folders = folders;
        run.files_total = count(files);
        run.ops = ops;
    }

    /// The rows `offset..offset + limit` of the folder list with the folders
    /// in `open` opened.
    pub fn folders(&self, open: &[RelPath], offset: u32, limit: u32) -> LiveFolderPage {
        let run = self.lock();
        let ended = run.state == RunStateView::Finished;
        run.folders
            .page(open, ended, offset as usize, limit as usize)
    }

    /// The speed until `now`, over the time the run was not held up.
    pub fn speed(&self, now: Instant) -> SpeedView {
        let run = self.lock();
        run.speed.view(run.active(now))
    }

    /// How many seconds the run took until `now`, without pauses and waits.
    pub fn seconds(&self, now: Instant) -> f64 {
        self.lock().active(now).as_secs_f64()
    }
}

impl Run {
    /// The time spent `Running` until `now`.
    fn active(&self, now: Instant) -> Duration {
        let current = self
            .running_since
            .map_or(Duration::ZERO, |t| now.saturating_duration_since(t));
        self.active_time + current
    }

    pub(crate) fn view(&self, now: Instant) -> ProgressView {
        ProgressView {
            state: self.state.clone(),
            bytes_done: self.bytes_done,
            bytes_total: self.bytes_total,
            bytes_left: self.bytes_left,
            check_total: self.check_total,
            check_done: self.check_done,
            check_left: self.check_left,
            ops_done: count(self.ops_done),
            ops_total: count(self.ops_total),
            files_done: self.files_done,
            files_total: self.files_total,
            problems: self.problems,
            seconds: self.active(now).as_secs_f64(),
            active: self.active_files(),
        }
    }

    fn active_files(&self) -> Vec<ActiveFileView> {
        let Some(plan) = &self.plan else {
            return Vec::new();
        };
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(slot, op)| {
                let id = (*op)? as usize;
                let kind = &plan.ops[id].kind;
                let op = &self.ops[id];
                let (done, size) = match op.checking {
                    true => (op.checked, size_of(kind).unwrap_or(0)),
                    false => (op.done, copy_size(kind).unwrap_or(0)),
                };
                Some(ActiveFileView {
                    slot: count(slot),
                    path: rel_display(kind.path()),
                    action: self.action(id, kind),
                    done,
                    size,
                    checking: op.checking,
                })
            })
            .collect()
    }

    /// The state `Connecting`: the sync waits for both folders.
    pub(crate) fn connecting(&mut self) {
        self.state = RunStateView::Connecting;
    }

    /// Applies `e`. True when the state changed, which is sent at once.
    pub(crate) fn apply(&mut self, e: Event, now: Instant) -> bool {
        let state = match e {
            Event::Started {
                ops,
                bytes_total,
                check_total,
            } => {
                self.check_total = check_total;
                self.check_left = check_total;
                self.ops_total = ops;
                self.bytes_total = bytes_total;
                self.bytes_left = bytes_total;
                RunStateView::Running
            }
            Event::OpStarted { op, .. } => {
                self.op_started(op);
                return false;
            }
            Event::Bytes { op, op_done, done } => {
                self.op_bytes(op, op_done, done, now);
                return false;
            }
            Event::Checking { op, done } => {
                if let Some(op) = self.ops.get_mut(op) {
                    op.checking = true;
                    let more = done.saturating_sub(op.checked);
                    op.checked += more;
                    self.check_done += more;
                    self.check_left = self.check_left.saturating_sub(more);
                }
                return false;
            }
            Event::CopiesInstead { op } => {
                if let Some(op) = self.ops.get_mut(op) {
                    op.copies_instead = true;
                    op.checking = false;
                }
                return false;
            }
            Event::OpFinished { op, outcome } => {
                self.op_ended(op, outcome);
                return false;
            }
            Event::ConnectionLost { side } => {
                self.lost = Some(side);
                RunStateView::Waiting { side }
            }
            Event::ConnectionBack { .. } => {
                self.lost = None;
                self.holding()
            }
            Event::Paused => {
                self.paused = true;
                RunStateView::Paused
            }
            Event::Resumed => {
                self.paused = false;
                self.holding()
            }
            Event::Finished { end } => {
                self.finished(end);
                RunStateView::Finished
            }
        };
        // The time is counted while the state is `Running`, whatever ends it.
        self.active_time = self.active(now);
        self.running_since = (state == RunStateView::Running).then_some(now);
        self.state = state;
        true
    }

    /// The state once a pause or a wait ends: `Running`, unless the other
    /// one still holds. The user can pause while a connection is lost, and
    /// the connection can come back during a pause.
    fn holding(&self) -> RunStateView {
        match (self.paused, self.lost) {
            (true, _) => RunStateView::Paused,
            (false, Some(side)) => RunStateView::Waiting { side },
            (false, None) => RunStateView::Running,
        }
    }

    fn op_started(&mut self, id: usize) {
        let Some(op) = self.ops.get_mut(id) else {
            return;
        };
        op.state = OpState::Active;
        op.checking = false;
        self.folders.change(id, Change::Started);
        match self.slots.iter_mut().find(|s| s.is_none()) {
            Some(free) => *free = Some(count(id)),
            None => self.not_shown.push(count(id)),
        }
    }

    fn op_bytes(&mut self, id: usize, op_done: u64, done: u64, now: Instant) {
        let more = done.saturating_sub(self.bytes_done);
        self.bytes_done = done;
        self.bytes_left = self.bytes_left.saturating_sub(more);
        self.speed.add(self.active(now), more);
        if let Some(op) = self.ops.get_mut(id) {
            op.done = op_done;
            op.checking = false;
            self.folders.change(id, Change::Bytes(more));
        }
    }

    fn op_ended(&mut self, id: usize, outcome: OpOutcome) {
        self.ops_done += 1;
        let Some(plan) = self.plan.clone() else {
            return;
        };
        let (Some(op), Some(planned)) = (self.ops.get_mut(id), plan.ops.get(id)) else {
            return;
        };
        // One that never started was held back by a problem with its item
        // (ruling R9), so it is dealt with. One that did was stopped.
        let stopped = outcome == OpOutcome::NotRun && op.state == OpState::Active;
        let problem = outcome.is_problem();
        let state = match outcome {
            OpOutcome::Done => OpState::Done,
            OpOutcome::NotRun => OpState::NotDone,
            OpOutcome::Skipped { .. } if !problem => OpState::Kept,
            OpOutcome::Skipped { kind, detail } => {
                self.skips.insert(id, (kind, detail));
                OpState::Skipped
            }
        };
        op.state = state;
        if self.check_total > 0 {
            let rest = size_of(&planned.kind)
                .unwrap_or(0)
                .saturating_sub(op.checked);
            self.check_left = self.check_left.saturating_sub(rest);
            if state == OpState::Done {
                self.check_done += rest;
            }
        }
        let unwritten = copy_size(&planned.kind)
            .unwrap_or(0)
            .saturating_sub(op.done);
        self.bytes_left = self.bytes_left.saturating_sub(unwritten);
        self.problems += u32::from(problem);
        self.not_done += u32::from(state == OpState::NotDone);
        if !stopped {
            self.files_done += u32::from(is_file(&planned.kind));
            let held = state == OpState::NotDone;
            self.folders.change(id, Change::Ended { problem, held });
        }
        self.ended.push(count(id));
        self.not_shown.retain(|&other| other != count(id));
        if let Some(slot) = self.slots.iter_mut().find(|s| **s == Some(count(id))) {
            let size = |&at: &usize| size_of(&plan.ops[self.not_shown[at] as usize].kind);
            // `rev`, so that the first of several equal ones wins.
            let next = (0..self.not_shown.len()).rev().max_by_key(size);
            *slot = next.map(|at| self.not_shown.remove(at));
        }
    }

    fn finished(&mut self, end: RunEnd) {
        if end == RunEnd::Completed {
            self.bytes_done = self.bytes_total;
            self.bytes_left = 0;
            self.check_left = 0;
            self.ops_done = self.ops_total;
        }
        self.slots = [None; SHOWN];
        self.not_shown.clear();
        // Nothing more will come for the ops that are left.
        for (id, op) in self.ops.iter_mut().enumerate() {
            if matches!(op.state, OpState::Waiting | OpState::Active) {
                op.state = OpState::NotDone;
                self.not_done += 1;
                self.ended.push(count(id));
            }
        }
    }

    /// What the op does, as far as is known by now.
    fn action(&self, id: usize, kind: &OpKind) -> LogAction {
        if self.ops[id].copies_instead {
            LogAction::Copy
        } else {
            action_of(kind)
        }
    }

    /// The log's result for an op that ended.
    fn result(&self, id: usize) -> LogResult {
        match self.ops[id].state {
            OpState::Done => LogResult::Done,
            OpState::Kept => LogResult::Kept,
            OpState::Skipped => {
                let (kind, detail) = self.skips[&id].clone();
                LogResult::Skipped { kind, detail }
            }
            OpState::NotDone | OpState::Waiting | OpState::Active => LogResult::NotDone,
        }
    }
}
