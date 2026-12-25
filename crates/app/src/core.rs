//! `AppCore`: the compare session behind the Tauri commands. Tauri shares
//! it across threads, so all state sits behind mutexes.
//!
//! Lock order: when more than one lock is held, take `session`, then
//! `recent`, then `history`, then `settings`. `running` (the sync's controls) may be taken
//! while `session` is held, and no other lock is taken while it is held. No
//! lock is held while `Engine::compare` or a sync runs, nor while sync
//! progress is sent: a compare or a sync can take minutes, and the controls
//! (or the progress callback) must be able to use the core meanwhile. The
//! sync lives in the `sync` submodule.

use crate::history::HistoryStore;
use crate::live::LiveRun;
use crate::recent::RecentStore;
use crate::session::Session;
use crate::settings::SettingsStore;
use crate::views::{
    AppError, CompareOutcome, CompareView, FolderRowView, ItemPage, ItemQueryView, SelectionResult,
    Sides, TransferOptions, item_page, side_view,
};
use filesync_engine::fs::{Fs, RealFs};
use filesync_engine::tree::{TreeQuery, query_tree};
use filesync_engine::{
    CompareError, CompareRequest, Compared, ConflictKind, Engine, Key, Mode, Note, Platform,
    RelPath, Resolution, ScanProgress, Selection, Side, platform,
};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

mod history;
mod sync;

/// The most rows one `query_items` call returns.
pub const QUERY_LIMIT_MAX: u32 = 500;

/// A folder path or key the interface sent, as a path inside the sync root.
/// Takes `\` and `/` as separators (a row's display path or its key); `""`
/// is the root. Refuses, with `BadPath`, a `.` or `..` part, a `:` anywhere
/// and a leading `\\` or `//`.
pub fn checked_rel(s: &str) -> Result<RelPath, AppError> {
    let bad = || AppError::BadPath {
        path: s.to_string(),
    };
    let slashed = s.replace('\\', "/");
    if slashed.starts_with("//") || slashed.contains(':') {
        return Err(bad());
    }
    let mut parts = Vec::new();
    for part in slashed.split('/').filter(|p| !p.is_empty()) {
        if part == "." || part == ".." {
            return Err(bad());
        }
        parts.push(part);
    }
    Ok(RelPath::new(&parts.join("/")))
}

/// A panic in one command must not lock every later one out.
pub(crate) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

pub struct AppCore {
    pub engine: Engine,
    pub recent: Mutex<RecentStore>,
    pub settings: Mutex<SettingsStore>,
    pub(crate) history: Mutex<HistoryStore>,
    /// The last finished compare. A sync marks it `syncing` under this lock
    /// and clears the mark when it ends; while it is set, `compare` and the
    /// selection methods return `Busy`.
    session: Mutex<Option<Session>>,
    /// The running compare's cancel flag; each compare gets a new one.
    compare_cancel: Mutex<Arc<AtomicBool>>,
    /// The running sync's controls; `None` when no sync runs.
    running: Mutex<Option<sync::Running>>,
    /// The running sync as the interface shows it, or the last one until the
    /// next compare finishes.
    live: Mutex<Arc<LiveRun>>,
    /// The app is being replaced by a newer version: no sync may start. Set
    /// and looked at while `session` is held.
    updating: AtomicBool,
}

/// No sync starts while this is held; see [`AppCore::hold_syncs`].
pub struct SyncsHeld<'a>(&'a AppCore);

impl Drop for SyncsHeld<'_> {
    fn drop(&mut self) {
        let _session = lock(&self.0.session);
        self.0.updating.store(false, Ordering::Relaxed);
    }
}

impl AppCore {
    pub fn new(data_dir: PathBuf, platform: Arc<dyn Platform>, fs: Arc<dyn Fs>) -> AppCore {
        AppCore {
            engine: Engine::with_parts(data_dir.clone(), platform, fs),
            recent: Mutex::new(RecentStore::open(&data_dir)),
            settings: Mutex::new(SettingsStore::open(&data_dir)),
            history: Mutex::new(HistoryStore::open(&data_dir)),
            session: Mutex::new(None),
            compare_cancel: Mutex::new(Arc::new(AtomicBool::new(false))),
            running: Mutex::new(None),
            live: Mutex::default(),
            updating: AtomicBool::new(false),
        }
    }

    /// This computer's platform and the real file system.
    pub fn for_os(data_dir: PathBuf) -> AppCore {
        AppCore::new(data_dir, platform::current(), Arc::new(RealFs))
    }

    /// Keeps syncs from starting until the answer is dropped. `None` while
    /// one runs, or while they are held already.
    pub fn hold_syncs(&self) -> Option<SyncsHeld<'_>> {
        let session = lock(&self.session);
        if session.as_ref().is_some_and(|s| s.syncing) {
            return None;
        }
        let held = self.updating.swap(true, Ordering::Relaxed);
        // Not `then_some`: a second one made and dropped here would let syncs go.
        (!held).then(|| SyncsHeld(self))
    }

    fn syncing(&self) -> bool {
        lock(&self.session).as_ref().is_some_and(|s| s.syncing)
    }

    /// As [`AppCore::compare_shown`], for folders not looked at before.
    pub fn compare(
        &self,
        left: &str,
        right: &str,
        mode: Mode,
        options: TransferOptions,
        progress: &(dyn Fn(ScanProgress) + Sync),
    ) -> Result<CompareOutcome, AppError> {
        self.compare_shown(left, right, None, mode, options, progress)
    }

    /// Compares the two folders, leaving out the Settings names. A finished
    /// compare becomes the session: free space is read once here (ruling
    /// A3), the pair goes to the front of Recent, and the folders left out
    /// last time are left out again. A failed or cancelled compare keeps the
    /// previous session. A compare that a newer one has replaced counts as
    /// cancelled, even if it finished its scan. `shown` says which places the
    /// user saw behind the paths. Not keeping old versions was chosen for
    /// those, so with others there the compare counts for nothing.
    pub fn compare_shown(
        &self,
        left: &str,
        right: &str,
        shown: Option<&Sides<String>>,
        mode: Mode,
        options: TransferOptions,
        progress: &(dyn Fn(ScanProgress) + Sync),
    ) -> Result<CompareOutcome, AppError> {
        if self.syncing() {
            return Err(AppError::Busy);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        *lock(&self.compare_cancel) = Arc::clone(&cancel);
        let (always_leave_out, settings_problem, find_moves) = {
            let mut settings = lock(&self.settings);
            settings.refresh();
            (
                settings.names().to_vec(),
                settings.problem(),
                settings.choices().find_moves,
            )
        };
        let req = CompareRequest {
            left: PathBuf::from(left),
            right: PathBuf::from(right),
            mode,
            always_leave_out,
            find_moves,
            keep_old: options.keep_old,
        };
        let compared = match self.engine.compare(&req, progress, &cancel) {
            Ok(c) => c,
            Err(CompareError::Overlap) => return Ok(CompareOutcome::Overlap),
            Err(CompareError::Unreachable { side, detail }) => {
                return Ok(CompareOutcome::Unreachable { side, detail });
            }
            Err(CompareError::Cancelled) => return Ok(CompareOutcome::Cancelled),
        };
        if let Some(shown) = shown.filter(|_| !options.keep_old) {
            let other = |side: Side, shown: &String| {
                (compared.sides.get(side).location.id() != *shown).then_some(side)
            };
            if let Some(side) =
                other(Side::Left, &shown.left).or_else(|| other(Side::Right, &shown.right))
            {
                return Ok(CompareOutcome::OtherDrive { side });
            }
        }
        let free = self.engine.room(&compared);
        let mut slot = lock(&self.session);
        // The engine looks at the flag only while it waits and scans, and a
        // newer compare has its own flag. Checked under the session lock, so
        // a newer compare can only store after this one. Lock order: session,
        // then compare_cancel.
        if cancel.load(Ordering::Relaxed) || !Arc::ptr_eq(&cancel, &lock(&self.compare_cancel)) {
            return Ok(CompareOutcome::Cancelled);
        }
        // A sync of the previous compare may have started meanwhile.
        if slot.as_ref().is_some_and(|s| s.syncing) {
            return Err(AppError::Busy);
        }
        let (recent_id, left_out, recent_problem) = self.remember(&compared, options);
        let session = Session {
            compared: Arc::new(compared),
            selection: Selection {
                left_out,
                ..Selection::default()
            },
            check_copies: options.check_copies,
            free,
            recent_id,
            last_report: None,
            syncing: false,
        };
        let sides = &session.compared.sides;
        let view = CompareView {
            mode,
            options,
            sides: Sides {
                left: side_view(&sides.left),
                right: side_view(&sides.right),
            },
            review: session.review(),
            rows: session.rows(&RelPath::root()),
            settings_problem,
            recent_problem,
        };
        *slot = Some(session);
        *lock(&self.live) = Arc::default();
        Ok(CompareOutcome::Compared { view })
    }

    /// Stops the running compare, which then returns `Cancelled`.
    pub fn cancel_compare(&self) {
        lock(&self.compare_cancel).store(true, Ordering::Relaxed);
    }

    /// Puts the pair at the front of Recent. Returns its id, the keys left
    /// out last time, skipping any that fail `checked_rel` and the root, and
    /// why Recent couldn't be saved. That must not stop a compare; the
    /// choices are then only not remembered.
    fn remember(
        &self,
        c: &Compared,
        options: TransferOptions,
    ) -> (String, BTreeSet<Key>, Option<String>) {
        let (left, right) = (&c.sides.left, &c.sides.right);
        let mut recent = lock(&self.recent);
        let (id, problem) = match recent.upsert(left, right, c.mode, options, now_ms()) {
            Ok(id) => (id, None),
            Err(e) => {
                let id = RecentStore::pair_id(&left.location, &right.location);
                (id, Some(e.to_string()))
            }
        };
        let left_out = recent
            .find(&id)
            .map(|e| {
                e.left_out
                    .iter()
                    .filter_map(|k| checked_rel(k).ok())
                    .filter(|rel| *rel != RelPath::root())
                    .map(|rel| rel.key())
                    .collect()
            })
            .unwrap_or_default();
        (id, left_out, problem)
    }

    /// The folder rows under `parent` (a row's path; `""` is the root).
    pub fn folder_rows(&self, parent: &str) -> Result<Vec<FolderRowView>, AppError> {
        let parent = checked_rel(parent)?;
        let slot = lock(&self.session);
        let session = slot.as_ref().ok_or(AppError::NoSession)?;
        Ok(session.rows(&parent))
    }

    /// Checks `expanded`, applies `edit` to the session and returns the new
    /// review and rows. With `save_left_out`, the left-out keys go to Recent
    /// at once (ruling A4), best effort as in `remember`.
    fn change(
        &self,
        expanded: &[String],
        save_left_out: bool,
        edit: impl FnOnce(&mut Session) -> Result<(), AppError>,
    ) -> Result<SelectionResult, AppError> {
        let expanded = expanded
            .iter()
            .map(|shown| Ok((shown.clone(), checked_rel(shown)?)))
            .collect::<Result<Vec<_>, AppError>>()?;
        let mut slot = lock(&self.session);
        let session = slot.as_mut().ok_or(AppError::NoSession)?;
        if session.syncing {
            return Err(AppError::Busy);
        }
        edit(session)?;
        let mut result = session.result(&expanded);
        if save_left_out {
            let keys = session.left_out_keys();
            let options = session.options();
            let c = &session.compared;
            let mut recent = lock(&self.recent);
            // It is missing when the compare couldn't save it.
            let saved = match recent.find(&session.recent_id) {
                Some(_) => Ok(()),
                None => recent
                    .upsert(&c.sides.left, &c.sides.right, c.mode, options, now_ms())
                    .map(|_| ()),
            }
            .and_then(|()| recent.set_left_out(&session.recent_id, keys));
            result.recent_problem = saved.err().map(|e| e.to_string());
        }
        Ok(result)
    }

    /// Leaves out (or puts back) the item at `key` and everything under it.
    /// The root can't be left out: no row could put it back.
    pub fn set_left_out(
        &self,
        key: &str,
        left_out: bool,
        expanded: &[String],
    ) -> Result<SelectionResult, AppError> {
        let rel = checked_rel(key)?;
        self.change(expanded, true, |s| {
            if rel == RelPath::root() {
                return Err(AppError::NotApplicable);
            }
            let key = rel.key();
            if left_out {
                s.selection.left_out.insert(key);
            } else {
                s.selection.left_out.remove(&key);
            }
            Ok(())
        })
    }

    /// Leaves out (`included` false) or puts back the files directly in
    /// `parent` (a row's path).
    pub fn set_loose_files(
        &self,
        parent: &str,
        included: bool,
        expanded: &[String],
    ) -> Result<SelectionResult, AppError> {
        let parent = checked_rel(parent)?;
        self.change(expanded, true, |s| {
            s.selection
                .set_loose_files(&s.compared.comparison, &parent, included);
            Ok(())
        })
    }

    /// Copies back (or not) an item deleted on the right. Any other item is
    /// `NotApplicable`.
    pub fn set_opted_in(
        &self,
        key: &str,
        opted_in: bool,
        expanded: &[String],
    ) -> Result<SelectionResult, AppError> {
        let key = checked_rel(key)?.key();
        self.change(expanded, false, |s| {
            let item = s.compared.comparison.items.get(&key);
            if !item.is_some_and(|i| i.note == Some(Note::DeletedOnRight)) {
                return Err(AppError::NotApplicable);
            }
            if opted_in {
                s.selection.opted_in.insert(key);
            } else {
                s.selection.opted_in.remove(&key);
            }
            Ok(())
        })
    }

    /// Resolves a Two-way conflict; `None` takes the resolution away. Any
    /// other mode or item, and a file/folder conflict, is `NotApplicable`.
    pub fn set_resolution(
        &self,
        key: &str,
        resolution: Option<Resolution>,
        expanded: &[String],
    ) -> Result<SelectionResult, AppError> {
        let key = checked_rel(key)?.key();
        self.change(expanded, false, |s| {
            let note = s.compared.comparison.items.get(&key).and_then(|i| i.note.as_ref());
            let resolvable = s.compared.mode == Mode::TwoWay
                && matches!(note, Some(Note::Conflict(kind)) if *kind != ConflictKind::KindMismatch);
            if !resolvable {
                return Err(AppError::NotApplicable);
            }
            match resolution {
                Some(r) => s.selection.resolutions.insert(key, r),
                None => s.selection.resolutions.remove(&key),
            };
            Ok(())
        })
    }

    /// One page of the file list; at most [`QUERY_LIMIT_MAX`] rows.
    pub fn query_items(&self, q: &ItemQueryView) -> Result<ItemPage, AppError> {
        let slot = lock(&self.session);
        let session = slot.as_ref().ok_or(AppError::NoSession)?;
        let query = TreeQuery {
            categories: q.categories.clone(),
            search: q.search.clone(),
            open: q.open,
            // Looked up only, so a key that names nothing does no harm.
            toggled: q.toggled.iter().map(|k| RelPath::new(k).key()).collect(),
            offset: q.offset as usize,
            limit: q.limit.min(QUERY_LIMIT_MAX) as usize,
        };
        let sel = &session.selection;
        let page = query_tree(&session.compared.comparison, sel, &query);
        Ok(item_page(&page, sel))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::SyncOutcome;
    use filesync_engine::fs::RealFs;
    use filesync_engine::platform::{
        self, AwakeGuard, Device, EjectError, FolderRef, Location, Platform, Space,
    };
    use std::io;
    use std::path::Path;

    fn bad(s: &str) -> Result<RelPath, AppError> {
        Err(AppError::BadPath { path: s.into() })
    }

    #[test]
    fn checked_rel_accepts_both_separators() {
        assert_eq!(checked_rel(r"Photos\2024"), Ok(RelPath::new("Photos/2024")));
        assert_eq!(checked_rel("photos/2024"), Ok(RelPath::new("photos/2024")));
        assert_eq!(checked_rel(""), Ok(RelPath::root()));
        assert_eq!(checked_rel(r"a\b\"), Ok(RelPath::new("a/b")));
        assert_eq!(checked_rel("a//b"), Ok(RelPath::new("a/b")));
        assert_eq!(checked_rel("...x"), Ok(RelPath::new("...x")));
    }

    #[test]
    fn checked_rel_rejects_unsafe_paths() {
        for s in [
            "..",
            ".",
            "../x",
            r"a\..\b",
            "a/./b",
            "a/..",
            "C:/x",
            r"C:\x",
            "a:b",
            r"\\srv\share",
            "//srv/share",
            r"\/srv",
            r"\\?\C:\x",
        ] {
            assert_eq!(checked_rel(s), bad(s), "input {s:?}");
        }
    }

    /// A core with a finished Mirror compare of `a/1.txt` onto an empty folder.
    fn compared_core() -> (tempfile::TempDir, AppCore) {
        let tmp = tempfile::tempdir().unwrap();
        let (left, right) = (tmp.path().join("l"), tmp.path().join("r"));
        std::fs::create_dir_all(left.join("a")).unwrap();
        std::fs::create_dir_all(&right).unwrap();
        std::fs::write(left.join("a").join("1.txt"), b"1").unwrap();
        let core = AppCore::new(
            tmp.path().join("data"),
            platform::current(),
            Arc::new(RealFs),
        );
        let out = core
            .compare(
                left.to_str().unwrap(),
                right.to_str().unwrap(),
                Mode::Mirror,
                TransferOptions::default(),
                &|_| {},
            )
            .unwrap();
        assert!(matches!(out, CompareOutcome::Compared { .. }));
        (tmp, core)
    }

    fn query() -> ItemQueryView {
        ItemQueryView {
            categories: vec![],
            search: String::new(),
            open: true,
            toggled: vec![],
            offset: 0,
            limit: 10,
        }
    }

    #[test]
    fn nothing_works_without_a_session() {
        let tmp = tempfile::tempdir().unwrap();
        let core = AppCore::for_os(tmp.path().to_path_buf());
        let none = Some(AppError::NoSession);
        assert_eq!(core.folder_rows("").err(), none);
        assert_eq!(core.set_left_out("a", true, &[]).err(), none);
        assert_eq!(core.set_loose_files("", false, &[]).err(), none);
        assert_eq!(core.set_opted_in("a", true, &[]).err(), none);
        assert_eq!(core.set_resolution("a", None, &[]).err(), none);
        assert_eq!(core.query_items(&query()).err(), none);
    }

    #[test]
    fn compare_and_selection_are_busy_while_syncing() {
        let (tmp, core) = compared_core();
        core.session.lock().unwrap().as_mut().unwrap().syncing = true;
        let busy = Some(AppError::Busy);
        assert_eq!(core.set_left_out("a", true, &[]).err(), busy);
        assert_eq!(core.set_loose_files("", false, &[]).err(), busy);
        assert_eq!(core.set_opted_in("a/1.txt", true, &[]).err(), busy);
        assert_eq!(core.set_resolution("a/1.txt", None, &[]).err(), busy);
        let (l, r) = (tmp.path().join("l"), tmp.path().join("r"));
        assert_eq!(
            core.compare(
                l.to_str().unwrap(),
                r.to_str().unwrap(),
                Mode::Mirror,
                TransferOptions::default(),
                &|_| {}
            )
            .err(),
            busy
        );
        // Reading is still fine, and nothing changed.
        let rows = core.folder_rows("").unwrap();
        assert!(!rows[0].left_out);
        assert_eq!(core.query_items(&query()).unwrap().total, 2);
    }

    #[test]
    fn the_root_cannot_be_left_out() {
        let (_tmp, core) = compared_core();
        assert_eq!(
            core.set_left_out("", true, &[]),
            Err(AppError::NotApplicable)
        );
        assert_eq!(
            core.set_left_out(r"\", true, &[]),
            Err(AppError::NotApplicable)
        );
    }

    #[test]
    fn opt_in_and_resolution_need_a_known_item() {
        let (_tmp, core) = compared_core();
        let na = Some(AppError::NotApplicable);
        assert_eq!(core.set_opted_in("missing", true, &[]).err(), na);
        // Not Two-way, and not a conflict.
        assert_eq!(
            core.set_resolution("a/1.txt", Some(Resolution::KeepLeft), &[])
                .err(),
            na
        );
    }

    #[test]
    fn expanded_rows_echo_the_path_and_list_the_root_once() {
        let (_tmp, core) = compared_core();
        let r = core
            .set_left_out("a", false, &["".into(), "A".into()])
            .unwrap();
        let parents: Vec<&str> = r.rows.iter().map(|u| u.parent.as_str()).collect();
        assert_eq!(parents, ["", "A"]);
        assert_eq!(r.rows[1].rows.len(), 1);
        assert!(r.rows[1].rows[0].loose_files);
    }

    #[test]
    fn untick_is_saved_to_recent_at_once() {
        let (_tmp, core) = compared_core();
        core.set_left_out("A", true, &[]).unwrap();
        let id = core
            .session
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .recent_id
            .clone();
        assert_eq!(
            core.recent.lock().unwrap().find(&id).unwrap().left_out,
            ["a"]
        );
        core.set_left_out("a", false, &[]).unwrap();
        assert!(
            core.recent
                .lock()
                .unwrap()
                .find(&id)
                .unwrap()
                .left_out
                .is_empty()
        );
    }

    /// The real platform, with something to run when free space is first
    /// read: after a compare's last look at its cancel flag in the engine,
    /// and before it is stored.
    struct HookedPlatform {
        real: Arc<dyn Platform>,
        on_space: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl Platform for HookedPlatform {
        fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
            self.real.resolve(path)
        }
        fn locate(&self, loc: &Location) -> Option<PathBuf> {
            self.real.locate(loc)
        }
        fn space(&self, path: &Path) -> io::Result<Space> {
            let hook = lock(&self.on_space).take();
            if let Some(hook) = hook {
                hook();
            }
            self.real.space(path)
        }
        fn devices(&self) -> Vec<Device> {
            self.real.devices()
        }
        fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard> {
            self.real.keep_awake(screen)
        }
        fn eject(&self, path: &Path) -> Result<(), EjectError> {
            self.real.eject(path)
        }
    }

    /// `name`/l with one file, and an empty `name`/r.
    fn pair(tmp: &Path, name: &str) -> (String, String) {
        let (left, right) = (tmp.join(name).join("l"), tmp.join(name).join("r"));
        std::fs::create_dir_all(&left).unwrap();
        std::fs::create_dir_all(&right).unwrap();
        std::fs::write(left.join(format!("{name}.txt")), b"1").unwrap();
        let text = |p: PathBuf| p.to_str().unwrap().to_string();
        (text(left), text(right))
    }

    #[test]
    fn a_superseded_compare_never_replaces_the_newer_one() {
        let tmp = tempfile::tempdir().unwrap();
        let core = AppCore::for_os(tmp.path().join("data"));
        let (old, new) = (pair(tmp.path(), "old"), pair(tmp.path(), "new"));
        let started = AtomicBool::new(false);
        // The newer compare runs from start to end inside the older one's scan.
        let progress = |_: ScanProgress| {
            if !started.swap(true, Ordering::SeqCst) {
                let out = core.compare(
                    &new.0,
                    &new.1,
                    Mode::Mirror,
                    TransferOptions::default(),
                    &|_| {},
                );
                assert!(matches!(out, Ok(CompareOutcome::Compared { .. })));
            }
        };
        let out = core.compare(
            &old.0,
            &old.1,
            Mode::Mirror,
            TransferOptions::default(),
            &progress,
        );
        assert_eq!(out, Ok(CompareOutcome::Cancelled));

        let page = core.query_items(&query()).unwrap();
        assert_eq!(page.rows.len(), 1);
        assert_eq!(page.rows[0].path, "new.txt");
        let recent = lock(&core.recent).views(core.engine.platform());
        assert_eq!(recent.len(), 1);
        assert!(recent[0].left.short_path.ends_with("l"));
        assert!(recent[0].left.path.as_deref().unwrap().contains("new"));
    }

    #[test]
    fn a_compare_cancelled_after_its_scan_stores_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let platform = Arc::new(HookedPlatform {
            real: platform::current(),
            on_space: Mutex::new(None),
        });
        let core = Arc::new(AppCore::new(
            tmp.path().join("data"),
            Arc::clone(&platform) as Arc<dyn Platform>,
            Arc::new(RealFs),
        ));
        let (left, right) = pair(tmp.path(), "p");
        let cancel = Arc::clone(&core);
        *lock(&platform.on_space) = Some(Box::new(move || cancel.cancel_compare()));

        let out = core.compare(
            &left,
            &right,
            Mode::Mirror,
            TransferOptions::default(),
            &|_| {},
        );

        assert_eq!(out, Ok(CompareOutcome::Cancelled));
        assert_eq!(core.folder_rows("").err(), Some(AppError::NoSession));
        assert!(lock(&core.recent).views(core.engine.platform()).is_empty());
    }

    #[test]
    fn a_cancel_during_the_engines_checks_wins_over_what_they_found() {
        let tmp = tempfile::tempdir().unwrap();
        let platform = Arc::new(HookedPlatform {
            real: platform::current(),
            on_space: Mutex::new(None),
        });
        let core = Arc::new(AppCore::new(
            tmp.path().join("data"),
            Arc::clone(&platform) as Arc<dyn Platform>,
            Arc::new(RealFs),
        ));
        let (left, right) = pair(tmp.path(), "p");
        for i in 0..5 {
            std::fs::write(Path::new(&right).join(format!("{i}.txt")), b"1").unwrap();
        }
        core.compare(
            &left,
            &right,
            Mode::Mirror,
            TransferOptions::default(),
            &|_| {},
        )
        .unwrap();
        // Without a cancel this removal needs a confirmation.
        let out = core.sync(false, Box::new(|_| {}));
        assert!(matches!(out, Ok(SyncOutcome::NeedsConfirmation { .. })));

        let cancel = Arc::clone(&core);
        *lock(&platform.on_space) = Some(Box::new(move || cancel.cancel_sync()));
        let out = core.sync(false, Box::new(|_| {}));
        assert_eq!(out, Ok(SyncOutcome::CancelledBeforeStart));
        assert!(!core.is_syncing());
    }
}
