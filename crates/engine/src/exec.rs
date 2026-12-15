//! Runs a [`Plan`] against the two folders. Every copy follows spec 6.4: it is
//! written to a temporary file and verified, the old version moves into the
//! restore folder, and only then is the copy renamed into place. Nothing is
//! overwritten or deleted outright, and one item's problem never stops another's.

use crate::fs::{Fs, ProblemKind, tmp_name};
use crate::model::{Kind, Meta, PerSide, Side, TIME_TOLERANCE_NS};
use crate::paths::{Key, RelPath};
use crate::plan::{Op, OpKind, Plan};
use crate::platform::classify;
use crate::restore::RestoreBin;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecOptions {
    /// How many files are copied at the same time.
    pub parallel_copies: usize,
    /// How often a lost connection is checked again.
    pub retry_every: Duration,
}

impl Default for ExecOptions {
    fn default() -> ExecOptions {
        ExecOptions {
            parallel_copies: 4,
            retry_every: Duration::from_secs(5),
        }
    }
}

/// The user's controls over a running sync, shared with the interface.
#[derive(Debug, Default)]
pub struct Control {
    paused: AtomicBool,
    cancelled: AtomicBool,
    retry: AtomicBool,
}

impl Control {
    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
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
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Event {
    Started {
        ops: usize,
        bytes_total: u64,
    },
    /// `path` is the op's path; for a rename, the old name.
    OpStarted {
        op: usize,
        path: RelPath,
    },
    /// Bytes copied so far in the whole run.
    Bytes {
        done: u64,
    },
    OpFinished {
        op: usize,
        outcome: OpOutcome,
    },
    ConnectionLost {
        side: Side,
    },
    ConnectionBack {
        side: Side,
    },
    Paused,
    Resumed,
    Finished {
        end: RunEnd,
    },
}

/// Receives the run's events.
pub trait EventSink: Send + Sync {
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
    /// The op never started: the run ended first, or an earlier op of the
    /// same item was skipped (see [`execute`]).
    NotRun,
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
#[serde(rename_all = "camelCase")]
pub struct DoneCounts {
    /// Files copied where there was none.
    pub copied: u64,
    /// Files that replaced an older version.
    pub replaced: u64,
    /// Files and folders moved into the restore folder.
    pub removed: u64,
    pub renamed: u64,
    /// Ops skipped for a problem, as in [`RunReport::problems`].
    pub skipped: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunReport {
    /// One per op, indexed by op id.
    pub outcomes: Vec<OpOutcome>,
    pub end: RunEnd,
    /// The total size of the copies that ended `Done`.
    pub bytes_copied: u64,
    /// Each side's run folder in its restore folder, once anything moved there.
    pub restore_dirs: PerSide<Option<PathBuf>>,
    pub started: DateTime<Local>,
    pub finished: DateTime<Local>,
    /// The run log, once it is written.
    pub log_path: Option<PathBuf>,
}

impl RunReport {
    pub fn counts(&self, plan: &Plan) -> DoneCounts {
        let mut c = DoneCounts::default();
        for op in &plan.ops {
            match (&self.outcomes[op.id], &op.kind) {
                (OpOutcome::Done, OpKind::Copy { replace: None, .. }) => c.copied += 1,
                (
                    OpOutcome::Done,
                    OpKind::Copy {
                        replace: Some(_), ..
                    },
                ) => c.replaced += 1,
                (OpOutcome::Done, OpKind::Remove { .. }) => c.removed += 1,
                (OpOutcome::Done, OpKind::Rename { .. }) => c.renamed += 1,
                _ => {}
            }
        }
        c.skipped = self.reported_skips(plan).count() as u64;
        c
    }

    /// The skipped ops' paths and reasons, in plan order. A `NotEmpty` skip
    /// is left out unless it held back later ops of its item.
    pub fn problems(&self, plan: &Plan) -> Vec<(RelPath, ProblemKind, String)> {
        self.reported_skips(plan)
            .map(|(op, kind, detail)| (op_path(&op.kind).clone(), kind, detail.to_string()))
            .collect()
    }

    /// Every skip except a `NotEmpty` that held nothing back: a folder kept
    /// only because it still holds something, such as files that are always
    /// left out. One that held back later ops of its item (some later op with
    /// the same key ended `NotRun`, ruling R9) is a problem.
    fn reported_skips<'p>(
        &'p self,
        plan: &'p Plan,
    ) -> impl Iterator<Item = (&'p Op, ProblemKind, &'p str)> {
        // Ops are in id order, so each key ends up with its last `NotRun` id.
        let last_not_run: HashMap<&Key, usize> = plan
            .ops
            .iter()
            .filter(|op| self.outcomes[op.id] == OpOutcome::NotRun)
            .map(|op| (&op.key, op.id))
            .collect();
        plan.ops
            .iter()
            .filter_map(move |op| match &self.outcomes[op.id] {
                OpOutcome::Skipped { kind, detail }
                    if *kind != ProblemKind::NotEmpty
                        || last_not_run.get(&op.key).is_some_and(|&j| j > op.id) =>
                {
                    Some((op, *kind, detail.as_str()))
                }
                _ => None,
            })
    }
}

/// Runs the plan's ops in order, one at a time. `bins` must have the same
/// roots as `roots`.
///
/// The ops of one comparison item (same `Op::key`) depend on each other
/// (ruling R9). Once one of them is skipped, the item's later ops end
/// `NotRun`: they send no events and don't touch the filesystem, so the
/// skipped op's problem is the item's only one. For example, when a keep-both
/// rename fails, neither copy runs.
pub fn execute(
    plan: &Plan,
    roots: &PerSide<PathBuf>,
    fs: &dyn Fs,
    bins: &PerSide<RestoreBin>,
    _opts: &ExecOptions,
    _control: &Control,
    sink: &dyn EventSink,
) -> RunReport {
    let started = Local::now();
    let ctx = Ctx {
        roots,
        fs,
        bins,
        // Ops are in id order, so each key ends up with its last op's id.
        last_op: plan.ops.iter().map(|op| (&op.key, op.id)).collect(),
        failed: FailedItems::default(),
    };
    sink.emit(Event::Started {
        ops: plan.ops.len(),
        bytes_total: plan.bytes_total,
    });
    let mut outcomes = vec![OpOutcome::NotRun; plan.ops.len()];
    let mut done = 0u64;
    for op in &plan.ops {
        outcomes[op.id] = dispatch(&ctx, op, sink, &mut |n| {
            done += n;
            sink.emit(Event::Bytes { done });
            true
        });
    }
    let end = RunEnd::Completed;
    sink.emit(Event::Finished { end });
    RunReport {
        bytes_copied: copied_bytes(plan, &outcomes),
        outcomes,
        end,
        restore_dirs: PerSide::new(bins.left.run_dir(), bins.right.run_dir()),
        started,
        finished: Local::now(),
        log_path: None,
    }
}

/// The path an op works on; for a rename, the old name.
fn op_path(kind: &OpKind) -> &RelPath {
    match kind {
        OpKind::Rename { from, .. } => from,
        OpKind::Remove { path, .. }
        | OpKind::CreateDir { path, .. }
        | OpKind::Copy { path, .. } => path,
    }
}

fn copied_bytes(plan: &Plan, outcomes: &[OpOutcome]) -> u64 {
    plan.ops
        .iter()
        .filter(|op| outcomes[op.id] == OpOutcome::Done)
        .map(|op| match &op.kind {
            OpKind::Copy { expect, .. } => expect.size,
            _ => 0,
        })
        .sum()
}

/// What every op needs, shared by reference.
struct Ctx<'a> {
    roots: &'a PerSide<PathBuf>,
    fs: &'a dyn Fs,
    bins: &'a PerSide<RestoreBin>,
    /// The id of each item's last op.
    last_op: HashMap<&'a Key, usize>,
    failed: FailedItems,
}

impl Ctx<'_> {
    /// Whether ops of `op`'s item come after it in the plan.
    fn has_later_ops(&self, op: &Op) -> bool {
        self.last_op.get(&op.key).is_some_and(|&last| last > op.id)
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

/// Runs one op with its `OpStarted` and `OpFinished` events. An op whose item
/// already has a skipped op is held back: no events, no filesystem calls,
/// `NotRun` (ruling R9). A `NotEmpty` skip that holds back the rest of its
/// item gets a detail saying why, since it is then reported as a problem.
fn dispatch(
    ctx: &Ctx,
    op: &Op,
    sink: &dyn EventSink,
    on_bytes: &mut dyn FnMut(u64) -> bool,
) -> OpOutcome {
    if ctx.failed.contains(&op.key) {
        return OpOutcome::NotRun;
    }
    sink.emit(Event::OpStarted {
        op: op.id,
        path: op_path(&op.kind).clone(),
    });
    let mut outcome = run_op(ctx, op, on_bytes);
    if let OpOutcome::Skipped { kind, detail } = &mut outcome {
        if *kind == ProblemKind::NotEmpty && ctx.has_later_ops(op) {
            *detail = NOT_EMPTY_HOLDS_BACK.to_string();
        }
        ctx.failed.insert(&op.key);
    }
    sink.emit(Event::OpFinished {
        op: op.id,
        outcome: outcome.clone(),
    });
    outcome
}

/// Why an op was skipped.
struct Skip {
    kind: ProblemKind,
    detail: String,
}

impl Skip {
    fn new(kind: ProblemKind, detail: &str) -> Skip {
        Skip {
            kind,
            detail: detail.to_string(),
        }
    }
}

impl From<io::Error> for Skip {
    fn from(e: io::Error) -> Skip {
        Skip {
            kind: classify(&e),
            detail: e.to_string(),
        }
    }
}

/// Runs one op. A copy passes each chunk's length to `on_bytes`; returning
/// false stops the copy and removes its temporary file.
fn run_op(ctx: &Ctx, op: &Op, on_bytes: &mut dyn FnMut(u64) -> bool) -> OpOutcome {
    let side = op.kind.target_side();
    let root = ctx.roots.get(side);
    let result = match &op.kind {
        OpKind::Rename { from, to, .. } => ctx
            .fs
            .rename(&from.to_os(root), &to.to_os(root))
            .map_err(Skip::from),
        OpKind::Remove { path, .. } => remove(ctx, side, path),
        OpKind::CreateDir { path, .. } => {
            ctx.fs.create_dir_all(&path.to_os(root)).map_err(Skip::from)
        }
        OpKind::Copy {
            from,
            path,
            replace,
            expect,
        } => copy(ctx, *from, path, replace.as_ref(), expect, on_bytes),
    };
    match result {
        Ok(()) => OpOutcome::Done,
        Err(Skip { kind, detail }) => OpOutcome::Skipped { kind, detail },
    }
}

/// Moves the file or empty folder at `path` into the restore folder. A folder
/// that still holds something gives `NotEmpty`. Already gone is done.
fn remove(ctx: &Ctx, side: Side, path: &RelPath) -> Result<(), Skip> {
    let (fs, bin) = (ctx.fs, ctx.bins.get(side));
    match fs.stat(&path.to_os(ctx.roots.get(side)))? {
        None => Ok(()),
        Some((Kind::File, _)) => Ok(bin.stash_file(fs, path)?),
        Some((Kind::Dir, _)) => Ok(bin.stash_empty_dir(fs, path)?),
    }
}

/// Spec 6.4, in this order:
/// 1. the source must still be the file the comparison saw;
/// 2. create the target's folder;
/// 3. copy into a temporary file next to the target;
/// 4. the source must not have changed during the copy;
/// 5. the temporary file must have the source's size and time;
/// 6. move the file at the target, if any, into the restore folder;
/// 7. rename the temporary file into place;
/// 8. set the read-only and hidden attributes.
///
/// Every failure from step 3 to step 7 removes the temporary file, except
/// when step 3 finds its name already taken (ruling R10).
fn copy(
    ctx: &Ctx,
    from: Side,
    path: &RelPath,
    replace: Option<&RelPath>,
    expect: &Meta,
    on_bytes: &mut dyn FnMut(u64) -> bool,
) -> Result<(), Skip> {
    let (fs, to) = (ctx.fs, from.other());
    let src = path.to_os(ctx.roots.get(from));
    let dest = path.to_os(ctx.roots.get(to));
    check_source(fs, &src, expect, "it changed after the comparison")?;
    let parent = dest.parent().expect("a copied file is never the sync root");
    fs.create_dir_all(parent)?;
    let tmp = parent.join(tmp_name());
    if let Err(e) = fs.copy_to_tmp(&src, &tmp, on_bytes) {
        // R10: `AlreadyExists` means the name was already taken, so that file isn't ours.
        if e.kind() != io::ErrorKind::AlreadyExists {
            discard(fs, &tmp);
        }
        return Err(e.into());
    }
    let placed = check_source(fs, &src, expect, "it changed while it was being copied")
        .and_then(|()| verify_copy(fs, &tmp, expect))
        .and_then(|()| put_in_place(ctx, to, &tmp, path, replace));
    if let Err(skip) = placed {
        discard(fs, &tmp);
        return Err(skip);
    }
    fs.set_attributes(&dest, expect.readonly, expect.hidden)
        .map_err(|e| Skip {
            kind: classify(&e),
            detail: format!("copied, but its attributes could not be set: {e}"),
        })
}

/// Steps 1 and 4: the source must have exactly the size and time in `expect`.
fn check_source(fs: &dyn Fs, src: &Path, expect: &Meta, detail: &str) -> Result<(), Skip> {
    match fs.stat(src)? {
        Some((Kind::File, m)) if m.size == expect.size && m.mtime_ns == expect.mtime_ns => Ok(()),
        _ => Err(Skip::new(ProblemKind::SourceChanged, detail)),
    }
}

/// Step 5: the copy has the source's size, and its time is within the tolerance.
fn verify_copy(fs: &dyn Fs, tmp: &Path, expect: &Meta) -> Result<(), Skip> {
    match fs.stat(tmp)? {
        Some((Kind::File, m))
            if m.size == expect.size
                && m.mtime_ns.abs_diff(expect.mtime_ns) <= TIME_TOLERANCE_NS as u64 =>
        {
            Ok(())
        }
        _ => Err(Skip::new(
            ProblemKind::VerifyFailed,
            "the copy's size or time does not match the source",
        )),
    }
}

/// Steps 6 and 7: moves the file at `replace` (or `path`) into the restore
/// folder, then renames `tmp` to `path`. A file that appears at `path` in the
/// meantime is moved into the restore folder too, and the rename tried once more.
fn put_in_place(
    ctx: &Ctx,
    side: Side,
    tmp: &Path,
    path: &RelPath,
    replace: Option<&RelPath>,
) -> Result<(), Skip> {
    let (fs, root, bin) = (ctx.fs, ctx.roots.get(side), ctx.bins.get(side));
    let old = replace.unwrap_or(path);
    match fs.stat(&old.to_os(root))? {
        None => {}
        Some((Kind::Dir, _)) => {
            return Err(Skip::new(
                ProblemKind::InTheWay,
                "a folder with this name is in the way",
            ));
        }
        Some((Kind::File, _)) => bin.stash_file(fs, old)?,
    }
    let dest = path.to_os(root);
    match fs.rename(tmp, &dest) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            bin.stash_file(fs, path)?;
            fs.rename(tmp, &dest)?;
        }
        other => other?,
    }
    Ok(())
}

/// Best effort: a temporary file left behind is found by the next scan.
fn discard(fs: &dyn Fs, tmp: &Path) {
    let _ = fs.remove_file(tmp);
}
