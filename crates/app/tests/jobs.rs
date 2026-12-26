//! The drives, the time estimate, the queue and the schedules of `AppCore`,
//! over real temporary folders. No test touches this computer's Task
//! Scheduler.

use chrono::NaiveDateTime;
use filesync_app::core::AppCore;
use filesync_app::tasks::Tasks;
use filesync_app::views::{
    AppError, CompareOutcome, CompareView, GuardView, HealthView, NotRun, QueueOutcome, QueueView,
    ScheduleError, ScheduleResult, ScheduleStart, ScheduleView, ScheduledEnd, SettingsProblem,
    SpeedTestOutcome, SyncOutcome, TransferOptions, When,
};
use filesync_engine::fs::RealFs;
use filesync_engine::platform::{self, AwakeGuard, Device, Space};
use filesync_engine::{
    DeviceInfo, DeviceKind, DriveHealth, EjectError, FolderRef, HealthLevel, Location, Mode,
    Platform, Side,
};
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// This computer, but with as much free space as `free`, one drive at
/// `drive`, and folders that `gone` can take away.
struct Fake {
    real: Arc<dyn Platform>,
    free: AtomicU64,
    drive: Mutex<Option<PathBuf>>,
    gone: AtomicBool,
    /// Runs when a folder is looked for, once.
    on_locate: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Platform for Fake {
    fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
        self.real.resolve(path)
    }
    fn locate(&self, loc: &Location) -> Option<PathBuf> {
        let hook = self.on_locate.lock().unwrap().take();
        if let Some(hook) = hook {
            hook();
        }
        match self.gone.load(Ordering::Relaxed) {
            true => None,
            false => self.real.locate(loc),
        }
    }
    fn space(&self, _: &Path) -> io::Result<Space> {
        let free = self.free.load(Ordering::Relaxed);
        Ok(Space { free, total: free })
    }
    fn devices(&self) -> Vec<Device> {
        let device = |root: &PathBuf| Device {
            info: DeviceInfo {
                kind: DeviceKind::External,
                name: "Samsung T7".into(),
            },
            root: root.clone(),
            space: None,
        };
        self.drive.lock().unwrap().iter().map(device).collect()
    }
    fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard> {
        self.real.keep_awake(screen)
    }
    fn eject(&self, _: &Path) -> Result<(), EjectError> {
        Err(EjectError::NotRemovable)
    }
    fn health(&self, _: &Path) -> Option<DriveHealth> {
        let drive = self.drive.lock().unwrap();
        drive.as_ref().map(|_| DriveHealth {
            model: Some("Samsung T7".into()),
            level: HealthLevel::Healthy,
            celsius: Some(31),
            used_percent: Some(1),
            spare_percent: None,
            bytes_written: None,
            hours_on: None,
            media_errors: None,
        })
    }
}

/// Remembers what the system was told, and can refuse it.
#[derive(Default)]
struct FakeTasks {
    set: Mutex<BTreeMap<String, When>>,
    refuse: AtomicBool,
}

impl FakeTasks {
    fn all(&self) -> Vec<When> {
        self.set.lock().unwrap().values().cloned().collect()
    }
}

impl Tasks for FakeTasks {
    fn set(&self, id: &str, when: &When, _: NaiveDateTime) -> io::Result<()> {
        if self.refuse.load(Ordering::Relaxed) {
            return Err(io::Error::other("no"));
        }
        self.set.lock().unwrap().insert(id.into(), when.clone());
        Ok(())
    }
    fn remove(&self, id: &str) -> io::Result<()> {
        self.set.lock().unwrap().remove(id);
        Ok(())
    }
    fn is_set(&self, id: &str) -> io::Result<bool> {
        Ok(self.set.lock().unwrap().contains_key(id))
    }
}

struct Env {
    tmp: TempDir,
    platform: Arc<Fake>,
    tasks: Arc<FakeTasks>,
    core: AppCore,
}

const KEEP: TransferOptions = TransferOptions {
    keep_old: true,
    check_copies: false,
};

const GB: u64 = 1_000_000_000;

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let platform = Arc::new(Fake {
            real: platform::current(),
            free: AtomicU64::new(100 * GB),
            drive: Mutex::default(),
            gone: AtomicBool::new(false),
            on_locate: Mutex::default(),
        });
        let tasks = Arc::new(FakeTasks::default());
        let core = Env::core(&tmp, &platform, &tasks);
        Env {
            tmp,
            platform,
            tasks,
            core,
        }
    }

    fn core(tmp: &TempDir, platform: &Arc<Fake>, tasks: &Arc<FakeTasks>) -> AppCore {
        let data = tmp.path().join("data");
        std::fs::create_dir_all(&data).unwrap();
        let platform: Arc<dyn Platform> = Arc::clone(platform) as _;
        AppCore::new(data, platform, Arc::new(RealFs)).with_tasks(Arc::clone(tasks) as _)
    }

    /// As if the app was closed and opened again.
    fn restart(&mut self) {
        self.core = Env::core(&self.tmp, &self.platform, &self.tasks);
    }

    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.tmp.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        let path = self.tmp.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }

    fn has(&self, name: &str) -> bool {
        self.tmp.path().join(name).exists()
    }

    fn compare(&self, left: &str, right: &str, mode: Mode) -> CompareView {
        let (left, right) = (self.dir(left), self.dir(right));
        let out = self
            .core
            .compare(s(&left), s(&right), mode, KEEP, &|_| {})
            .unwrap();
        match out {
            CompareOutcome::Compared { view } => view,
            other => panic!("expected a finished compare, got {other:?}"),
        }
    }

    fn add(&self) -> Vec<QueueView> {
        match self.core.queue_add(false).unwrap() {
            QueueOutcome::Added { queue } => queue,
            other => panic!("expected it in the queue, got {other:?}"),
        }
    }

    fn sync(&self) -> SyncOutcome {
        self.core.sync(false, Box::new(|_| {})).unwrap()
    }

    fn schedule(&self, left: &str, right: &str, mode: Mode) -> ScheduleView {
        let (left, right) = (self.dir(left), self.dir(right));
        let result = self
            .core
            .schedule_add(s(&left), s(&right), mode, false, daily());
        saved(result).pop().unwrap()
    }

    fn start(&self, id: &str) -> ScheduleStart {
        self.core.schedule_start(id, &|_| {}).unwrap()
    }

    fn ended(&self, id: &str) -> ScheduledEnd {
        match self.start(id) {
            ScheduleStart::Ended { end } => end,
            ScheduleStart::Ready { .. } => panic!("it would sync"),
        }
    }

    fn last(&self, id: &str) -> (ScheduledEnd, bool) {
        let all = self.core.schedules();
        let last = all.into_iter().find(|s| s.id == id).unwrap().last.unwrap();
        (last.end, last.seen)
    }
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn daily() -> When {
    When {
        days: (0..7).collect(),
        hour: 18,
        minute: 0,
    }
}

fn saved(result: ScheduleResult) -> Vec<ScheduleView> {
    match result {
        ScheduleResult::Saved { list } => list,
        ScheduleResult::Rejected { error } => panic!("not saved: {error:?}"),
    }
}

fn rejected(result: ScheduleResult) -> ScheduleError {
    match result {
        ScheduleResult::Rejected { error } => error,
        ScheduleResult::Saved { .. } => panic!("it was saved"),
    }
}

fn is_done(out: &SyncOutcome) -> bool {
    matches!(out, SyncOutcome::Done { .. })
}

// Drives.

#[test]
fn a_drive_tells_how_it_is() {
    let env = Env::new();
    assert_eq!(env.core.drive_health("X:\\"), None);
    *env.platform.drive.lock().unwrap() = Some(env.dir("drive"));
    let health = env.core.drive_health(s(&env.dir("drive"))).unwrap();
    assert!(matches!(
        health,
        HealthView {
            level: HealthLevel::Healthy,
            celsius: Some(31),
            ..
        }
    ));
}

#[test]
fn a_speed_test_leaves_nothing_behind() {
    let env = Env::new();
    let drive = env.dir("drive");
    *env.platform.drive.lock().unwrap() = Some(drive.clone());
    // Only a tenth of the free space is used, so this keeps the test short.
    env.platform.free.store(200_000_000, Ordering::Relaxed);
    let out = env.core.test_speed(s(&drive)).unwrap();
    match out {
        SpeedTestOutcome::Done {
            write,
            read,
            small_files,
        } => assert!(write > 0.0 && read > 0.0 && small_files > 0.0),
        other => panic!("expected speeds, got {other:?}"),
    }
    assert_eq!(std::fs::read_dir(&drive).unwrap().count(), 0);
}

#[test]
fn only_a_drive_in_the_list_is_tested() {
    let env = Env::new();
    let other = env.dir("not a drive");
    let out = env.core.test_speed(s(&other)).unwrap();
    assert_eq!(out, SpeedTestOutcome::Gone);
    let drive = env.dir("drive");
    *env.platform.drive.lock().unwrap() = Some(drive.clone());
    env.platform.free.store(1_000, Ordering::Relaxed);
    let out = env.core.test_speed(s(&drive)).unwrap();
    assert_eq!(out, SpeedTestOutcome::NoRoom);
}

// The time estimate.

/// A folder worth a speed test: many files, small ones so that it is quick.
fn many_files(env: &Env) {
    for i in 0..1_000 {
        env.write(&format!("left/{i}.txt"), &[7; 2_000]);
    }
}

#[test]
fn the_speed_is_measured_only_when_settings_say_so() {
    let env = Env::new();
    many_files(&env);
    let view = env.compare("left", "right", Mode::Mirror);
    assert!(!view.measure);
    assert_eq!(view.review.estimate, None);
    assert_eq!(env.core.measure_speed(), Err(AppError::NotApplicable));

    let mut settings = env.core.settings.lock().unwrap();
    settings.choose(|c| c.measure_speed = true).unwrap();
    drop(settings);
    env.platform.free.store(200_000_000, Ordering::Relaxed);
    let view = env.compare("left", "right", Mode::Mirror);
    assert!(view.measure);
    let estimate = env.core.measure_speed().unwrap().unwrap().estimate.unwrap();
    assert!(estimate.tested && estimate.seconds > 0.0);
    assert_eq!(std::fs::read_dir(env.dir("right")).unwrap().count(), 0);
    // It goes by what is still to be copied.
    let less = env.core.set_loose_files("", false, &[]).unwrap();
    assert_eq!(less.review.estimate, None);
}

#[test]
fn a_few_files_are_not_worth_a_speed_test() {
    let env = Env::new();
    env.write("left/a.txt", b"a");
    let mut settings = env.core.settings.lock().unwrap();
    settings.choose(|c| c.measure_speed = true).unwrap();
    drop(settings);
    assert!(!env.compare("left", "right", Mode::Mirror).measure);
}

/// A past transfer of 1 GB in 20 s, as `history.json` has it, between the
/// drives of the last compare.
fn past_transfer(env: &Env, checked: u64) {
    let recent = env.tmp.path().join("data/recent.json");
    let recent: serde_json::Value =
        serde_json::from_slice(&std::fs::read(recent).unwrap()).unwrap();
    let pair = &recent["entries"][0];
    let run = serde_json::json!({
        "id": "1",
        "sides": { "left": pair["left"], "right": pair["right"] },
        "mode": "mirror",
        "startedMs": 1_000,
        "seconds": 20.0,
        "end": "completed",
        "counts": { "copied": 1_000 },
        "bytesCopied": GB,
        "checked": checked,
        "log": null,
        "restore": { "left": null, "right": null },
    });
    let file = serde_json::json!({ "version": 1, "runs": [run] });
    let path = env.tmp.path().join("data/history.json");
    std::fs::write(path, serde_json::to_vec(&file).unwrap()).unwrap();
}

#[test]
fn the_last_transfer_between_the_same_drives_tells_the_time() {
    let mut env = Env::new();
    for i in 0..4 {
        env.write(&format!("left/{i}.bin"), &vec![7; 1_000_000]);
    }
    assert_eq!(
        env.compare("left", "right", Mode::Mirror).review.estimate,
        None
    );
    past_transfer(&env, 0);
    env.restart();
    let estimate = |mode| env.compare("left", "right", mode).review.estimate;
    let mirror = estimate(Mode::Mirror).expect("the past transfer counts");
    assert!(!mirror.tested);
    assert!((mirror.seconds - 0.08).abs() < 1e-9, "{mirror:?}");
    assert!(estimate(Mode::Update).is_some());
    assert_eq!(estimate(Mode::TwoWay), None);

    past_transfer(&env, 1_000);
    env.restart();
    let checked = env.compare("left", "right", Mode::Mirror);
    assert_eq!(
        checked.review.estimate, None,
        "that one read every copy back"
    );
}

// The queue.

#[test]
fn the_queue_runs_what_was_reviewed() {
    let env = Env::new();
    env.write("a/1.txt", b"1");
    env.write("a/left out/2.txt", b"2");
    env.write("b/3.txt", b"3");
    env.compare("a", "a copy", Mode::Mirror);
    env.core.set_left_out("left out", true, &[]).unwrap();
    assert_eq!(env.add().len(), 1);
    assert_eq!(env.core.queue_add(false), Err(AppError::NoSession));
    env.compare("b", "b copy", Mode::Mirror);
    let queue = env.add();
    assert_eq!(queue.len(), 2);
    assert_eq!((queue[0].copy.files, queue[0].copy.bytes), (1, 1));

    let view = env.core.queue_take(&queue[0].id, true).unwrap();
    assert_eq!(view.review.write_files.right, 1);
    assert_eq!(env.core.queue().len(), 1);
    assert!(is_done(&env.sync()));
    assert!(env.has("a copy/1.txt") && !env.has("a copy/left out"));
    assert_eq!(
        env.core.queue_add(false),
        Err(AppError::NotApplicable),
        "it has run"
    );
    assert_eq!(env.core.queue_put_back(), Err(AppError::NotApplicable));

    assert!(env.core.queue_remove(&queue[1].id).is_empty());
    let gone = env.core.queue_take(&queue[1].id, true);
    assert_eq!(gone, Err(AppError::NotApplicable));
}

#[test]
fn what_did_not_run_goes_back_to_the_front() {
    let env = Env::new();
    env.write("a/1.txt", b"1");
    env.write("b/1.txt", b"1");
    env.compare("a", "a copy", Mode::Mirror);
    env.add();
    env.compare("b", "b copy", Mode::Mirror);
    let queue = env.add();
    env.core.queue_take(&queue[0].id, true).unwrap();
    let after = env.core.queue_put_back().unwrap();
    assert_eq!(after.len(), 2);
    assert_eq!(after[0].left, queue[0].left);
    assert_eq!(env.core.queue_put_back(), Err(AppError::NoSession));
}

#[test]
fn folders_one_of_them_changes_are_not_queued_twice() {
    let env = Env::new();
    env.write("a/1.txt", b"1");
    env.write("a/sub/1.txt", b"1");
    env.write("b/1.txt", b"1");
    env.compare("a", "copy", Mode::Mirror);
    env.add();
    let clash = |left, right, mode| {
        env.compare(left, right, mode);
        env.core.queue_add(false).unwrap()
    };
    assert_eq!(
        clash("b", "copy", Mode::Mirror),
        QueueOutcome::Clash { side: Side::Right }
    );
    assert_eq!(
        clash("copy", "other", Mode::Mirror),
        QueueOutcome::Clash { side: Side::Left }
    );
    assert_eq!(
        clash("a/sub", "other", Mode::TwoWay),
        QueueOutcome::Clash { side: Side::Left }
    );
    // Both only read it.
    assert!(matches!(
        clash("a/sub", "other", Mode::Mirror),
        QueueOutcome::Added { .. }
    ));
}

#[test]
fn the_queue_must_fit_together() {
    let env = Env::new();
    env.write("a/1.bin", &[1; 600]);
    env.write("b/1.bin", &[1; 600]);
    env.platform.free.store(1_000, Ordering::Relaxed);
    env.compare("a", "a copy", Mode::Mirror);
    env.add();
    env.compare("b", "b copy", Mode::Mirror);
    assert_eq!(
        env.core.queue_add(true).unwrap(),
        QueueOutcome::NoRoom {
            side: Side::Right,
            need: 1_200,
            free: 1_000
        }
    );
    assert!(is_done(&env.sync()), "on its own it does");
}

/// 60 files on the right that the left lacks: enough to be asked about.
fn removes_many(env: &Env) {
    env.write("left/keep.txt", b"k");
    for i in 0..60 {
        env.write(&format!("right/{i}.txt"), b"x");
    }
}

#[test]
fn a_removal_is_asked_about_once_when_it_is_queued() {
    let env = Env::new();
    removes_many(&env);
    env.compare("left", "right", Mode::Mirror);
    let asked = env.core.queue_add(false).unwrap();
    assert!(matches!(
        &asked,
        QueueOutcome::NeedsConfirmation { guards } if matches!(guards[0], GuardView::LargeRemoval { count: 60, .. })
    ));
    let QueueOutcome::Added { queue } = env.core.queue_add(true).unwrap() else {
        panic!("it was confirmed");
    };
    // Looked at and put back as it is, it isn't asked again.
    env.core.queue_take(&queue[0].id, false).unwrap();
    let queue = env.add();
    // To sync it from there, it is.
    env.core.queue_take(&queue[0].id, false).unwrap();
    assert!(matches!(env.sync(), SyncOutcome::NeedsConfirmation { .. }));
    let QueueOutcome::Added { queue } = env.core.queue_add(true).unwrap() else {
        panic!("it was confirmed");
    };
    env.core.queue_take(&queue[0].id, true).unwrap();
    assert!(is_done(&env.sync()));
    assert!(!env.has("right/1.txt"));
}

#[test]
fn a_changed_choice_is_asked_about_again() {
    let env = Env::new();
    removes_many(&env);
    env.compare("left", "right", Mode::Mirror);
    let QueueOutcome::Added { queue } = env.core.queue_add(true).unwrap() else {
        panic!("it was confirmed");
    };
    env.core.queue_take(&queue[0].id, true).unwrap();
    env.core.set_left_out("1.txt", true, &[]).unwrap();
    assert!(matches!(env.sync(), SyncOutcome::NeedsConfirmation { .. }));
    let again = env.core.queue_add(false).unwrap();
    assert!(matches!(again, QueueOutcome::NeedsConfirmation { .. }));
}

// Schedules.

#[test]
fn a_schedule_syncs_and_says_so() {
    let env = Env::new();
    env.write("left/a.txt", b"a");
    env.write("left/secret/b.txt", b"b");
    env.compare("left", "right", Mode::Mirror);
    env.core.set_left_out("secret", true, &[]).unwrap();
    let schedule = env.schedule("left", "right", Mode::Mirror);
    assert_eq!(schedule.left_out, 1);
    assert!(schedule.on && schedule.next_ms.is_some() && schedule.last.is_none());
    assert_eq!(env.tasks.all(), [daily()]);

    assert!(matches!(
        env.start(&schedule.id),
        ScheduleStart::Ready { .. }
    ));
    assert!(is_done(&env.sync()));
    assert!(env.has("right/a.txt") && !env.has("right/secret"));
    let (end, seen) = env.last(&schedule.id);
    assert_eq!(
        end,
        ScheduledEnd::Done {
            copied: 1,
            moved: 0,
            removed: 0,
            problems: 0,
            conflicts: 0,
            unread: 0
        }
    );
    assert!(seen, "nothing to look at");
    assert!(env.core.history()[0].scheduled);

    let nothing = ScheduledEnd::NothingToDo {
        conflicts: 0,
        unread: 0,
    };
    assert_eq!(env.ended(&schedule.id), nothing);
    assert_eq!(env.last(&schedule.id).0, nothing);
    // The next one by hand is not the schedule's.
    env.write("left/c.txt", b"c");
    env.compare("left", "right", Mode::Mirror);
    assert!(is_done(&env.sync()));
    assert!(!env.core.history()[0].scheduled);
    assert_eq!(env.last(&schedule.id).0, nothing);
}

#[test]
fn a_schedule_keeps_old_versions_and_leaves_recent_alone() {
    let env = Env::new();
    env.write("left/a.txt", b"newer and longer");
    env.write("right/a.txt", b"old");
    let schedule = env.schedule("left", "right", Mode::Mirror);
    let ScheduleStart::Ready { view } = env.start(&schedule.id) else {
        panic!("there is something to sync");
    };
    assert!(view.options.keep_old);
    assert!(env.core.recent.lock().unwrap().entries().is_empty());
    assert!(is_done(&env.sync()));
    assert!(env.core.restore_dir(Side::Right).unwrap().is_dir());
}

#[test]
fn a_schedule_never_removes_many_files_or_mirrors_an_empty_folder() {
    let env = Env::new();
    removes_many(&env);
    let schedule = env.schedule("left", "right", Mode::Mirror);
    let not = |why| ScheduledEnd::NotRun { why };
    let many = not(NotRun::ManyRemovals {
        side: Side::Right,
        count: 60,
        of: 60,
    });
    assert_eq!(env.ended(&schedule.id), many);
    assert_eq!(env.last(&schedule.id), (many, false));
    let refused = env.core.sync(true, Box::new(|_| {}));
    assert_eq!(refused, Err(AppError::NoSession), "nothing is left to run");
    env.core.schedules_seen();
    assert!(env.last(&schedule.id).1);

    std::fs::remove_file(env.tmp.path().join("left/keep.txt")).unwrap();
    assert_eq!(env.ended(&schedule.id), not(NotRun::EmptySource));
    assert!(env.has("right/1.txt"));
}

#[test]
fn a_schedule_does_not_run_without_its_folders_or_the_settings() {
    let mut env = Env::new();
    env.write("left/a.txt", b"a");
    let schedule = env.schedule("left", "right", Mode::Mirror);
    let not = |why| ScheduledEnd::NotRun { why };
    env.platform.gone.store(true, Ordering::Relaxed);
    let gone = not(NotRun::FolderGone { side: Side::Left });
    assert_eq!(env.ended(&schedule.id), gone);
    env.platform.gone.store(false, Ordering::Relaxed);

    // A folder of that name is a file it can't read.
    std::fs::create_dir(env.tmp.path().join("data/settings.json")).unwrap();
    env.restart();
    assert_eq!(env.ended(&schedule.id), not(NotRun::SettingsUnreadable));
    assert!(!env.has("right/a.txt"));
}

#[test]
fn conflicts_are_left_alone() {
    let env = Env::new();
    env.write("left/a.txt", b"left");
    env.write("right/a.txt", b"the right one");
    let schedule = env.schedule("left", "right", Mode::TwoWay);
    let end = ScheduledEnd::NothingToDo {
        conflicts: 1,
        unread: 0,
    };
    assert_eq!(env.ended(&schedule.id), end);
}

#[test]
fn a_schedule_changes_with_what_the_system_knows() {
    let mut env = Env::new();
    let id = env.schedule("left", "right", Mode::Mirror).id;
    let evening = When {
        days: vec![4],
        hour: 21,
        minute: 15,
    };
    let list = saved(env.core.schedule_set_when(&id, evening.clone()));
    assert_eq!(list[0].when, evening);
    assert_eq!(env.tasks.all(), std::slice::from_ref(&evening));

    env.tasks.refuse.store(true, Ordering::Relaxed);
    let refused = rejected(env.core.schedule_set_when(&id, daily()));
    assert!(matches!(refused, ScheduleError::System { .. }));
    assert_eq!(env.core.schedules()[0].when, evening);
    env.tasks.refuse.store(false, Ordering::Relaxed);

    let off = saved(env.core.schedule_set_on(&id, false));
    assert!(!off[0].on && off[0].next_ms.is_none());
    assert!(env.tasks.all().is_empty());
    assert!(!env.core.is_due(&id));
    saved(env.core.schedule_set_on(&id, true));
    assert!(env.core.is_due(&id));

    // The system lost it.
    env.tasks.set.lock().unwrap().clear();
    env.restart();
    assert_eq!(env.core.schedules()[0].when, evening);
    env.core.refresh_tasks();
    assert_eq!(env.tasks.all(), std::slice::from_ref(&evening));

    assert!(saved(env.core.schedule_remove(&id)).is_empty());
    assert!(env.tasks.all().is_empty());
}

#[test]
fn a_task_without_its_schedule_is_forgotten_but_not_when_the_file_is_unreadable() {
    let mut env = Env::new();
    let set = |env: &Env| env.tasks.set("gone", &daily(), NaiveDateTime::default());
    set(&env).unwrap();
    assert!(!env.core.is_due("gone"));
    assert!(env.tasks.all().is_empty());

    std::fs::create_dir(env.tmp.path().join("data/schedules.json")).unwrap();
    env.restart();
    set(&env).unwrap();
    assert!(!env.core.is_due("gone"));
    assert_eq!(env.tasks.all().len(), 1);
}

#[test]
fn a_schedule_needs_two_folders_and_a_day() {
    let env = Env::new();
    let (left, inside) = (env.dir("left"), env.dir("left/inside"));
    let add = |left: &Path, right: &Path, when: When| {
        let result = env
            .core
            .schedule_add(s(left), s(right), Mode::Mirror, false, when);
        rejected(result)
    };
    let none = When {
        days: vec![],
        ..daily()
    };
    assert_eq!(add(&left, &env.dir("right"), none), ScheduleError::NoDays);
    assert_eq!(add(&left, &inside, daily()), ScheduleError::Overlap);
    let missing = env.tmp.path().join("missing");
    assert_eq!(
        add(&left, &missing, daily()),
        ScheduleError::Unreachable { side: Side::Right }
    );
    env.tasks.refuse.store(true, Ordering::Relaxed);
    let refused = add(&left, &env.dir("right"), daily());
    assert!(matches!(refused, ScheduleError::System { .. }));
    assert!(env.core.schedules().is_empty());
}

#[test]
fn what_is_left_out_later_is_left_out_by_the_schedule_too() {
    let env = Env::new();
    env.write("left/a.txt", b"a");
    env.write("left/secret/b.txt", b"b");
    let id = env.schedule("left", "right", Mode::Mirror).id;
    env.compare("left", "right", Mode::Mirror);
    env.core.set_left_out("secret", true, &[]).unwrap();
    assert_eq!(env.core.schedules()[0].left_out, 1);
    let recent = env.core.recent.lock().unwrap().entries()[0].id.clone();
    env.core.recent.lock().unwrap().remove(&recent).unwrap();
    // Recent has forgotten it, the schedule has not.
    let view = env.compare("left", "right", Mode::Mirror);
    assert_eq!(view.review.write_files.right, 1);
    assert!(matches!(env.start(&id), ScheduleStart::Ready { .. }));
    assert!(is_done(&env.sync()));
    assert!(!env.has("right/secret"));
}

/// Someone else's sync, or a schedule's, comes between the review and the
/// queue's turn.
#[test]
fn a_sync_of_the_same_folders_outdates_what_is_in_the_queue() {
    let env = Env::new();
    env.write("left/a.txt", b"a");
    env.write("other/a.txt", b"a");
    env.compare("other", "elsewhere", Mode::Mirror);
    env.add();
    env.compare("left", "right", Mode::TwoWay);
    let queue = env.add();
    let schedule = env.schedule("left", "right", Mode::TwoWay);
    assert!(matches!(
        env.start(&schedule.id),
        ScheduleStart::Ready { .. }
    ));
    assert!(env.core.queue().iter().all(|q| !q.outdated));
    assert!(is_done(&env.sync()));
    let outdated: Vec<bool> = env.core.queue().iter().map(|q| q.outdated).collect();
    assert_eq!(outdated, [false, true]);
    for run in [true, false] {
        let taken = env.core.queue_take(&queue[1].id, run);
        assert_eq!(taken, Err(AppError::NotApplicable));
    }
    assert_eq!(env.core.queue().len(), 2);
    assert!(env.core.queue_take(&queue[0].id, true).is_ok());
}

#[test]
fn a_sync_that_only_reads_a_folder_of_the_queue_outdates_nothing() {
    let env = Env::new();
    env.write("third/a.txt", b"a");
    env.write("left/b.txt", b"b");
    env.compare("third", "left", Mode::Mirror);
    env.add();
    env.compare("left", "right", Mode::Mirror);
    assert!(is_done(&env.sync()));
    assert!(!env.core.queue()[0].outdated);
    // One that writes to what the queue reads does.
    env.compare("right", "third", Mode::Update);
    assert!(is_done(&env.sync()));
    assert!(env.core.queue()[0].outdated);
}

/// The user cancels while the schedule still looks for its folders, and goes
/// on to something else.
#[test]
fn a_schedule_cancelled_at_once_never_replaces_what_is_opened_next() {
    let env = Env::new();
    env.write("left/scheduled.txt", b"a");
    env.write("other/queued.txt", b"a");
    let id = env.schedule("left", "right", Mode::Mirror).id;
    env.compare("other", "elsewhere", Mode::Mirror);
    let queue = env.add();
    let (looks, looking) = std::sync::mpsc::channel();
    let (go, goes) = std::sync::mpsc::channel::<()>();
    *env.platform.on_locate.lock().unwrap() = Some(Box::new(move || {
        looks.send(()).unwrap();
        goes.recv().unwrap();
    }));
    let end = std::thread::scope(|scope| {
        let schedule = scope.spawn(|| env.ended(&id));
        looking.recv().unwrap();
        env.core.cancel_compare();
        env.core.queue_take(&queue[0].id, false).unwrap();
        go.send(()).unwrap();
        schedule.join().unwrap()
    });
    assert_eq!(end, ScheduledEnd::Stopped);
    assert!(is_done(&env.sync()));
    assert!(env.has("elsewhere/queued.txt"));
    assert!(!env.has("right/scheduled.txt"));
}

#[test]
fn a_transfer_opened_again_knows_the_folders_that_are_copied_back() {
    let env = Env::new();
    env.write("left/keep.txt", b"k");
    env.write("left/gone/a.txt", b"a");
    env.compare("left", "right", Mode::Update);
    assert!(is_done(&env.sync()));
    std::fs::remove_dir_all(env.dir("right/gone")).unwrap();
    assert!(
        env.compare("left", "right", Mode::Update)
            .opted_in_folders
            .is_empty()
    );
    env.core.set_opted_in("gone", true, &[]).unwrap();
    let queue = env.add();
    let view = env.core.queue_take(&queue[0].id, false).unwrap();
    assert_eq!(view.opted_in_folders, ["gone"]);
}

#[test]
fn a_schedule_the_app_was_closed_over_says_so() {
    let mut env = Env::new();
    let id = env.schedule("left", "right", Mode::Mirror).id;
    env.core.say_what_was_missed();
    assert!(env.core.schedules()[0].last.is_none());
    assert!(env.core.is_due(&id));
    assert!(env.core.schedules()[0].due);
    env.restart();
    env.core.say_what_was_missed();
    let missed = ScheduledEnd::NotRun {
        why: NotRun::Closed,
    };
    assert_eq!(env.last(&id), (missed.clone(), false));
    assert!(!env.core.schedules()[0].due);

    // One that ran isn't missed.
    assert!(env.core.is_due(&id));
    let done = env.ended(&id);
    env.restart();
    env.core.say_what_was_missed();
    assert_eq!(env.last(&id).0, done);

    // Nor is one that was switched off, or got another time, while it waited.
    assert!(env.core.is_due(&id));
    let list = saved(env.core.schedule_set_when(&id, daily()));
    assert!(!list[0].due);
    assert!(env.core.is_due(&id));
    assert!(!saved(env.core.schedule_set_on(&id, false))[0].due);
}

#[test]
fn an_update_that_starts_first_is_told() {
    let env = Env::new();
    env.write("left/a.txt", b"a");
    let id = env.schedule("left", "right", Mode::Mirror).id;
    assert!(matches!(env.start(&id), ScheduleStart::Ready { .. }));
    let held = env.core.hold_syncs().unwrap();
    let refused = env.core.sync(false, Box::new(|_| {}));
    assert_eq!(refused, Err(AppError::Busy));
    drop(held);
    let why = NotRun::Closed;
    assert_eq!(env.last(&id).0, ScheduledEnd::NotRun { why });
}

/// Damaged once, a file is missing from the next start on. That must not look
/// like an app without schedules or names.
#[test]
fn damaged_files_are_told_of_until_the_user_goes_on() {
    let mut env = Env::new();
    env.write("left/a.txt", b"a");
    let id = env.schedule("left", "right", Mode::Mirror).id;
    env.write("data/schedules.json", b"");
    for _ in 0..2 {
        env.restart();
        let problem = env.core.schedules_problem();
        assert_eq!(problem, Some(SettingsProblem::Damaged));
        assert!(!env.core.is_due(&id));
        assert_eq!(env.tasks.all().len(), 1, "it may come back");
    }
    env.core.schedules_seen();
    env.restart();
    assert_eq!(env.core.schedules_problem(), None);
    assert!(!env.core.is_due(&id));
    assert!(env.tasks.all().is_empty());

    let id = env.schedule("left", "right", Mode::Mirror).id;
    env.write("data/settings.json", b"{");
    let why = NotRun::SettingsUnreadable;
    let not = ScheduledEnd::NotRun { why };
    for _ in 0..2 {
        env.restart();
        assert_eq!(env.ended(&id), not);
        // The names are still missing.
        let mut settings = env.core.settings.lock().unwrap();
        settings.choose(|c| c.keep_screen_on = true).unwrap();
    }
    let mut settings = env.core.settings.lock().unwrap();
    settings.accept_problem().unwrap();
    drop(settings);
    env.restart();
    assert!(matches!(env.start(&id), ScheduleStart::Ready { .. }));
}

#[test]
fn a_new_schedule_leaves_out_what_another_for_the_pair_does() {
    let mut env = Env::new();
    env.write("left/secret/b.txt", b"b");
    env.compare("left", "right", Mode::Mirror);
    env.core.set_left_out("secret", true, &[]).unwrap();
    env.schedule("left", "right", Mode::Mirror);
    let pair = env.core.recent.lock().unwrap().entries()[0].id.clone();
    env.core.recent.lock().unwrap().remove(&pair).unwrap();
    env.schedule("left", "right", Mode::Update);
    assert!(env.core.schedules().iter().all(|s| s.left_out == 1));

    // What was left out can't be known, and it would be copied.
    let recent = env.tmp.path().join("data/recent.json");
    std::fs::remove_file(&recent).unwrap();
    std::fs::create_dir(&recent).unwrap();
    env.restart();
    let (a, b) = (env.dir("a"), env.dir("b"));
    let add = env
        .core
        .schedule_add(s(&a), s(&b), Mode::Mirror, false, daily());
    assert!(matches!(rejected(add), ScheduleError::CouldNotSave { .. }));
}

#[test]
fn a_schedule_hears_what_is_left_out_even_if_recent_cannot_save() {
    let env = Env::new();
    env.write("left/secret/b.txt", b"b");
    env.schedule("left", "right", Mode::Mirror);
    let recent = env.tmp.path().join("data/recent.json");
    std::fs::create_dir(&recent).unwrap();
    env.compare("left", "right", Mode::Mirror);
    let result = env.core.set_left_out("secret", true, &[]).unwrap();
    assert!(result.recent_problem.is_some());
    assert_eq!(env.core.schedules()[0].left_out, 1);
}
