//! `AppCore` over real temporary folders: compare, selection, folder rows and
//! the file query.

use filesync_app::core::AppCore;
use filesync_app::views::{
    ActionView, AppError, CompareOutcome, CompareView, ConflictView, FolderRowView, ItemPage,
    ItemQueryView, NoteView, RecentView, SettingsProblem, Sides, TransferOptions,
};
use filesync_engine::fs::RealFs;
use filesync_engine::platform::{self, AwakeGuard, Device, Space};
use filesync_engine::{
    CompareRequest, Control, DeviceKind, ExecOptions, FolderRef, Location, Mode, NullSink,
    Platform, Resolution, ScanProgress, Selection, Side,
};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use tempfile::TempDir;

/// A left and a right folder, a data folder, and an `AppCore` over them.
struct Env {
    _tmp: TempDir,
    left: PathBuf,
    right: PathBuf,
    core: AppCore,
}

impl Env {
    fn new() -> Env {
        Env::with_platform(platform::current())
    }

    fn with_platform(platform: Arc<dyn Platform>) -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let (left, right, data) = (
            tmp.path().join("left"),
            tmp.path().join("right"),
            tmp.path().join("data"),
        );
        for dir in [&left, &right, &data] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let core = AppCore::new(data, platform, Arc::new(RealFs));
        Env {
            _tmp: tmp,
            left,
            right,
            core,
        }
    }

    fn compare(&self, mode: Mode) -> CompareOutcome {
        self.core
            .compare(
                s(&self.left),
                s(&self.right),
                mode,
                TransferOptions::default(),
                &|_| {},
            )
            .unwrap()
    }

    fn recent(&self) -> Vec<RecentView> {
        let platform = platform::current();
        self.core.recent.lock().unwrap().views(&*platform)
    }

    fn view(&self, mode: Mode) -> CompareView {
        match self.compare(mode) {
            CompareOutcome::Compared { view } => view,
            other => panic!("expected a finished compare, got {other:?}"),
        }
    }

    fn query(&self, search: &str, offset: u32, limit: u32) -> ItemPage {
        self.core
            .query_items(&ItemQueryView {
                categories: vec![],
                search: search.into(),
                open: true,
                toggled: vec![],
                offset,
                limit,
            })
            .unwrap()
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

/// Creates each path under `dir`: a folder when it ends in `/`, otherwise a
/// file holding its own path.
fn make(dir: &Path, paths: &[&str]) {
    for p in paths {
        match p.strip_suffix('/') {
            Some(folder) => std::fs::create_dir_all(dir.join(folder)).unwrap(),
            None => write(dir, p, p.as_bytes()),
        }
    }
}

fn paths(rows: &[FolderRowView]) -> Vec<&str> {
    rows.iter().map(|r| r.path.as_str()).collect()
}

fn row<'a>(rows: &'a [FolderRowView], path: &str) -> &'a FolderRowView {
    rows.iter()
        .find(|r| r.path == path && !r.loose_files)
        .unwrap_or_else(|| panic!("no row {path:?} in {rows:?}"))
}

#[test]
fn compare_returns_totals_rows_and_sides() {
    let env = Env::new();
    make(&env.left, &["a/1.txt", "b/2.txt"]);
    let view = env.view(Mode::Mirror);
    assert_eq!(view.mode, Mode::Mirror);
    assert_eq!(view.review.totals.new.files, 2);
    assert_eq!(paths(&view.rows), ["a", "b"]);
    assert_eq!(view.sides.left.device.kind, DeviceKind::Internal);
    assert_eq!(
        view.sides.right.path,
        filesync_app::views::display_path(&env.right)
    );
}

#[test]
fn overlap_is_an_outcome() {
    let env = Env::new();
    make(&env.left, &["inner/"]);
    let out = env
        .core
        .compare(
            s(&env.left),
            s(&env.left.join("inner")),
            Mode::Mirror,
            TransferOptions::default(),
            &|_| {},
        )
        .unwrap();
    assert_eq!(out, CompareOutcome::Overlap);
}

#[test]
fn missing_folder_is_unreachable() {
    let env = Env::new();
    let out = env
        .core
        .compare(
            s(&env.left.join("missing")),
            s(&env.right),
            Mode::Mirror,
            TransferOptions::default(),
            &|_| {},
        )
        .unwrap();
    assert!(
        matches!(
            out,
            CompareOutcome::Unreachable {
                side: Side::Left,
                ..
            }
        ),
        "got {out:?}"
    );
}

#[test]
fn cancel_from_progress_cancels() {
    let env = Env::new();
    for i in 0..2_500 {
        std::fs::write(env.left.join(format!("f{i}.txt")), b"x").unwrap();
    }
    let calls = AtomicUsize::new(0);
    let progress = |_: ScanProgress| {
        if calls.fetch_add(1, Ordering::SeqCst) == 0 {
            env.core.cancel_compare();
        }
    };
    let out = env
        .core
        .compare(
            s(&env.left),
            s(&env.right),
            Mode::Mirror,
            TransferOptions::default(),
            &progress,
        )
        .unwrap();
    assert_eq!(out, CompareOutcome::Cancelled);
    assert!(calls.load(Ordering::SeqCst) >= 1);
}

#[test]
fn untick_is_remembered_for_the_pair() {
    let env = Env::new();
    make(&env.left, &["a/1.txt", "b/2.txt"]);
    env.view(Mode::Mirror);
    env.core.set_left_out("a", true, &[]).unwrap();
    let view = env.view(Mode::Mirror);
    assert_eq!(view.review.totals.new.files, 1);
    assert!(row(&view.rows, "a").left_out);
    assert!(!row(&view.rows, "b").left_out);
}

#[test]
fn set_left_out_returns_review_and_expanded_rows() {
    let env = Env::new();
    make(&env.left, &["a/x/1.txt", "a/2.txt", "b/3.txt"]);
    env.view(Mode::Mirror);
    let r = env.core.set_left_out("b", true, &["a".into()]).unwrap();
    assert_eq!(r.review.totals.new.files, 2);
    assert_eq!(r.rows.len(), 2);
    assert_eq!(r.rows[0].parent, "");
    assert_eq!(paths(&r.rows[0].rows), ["a", "b"]);
    assert!(row(&r.rows[0].rows, "b").left_out);
    assert_eq!(r.rows[1].parent, "a");
    assert_eq!(paths(&r.rows[1].rows), [r"a\x", "a"]);
}

#[test]
fn a_row_with_something_left_out_below_is_partly_left_out() {
    let env = Env::new();
    make(&env.left, &["a/x/1.txt", "a/2.txt", "b/3.txt"]);
    env.view(Mode::Mirror);
    let r = env.core.set_left_out("a/x", true, &[]).unwrap();
    let a = row(&r.rows[0].rows, "a").clone();
    assert_eq!((a.new, a.partly_left_out, a.left_out), (1, true, false));
    assert!(!row(&r.rows[0].rows, "b").partly_left_out);
    // Leaving the whole folder out and putting it back keeps the untick inside.
    let r = env.core.set_left_out("a", true, &[]).unwrap();
    assert!(row(&r.rows[0].rows, "a").left_out);
    let r = env.core.set_left_out("a", false, &[]).unwrap();
    assert_eq!(*row(&r.rows[0].rows, "a"), a);
}

#[test]
fn folder_only_changes_reach_the_review_and_run() {
    let env = Env::new();
    make(&env.left, &["same.txt", "new/"]);
    make(&env.right, &["old/"]);
    std::fs::copy(env.left.join("same.txt"), env.right.join("same.txt")).unwrap();
    let r = env.view(Mode::Mirror).review;
    assert_eq!((r.new_folders.right, r.remove_folders.right), (1, 1));
    assert_eq!(r.write_files.right + r.remove_files.right, 0);
    assert!(r.differs);
    let done = env
        .core
        .sync(false, Box::new(|_| {}))
        .expect("a session is open");
    assert!(
        matches!(done, filesync_app::views::SyncOutcome::Done { .. }),
        "{done:?}"
    );
    assert!(env.right.join("new").is_dir() && !env.right.join("old").exists());
    assert!(!env.view(Mode::Mirror).review.differs);
}

#[test]
fn loose_files_toggle() {
    let env = Env::new();
    make(&env.left, &["x.txt", "y.txt"]);
    env.view(Mode::Mirror);
    let r = env.core.set_loose_files("", false, &[]).unwrap();
    assert_eq!(r.review.totals.new.files, 0);
    let loose = r.rows[0].rows.iter().find(|r| r.loose_files).unwrap();
    assert!(loose.left_out);
    let r = env.core.set_loose_files("", true, &[]).unwrap();
    assert_eq!(r.review.totals.new.files, 2);
}

#[test]
fn opt_in_only_for_deleted_on_right() {
    let env = Env::new();
    make(&env.left, &["a/1.txt", "b/2.txt"]);
    let req = CompareRequest {
        left: env.left.clone(),
        right: env.right.clone(),
        mode: Mode::Update,
        always_leave_out: vec![],
        find_moves: false,
        keep_old: true,
    };
    let c = env
        .core
        .engine
        .compare(&req, &|_| {}, &AtomicBool::new(false))
        .unwrap();
    let report = env
        .core
        .engine
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &Control::default(),
            &NullSink,
        )
        .unwrap();
    assert_eq!(report.counts.copied, 2);
    std::fs::remove_file(env.right.join("b").join("2.txt")).unwrap();
    let view = env.view(Mode::Update);
    assert_eq!(
        (view.review.deleted_on_right, view.review.totals.new.files),
        (1, 0)
    );
    let r = env.core.set_opted_in("b/2.txt", true, &[]).unwrap();
    assert_eq!(r.review.totals.new.files, 1);
    assert_eq!(
        env.core.set_opted_in("a/1.txt", true, &[]),
        Err(AppError::NotApplicable)
    );
    let r = env.core.set_opted_in("b/2.txt", false, &[]).unwrap();
    assert_eq!(r.review.totals.new.files, 0);
}

#[test]
fn kind_mismatch_conflict_cannot_be_resolved() {
    let env = Env::new();
    make(&env.left, &["x"]);
    make(&env.right, &["x/"]);
    env.view(Mode::TwoWay);
    let page = env.query("", 0, 10);
    assert_eq!(
        page.rows[0].note,
        Some(NoteView::Conflict {
            conflict: ConflictView::KindMismatch
        })
    );
    assert_eq!(
        env.core
            .set_resolution("x", Some(Resolution::KeepLeft), &[]),
        Err(AppError::NotApplicable)
    );
}

#[test]
fn keep_both_changes_the_action() {
    let env = Env::new();
    write(&env.left, "n.txt", b"left");
    write(&env.right, "n.txt", b"the right side");
    let view = env.view(Mode::TwoWay);
    assert_eq!(view.review.totals.conflicts, 1);
    let r = env
        .core
        .set_resolution("n.txt", Some(Resolution::KeepBoth), &[])
        .unwrap();
    assert_eq!(r.review.totals.conflicts, 0);
    let page = env.query("n.txt", 0, 10);
    assert_eq!(page.rows.len(), 1);
    assert_eq!(page.rows[0].path, "n.txt");
    assert_eq!(page.rows[0].action, ActionView::KeepBoth);
    assert_eq!(page.rows[0].resolution, Some(Resolution::KeepBoth));
    // None takes the resolution away again.
    let r = env.core.set_resolution("n.txt", None, &[]).unwrap();
    assert_eq!(r.review.totals.conflicts, 1);
    assert_eq!(env.query("n.txt", 0, 10).rows[0].resolution, None);
}

#[test]
fn rejects_unsafe_paths() {
    let env = Env::new();
    make(&env.left, &["a/1.txt", "b/2.txt"]);
    env.view(Mode::Mirror);
    let bad = |e: Option<AppError>| matches!(e, Some(AppError::BadPath { .. }));
    assert!(bad(env.core.folder_rows("../x").err()));
    assert!(bad(env.core.set_left_out("a/../b", true, &[]).err()));
    assert!(bad(env.core.set_left_out("C:/x", true, &[]).err()));
    // A bad `expanded` entry refuses the whole change.
    assert!(bad(env.core.set_left_out("a", true, &["..".into()]).err()));
    assert!(!row(&env.core.folder_rows("").unwrap(), "a").left_out);
}

/// The current platform, counting `space` calls.
struct CountingPlatform {
    inner: Arc<dyn Platform>,
    space_calls: AtomicUsize,
}

impl Platform for CountingPlatform {
    fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
        self.inner.resolve(path)
    }
    fn locate(&self, loc: &Location) -> Option<PathBuf> {
        self.inner.locate(loc)
    }
    fn space(&self, path: &Path) -> io::Result<Space> {
        self.space_calls.fetch_add(1, Ordering::SeqCst);
        self.inner.space(path)
    }
    fn devices(&self) -> Vec<Device> {
        self.inner.devices()
    }
    fn keep_awake(&self, _: bool) -> io::Result<AwakeGuard> {
        self.inner.keep_awake(false)
    }
    fn eject(&self, path: &Path) -> Result<(), filesync_engine::EjectError> {
        self.inner.eject(path)
    }
}

#[test]
fn free_space_is_read_once() {
    let counting = Arc::new(CountingPlatform {
        inner: platform::current(),
        space_calls: AtomicUsize::new(0),
    });
    let env = Env::with_platform(counting.clone());
    make(&env.left, &["a/1.txt", "b/2.txt"]);
    let view = env.view(Mode::Mirror);
    assert!(view.review.free_bytes.right.is_some());
    for left_out in [true, false, true] {
        env.core.set_left_out("a", left_out, &[]).unwrap();
    }
    assert_eq!(counting.space_calls.load(Ordering::SeqCst), 2);
}

#[test]
fn query_pages_and_search() {
    let env = Env::new();
    let names: Vec<String> = (0..30).map(|i| format!("file-{i}.txt")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    make(&env.left, &names);
    env.view(Mode::Mirror);
    let page = env.query("", 10, 5);
    assert_eq!((page.rows.len(), page.total), (5, 30));
    assert!(env.query("", 0, 10_000).rows.len() <= 500);
    let page = env.query("file-2", 0, 100);
    // file-2 and file-20 to file-29.
    assert_eq!(page.total, 11);
    assert!(page.rows.iter().all(|r| r.path.contains("file-2")));
}

#[test]
fn the_file_list_is_a_tree_whose_folders_close() {
    let env = Env::new();
    make(&env.left, &["Docs/in/a.txt", "Docs/b.txt", "c.txt"]);
    env.view(Mode::Mirror);
    let page = env.query("", 0, 10);
    let rows: Vec<_> = page
        .rows
        .iter()
        .map(|r| (r.path.as_str(), r.depth, r.parent))
        .collect();
    assert_eq!(
        rows,
        [
            ("Docs", 0, None),
            (r"Docs\in", 1, Some(0)),
            (r"Docs\in\a.txt", 2, Some(1)),
            (r"Docs\b.txt", 1, Some(0)),
            ("c.txt", 0, None),
        ]
    );
    // A row's key closes it.
    let closed = |open, toggled: &[&str]| {
        env.core
            .query_items(&ItemQueryView {
                categories: vec![],
                search: String::new(),
                open,
                toggled: toggled.iter().map(|k| k.to_string()).collect(),
                offset: 0,
                limit: 10,
            })
            .unwrap()
    };
    let page = closed(true, &[&page.rows[1].key]);
    assert_eq!((page.total, page.found), (4, 5));
    let folder = page.rows[1].folder.as_ref().unwrap();
    assert_eq!((folder.open, folder.files), (false, 1));
    assert_eq!(closed(false, &[]).total, 2);

    env.core.set_left_out("docs", true, &[]).unwrap();
    let page = env.query("", 0, 10);
    assert!(!page.rows[0].included && !page.rows[0].folder_left_out);
    assert!(page.rows[1].folder_left_out);
}

#[test]
fn query_limit_is_capped_at_500() {
    let env = Env::new();
    for i in 0..600 {
        std::fs::write(env.left.join(format!("f{i}.txt")), b"x").unwrap();
    }
    env.view(Mode::Mirror);
    let page = env.query("", 0, 10_000);
    assert_eq!((page.rows.len(), page.total), (500, 600));
}

#[test]
fn settings_names_are_left_out() {
    let env = Env::new();
    make(&env.left, &["node_modules/x.js", "a/1.txt"]);
    env.core
        .settings
        .lock()
        .unwrap()
        .add("node_modules")
        .unwrap();
    let view = env.view(Mode::Mirror);
    assert!(view.rows.iter().all(|r| r.path != "node_modules"));
    assert_eq!(paths(&view.rows), ["a"]);
    assert_eq!(view.review.totals.new.files, 1);
}

/// Leave-out names that don't apply are never passed over in silence.
#[cfg(windows)]
#[test]
fn a_compare_without_the_settings_names_says_so_until_they_are_back() {
    use std::os::windows::fs::OpenOptionsExt;
    let env = Env::new();
    make(&env.left, &["node_modules/x.js", "a/1.txt"]);
    let file = env._tmp.path().join("data/settings.json");
    let names = r#"{"version":1,"alwaysLeaveOut":["node_modules"]}"#;
    std::fs::write(&file, names).unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&file)
        .unwrap();
    // FastFileSync starts while something else holds the file.
    let core = AppCore::new(
        env._tmp.path().join("data"),
        platform::current(),
        Arc::new(RealFs),
    );
    let env = Env { core, ..env };
    let view = env.view(Mode::Mirror);
    assert_eq!(view.settings_problem, Some(SettingsProblem::Unreadable));
    assert_eq!(paths(&view.rows), ["a", "node_modules"]);
    drop(held);
    let view = env.view(Mode::Mirror);
    assert_eq!(view.settings_problem, None);
    assert_eq!(paths(&view.rows), ["a"]);
}

/// Another drive can get the letter of the one that was on screen.
#[test]
fn overwriting_is_only_for_the_folders_that_were_shown() {
    let env = Env::new();
    let CompareView { sides, .. } = env.view(Mode::Mirror);
    let shown = Sides {
        left: sides.left.place,
        right: sides.right.place,
    };
    let other = Sides {
        right: "vol:00000001/r".to_string(),
        ..shown.clone()
    };
    let compare = |places: &Sides<String>, keep_old: bool| {
        let options = TransferOptions {
            keep_old,
            check_copies: false,
        };
        let (left, right) = (s(&env.left), s(&env.right));
        env.core
            .compare_shown(left, right, Some(places), Mode::Update, options, &|_| {})
            .unwrap()
    };
    let out = compare(&other, false);
    assert_eq!(out, CompareOutcome::OtherDrive { side: Side::Right });
    let recent = env.recent();
    assert_eq!(recent[0].mode, Mode::Mirror, "nothing was remembered");
    assert_eq!(recent[0].right.place, shown.right);
    for (places, keep_old) in [(&other, true), (&shown, false)] {
        let out = compare(places, keep_old);
        assert!(matches!(out, CompareOutcome::Compared { .. }), "{out:?}");
    }
}
