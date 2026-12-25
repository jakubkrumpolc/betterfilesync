//! Plan and run a sync between two test folders, directly or through the
//! [`Engine`] facade.

use super::scan_ok;
use chrono::Local;
use filesync_engine::compare::{Action, Comparison, compare};
use filesync_engine::exec::{Control, Event, EventSink, ExecOptions, NullSink, RunReport, execute};
use filesync_engine::fs::{Fs, RealFs};
use filesync_engine::model::{Kind, Mode, PerSide};
use filesync_engine::plan::{Plan, PlanOptions, build_plan};
use filesync_engine::platform::Platform;
use filesync_engine::restore::RestoreBin;
use filesync_engine::selection::Selection;
use filesync_engine::state::{PairState, StateEntry};
use filesync_engine::{CompareRequest, Compared, Engine};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// Scans both folders, compares them and builds the plan, with the labels
/// "This PC" and "HOMENAS".
pub fn plan_for(
    l: &Path,
    r: &Path,
    mode: Mode,
    sel: &Selection,
    state: Option<&PairState>,
) -> (Comparison, Plan) {
    let cmp = compare(mode, scan_ok(l), scan_ok(r), state);
    let opts = PlanOptions {
        labels: PerSide::new("This PC".into(), "HOMENAS".into()),
    };
    let plan = build_plan(&cmp, sel, &opts);
    (cmp, plan)
}

/// Runs `plan` with a restore bin per side, both started now.
pub fn exec(
    l: &Path,
    r: &Path,
    plan: &Plan,
    fs: &dyn Fs,
    opts: &ExecOptions,
    control: &Control,
    sink: &dyn EventSink,
) -> RunReport {
    let now = Local::now();
    let roots = PerSide::new(l.to_path_buf(), r.to_path_buf());
    let bins = PerSide::new(RestoreBin::new(l, now), RestoreBin::new(r, now));
    execute(plan, &roots, fs, &bins, opts, control, sink)
}

/// Plans with the default selection and no stored state, then runs on the real disk.
pub fn sync_simple(l: &Path, r: &Path, mode: Mode) -> RunReport {
    let (_, plan) = plan_for(l, r, mode, &Selection::default(), None);
    exec(
        l,
        r,
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    )
}

/// The state a Two-way run would store when both folders were in sync as
/// they are now: every key present on both sides with the same kind and, for
/// files, the same content.
pub fn state_from_scan(l: &Path, r: &Path) -> PairState {
    let (lt, rt) = (scan_ok(l), scan_ok(r));
    let entries = lt
        .entries
        .into_iter()
        .filter_map(|(k, le)| {
            let re = rt.entries.get(&k)?;
            let same =
                le.kind == re.kind && (le.kind == Kind::Dir || le.meta.same_content(&re.meta));
            same.then(|| {
                let entry = StateEntry {
                    path: le.path,
                    kind: le.kind,
                    left: le.meta,
                    right: re.meta,
                };
                (k, entry)
            })
        })
        .collect();
    PairState {
        written_by: Mode::TwoWay,
        entries,
        exact: true,
    }
}

pub type Hook = Box<dyn Fn(&Event) + Send + Sync>;

/// Stores every event and calls the hook, if any, after storing it.
#[derive(Default)]
pub struct Recorder {
    events: Mutex<Vec<Event>>,
    hook: Option<Hook>,
}

impl Recorder {
    pub fn with_hook(hook: impl Fn(&Event) + Send + Sync + 'static) -> Recorder {
        Recorder {
            events: Mutex::default(),
            hook: Some(Box::new(hook)),
        }
    }

    pub fn events(&self) -> Vec<Event> {
        self.events.lock().unwrap().clone()
    }

    pub fn count(&self, pred: impl Fn(&Event) -> bool) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .filter(|e| pred(e))
            .count()
    }

    /// Index of the first matching event. Panics when none matches.
    pub fn position(&self, pred: impl Fn(&Event) -> bool) -> usize {
        self.events
            .lock()
            .unwrap()
            .iter()
            .position(pred)
            .expect("no recorded event matches")
    }
}

impl EventSink for Recorder {
    fn emit(&self, e: Event) {
        self.events.lock().unwrap().push(e.clone());
        if let Some(hook) = &self.hook {
            hook(&e);
        }
    }
}

/// Temporary `data`, `left` and `right` folders, and an engine whose data
/// folder is `data`.
pub struct Env {
    pub engine: Engine,
    left: PathBuf,
    right: PathBuf,
    data: PathBuf,
    find_moves: bool,
    keep_old: bool,
    _dir: TempDir,
}

impl Env {
    /// With the real platform and file system, through `Engine::new`.
    pub fn new() -> Env {
        Env::build(Engine::new)
    }

    /// With `platform` and the real file system.
    pub fn with_platform(platform: Arc<dyn Platform>) -> Env {
        Env::build(|data| Engine::with_parts(data, platform, Arc::new(RealFs)))
    }

    fn build(engine: impl FnOnce(PathBuf) -> Engine) -> Env {
        let dir = tempfile::tempdir().unwrap();
        let [data, left, right] = ["data", "left", "right"].map(|name| {
            let p = dir.path().join(name);
            std::fs::create_dir(&p).unwrap();
            p
        });
        Env {
            engine: engine(data.clone()),
            left,
            right,
            data,
            find_moves: false,
            keep_old: true,
            _dir: dir,
        }
    }

    /// Compares recognise moved files from now on.
    pub fn finding_moves(mut self) -> Env {
        self.find_moves = true;
        self
    }

    /// Its compares ask for syncs that don't keep old versions.
    pub fn overwriting(mut self) -> Env {
        self.keep_old = false;
        self
    }

    pub fn left(&self) -> &Path {
        &self.left
    }

    pub fn right(&self) -> &Path {
        &self.right
    }

    pub fn data(&self) -> &Path {
        &self.data
    }

    pub fn compare(&self, mode: Mode) -> Compared {
        self.compare_between(&self.left, &self.right, mode)
    }

    /// Compares with the folders exchanged: `right()` on the left.
    pub fn compare_swapped(&self, mode: Mode) -> Compared {
        self.compare_between(&self.right, &self.left, mode)
    }

    fn compare_between(&self, left: &Path, right: &Path, mode: Mode) -> Compared {
        let req = CompareRequest {
            left: left.to_path_buf(),
            right: right.to_path_buf(),
            mode,
            always_leave_out: Vec::new(),
            find_moves: self.find_moves,
            keep_old: self.keep_old,
        };
        self.engine
            .compare(&req, &|_| {}, &AtomicBool::new(false))
            .unwrap()
    }

    /// Syncs, confirmed, with the default options.
    pub fn sync(&self, c: &Compared, sel: &Selection) -> RunReport {
        self.engine
            .sync(
                c,
                sel,
                true,
                &ExecOptions::default(),
                &Control::default(),
                &NullSink,
            )
            .unwrap()
    }

    /// A fresh compare finds nothing to copy, replace, remove or rename.
    pub fn assert_nothing_left_to_do(&self, mode: Mode) {
        let c = self.compare(mode);
        let sel = Selection::default();
        let (s, _) = self.engine.check(&c, &sel);
        let t = s.totals;
        assert_eq!(
            (t.new.files, t.changed.files, t.remove.files),
            (0, 0, 0),
            "{mode:?}: totals {t:?}"
        );
        // Totals count files only; this catches folders too.
        let pending: Vec<(&str, Action)> = c
            .comparison
            .items
            .values()
            .map(|i| (i.path.as_str(), sel.effective_action(i)))
            .filter(|(_, a)| *a != Action::Nothing)
            .collect();
        assert!(pending.is_empty(), "{mode:?}: still to do {pending:?}");
    }
}
