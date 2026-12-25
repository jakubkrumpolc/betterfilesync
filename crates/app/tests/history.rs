//! What 0.3.0 added to `AppCore`: past transfers, moves, checked copies, and
//! making a drive safe to unplug. No real drive is ever ejected here.

use filesync_app::core::AppCore;
use filesync_app::settings::Choices;
use filesync_app::views::{
    AppError, CompareOutcome, CompareView, EjectOutcome, LogAction, LogFilter, LogPage, LogQuery,
    ReportView, RunEndView, SyncOutcome, TransferOptions,
};
use filesync_engine::fs::RealFs;
use filesync_engine::platform::{self, AwakeGuard, Device, Space};
use filesync_engine::{
    DeviceInfo, DeviceKind, EjectError, FolderRef, Location, Mode, Platform, Side,
};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// The real platform, except that the right folder is on an external drive
/// whose number and answer to ejecting the test sets.
struct WithDrive {
    real: Arc<dyn Platform>,
    drive: Mutex<Drive>,
}

struct Drive {
    root: PathBuf,
    serial: u64,
    answers: Vec<Result<(), EjectError>>,
    asked: Vec<PathBuf>,
}

impl Platform for WithDrive {
    fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
        let mut folder = self.real.resolve(path)?;
        let drive = self.drive.lock().unwrap();
        if path.starts_with(&drive.root) {
            folder.device = DeviceInfo {
                kind: DeviceKind::External,
                name: "Samsung T7".into(),
            };
            if let Location::Volume { serial, .. } = &mut folder.location {
                *serial = drive.serial.try_into().unwrap();
            }
        }
        Ok(folder)
    }
    fn locate(&self, loc: &Location) -> Option<PathBuf> {
        let drive = self.drive.lock().unwrap();
        match loc {
            Location::Volume { serial, .. } if u64::from(*serial) == drive.serial => {
                Some(drive.root.clone())
            }
            _ => self.real.locate(loc),
        }
    }
    fn space(&self, path: &Path) -> io::Result<Space> {
        self.real.space(path)
    }
    fn devices(&self) -> Vec<Device> {
        self.real.devices()
    }
    fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard> {
        self.real.keep_awake(screen)
    }
    fn eject(&self, path: &Path) -> Result<(), EjectError> {
        let mut drive = self.drive.lock().unwrap();
        drive.asked.push(path.to_path_buf());
        drive.answers.remove(0)
    }
}

struct Env {
    tmp: TempDir,
    left: PathBuf,
    right: PathBuf,
    platform: Arc<WithDrive>,
    core: Arc<AppCore>,
}

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (left, right) = (tmp.path().join("left"), tmp.path().join("right"));
        for dir in [&left, &right, &tmp.path().join("data")] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let platform = Arc::new(WithDrive {
            real: platform::current(),
            drive: Mutex::new(Drive {
                root: right.clone(),
                serial: 0x5AFE,
                answers: vec![],
                asked: vec![],
            }),
        });
        let core = core_in(tmp.path(), &platform);
        Env {
            tmp,
            left,
            right,
            platform,
            core,
        }
    }

    /// As after closing FastFileSync and opening it again.
    fn restart(&mut self) {
        self.core = core_in(self.tmp.path(), &self.platform);
    }

    fn choose(&self, change: impl FnOnce(&mut Choices)) {
        self.core.settings.lock().unwrap().choose(change).unwrap();
    }

    fn compare(&self, mode: Mode) -> CompareView {
        self.compare_with(mode, TransferOptions::default())
    }

    fn compare_with(&self, mode: Mode, options: TransferOptions) -> CompareView {
        let (left, right) = (s(&self.left), s(&self.right));
        match self
            .core
            .compare(left, right, mode, options, &|_| {})
            .unwrap()
        {
            CompareOutcome::Compared { view } => view,
            other => panic!("expected a finished compare, got {other:?}"),
        }
    }

    fn sync(&self, mode: Mode) -> ReportView {
        self.sync_with(mode, TransferOptions::default())
    }

    fn sync_with(&self, mode: Mode, options: TransferOptions) -> ReportView {
        self.compare_with(mode, options);
        match self.core.sync(true, Box::new(|_| {})).unwrap() {
            SyncOutcome::Done { report } => report,
            other => panic!("expected Done, got {other:?}"),
        }
    }

    fn log(&self, id: &str, search: &str) -> LogPage {
        let q = LogQuery {
            search: search.into(),
            filter: LogFilter::All,
            offset: Some(0),
            limit: 100,
        };
        self.core.history_log(id, &q).unwrap()
    }
}

fn core_in(dir: &Path, platform: &Arc<WithDrive>) -> Arc<AppCore> {
    let platform: Arc<dyn Platform> = Arc::clone(platform) as _;
    Arc::new(AppCore::new(dir.join("data"), platform, Arc::new(RealFs)))
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

#[test]
fn a_transfer_is_in_the_history_with_its_files() {
    let mut env = Env::new();
    write(&env.left, "a.txt", b"new and longer");
    write(&env.left, "docs/b.txt", b"b");
    write(&env.right, "a.txt", b"old");
    let report = env.sync(Mode::Mirror);
    env.restart();
    let past = env.core.history();
    assert_eq!(past.len(), 1);
    let run = &past[0];
    assert_eq!(run.right.device.name, "Samsung T7");
    assert_eq!((run.mode, &run.end), (Mode::Mirror, &RunEndView::Completed));
    assert_eq!(run.counts, report.counts);
    assert_eq!(run.bytes_copied, Some(report.bytes_copied));
    assert!(run.seconds.is_some());
    assert_eq!(run.restore_sides, [Side::Right]);

    let page = env.log(&run.id, "");
    let all: Vec<(&str, LogAction, Option<u64>)> = page
        .rows
        .iter()
        .map(|r| (r.path.as_str(), r.action, r.size))
        .collect();
    assert!(
        all.contains(&("a.txt", LogAction::Replace, Some(14))),
        "{all:?}"
    );
    assert!(
        all.contains(&("docs\\b.txt", LogAction::Copy, Some(1))),
        "{all:?}"
    );
    assert_eq!(env.log(&run.id, "DOCS\\B").total, 1);
    assert_eq!(
        env.core.history_log(
            "nothing",
            &LogQuery {
                search: String::new(),
                filter: LogFilter::All,
                offset: None,
                limit: 5,
            }
        ),
        Err(AppError::NotApplicable)
    );

    // The old file is where the button leads, also under a new letter.
    let kept = env.core.history_restore_dir(&run.id, Side::Right).unwrap();
    assert_eq!(std::fs::read(kept.unwrap().join("a.txt")).unwrap(), b"old");
    assert_eq!(env.core.history_restore_dir(&run.id, Side::Left), Ok(None));
    let folders = env.core.history_folders(&run.id).unwrap();
    assert_eq!(folders.right.as_deref(), Some(s(&env.right)));

    // With another drive in its place there is nothing to open.
    env.platform.drive.lock().unwrap().serial = 7;
    assert_eq!(env.core.history_folders(&run.id).unwrap().right, None);
    assert_eq!(env.core.history_restore_dir(&run.id, Side::Right), Ok(None));
}

#[test]
fn moves_are_found_unless_switched_off() {
    let env = Env::new();
    write(&env.left, "New/a.jpg", b"the same picture");
    write(&env.right, "Old/a.jpg", b"the same picture");
    let copy_time = |from: &Path, to: &Path| {
        let time = std::fs::metadata(from).unwrap().modified().unwrap();
        let file = std::fs::File::options().write(true).open(to).unwrap();
        file.set_modified(time).unwrap();
    };
    copy_time(&env.left.join("New/a.jpg"), &env.right.join("Old/a.jpg"));

    env.choose(|c| c.find_moves = false);
    let totals = env.compare(Mode::Mirror).review.totals;
    assert_eq!((totals.moved.files, totals.new.files), (0, 1));

    env.choose(|c| c.find_moves = true);
    let totals = env.compare(Mode::Mirror).review.totals;
    assert_eq!((totals.moved.files, totals.new.files), (1, 0));
    let report = env.sync(Mode::Mirror);
    assert_eq!((report.counts.moved, report.counts.copied), (1, 0));
    assert!(env.right.join("New/a.jpg").is_file() && !env.right.join("Old").exists());
    let id = &env.core.history()[0].id;
    let page = env.log(id, "old\\");
    let moved = page
        .rows
        .iter()
        .find(|r| r.action == LogAction::Move)
        .unwrap();
    assert_eq!(moved.moved_from.as_deref(), Some("Old\\a.jpg"));
}

#[test]
fn copies_are_checked_only_when_asked() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    assert_eq!(env.sync(Mode::Mirror).checked, 0);
    let options = TransferOptions {
        check_copies: true,
        ..TransferOptions::default()
    };
    write(&env.left, "b.txt", b"b");
    assert_eq!(env.sync_with(Mode::Mirror, options).checked, 1);
    assert_eq!(env.core.history()[0].checked, 1);
}

#[test]
fn old_versions_are_kept_unless_told_otherwise() {
    let env = Env::new();
    let options = TransferOptions {
        keep_old: false,
        check_copies: true,
    };
    let old = |view: &CompareView| (view.review.old.right.files, view.review.need_bytes.right);
    for (content, options) in [("v1", None), ("second", None), ("3rd", Some(options))] {
        write(&env.left, "a.txt", content.as_bytes());
        let options = options.unwrap_or_default();
        let view = env.compare_with(Mode::Mirror, options);
        assert_eq!(view.options, options);
        assert_eq!(
            old(&view),
            (u64::from(content != "v1"), content.len() as u64)
        );
        let kept = !env
            .sync_with(Mode::Mirror, options)
            .restore_sides
            .is_empty();
        assert_eq!(kept, content == "second");
        // The pair's next compare can start the same way.
        let recent = env.core.recent.lock().unwrap().views(&*env.platform);
        assert_eq!(recent[0].options, Some(options));
    }
}

#[test]
fn a_drive_is_made_safe_to_unplug() {
    let env = Env::new();
    assert_eq!(env.core.eject(Side::Right), Err(AppError::NoSession));
    write(&env.left, "a.txt", b"a");
    let report = env.sync(Mode::Mirror);
    assert_eq!(report.external_sides, [Side::Right]);
    env.platform.drive.lock().unwrap().answers = vec![
        Err(EjectError::InUse),
        Err(EjectError::Other("why".into())),
        Ok(()),
    ];
    let got: Vec<EjectOutcome> = (0..3)
        .map(|_| env.core.eject(Side::Right).unwrap())
        .collect();
    let failed = EjectOutcome::Failed {
        detail: "why".into(),
    };
    assert_eq!(got, [EjectOutcome::InUse, failed, EjectOutcome::Removed]);
    let asked = env.platform.drive.lock().unwrap().asked.clone();
    assert_eq!(asked, vec![env.right.clone(); 3]);
}

/// The wrong drive must never be asked to go: not this computer's own, and
/// not one that took the letter since the compare.
#[test]
fn only_the_drive_that_was_compared_is_ejected() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    env.sync(Mode::Mirror);
    assert_eq!(env.core.eject(Side::Left), Ok(EjectOutcome::NotRemovable));
    env.platform.drive.lock().unwrap().serial = 7;
    assert_eq!(env.core.eject(Side::Right), Ok(EjectOutcome::Gone));
    assert!(env.platform.drive.lock().unwrap().asked.is_empty());
}

#[test]
fn a_drive_is_not_ejected_during_a_sync() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    env.compare(Mode::Mirror);
    let got = Arc::new(Mutex::new(None));
    let (core, seen) = (Arc::clone(&env.core), Arc::clone(&got));
    env.core
        .sync(
            true,
            Box::new(move |_| {
                seen.lock().unwrap().get_or_insert(core.eject(Side::Right));
            }),
        )
        .unwrap();
    assert_eq!(*got.lock().unwrap(), Some(Err(AppError::Busy)));
}

#[test]
fn a_recent_list_that_cannot_be_saved_says_so() {
    let env = Env::new();
    write(&env.left, "docs/a.txt", b"a");
    let file = env.tmp.path().join("data/recent.json");
    std::fs::create_dir(&file).unwrap();
    assert!(env.compare(Mode::Mirror).recent_problem.is_some());
    let left_out = |on| env.core.set_left_out("docs", on, &[]).unwrap();
    assert!(left_out(true).recent_problem.is_some());
    std::fs::remove_dir(&file).unwrap();
    assert_eq!(left_out(false).recent_problem, None);
    assert_eq!(env.compare(Mode::Mirror).recent_problem, None);
}
