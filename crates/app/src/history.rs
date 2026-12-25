//! Past transfers, saved as `history.json`. The files of each are in its run
//! log; this keeps what the log doesn't: the devices, the size and the time.

use crate::live::fold;
use crate::recent::{SideMemo, short_path};
use crate::settings::{load, write_atomic};
use crate::views::{
    HistorySideView, HistoryView, LogAction, LogFilter, LogPage, LogQuery, LogResult, LogRowView,
    count, counts_view, device_view, end_view, rel_display,
};
use filesync_engine::restore::{RESTORE_DIR, RETENTION_DAYS};
use filesync_engine::{
    DeviceInfo, DeviceKind, DoneCounts, LoggedAction, LoggedOp, LoggedRun, Mode, OpOutcome,
    PerSide, RunEnd, Side, platform::parse_unc,
};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const HISTORY_MAX: usize = 500;

const DAY_MS: i64 = 24 * 60 * 60 * 1000;

/// One side of a past transfer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", untagged)]
pub enum PastSide {
    Known(SideMemo),
    /// From a log of before 0.3.0, which has only the path.
    PathOnly {
        path: PathBuf,
        device: DeviceInfo,
    },
}

impl PastSide {
    fn view(&self) -> HistorySideView {
        match self {
            PastSide::Known(m) => HistorySideView {
                device: device_view(&m.device),
                short_path: short_path(&m.location),
            },
            PastSide::PathOnly { path, device } => HistorySideView {
                device: device_view(device),
                short_path: short_of(path),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PastRun {
    pub id: String,
    pub sides: PerSide<PastSide>,
    pub mode: Mode,
    pub started_ms: i64,
    pub seconds: Option<f64>,
    pub end: RunEnd,
    pub counts: DoneCounts,
    pub bytes_copied: Option<u64>,
    pub checked: u64,
    /// The name of its log in the `logs` folder.
    pub log: Option<String>,
    /// The name of its folder in each side's restore folder.
    pub restore: PerSide<Option<String>>,
    /// It ran by a schedule. Not there in a file from before 0.5.0.
    #[serde(default)]
    pub scheduled: bool,
}

impl PastRun {
    /// Sides with a restore folder that is not yet too old to be there.
    fn restore_sides(&self, now_ms: i64) -> Vec<Side> {
        if now_ms - self.started_ms > RETENTION_DAYS * DAY_MS {
            return Vec::new();
        }
        [Side::Left, Side::Right]
            .into_iter()
            .filter(|s| self.restore.get(*s).is_some())
            .collect()
    }

    fn view(&self, now_ms: i64) -> HistoryView {
        HistoryView {
            id: self.id.clone(),
            left: self.sides.left.view(),
            right: self.sides.right.view(),
            mode: self.mode,
            started_ms: self.started_ms,
            seconds: self.seconds,
            end: end_view(self.end),
            counts: counts_view(&self.counts),
            bytes_copied: self.bytes_copied,
            checked: self.checked,
            scheduled: self.scheduled,
            has_log: self.log.is_some(),
            restore_sides: self.restore_sides(now_ms),
        }
    }

    /// Its folder in the restore folder of the sync folder `root`.
    pub fn restore_dir(&self, side: Side, root: &Path) -> Option<PathBuf> {
        let name = plain_name(self.restore.get(side).as_deref()?)?;
        Some(root.join(RESTORE_DIR).join(name))
    }
}

/// `name` if it can only be something directly in a folder.
fn plain_name(name: &str) -> Option<&str> {
    let bad = name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', ':']);
    (!bad).then_some(name)
}

/// The path without its drive or server.
fn short_of(path: &Path) -> String {
    let text = path.to_string_lossy();
    match parse_unc(path) {
        Some((_, share, rel)) if rel.is_empty() => share,
        Some((_, share, rel)) => format!("{share}\\{}", rel.replace('/', "\\")),
        None => match text.split_once(':') {
            Some((_, rest)) => rest.trim_start_matches('\\').to_string(),
            None => text.into_owned(),
        },
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    /// Newest first.
    runs: Vec<PastRun>,
}

pub struct HistoryStore {
    path: PathBuf,
    logs: PathBuf,
    runs: Vec<PastRun>,
    no_save: Option<String>,
    /// There was no file: earlier logs are still to be looked at.
    first_start: bool,
    /// The log looked at last.
    opened: Option<(String, Arc<Vec<LogRowView>>)>,
}

impl HistoryStore {
    /// Reads `history.json`. A missing or damaged file starts from the logs.
    /// One that can't be read starts empty, and nothing is saved over it.
    pub fn open(data_dir: &Path) -> HistoryStore {
        let path = data_dir.join("history.json");
        let loaded = load::<File>(&path);
        HistoryStore {
            path,
            logs: data_dir.join("logs"),
            first_start: loaded.data.is_none() && loaded.no_save.is_none(),
            runs: loaded.data.map(|f| f.runs).unwrap_or_default(),
            no_save: loaded.no_save,
            opened: None,
        }
    }

    /// Takes over the logs there are, once. `known` are the folders in
    /// Recent, whose devices have names.
    pub fn take_over_logs(&mut self, known: &[SideMemo]) {
        if !std::mem::take(&mut self.first_start) {
            return;
        }
        let mut names: Vec<String> = std::fs::read_dir(&self.logs)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|f| f.file_name().into_string().ok())
            .filter(|n| n.ends_with(".log"))
            .collect();
        // They are named by their time.
        names.sort_unstable_by(|a, b| b.cmp(a));
        names.truncate(HISTORY_MAX);
        let mut runs: Vec<PastRun> = names
            .into_iter()
            .filter_map(|name| {
                let log = LoggedRun::read(&self.logs.join(&name)).ok()?;
                from_log(name, &log, known)
            })
            .collect();
        runs.sort_by_key(|r| std::cmp::Reverse(r.started_ms));
        self.runs = runs;
        // If it can't be saved, the next start does this again.
        let _ = self.save(&self.runs);
    }

    /// Newest first.
    pub fn views(&self, now_ms: i64) -> Vec<HistoryView> {
        self.runs.iter().map(|r| r.view(now_ms)).collect()
    }

    /// Newest first.
    pub fn runs(&self) -> &[PastRun] {
        &self.runs
    }

    pub fn find(&self, id: &str) -> Option<&PastRun> {
        self.runs.iter().find(|r| r.id == id)
    }

    /// Adds a run at the front, under an id of its own. When it can't be
    /// saved it is still there until FastFileSync closes.
    pub fn add(&mut self, mut run: PastRun) -> io::Result<()> {
        let id = run.started_ms.to_string();
        run.id = (1..)
            .map(|n| {
                if n == 1 {
                    id.clone()
                } else {
                    format!("{id}-{n}")
                }
            })
            .find(|id| self.find(id).is_none())
            .expect("there is always a free number");
        self.runs.insert(0, run);
        self.runs.truncate(HISTORY_MAX);
        self.save(&self.runs)
    }

    fn save(&self, runs: &[PastRun]) -> io::Result<()> {
        if let Some(why) = &self.no_save {
            return Err(io::Error::other(why.clone()));
        }
        let file = File {
            version: 1,
            runs: runs.to_vec(),
        };
        let bytes = serde_json::to_vec(&file).map_err(io::Error::other)?;
        write_atomic(&self.path, &bytes)
    }

    /// Where the log of `id` is. `None` when it has none.
    pub fn log_path(&self, id: &str) -> Option<PathBuf> {
        let name = plain_name(self.find(id)?.log.as_deref()?)?;
        Some(self.logs.join(name))
    }

    /// The rows of the log of `id`, if they were the last ones asked for.
    pub fn opened(&self, id: &str) -> Option<Arc<Vec<LogRowView>>> {
        let (opened, rows) = self.opened.as_ref()?;
        (opened == id).then(|| Arc::clone(rows))
    }

    pub fn keep_opened(&mut self, id: &str, rows: &Arc<Vec<LogRowView>>) {
        self.opened = Some((id.to_string(), Arc::clone(rows)));
    }
}

fn from_log(name: String, log: &LoggedRun, known: &[SideMemo]) -> Option<PastRun> {
    let side = |path: &Path| {
        let same = |m: &&SideMemo| {
            m.path.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase()
        };
        match known.iter().find(same) {
            Some(memo) => PastSide::Known(memo.clone()),
            None => PastSide::PathOnly {
                path: path.to_path_buf(),
                device: device_of(path),
            },
        }
    };
    Some(PastRun {
        id: name.clone(),
        sides: PerSide::new(side(&log.left), side(&log.right)),
        mode: log.mode?,
        started_ms: log.started?.timestamp_millis(),
        seconds: None,
        // A log that stops short is of a run that did.
        end: log.end.unwrap_or(RunEnd::Cancelled),
        counts: counts_of(&log.ops),
        bytes_copied: None,
        checked: 0,
        log: Some(name),
        restore: PerSide::new(None, None),
        scheduled: false,
    })
}

/// What a path tells about its device.
fn device_of(path: &Path) -> DeviceInfo {
    if let Some((server, _, _)) = parse_unc(path) {
        return DeviceInfo {
            kind: DeviceKind::Network,
            name: server.to_uppercase(),
        };
    }
    let letter = path.to_string_lossy().chars().next().unwrap_or('?');
    DeviceInfo {
        kind: DeviceKind::Internal,
        name: format!("Drive {}:", letter.to_ascii_uppercase()),
    }
}

fn counts_of(ops: &[LoggedOp]) -> DoneCounts {
    let mut c = DoneCounts::default();
    for op in ops {
        c.skipped += u64::from(op.outcome.is_problem());
        if op.outcome != OpOutcome::Done {
            continue;
        }
        match op.action {
            LoggedAction::Copy => c.copied += 1,
            LoggedAction::Replace => c.replaced += 1,
            LoggedAction::Move => c.moved += 1,
            LoggedAction::Remove => c.removed += 1,
            LoggedAction::RemoveFolder => c.removed_folders += 1,
            LoggedAction::Rename => c.renamed += 1,
            LoggedAction::CreateFolder => c.created_folders += 1,
        }
    }
    c
}

/// The rows of a log as the interface shows them.
pub fn log_rows(log: &LoggedRun) -> Vec<LogRowView> {
    log.ops
        .iter()
        .map(|op| LogRowView {
            path: rel_display(&op.path),
            moved_from: op.moved_from.as_ref().map(rel_display),
            action: match op.action {
                LoggedAction::Copy => LogAction::Copy,
                LoggedAction::Replace => LogAction::Replace,
                LoggedAction::Move => LogAction::Move,
                LoggedAction::Remove => LogAction::Remove,
                LoggedAction::RemoveFolder => LogAction::RemoveFolder,
                LoggedAction::CreateFolder => LogAction::CreateFolder,
                LoggedAction::Rename => LogAction::Rename,
            },
            to: op.on,
            size: op.size,
            result: match &op.outcome {
                OpOutcome::Done => LogResult::Done,
                OpOutcome::NotRun => LogResult::NotDone,
                OpOutcome::Skipped { .. } if !op.outcome.is_problem() => LogResult::Kept,
                OpOutcome::Skipped { kind, detail } => LogResult::Skipped {
                    kind: *kind,
                    detail: detail.clone(),
                },
            },
        })
        .collect()
}

/// The page of `rows` that `q` asks for.
pub fn log_page(rows: &[LogRowView], q: &LogQuery) -> LogPage {
    let needle = fold(&q.search);
    let has = |path: &str| fold(path).contains(&needle);
    let is_problem = |r: &LogRowView| matches!(r.result, LogResult::Skipped { .. });
    let not_done = |r: &LogRowView| r.result == LogResult::NotDone;
    let found: Vec<&LogRowView> = rows
        .iter()
        .filter(|r| match q.filter {
            LogFilter::All => true,
            LogFilter::Problems => is_problem(r),
            LogFilter::NotDone => not_done(r),
        })
        .filter(|r| needle.is_empty() || has(&r.path) || r.moved_from.as_deref().is_some_and(has))
        .collect();
    let limit = q.limit as usize;
    let offset = q
        .offset
        .map_or(found.len().saturating_sub(limit), |n| n as usize);
    LogPage {
        offset: count(offset),
        rows: found
            .iter()
            .skip(offset)
            .take(limit)
            .map(|r| (*r).clone())
            .collect(),
        total: count(found.len()),
        problems: count(rows.iter().filter(|r| is_problem(r)).count()),
        not_done: count(rows.iter().filter(|r| not_done(r)).count()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use filesync_engine::Location;

    fn memo(name: &str, path: &str) -> SideMemo {
        SideMemo {
            location: Location::Volume {
                serial: 7,
                rel: "Photos".into(),
            },
            path: path.into(),
            device: DeviceInfo {
                kind: DeviceKind::External,
                name: name.into(),
            },
        }
    }

    fn run(started_ms: i64) -> PastRun {
        PastRun {
            id: String::new(),
            sides: PerSide::new(
                PastSide::Known(memo("This PC", "C:\\Photos")),
                PastSide::Known(memo("Samsung T7", "E:\\Photos")),
            ),
            mode: Mode::Mirror,
            started_ms,
            seconds: Some(12.5),
            end: RunEnd::DiskFull { side: Side::Right },
            counts: DoneCounts {
                copied: 3,
                ..DoneCounts::default()
            },
            bytes_copied: Some(99),
            checked: 3,
            log: Some("a.log".into()),
            restore: PerSide::new(None, Some("2026-12-25 10.00.00".into())),
            scheduled: false,
        }
    }

    const LOG: &str = "From: C:\\Photos\nTo: \\\\nas\\media\\Pics\nMode: Update\n\
        Started: 2026-12-20 18:04:05\nremove R old.txt\tdone\nmkdir R New\tdone\n\
        copy L->R New/a.txt\tdone\ncopy L->R New/b.txt (replace)\tskipped: InUse (busy)\n\
        copy L->R c.txt\tnot run\nResult: Cancelled\n";

    #[test]
    fn runs_survive_a_restart_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = HistoryStore::open(dir.path());
        h.add(run(1000)).unwrap();
        h.add(run(2000)).unwrap();
        h.add(run(2000)).unwrap();
        let h = HistoryStore::open(dir.path());
        let views = h.views(2000);
        let ids: Vec<&str> = views.iter().map(|v| v.id.as_str()).collect();
        assert_eq!(ids, ["2000-2", "2000", "1000"]);
        assert_eq!(h.runs[1].sides, run(0).sides);
        assert_eq!(views[0].right.device.name, "Samsung T7");
        assert_eq!(views[0].right.short_path, "Photos");
        assert_eq!(views[0].restore_sides, [Side::Right]);
        // After 30 days the restore folder is gone.
        assert!(h.views(2000 + 31 * DAY_MS)[0].restore_sides.is_empty());
    }

    #[test]
    fn it_keeps_the_last_500() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = HistoryStore::open(dir.path());
        h.runs = (0..HISTORY_MAX as i64).rev().map(run).collect();
        h.add(run(9999)).unwrap();
        let h = HistoryStore::open(dir.path());
        assert_eq!(h.runs.len(), HISTORY_MAX);
        assert_eq!((h.runs[0].started_ms, h.runs[499].started_ms), (9999, 1));
    }

    #[test]
    fn the_first_start_takes_over_earlier_logs_once() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        std::fs::create_dir(&logs).unwrap();
        std::fs::write(logs.join("2026-12-20 18.04.05.log"), LOG).unwrap();
        std::fs::write(logs.join("2026-12-21 18.04.05.log"), "no log").unwrap();
        std::fs::write(logs.join("notes.txt"), LOG).unwrap();
        let mut h = HistoryStore::open(dir.path());
        h.take_over_logs(&[memo("Work laptop", "c:\\photos")]);
        for h in [h, HistoryStore::open(dir.path())] {
            let views = h.views(0);
            assert_eq!(views.len(), 1);
            let v = &views[0];
            assert_eq!(v.left.device.name, "Work laptop");
            assert_eq!(
                (v.right.device.name.as_str(), v.right.device.kind),
                ("NAS", DeviceKind::Network)
            );
            assert_eq!(v.right.short_path, "media\\Pics");
            assert_eq!(
                (v.mode, v.seconds, v.bytes_copied),
                (Mode::Update, None, None)
            );
            assert_eq!(
                (v.counts.copied, v.counts.removed, v.counts.skipped),
                (1, 1, 1)
            );
            assert!(v.has_log && v.restore_sides.is_empty());
            assert!(h.log_path(&v.id).unwrap().is_file());
        }
        // A later log is not taken twice.
        let mut h = HistoryStore::open(dir.path());
        std::fs::write(logs.join("2026-12-22 18.04.05.log"), LOG).unwrap();
        h.take_over_logs(&[]);
        assert_eq!(h.views(0).len(), 1);
    }

    #[test]
    fn a_run_that_cannot_be_saved_is_there_until_the_end() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = HistoryStore::open(dir.path());
        std::fs::create_dir(dir.path().join("history.json")).unwrap();
        assert!(h.add(run(1)).is_err());
        assert_eq!(h.views(0).len(), 1);
    }

    #[test]
    fn names_from_the_file_stay_in_their_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = HistoryStore::open(dir.path());
        for bad in ["..", "..\\recent.json", "a/b", "C:x", ""] {
            let mut r = run(1);
            r.log = Some(bad.into());
            r.restore.right = Some(bad.into());
            assert_eq!(r.restore_dir(Side::Right, Path::new("E:\\")), None);
            h.add(r).unwrap();
            let id = h.runs[0].id.clone();
            assert_eq!(h.log_path(&id), None, "{bad:?}");
        }
        assert_eq!(
            run(1).restore_dir(Side::Right, Path::new("E:\\Photos")),
            Some("E:\\Photos\\.filesync-restore\\2026-12-25 10.00.00".into())
        );
    }

    #[test]
    fn a_log_can_be_searched_and_filtered() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.log");
        std::fs::write(&file, LOG).unwrap();
        let rows = log_rows(&LoggedRun::read(&file).unwrap());
        let page = |search: &str, filter, offset, limit| {
            let q = LogQuery {
                search: search.into(),
                filter,
                offset,
                limit,
            };
            let p = log_page(&rows, &q);
            assert_eq!((p.problems, p.not_done), (1, 1));
            let paths: Vec<String> = p.rows.into_iter().map(|r| r.path).collect();
            (p.offset, paths.join(" "), p.total)
        };
        let all = "old.txt New New\\a.txt New\\b.txt c.txt";
        assert_eq!(page("", LogFilter::All, Some(0), 9), (0, all.into(), 5));
        assert_eq!(
            page("", LogFilter::All, None, 2),
            (3, "New\\b.txt c.txt".into(), 5)
        );
        assert_eq!(
            page("NEW\\", LogFilter::All, Some(0), 1),
            (0, "New\\a.txt".into(), 2)
        );
        assert_eq!(
            page("", LogFilter::Problems, Some(0), 9),
            (0, "New\\b.txt".into(), 1)
        );
        assert_eq!(
            page("", LogFilter::NotDone, Some(0), 9),
            (0, "c.txt".into(), 1)
        );
    }

    #[test]
    fn paths_without_their_device() {
        assert_eq!(short_of(Path::new("D:\\")), "");
        assert_eq!(short_of(Path::new("D:\\a\\b")), "a\\b");
        assert_eq!(short_of(Path::new("\\\\nas\\media")), "media");
    }
}
