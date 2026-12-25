//! `AppCore::sync` over real temporary folders: the outcomes, the report,
//! the progress it sends, and the controls used from inside that progress.

use filesync_app::core::AppCore;
use filesync_app::views::{
    AppError, CompareOutcome, GuardView, LiveFolderState, LogFilter, LogPage, LogQuery,
    ProgressView, ReportView, RunEndView, RunStateView, SyncOutcome, TransferOptions,
};
use filesync_engine::{Mode, Side};
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

type Progress = Box<dyn Fn(ProgressView) + Send + Sync>;

/// A left and a right folder, a data folder, and an `AppCore` over them. The
/// core is shared, so a progress callback can hold it.
struct Env {
    _tmp: TempDir,
    left: PathBuf,
    right: PathBuf,
    core: Arc<AppCore>,
}

impl Env {
    fn new() -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (left, right, data) = (
            tmp.path().join("left"),
            tmp.path().join("right"),
            tmp.path().join("data"),
        );
        for dir in [&left, &right, &data] {
            std::fs::create_dir_all(dir).unwrap();
        }
        Env {
            _tmp: tmp,
            left,
            right,
            core: Arc::new(AppCore::for_os(data)),
        }
    }

    fn compare(&self, mode: Mode) {
        let out = self
            .core
            .compare(
                s(&self.left),
                s(&self.right),
                mode,
                TransferOptions::default(),
                &|_| {},
            )
            .unwrap();
        assert!(
            matches!(out, CompareOutcome::Compared { .. }),
            "got {out:?}"
        );
    }

    /// Syncs and returns the outcome with every progress view sent.
    fn sync(&self, confirmed: bool) -> (SyncOutcome, Vec<ProgressView>) {
        let views = Arc::new(Mutex::new(Vec::new()));
        let collect = Arc::clone(&views);
        let out = self
            .core
            .sync(
                confirmed,
                Box::new(move |v| collect.lock().unwrap().push(v)),
            )
            .unwrap();
        let views = views.lock().unwrap().clone();
        (out, views)
    }
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn write(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

fn done(out: SyncOutcome) -> ReportView {
    match out {
        SyncOutcome::Done { report } => report,
        other => panic!("expected Done, got {other:?}"),
    }
}

/// A progress callback that runs `f` once, on the first view in `state`.
fn once_at(state: RunStateView, f: impl Fn() + Send + Sync + 'static) -> Progress {
    let fired = AtomicBool::new(false);
    Box::new(move |v| {
        if v.state == state && !fired.swap(true, Ordering::SeqCst) {
            f();
        }
    })
}

#[test]
fn sync_mirror_copies_and_reports() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    write(&env.left, "docs/b.txt", b"b");
    env.compare(Mode::Mirror);
    let (out, views) = env.sync(false);
    let report = done(out);
    assert_eq!(report.end, RunEndView::Completed);
    assert_eq!(report.counts.copied, 2);
    assert!(report.has_log);
    assert!(report.restore_sides.is_empty());
    assert_eq!(views[0].state, RunStateView::Connecting);
    let last = views.last().unwrap();
    assert_eq!(last.state, RunStateView::Finished);
    assert_eq!((last.bytes_done, last.bytes_total), (2, 2));
    assert_eq!(last.ops_done, last.ops_total);
    assert_eq!(std::fs::read(env.right.join("docs/b.txt")).unwrap(), b"b");
    assert!(env.core.log_path().unwrap().is_file());
    assert_eq!(env.core.restore_dir(Side::Right), None);
    assert!(!env.core.is_syncing());
}

#[test]
fn no_sync_starts_during_an_update_and_no_update_during_a_sync() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    env.compare(Mode::Mirror);
    let held = env.core.hold_syncs().unwrap();
    assert!(env.core.hold_syncs().is_none(), "one update at a time");
    let refused = env.core.sync(false, Box::new(|_| {})).unwrap_err();
    assert_eq!(refused, AppError::Busy);
    assert!(!env.right.join("a.txt").exists());
    drop(held);

    let core = Arc::clone(&env.core);
    let seen = Arc::new(Mutex::new(None));
    let saw = Arc::clone(&seen);
    let progress = once_at(RunStateView::Connecting, move || {
        *saw.lock().unwrap() = Some(core.hold_syncs().is_some());
    });
    done(env.core.sync(false, progress).unwrap());
    assert_eq!(*seen.lock().unwrap(), Some(false));
    assert!(env.core.hold_syncs().is_some());
}

#[test]
fn large_removal_needs_confirmation_then_runs() {
    let env = Env::new();
    write(&env.left, "keep.txt", b"k");
    for name in ["keep.txt", "x1.txt", "x2.txt", "x3.txt"] {
        write(&env.right, name, b"k");
    }
    env.compare(Mode::Mirror);
    let (out, _) = env.sync(false);
    assert_eq!(
        out,
        SyncOutcome::NeedsConfirmation {
            guards: vec![GuardView::LargeRemoval {
                side: Side::Right,
                count: 3,
                of: 4,
            }],
        }
    );
    assert!(!env.core.is_syncing());
    assert!(env.right.join("x1.txt").exists());
    let report = done(env.sync(true).0);
    assert_eq!(report.counts.removed, 3);
    assert!(!env.right.join("x1.txt").exists());
    assert!(env.right.join("keep.txt").exists());
}

#[test]
fn sync_reports_folder_gone() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    env.compare(Mode::Mirror);
    std::fs::remove_dir_all(&env.right).unwrap();
    let (out, views) = env.sync(false);
    assert_eq!(out, SyncOutcome::FolderGone { side: Side::Right });
    let states: Vec<_> = views.iter().map(|v| v.state.clone()).collect();
    assert_eq!(states, [RunStateView::Connecting]);
    // Nothing was written: the folder is not made again.
    assert!(!env.right.exists());
    assert_eq!(env.core.log_path(), None);
    assert!(!env.core.is_syncing());
}

#[test]
fn report_lists_restore_side_after_replace() {
    let env = Env::new();
    write(&env.left, "a.txt", b"the new version");
    write(&env.right, "a.txt", b"old");
    env.compare(Mode::Mirror);
    let report = done(env.sync(false).0);
    assert_eq!(report.counts.replaced, 1);
    assert_eq!(report.restore_sides, [Side::Right]);
    let dir = env.core.restore_dir(Side::Right).unwrap();
    assert!(dir.is_dir(), "{dir:?}");
    assert_eq!(env.core.restore_dir(Side::Left), None);
    assert_eq!(
        std::fs::read(env.right.join("a.txt")).unwrap(),
        b"the new version"
    );
}

#[test]
fn selection_is_busy_while_syncing() {
    let env = Env::new();
    write(&env.left, "a/1.txt", b"1");
    env.compare(Mode::Mirror);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (core, record) = (Arc::clone(&env.core), Arc::clone(&seen));
    let (left, right) = (env.left.clone(), env.right.clone());
    let out = env
        .core
        .sync(
            false,
            Box::new(move |_| {
                let mut seen = record.lock().unwrap();
                seen.push(core.set_left_out("a", true, &[]).err());
                seen.push(core.set_loose_files("", false, &[]).err());
                let compare = core.compare(
                    s(&left),
                    s(&right),
                    Mode::Mirror,
                    TransferOptions::default(),
                    &|_| {},
                );
                seen.push(compare.err());
                assert!(core.is_syncing());
            }),
        )
        .unwrap();
    assert_eq!(done(out).counts.copied, 1);
    let seen = seen.lock().unwrap();
    assert!(!seen.is_empty());
    assert!(seen.iter().all(|r| *r == Some(AppError::Busy)), "{seen:?}");
    // Once the sync is over, the selection can change again.
    assert!(!env.core.is_syncing());
    assert!(env.core.set_left_out("a", true, &[]).is_ok());
}

#[test]
fn cancel_from_progress_ends_cancelled() {
    let env = Env::new();
    for i in 0..200 {
        write(&env.left, &format!("f{i:03}.txt"), b"x");
    }
    env.compare(Mode::Mirror);
    let core = Arc::clone(&env.core);
    let out = env
        .core
        .sync(
            false,
            once_at(RunStateView::Running, move || core.cancel_sync()),
        )
        .unwrap();
    let report = done(out);
    assert_eq!(report.end, RunEndView::Cancelled);
    assert!(report.counts.copied < 200);
    assert!(!env.core.is_syncing());
}

#[test]
fn cancel_while_connecting_is_cancelled_before_start() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    env.compare(Mode::Mirror);
    let core = Arc::clone(&env.core);
    let out = env
        .core
        .sync(
            false,
            once_at(RunStateView::Connecting, move || core.cancel_sync()),
        )
        .unwrap();
    assert_eq!(out, SyncOutcome::CancelledBeforeStart);
    assert!(!env.right.join("a.txt").exists());
    assert_eq!(env.core.log_path(), None);
    assert!(!env.core.is_syncing());
}

fn log_of(core: &AppCore, filter: LogFilter) -> LogPage {
    core.sync_log(&LogQuery {
        search: String::new(),
        filter,
        offset: Some(0),
        limit: 1_000,
    })
}

#[test]
fn folders_and_log_are_there_during_and_after_a_sync() {
    let env = Env::new();
    for i in 0..20 {
        write(&env.left, &format!("docs/{i:02}.txt"), b"12345");
    }
    write(&env.left, "top.txt", b"1");
    env.compare(Mode::Mirror);
    let core = Arc::clone(&env.core);
    let during = Arc::new(Mutex::new(None));
    let record = Arc::clone(&during);
    // The interface asks while progress is being sent.
    let out = env
        .core
        .sync(
            false,
            once_at(RunStateView::Running, move || {
                let folders = core.sync_folders(&[], 0, 10).unwrap();
                *record.lock().unwrap() = Some((folders, log_of(&core, LogFilter::All)));
                core.sync_speed();
            }),
        )
        .unwrap();
    let report = done(out);
    assert!(report.active_seconds <= report.seconds + 0.1);
    let (folders, log) = during.lock().unwrap().take().unwrap();
    assert_eq!((folders.total, folders.rows[0].files), (2, 20));
    assert_eq!(log.total, 0);

    let folders = env.core.sync_folders(&[], 0, 10).unwrap();
    let docs = &folders.rows[0];
    assert_eq!((docs.name.as_str(), docs.files_done), ("docs", 20));
    assert_eq!((docs.bytes, docs.bytes_done), (100, 100));
    assert!(
        folders
            .rows
            .iter()
            .all(|r| r.state == LiveFolderState::Done)
    );
    // The files and the new folder.
    assert_eq!(log_of(&env.core, LogFilter::All).total, 22);
    assert_eq!(
        env.core.sync_folders(&["../x".into()], 0, 10).err(),
        Some(AppError::BadPath {
            path: "../x".into()
        })
    );
}

#[test]
fn the_log_agrees_with_the_report_after_a_cancel() {
    let env = Env::new();
    for i in 0..200 {
        write(&env.left, &format!("f{i:03}.txt"), b"x");
    }
    env.compare(Mode::Mirror);
    let core = Arc::clone(&env.core);
    let report = done(
        env.core
            .sync(
                false,
                once_at(RunStateView::Running, move || core.cancel_sync()),
            )
            .unwrap(),
    );
    let all = log_of(&env.core, LogFilter::All);
    assert_eq!(all.total, 200);
    assert_eq!(u64::from(all.not_done), 200 - report.counts.copied);
}

#[test]
fn a_new_compare_forgets_the_last_run() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    env.compare(Mode::Mirror);
    done(env.sync(false).0);
    assert_eq!(log_of(&env.core, LogFilter::All).total, 1);
    env.compare(Mode::Mirror);
    assert_eq!(log_of(&env.core, LogFilter::All).total, 0);
    assert_eq!(env.core.sync_folders(&[], 0, 10).unwrap().total, 0);
}

#[test]
fn sync_needs_a_session_and_only_one_runs() {
    let env = Env::new();
    let nothing: Progress = Box::new(|_| {});
    assert_eq!(
        env.core.sync(false, nothing).err(),
        Some(AppError::NoSession)
    );
    write(&env.left, "a.txt", b"a");
    env.compare(Mode::Mirror);
    let second = Arc::new(Mutex::new(None));
    let (core, record) = (Arc::clone(&env.core), Arc::clone(&second));
    let out = env
        .core
        .sync(
            false,
            once_at(RunStateView::Running, move || {
                let nothing: Progress = Box::new(|_| {});
                *record.lock().unwrap() = Some(core.sync(true, nothing).err());
            }),
        )
        .unwrap();
    assert_eq!(done(out).counts.copied, 1);
    assert_eq!(*second.lock().unwrap(), Some(Some(AppError::Busy)));
}

#[test]
fn controls_do_nothing_without_a_sync() {
    let env = Env::new();
    write(&env.left, "a.txt", b"a");
    env.compare(Mode::Mirror);
    // None of these may carry over into the next sync.
    env.core.pause_sync();
    env.core.cancel_sync();
    env.core.retry_sync_now();
    let report = done(env.sync(false).0);
    assert_eq!(report.end, RunEndView::Completed);
    assert_eq!(report.counts.copied, 1);
    env.core.resume_sync();
    assert!(!env.core.is_syncing());
}

#[test]
fn a_panic_during_the_run_ends_the_sync() {
    let env = Env::new();
    write(&env.left, "a/1.txt", b"1");
    env.compare(Mode::Mirror);
    // `resume_unwind` skips the panic hook, so the test prints nothing.
    let boom = once_at(RunStateView::Running, || {
        panic::resume_unwind(Box::new("boom"));
    });
    let out = panic::catch_unwind(AssertUnwindSafe(|| env.core.sync(false, boom)));
    assert!(out.is_err());
    assert!(!env.core.is_syncing());
    // The session is intact: the selection works and a new sync runs.
    assert!(env.core.set_left_out("a", false, &[]).is_ok());
    assert_eq!(done(env.sync(false).0).counts.copied, 1);
}
