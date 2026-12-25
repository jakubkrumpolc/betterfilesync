//! The facade the command-line tool and the app call: compare two folders,
//! check the guard rails, and sync.

use crate::compare::{self, Comparison};
use crate::excludes::Excludes;
use crate::exec::{self, Control, EventSink, ExecOptions, RunReport};
use crate::fs::{ContentHash, Extent, Fs, RealFs};
use crate::guards::{Guard, check_guards};
use crate::log::write_log;
use crate::model::{Kind, Meta, Mode, PerSide, Side};
use crate::moves::pair_moves;
use crate::paths::RelPath;
use crate::plan::{Plan, PlanOptions, build_plan};
use crate::platform::{self, FolderRef, Platform, Reachability, WAKE_TIMEOUT};
use crate::restore::{self, RestoreBin, run_folder_name};
use crate::scan::{ScanError, Tree, scan};
use crate::selection::Selection;
use crate::speed::{self, Measured};
use crate::state::{PairKey, PairState, StateStore, next_state};
use crate::summary::{Summary, summarize};
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::thread;
use std::time::Duration;

/// How often a compare waiting for a folder to answer looks at `cancel`.
const CANCEL_TICK: Duration = Duration::from_millis(100);

/// The most logs one second can have: `<time>.log`, then `<time> (2).log`...
const MAX_LOGS_PER_SECOND: u32 = 1_000;

/// What to compare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareRequest {
    pub left: PathBuf,
    pub right: PathBuf,
    pub mode: Mode,
    /// Names left out at any depth, on top of the built-in ones.
    pub always_leave_out: Vec<String>,
    /// Recognise files that were moved or renamed on one side.
    pub find_moves: bool,
    /// Keep what the sync replaces or removes in the restore folder. Without
    /// it that is gone for good.
    pub keep_old: bool,
}

/// How far one side's scan has got.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProgress {
    pub side: Side,
    pub entries: u64,
}

/// A finished compare: everything a sync needs.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Compared {
    pub mode: Mode,
    pub sides: PerSide<FolderRef>,
    pub comparison: Comparison,
    pub pair: PairKey,
    /// The stored state the compare used (Update and Two-way only).
    pub state: Option<PairState>,
    /// The engine's temporary files left by an earlier run that stopped.
    pub tmp_leftovers: PerSide<Vec<RelPath>>,
    /// As asked for in [`CompareRequest::keep_old`].
    pub keep_old: bool,
}

impl Compared {
    /// The plan [`Engine::sync`] runs for `sel`. "Keep both" names use the
    /// device names.
    pub fn plan(&self, sel: &Selection) -> Plan {
        let label = |s: Side| file_name_label(&self.sides.get(s).device.name);
        let labels = PerSide::new(label(Side::Left), label(Side::Right));
        build_plan(&self.comparison, sel, &PlanOptions { labels })
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum CompareError {
    #[error("the folders overlap: one is inside the other")]
    Overlap,
    #[error("folder can't be reached: {detail}")]
    Unreachable { side: Side, detail: String },
    #[error("compare cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SyncError {
    /// Only the blocking guards.
    #[error("a guard rail blocks the sync")]
    Blocked(Vec<Guard>),
    /// The guards that need the user's confirmation.
    #[error("the sync needs confirmation")]
    NeedsConfirmation(Vec<Guard>),
    /// `side`'s folder can't be found: it was deleted, or its drive is
    /// unplugged. Nothing was done; reconnect it and compare again. Run
    /// [`wait_until_reachable`] first, so a NAS that is still waking up is
    /// not reported as gone.
    #[error("the {side:?} folder can't be found")]
    FolderGone { side: Side },
    /// `side`'s folder is no longer the one that was compared: another drive
    /// has taken its drive letter, say. Nothing was done; compare again.
    #[error("the {side:?} folder is not the one that was compared")]
    FolderChanged { side: Side },
}

pub struct Engine {
    data_dir: PathBuf,
    platform: Arc<dyn Platform>,
    fs: Arc<dyn Fs>,
}

impl Engine {
    /// The current platform and the real file system. `data_dir` holds the
    /// stored pair states (`pairs`) and the run logs (`logs`).
    pub fn new(data_dir: PathBuf) -> Engine {
        Engine::with_parts(data_dir, platform::current(), Arc::new(RealFs))
    }

    pub fn with_parts(data_dir: PathBuf, platform: Arc<dyn Platform>, fs: Arc<dyn Fs>) -> Engine {
        Engine {
            data_dir,
            platform,
            fs,
        }
    }

    pub fn platform(&self) -> &dyn Platform {
        &*self.platform
    }

    /// Waits for both folders to answer (up to [`WAKE_TIMEOUT`], so a NAS can
    /// wake), identifies them, refuses overlapping ones, scans both at the
    /// same time and compares them. `cancel` is looked at while waiting and
    /// while scanning.
    ///
    /// Stored state is used for Update and Two-way only. Two-way uses only
    /// state written by Two-way (ruling R18): after an Update run it follows
    /// its first-sync rules and removes nothing, so a file pruned from the
    /// backup is never removed from the original. Update uses state written
    /// by either mode.
    pub fn compare(
        &self,
        req: &CompareRequest,
        progress: &(dyn Fn(ScanProgress) + Sync),
        cancel: &AtomicBool,
    ) -> Result<Compared, CompareError> {
        if cancel.load(Ordering::Relaxed) {
            return Err(CompareError::Cancelled);
        }
        let paths = PerSide::new(req.left.clone(), req.right.clone());
        wait_until_reachable(&paths, cancel)?;
        let resolve = |side: Side| {
            self.platform
                .resolve(paths.get(side))
                .map_err(|e| CompareError::Unreachable {
                    side,
                    detail: e.to_string(),
                })
        };
        let sides = PerSide::new(resolve(Side::Left)?, resolve(Side::Right)?);
        if platform::overlaps(&sides.left.location, &sides.right.location) {
            return Err(CompareError::Overlap);
        }
        let excludes = Excludes::new(&req.always_leave_out);
        let (mut left, mut right) = scan_both(&sides, &excludes, progress, cancel)?;
        let tmp_leftovers = PerSide::new(
            std::mem::take(&mut left.tmp_leftovers),
            std::mem::take(&mut right.tmp_leftovers),
        );
        let pair = PairKey::new(&sides.left.location.id(), &sides.right.location.id());
        let state = match req.mode {
            Mode::Mirror => None,
            Mode::Update | Mode::TwoWay => StateStore::new(&self.data_dir)
                .load(&pair)
                .filter(|s| s.usable_by(req.mode)),
        };
        let mut comparison = compare::compare(req.mode, left, right, state.as_ref());
        if req.find_moves {
            pair_moves(&mut comparison, state.as_ref());
        }
        Ok(Compared {
            mode: req.mode,
            sides,
            comparison,
            pair,
            state,
            tmp_leftovers,
            keep_old: req.keep_old,
        })
    }

    /// The Review screen's summary and the guard rails that fire.
    pub fn check(&self, c: &Compared, sel: &Selection) -> (Summary, Vec<Guard>) {
        let summary = summarize(&c.comparison, sel);
        let guards = check_guards(&c.comparison, &summary, self.room(c), c.keep_old);
        (summary, guards)
    }

    /// The room a sync has on each side: what is free, and what the old
    /// versions and the leftovers of a broken-off run take that it deletes
    /// before it starts. Free space the platform can't tell counts as
    /// unlimited.
    pub fn room(&self, c: &Compared) -> PerSide<u64> {
        let now = Local::now();
        let room = |s: Side| {
            let root = &c.sides.get(s).path;
            let leftover = |rel: &RelPath| match self.fs.stat(&rel.to_os(root)) {
                Ok(Some((Kind::File, m))) if Excludes::is_tmp(rel.name()) => m.size,
                _ => 0,
            };
            let goes = match written_sides(c.mode).contains(&s) {
                true => {
                    let leftovers = c.tmp_leftovers.get(s).iter().map(leftover);
                    restore::expired_bytes(root, now) + leftovers.sum::<u64>()
                }
                false => 0,
            };
            self.platform
                .space(root)
                .map_or(u64::MAX, |sp| sp.free.saturating_add(goes))
        };
        PerSide::new(room(Side::Left), room(Side::Right))
    }

    /// Measures both drives with a short test, for [`Measured::seconds`]. It
    /// writes files of its own into the folders that get new files, but only
    /// while they are still the ones compared, and deletes them again.
    pub fn measure(
        &self,
        c: &Compared,
        sel: &Selection,
        stop: &AtomicBool,
    ) -> io::Result<Measured> {
        let sum = summarize(&c.comparison, sel);
        for side in [Side::Left, Side::Right] {
            let folder = c.sides.get(side);
            if self.platform.resolve(&folder.path)?.location.id() != folder.location.id() {
                return Err(io::ErrorKind::NotFound.into());
            }
        }
        let free = |side: Side| {
            let space = self.platform.space(&c.sides.get(side).path);
            space.map_or(0, |s| s.free)
        };
        let free = PerSide::new(free(Side::Left), free(Side::Right));
        speed::measure(c, sel, &sum, free, speed::SHORT, stop)
    }

    /// Runs the sync. First each folder must still resolve to the location
    /// the compare identified, the left one first, before anything is
    /// written: one that can't be found fails the sync with
    /// [`SyncError::FolderGone`], and one that is now somewhere else with
    /// [`SyncError::FolderChanged`]. This does not wait for a NAS to wake, so
    /// call [`wait_until_reachable`] first. Then the guard rails are checked.
    /// Before it starts, each side this mode writes gets its expired restore
    /// run folders and leftover temporary files deleted (best effort: a
    /// failure never stops the sync). The computer is kept awake while it
    /// runs. While it runs, a folder counts as reachable only if it is still
    /// the same one (see [`SameFolders`]), so a drive swapped during a lost
    /// connection or a pause is waited out like a lost connection.
    /// Afterwards the pair state is stored (Update and Two-way only) and the
    /// run log written; `report.log_path` stays `None` if the log can't be
    /// written. Whether old versions are kept is up to `c`, not `opts`, as
    /// that is what the user was shown.
    pub fn sync(
        &self,
        c: &Compared,
        sel: &Selection,
        confirmed: bool,
        opts: &ExecOptions,
        control: &Control,
        sink: &dyn EventSink,
    ) -> Result<RunReport, SyncError> {
        // The plan was made for the folders the compare identified. Another
        // drive given the same letter must not get it.
        for side in [Side::Left, Side::Right] {
            let compared = c.sides.get(side);
            match self.platform.resolve(&compared.path) {
                Err(_) => return Err(SyncError::FolderGone { side }),
                Ok(now) if now.location.id() != compared.location.id() => {
                    return Err(SyncError::FolderChanged { side });
                }
                Ok(_) => {}
            }
        }
        let (_, guards) = self.check(c, sel);
        let (blocking, to_confirm): (Vec<Guard>, Vec<Guard>) =
            guards.into_iter().partition(Guard::is_blocking);
        if !blocking.is_empty() {
            return Err(SyncError::Blocked(blocking));
        }
        if !confirmed && !to_confirm.is_empty() {
            return Err(SyncError::NeedsConfirmation(to_confirm));
        }
        // A sync cancelled before it starts writes nothing, so it cleans up
        // nothing either.
        if !control.is_cancelled() {
            let now = Local::now();
            for &side in written_sides(c.mode) {
                let root = &c.sides.get(side).path;
                let _ = restore::purge_expired(root, now);
                // `c` may not come from `compare`, so each name is checked
                // again: nothing but the engine's own temporary files goes.
                for rel in c.tmp_leftovers.get(side) {
                    if Excludes::is_tmp(rel.name()) {
                        let _ = self.fs.remove_file(&rel.to_os(root));
                    }
                }
            }
        }
        // Not being able to keep the computer awake is no reason not to sync.
        let awake = self.platform.keep_awake(opts.keep_screen_on).ok();
        let plan = Arc::new(c.plan(sel));
        sink.planned(&plan);
        let roots = PerSide::new(c.sides.left.path.clone(), c.sides.right.path.clone());
        let started = Local::now();
        let bins = PerSide::new(
            RestoreBin::new(&roots.left, started),
            RestoreBin::new(&roots.right, started),
        );
        let fs = SameFolders {
            fs: &*self.fs,
            platform: &*self.platform,
            sides: &c.sides,
        };
        let opts = ExecOptions {
            keep_old: c.keep_old,
            ..*opts
        };
        let mut report = exec::execute(&plan, &roots, &fs, &bins, &opts, control, sink);
        drop(awake);
        if c.mode != Mode::Mirror {
            let next = next_state(c.state.as_ref(), &c.comparison, sel, &plan, &report);
            // A state that can't be saved leaves the previous one in place.
            if let Err(e) = StateStore::new(&self.data_dir).save(&c.pair, &next) {
                report.state_error = Some(e.to_string());
            }
        }
        report.log_path = self.save_log(c, &plan, &report).ok();
        Ok(report)
    }

    /// Writes the run log to `data_dir/logs/<started>.log`, numbering the
    /// name when it is taken.
    fn save_log(&self, c: &Compared, plan: &Plan, report: &RunReport) -> io::Result<PathBuf> {
        let dir = self.data_dir.join("logs");
        std::fs::create_dir_all(&dir)?;
        let stamp = run_folder_name(report.started);
        for n in 1..=MAX_LOGS_PER_SECOND {
            let path = if n == 1 {
                dir.join(format!("{stamp}.log"))
            } else {
                dir.join(format!("{stamp} ({n}).log"))
            };
            match write_log(&path, c, plan, report) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                other => return other.map(|()| path),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }
}

/// Whether `folder.path` still resolves to the location the compare saw.
fn still_there(platform: &dyn Platform, folder: &FolderRef) -> bool {
    platform
        .resolve(&folder.path)
        .is_ok_and(|now| now.location.id() == folder.location.id())
}

/// The file system the executor gets during a sync. A sync folder counts as
/// reachable only while it still resolves to the location the compare saw:
/// after a lost connection or a pause, another volume at the same path reads
/// as lost, so the run waits instead of running the plan on it. The executor
/// asks only on its failure and retry paths and when a wait ends, so copies
/// that go well pay nothing for this, and the check never waits for a
/// sleeping NAS. Every other call is passed through unchanged.
struct SameFolders<'a> {
    fs: &'a dyn Fs,
    platform: &'a dyn Platform,
    sides: &'a PerSide<FolderRef>,
}

impl Fs for SameFolders<'_> {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        self.fs.stat(p)
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        hash: bool,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Option<ContentHash>> {
        self.fs.copy_to_tmp(src, tmp, hash, on_bytes)
    }

    fn holds(
        &self,
        copy: &Path,
        hash: &ContentHash,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.fs.holds(copy, hash, go_on)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.fs.rename(from, to)
    }

    fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.fs.replace(from, to)
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.fs.create_dir_all(p)
    }

    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        self.fs.remove_empty_dir(p)
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.fs.remove_file(p)
    }

    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
        self.fs.set_attributes(p, readonly, hidden)
    }

    fn reachable(&self, root: &Path) -> bool {
        self.fs.reachable(root)
            && [&self.sides.left, &self.sides.right]
                .into_iter()
                .filter(|f| f.path == root)
                .all(|f| still_there(self.platform, f))
    }

    fn same_bytes(
        &self,
        original: &Path,
        copy: &Path,
        extent: Extent,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.fs.same_bytes(original, copy, extent, go_on)
    }
}

/// The sides a mode writes into.
pub fn written_sides(mode: Mode) -> &'static [Side] {
    match mode {
        Mode::Mirror | Mode::Update => &[Side::Right],
        Mode::TwoWay => &[Side::Left, Side::Right],
    }
}

/// Waits for both folders to answer, up to [`WAKE_TIMEOUT`], so a NAS can
/// wake. [`Engine::compare`] calls it; call it before [`Engine::sync`] too,
/// which does not wait. The probes run at the same time on detached threads,
/// so a cancel returns at once even while a NAS is still waking. When both
/// fail, the left one is reported.
pub fn wait_until_reachable(
    paths: &PerSide<PathBuf>,
    cancel: &AtomicBool,
) -> Result<(), CompareError> {
    let (tx, rx) = mpsc::channel();
    for side in [Side::Left, Side::Right] {
        let (tx, path) = (tx.clone(), paths.get(side).clone());
        thread::spawn(move || {
            let _ = tx.send((side, platform::probe(&path, WAKE_TIMEOUT)));
        });
    }
    drop(tx);
    let mut answers: PerSide<Option<Reachability>> = PerSide::default();
    while answers.left.is_none() || answers.right.is_none() {
        if cancel.load(Ordering::Relaxed) {
            return Err(CompareError::Cancelled);
        }
        match rx.recv_timeout(CANCEL_TICK) {
            Ok((side, answer)) => *answers.get_mut(side) = Some(answer),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    for side in [Side::Left, Side::Right] {
        let detail = match answers.get(side) {
            Some(Reachability::Reachable) => continue,
            Some(Reachability::Unreachable { detail }) => detail.clone(),
            Some(Reachability::TimedOut) => {
                format!("did not answer within {} seconds", WAKE_TIMEOUT.as_secs())
            }
            None => "the check stopped unexpectedly".to_string(),
        };
        return Err(CompareError::Unreachable { side, detail });
    }
    Ok(())
}

/// Scans both folders at the same time.
fn scan_both(
    sides: &PerSide<FolderRef>,
    excludes: &Excludes,
    progress: &(dyn Fn(ScanProgress) + Sync),
    cancel: &AtomicBool,
) -> Result<(Tree, Tree), CompareError> {
    let (left, right) = thread::scope(|s| {
        let spawn = |side: Side| {
            let root: &Path = &sides.get(side).path;
            s.spawn(move || {
                let report = |entries| progress(ScanProgress { side, entries });
                scan(root, excludes, &report, cancel)
            })
        };
        let (l, r) = (spawn(Side::Left), spawn(Side::Right));
        let join = |h: thread::ScopedJoinHandle<'_, _>| {
            h.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
        };
        (join(l), join(r))
    });
    // An empty folder's scan never looks at `cancel`.
    if cancel.load(Ordering::Relaxed) {
        return Err(CompareError::Cancelled);
    }
    let failed = |side: Side, e: ScanError| match e {
        ScanError::Cancelled => CompareError::Cancelled,
        ScanError::RootUnreachable { detail } => CompareError::Unreachable { side, detail },
    };
    Ok((
        left.map_err(|e| failed(Side::Left, e))?,
        right.map_err(|e| failed(Side::Right, e))?,
    ))
}

/// `label` made safe for a file name: each of `<>:"/\|?*` and each control
/// character becomes `-`, trailing dots and spaces go, and an empty result
/// becomes "other side".
fn file_name_label(label: &str) -> String {
    let safe: String = label
        .chars()
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let safe = safe.trim_end_matches(['.', ' ']);
    if safe.is_empty() {
        "other side".to_string()
    } else {
        safe.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn device_names_become_safe_file_name_labels() {
        assert_eq!(file_name_label("Local Disk (D:)"), "Local Disk (D-)");
        assert_eq!(file_name_label(r#"a<b>c"d/e\f|g?h*i"#), "a-b-c-d-e-f-g-h-i");
        assert_eq!(file_name_label("tab\there\u{7f}"), "tab-here-");
        assert_eq!(file_name_label("NAS. . "), "NAS");
        assert_eq!(file_name_label(" .."), "other side");
        assert_eq!(file_name_label(""), "other side");
        assert_eq!(file_name_label("HOMENAS"), "HOMENAS");
    }
}
