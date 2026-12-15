//! Plan and run a sync between two test folders.

use super::scan_ok;
use chrono::Local;
use filesync_engine::compare::{Comparison, compare};
use filesync_engine::exec::{Control, Event, EventSink, ExecOptions, NullSink, RunReport, execute};
use filesync_engine::fs::{Fs, RealFs};
use filesync_engine::model::{Kind, Mode, PerSide};
use filesync_engine::plan::{Plan, PlanOptions, build_plan};
use filesync_engine::restore::RestoreBin;
use filesync_engine::selection::Selection;
use filesync_engine::state::{PairState, StateEntry};
use std::path::Path;
use std::sync::Mutex;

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

/// The state a run would store when both folders were in sync as they are
/// now: every key present on both sides with the same kind and, for files,
/// the same content.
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
    PairState { entries }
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
