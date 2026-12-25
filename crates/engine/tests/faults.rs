//! A fault at every filesystem call of a sync, in every mode. However a run
//! ends, no half-written file sits under a real name, no data is lost, and a
//! normal sync afterwards converges.

mod support;

use filesync_engine::paths::long_path;
use filesync_engine::platform;
use filesync_engine::restore::RESTORE_DIR;
use filesync_engine::{
    Action, Compared, Control, Engine, Event, ExecOptions, Mode, Note, OpOutcome, PerSide, RunEnd,
    RunReport, Selection,
};
use std::any::Any;
use std::collections::HashSet;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use support::fakes::{Call, Fault, FaultyFs};
use support::fixtures::all_differences;
use support::invariants::*;
use support::run::{Env, Recorder};
use support::*;

const FAULTS: [Fault; 3] = [Fault::DiskFull, Fault::Drop, Fault::Io];

/// One copy worker, so call `k` is the same call in every run.
fn one_worker() -> ExecOptions {
    ExecOptions {
        parallel_copies: 1,
        retry_every: Duration::from_millis(10),
        ..ExecOptions::default()
    }
}

/// Syncs `c` with the default selection through an engine on `fs` that
/// shares `env`'s data folder. On a lost connection the user gives up: the
/// sink cancels the run.
fn sync_on(env: &Env, fs: Arc<FaultyFs>, c: &Compared) -> RunReport {
    sync_with(env, fs, c, &one_worker())
}

fn sync_with(env: &Env, fs: Arc<FaultyFs>, c: &Compared, opts: &ExecOptions) -> RunReport {
    let engine = Engine::with_parts(env.data().to_path_buf(), platform::current(), fs);
    let control = Arc::new(Control::default());
    let c2 = control.clone();
    let sink = Recorder::with_hook(move |e| {
        if matches!(e, Event::ConnectionLost { .. }) {
            c2.cancel()
        }
    });
    engine
        .sync(c, &Selection::default(), true, opts, &control, &sink)
        .unwrap()
}

/// What a fault matrix runs on.
#[derive(Clone, Copy)]
struct Case {
    mode: Mode,
    setup: fn(&Env),
    /// Recognise moved files, and check every copy.
    moves_and_checks: bool,
    /// Don't keep old versions.
    overwrite: bool,
}

impl Case {
    fn overwriting(self) -> Case {
        Case {
            overwrite: true,
            ..self
        }
    }

    fn env(&self) -> Env {
        let env = Env::new();
        let env = if self.overwrite {
            env.overwriting()
        } else {
            env
        };
        let env = if self.moves_and_checks {
            env.finding_moves()
        } else {
            env
        };
        (self.setup)(&env);
        env
    }

    fn sync(&self, env: &Env, fs: Arc<FaultyFs>) -> RunReport {
        let opts = ExecOptions {
            check_copies: self.moves_and_checks,
            ..one_worker()
        };
        sync_with(env, fs, &env.compare(self.mode), &opts)
    }
}

/// Syncs a fresh setup without a fault. Returns every call it made and the
/// roots it ran on.
fn calls_of(case: Case) -> (Vec<Call>, PerSide<PathBuf>) {
    let mode = case.mode;
    let env = case.env();
    let c = env.compare(mode);
    let fs = Arc::new(FaultyFs::new(usize::MAX, Fault::Io));
    let report = case.sync(&env, fs.clone());
    assert!(
        report.outcomes.iter().all(|o| *o == OpOutcome::Done),
        "{mode:?} without a fault: {:?}",
        report.outcomes
    );
    if mode != Mode::TwoWay {
        assert_no_engine_files(env.left());
    }
    // A move that turns out not to be one still keeps the old file.
    if case.overwrite && !case.moves_and_checks {
        assert_no_engine_files(env.left());
        assert_no_engine_files(env.right());
    }
    let roots = PerSide::new(c.sides.left.path.clone(), c.sides.right.path.clone());
    (fs.log(), roots)
}

/// `p` relative to its side, as `L:a/b` or `R:a/b`, with temporary names
/// shown as `<tmp>` and the restore run folder as `<restore>`.
fn shown(p: &Path, roots: &PerSide<PathBuf>) -> String {
    let p = long_path(p);
    for (tag, root) in [("L", &roots.left), ("R", &roots.right)] {
        let Ok(rel) = p.strip_prefix(long_path(root)) else {
            continue;
        };
        let mut parts = Vec::new();
        let mut names = rel.iter().map(|c| c.to_string_lossy().into_owned());
        while let Some(name) = names.next() {
            if name == RESTORE_DIR {
                names.next();
                parts.push("<restore>".to_string());
            } else if name.ends_with(".filesync-tmp") {
                parts.push("<tmp>".to_string());
            } else {
                parts.push(name);
            }
        }
        return format!("{tag}:{}", parts.join("/"));
    }
    p.display().to_string()
}

fn describe(call: &Call, roots: &PerSide<PathBuf>) -> String {
    let paths: Vec<String> = call.paths.iter().map(|p| shown(p, roots)).collect();
    format!("{} {}", call.method, paths.join(" -> "))
}

fn panic_message(e: &(dyn Any + Send)) -> String {
    e.downcast_ref::<String>()
        .cloned()
        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_else(|| "a panic without a message".to_string())
}

fn hashes(s: &Snapshot) -> HashSet<blake3::Hash> {
    s.files.values().map(|(_, h)| *h).collect()
}

/// One faulted sync of a fresh setup, then a normal one, with every check.
/// `fires_at` is the call the fault must hit, if any.
fn check_point(case: Case, k: usize, fault: Fault, fires_at: Option<usize>) {
    let mode = case.mode;
    let env = case.env();
    let known: HashSet<blake3::Hash> = all_hashes(env.left())
        .into_iter()
        .chain(all_hashes(env.right()))
        .collect();
    let (bl, br) = (Snapshot::take(env.left()), Snapshot::take(env.right()));
    let left_unchanged = || {
        if mode != Mode::TwoWay {
            assert_eq!(Snapshot::take(env.left()), bl, "the left changed");
            assert_no_engine_files(env.left());
        }
    };

    let fs = Arc::new(FaultyFs::new(k, fault));
    let report = case.sync(&env, fs.clone());
    assert_eq!(fs.fired(), fires_at, "the fault fired at another call");
    // A lost connection is given up, so the run is cancelled; a full disk
    // stops it; an I/O error skips one item.
    let ended_as_expected = match (fires_at, fault) {
        (None, _) | (Some(_), Fault::Io) => report.end == RunEnd::Completed,
        (Some(_), Fault::Drop) => report.end == RunEnd::Cancelled,
        (Some(_), Fault::DiskFull) => matches!(report.end, RunEnd::DiskFull { .. }),
    };
    assert!(
        ended_as_expected,
        "the run ended {:?}: {:?}",
        report.end, report.outcomes
    );
    // No half-written file sits under a real name.
    for root in [env.left(), env.right()] {
        for (path, h) in Snapshot::take(root).files.values() {
            assert!(
                known.contains(h),
                "{path} under {} has content no file had",
                root.display()
            );
        }
    }
    // Only a lost connection can keep a run from removing its temporary
    // files; the next run removes those.
    if fault != Fault::Drop {
        for root in [env.left(), env.right()] {
            let tmp = tmp_files(root);
            assert!(tmp.is_empty(), "the faulted run left {tmp:?}");
        }
    }
    left_unchanged();
    // A file being replaced is there at every moment, old or new.
    if case.overwrite {
        for root in [env.left(), env.right()] {
            let now = Snapshot::take(root);
            for path in bl.files.keys().filter(|k| br.files.contains_key(*k)) {
                let there = now.files.contains_key(path);
                assert!(there, "{path:?} is missing under {}", root.display());
            }
        }
    }

    // A normal sync afterwards converges.
    env.sync(&env.compare(mode), &Selection::default());
    if mode == Mode::Mirror {
        assert_mirrored(env.left(), env.right(), &[]);
    }
    left_unchanged();
    env.assert_nothing_left_to_do(mode);
    if case.overwrite {
        // What both sides had, if only at another path, both still have.
        let (had_l, had_r) = (hashes(&bl), hashes(&br));
        for root in [env.left(), env.right()] {
            let now = hashes(&Snapshot::take(root));
            let kept = had_l.intersection(&had_r).all(|h| now.contains(h));
            assert!(kept, "lost under {}", root.display());
        }
    } else {
        assert_no_data_lost(&bl, env.left());
        assert_no_data_lost(&br, env.right());
    }
    for root in [env.left(), env.right()] {
        let tmp = tmp_files(root);
        assert!(tmp.is_empty(), "temporary files left: {tmp:?}");
    }
    // `assert_nothing_left_to_do` can't see conflicts: the setups have none,
    // so a fault must not leave one either (ruling R14).
    let c = env.compare(mode);
    let conflicts: Vec<(&str, &Note)> = c
        .comparison
        .items
        .values()
        .filter_map(|i| match &i.note {
            Some(note @ Note::Conflict(_)) => Some((i.path.as_str(), note)),
            _ => None,
        })
        .collect();
    assert!(conflicts.is_empty(), "conflicts left: {conflicts:?}");
}

/// Spec: a fault at each call `k` of the sync, with each [`Fault`], must
/// keep every invariant (see [`check_point`]). One worker copies, so call
/// `k` is the same call in every run.
fn check_every_fault_point(case: Case) {
    let mode = case.mode;
    let started = Instant::now();
    let (log, roots) = calls_of(case);
    let n = log.len();
    let copies: Vec<usize> = (0..n).filter(|&i| log[i].method == "copy_to_tmp").collect();
    assert!(n >= 15 && !copies.is_empty(), "{mode:?}: only {n} calls");
    let shown = |i: usize| describe(&log[i], &roots);
    let mut failures = Vec::new();
    for k in 0..n {
        for fault in FAULTS {
            // A full disk hits the first copy at or after call `k`.
            let fires_at = match fault {
                Fault::DiskFull => copies.iter().copied().find(|&c| c >= k),
                Fault::Drop | Fault::Io => Some(k),
            };
            let checked =
                panic::catch_unwind(AssertUnwindSafe(|| check_point(case, k, fault, fires_at)));
            if let Err(e) = checked {
                failures.push(format!(
                    "{fault:?} at call {k} ({}): {}",
                    shown(k),
                    panic_message(&*e)
                ));
            }
        }
    }
    let mut methods = std::collections::BTreeMap::<&str, usize>::new();
    for call in &log {
        *methods.entry(call.method).or_default() += 1;
    }
    eprintln!(
        "{mode:?}: {n} calls {methods:?} x {} faults checked in {:.1?}",
        FAULTS.len(),
        started.elapsed()
    );
    assert!(
        failures.is_empty(),
        "{mode:?}: {} of {} fault points failed:\n{}",
        failures.len(),
        n * FAULTS.len(),
        failures.join("\n")
    );
}

/// Two-way: a synced base, then changes on both sides without conflicts.
fn two_way_changes(e: &Env) {
    for name in ["a.txt", "b.txt", "c.txt"] {
        write_file(e.left(), name, format!("{name} v1").as_bytes(), T0);
    }
    e.sync(&e.compare(Mode::TwoWay), &Selection::default());
    write_file(e.left(), "a.txt", b"a.txt v2, edited on the left", T0 + 100);
    write_file(
        e.right(),
        "b.txt",
        b"b.txt v2, edited on the right",
        T0 + 100,
    );
    std::fs::remove_file(e.right().join("c.txt")).unwrap();
    write_file(e.left(), "d.txt", b"d.txt, new on the left", T0);
}

#[test]
fn every_fault_point_is_safe_in_mirror() {
    check_every_fault_point(plain(Mode::Mirror, |e| {
        all_differences(e.left(), e.right())
    }));
}

#[test]
fn every_fault_point_is_safe_in_update() {
    check_every_fault_point(plain(Mode::Update, |e| {
        all_differences(e.left(), e.right())
    }));
}

#[test]
fn every_fault_point_is_safe_in_two_way() {
    check_every_fault_point(plain(Mode::TwoWay, two_way_changes));
}

fn plain(mode: Mode, setup: fn(&Env)) -> Case {
    Case {
        mode,
        setup,
        moves_and_checks: false,
        overwrite: false,
    }
}

#[test]
fn every_fault_point_is_safe_when_overwriting_in_mirror() {
    let case = plain(Mode::Mirror, |e| all_differences(e.left(), e.right()));
    check_every_fault_point(case.overwriting());
}

#[test]
fn every_fault_point_is_safe_when_overwriting_in_two_way() {
    check_every_fault_point(plain(Mode::TwoWay, two_way_changes).overwriting());
}

#[test]
fn every_fault_point_is_safe_when_overwriting_with_moves() {
    let mirror = moving(Mode::Mirror, |e| moved_files(e, Mode::Mirror));
    check_every_fault_point(mirror.overwriting());
}

/// After a sync: a folder renamed on the left, a file renamed in place, a
/// file replaced by another one that only looks moved, and a change. The
/// Two-way case has the renamed folder on the right.
fn moved_files(e: &Env, mode: Mode) {
    let (l, r) = (e.left(), e.right());
    for name in ["old/a.txt", "old/sub/b.txt", "name.txt", "changed.txt"] {
        write_file(l, name, format!("{name} v1").as_bytes(), T0);
    }
    write_file(l, "alike-1.bin", b"one content", T0 + 7);
    e.sync(&e.compare(mode), &Selection::default());
    let renamed = if mode == Mode::TwoWay { r } else { l };
    std::fs::rename(renamed.join("old"), renamed.join("new")).unwrap();
    std::fs::rename(l.join("name.txt"), l.join("other name.txt")).unwrap();
    std::fs::remove_file(l.join("alike-1.bin")).unwrap();
    write_file(l, "alike-2.bin", b"two content", T0 + 7);
    write_file(l, "changed.txt", b"changed.txt v2", T0 + 100);
}

fn moving(mode: Mode, setup: fn(&Env)) -> Case {
    Case {
        mode,
        setup,
        moves_and_checks: true,
        overwrite: false,
    }
}

#[test]
fn every_fault_point_is_safe_with_moves_in_mirror() {
    check_every_fault_point(moving(Mode::Mirror, |e| moved_files(e, Mode::Mirror)));
}

#[test]
fn every_fault_point_is_safe_with_moves_in_update() {
    check_every_fault_point(moving(Mode::Update, |e| moved_files(e, Mode::Update)));
}

#[test]
fn every_fault_point_is_safe_with_moves_in_two_way() {
    check_every_fault_point(moving(Mode::TwoWay, |e| moved_files(e, Mode::TwoWay)));
}

/// Update: `a.txt` and `b.txt` deleted on the right and left unticked, plus a
/// change and a new file that make copies.
fn update_with_deletions(env: &Env) {
    for name in ["a.txt", "b.txt", "c.txt"] {
        write_file(env.left(), name, name.as_bytes(), T0);
    }
    env.sync(&env.compare(Mode::Update), &Selection::default());
    for name in ["a.txt", "b.txt"] {
        std::fs::remove_file(env.right().join(name)).unwrap();
    }
    write_file(env.left(), "c.txt", b"c.txt, changed", T0 + 100);
    write_file(env.left(), "new.txt", b"new.txt", T0);
}

fn assert_still_deleted_on_right(env: &Env, after: &str) {
    let c = env.compare(Mode::Update);
    for name in ["a.txt", "b.txt"] {
        assert_eq!(
            act(&c.comparison, name),
            (Action::Nothing, Some(Note::DeletedOnRight)),
            "{name} after {after}"
        );
    }
}

#[test]
fn update_deletions_survive_a_cancelled_or_failed_run() {
    // Review Focus 4, through the facade.
    let env = Env::new();
    update_with_deletions(&env);
    let c = env.compare(Mode::Update);
    assert_still_deleted_on_right(&env, "the setup");
    let lines: Vec<String> = c
        .plan(&Selection::default())
        .ops
        .iter()
        .map(|o| o.kind.to_string())
        .collect();
    assert_eq!(lines, ["copy L->R c.txt (replace)", "copy L->R new.txt"]);
    // Cancelled as soon as the first op starts.
    let control = Arc::new(Control::default());
    let c2 = control.clone();
    let sink = Recorder::with_hook(move |e| {
        if matches!(e, Event::OpStarted { .. }) {
            c2.cancel()
        }
    });
    let report = env
        .engine
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &control,
            &sink,
        )
        .unwrap();
    assert_eq!(report.end, RunEnd::Cancelled);
    assert_eq!(report.outcomes, [OpOutcome::NotRun, OpOutcome::NotRun]);
    assert_still_deleted_on_right(&env, "a cancel");

    // Failed or cancelled by a fault at any call. A normal sync afterwards
    // does the rest and still leaves the deleted files alone.
    let (log, _) = calls_of(plain(Mode::Update, update_with_deletions));
    for k in 0..log.len() {
        for fault in FAULTS {
            let after = format!("{fault:?} at call {k}");
            let env = Env::new();
            update_with_deletions(&env);
            let fs = Arc::new(FaultyFs::new(k, fault));
            sync_on(&env, fs.clone(), &env.compare(Mode::Update));
            assert!(fault == Fault::DiskFull || fs.fired() == Some(k), "{after}");
            assert_still_deleted_on_right(&env, &after);
            env.sync(&env.compare(Mode::Update), &Selection::default());
            assert_still_deleted_on_right(&env, &format!("{after} and a normal sync"));
            assert_eq!(
                (read(env.right(), "c.txt"), read(env.right(), "new.txt")),
                (b"c.txt, changed".to_vec(), b"new.txt".to_vec()),
                "{after}"
            );
            env.assert_nothing_left_to_do(Mode::Update);
            assert_no_engine_files(env.left());
        }
    }
}
