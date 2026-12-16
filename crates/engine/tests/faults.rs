//! A fault at every filesystem call of a sync, in every mode. However a run
//! ends, no half-written file sits under a real name, no data is lost, and a
//! normal sync afterwards converges.

mod support;

use filesync_engine::paths::long_path;
use filesync_engine::platform;
use filesync_engine::restore::RESTORE_DIR;
use filesync_engine::{
    Action, Compared, ConflictKind, Control, Engine, Event, ExecOptions, Mode, Note, OpOutcome,
    PerSide, RunEnd, RunReport, Selection, Side,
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
    }
}

/// Syncs `c` with the default selection through an engine on `fs` that
/// shares `env`'s data folder. On a lost connection the user gives up: the
/// sink cancels the run.
fn sync_on(env: &Env, fs: Arc<FaultyFs>, c: &Compared) -> RunReport {
    let engine = Engine::with_parts(env.data().to_path_buf(), platform::current(), fs);
    let control = Arc::new(Control::default());
    let c2 = control.clone();
    let sink = Recorder::with_hook(move |e| {
        if matches!(e, Event::ConnectionLost { .. }) {
            c2.cancel()
        }
    });
    engine
        .sync(
            c,
            &Selection::default(),
            true,
            &one_worker(),
            &control,
            &sink,
        )
        .unwrap()
}

/// Syncs a fresh setup without a fault. Returns every call it made and the
/// roots it ran on.
fn calls_of(mode: Mode, setup: fn(&Env)) -> (Vec<Call>, PerSide<PathBuf>) {
    let env = Env::new();
    setup(&env);
    let c = env.compare(mode);
    let fs = Arc::new(FaultyFs::new(usize::MAX, Fault::Io));
    let report = sync_on(&env, fs.clone(), &c);
    assert!(
        report.outcomes.iter().all(|o| *o == OpOutcome::Done),
        "{mode:?} without a fault: {:?}",
        report.outcomes
    );
    if mode != Mode::TwoWay {
        assert_no_engine_files(env.left());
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

/// A conflict a compare still shows after a faulted run and a normal one.
#[derive(Debug)]
struct Conflict {
    fault: Fault,
    /// The call the fault hit and the call before it, as [`describe`]
    /// shows them in the run without a fault.
    call: String,
    before: String,
    path: String,
    kind: ConflictKind,
}

/// One faulted sync of a fresh setup, then a normal one, with every check.
/// `fires_at` is the call the fault must hit, if any. Returns the conflicts a
/// compare still shows at the end, by path.
fn check_point(
    mode: Mode,
    setup: fn(&Env),
    k: usize,
    fault: Fault,
    fires_at: Option<usize>,
) -> Vec<(String, ConflictKind)> {
    let env = Env::new();
    setup(&env);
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
    let report = sync_on(&env, fs.clone(), &env.compare(mode));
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

    // A normal sync afterwards converges.
    env.sync(&env.compare(mode), &Selection::default());
    if mode == Mode::Mirror {
        assert_mirrored(env.left(), env.right(), &[]);
    }
    left_unchanged();
    env.assert_nothing_left_to_do(mode);
    assert_no_data_lost(&bl, env.left());
    assert_no_data_lost(&br, env.right());
    for root in [env.left(), env.right()] {
        let tmp = tmp_files(root);
        assert!(tmp.is_empty(), "temporary files left: {tmp:?}");
    }
    env.compare(mode)
        .comparison
        .items
        .values()
        .filter_map(|i| match &i.note {
            Some(Note::Conflict(kind)) => Some((i.path.as_str().to_string(), *kind)),
            _ => None,
        })
        .collect()
}

/// Spec: a fault at each call `k` of the sync, with each [`Fault`], must
/// keep every invariant (see [`check_point`]). One worker copies, so call
/// `k` is the same call in every run. Returns the conflicts left.
fn check_every_fault_point(mode: Mode, setup: fn(&Env)) -> Vec<Conflict> {
    let started = Instant::now();
    let (log, roots) = calls_of(mode, setup);
    let n = log.len();
    let copies: Vec<usize> = (0..n).filter(|&i| log[i].method == "copy_to_tmp").collect();
    assert!(n >= 30 && !copies.is_empty(), "{mode:?}: only {n} calls");
    let shown = |i: usize| describe(&log[i], &roots);
    let mut failures = Vec::new();
    let mut conflicts = Vec::new();
    for k in 0..n {
        for fault in FAULTS {
            // A full disk hits the first copy at or after call `k`.
            let fires_at = match fault {
                Fault::DiskFull => copies.iter().copied().find(|&c| c >= k),
                Fault::Drop | Fault::Io => Some(k),
            };
            let checked = panic::catch_unwind(AssertUnwindSafe(|| {
                check_point(mode, setup, k, fault, fires_at)
            }));
            match checked {
                Ok(found) => conflicts.extend(found.into_iter().map(|(path, kind)| Conflict {
                    fault,
                    call: shown(k),
                    before: k.checked_sub(1).map(shown).unwrap_or_default(),
                    path,
                    kind,
                })),
                Err(e) => failures.push(format!(
                    "{fault:?} at call {k} ({}): {}",
                    shown(k),
                    panic_message(&*e)
                )),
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
    for c in &conflicts {
        eprintln!("{mode:?}: {c:?}");
    }
    assert!(
        failures.is_empty(),
        "{mode:?}: {} of {} fault points failed:\n{}",
        failures.len(),
        n * FAULTS.len(),
        failures.join("\n")
    );
    conflicts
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
    let conflicts = check_every_fault_point(Mode::Mirror, |e| all_differences(e.left(), e.right()));
    assert!(conflicts.is_empty(), "{conflicts:#?}");
}

#[test]
fn every_fault_point_is_safe_in_update() {
    let conflicts = check_every_fault_point(Mode::Update, |e| all_differences(e.left(), e.right()));
    assert!(conflicts.is_empty(), "{conflicts:#?}");
}

#[test]
fn every_fault_point_is_safe_in_two_way() {
    let conflicts = check_every_fault_point(Mode::TwoWay, two_way_changes);
    // This pins behaviour that awaits a ruling. When a replace's final rename
    // fails after the old version was moved into the restore folder, the copy
    // is skipped and the old version stays there. Two-way keeps the item's old
    // state entry, so the next compare reads the missing file as deleted on
    // that side: a conflict for the user to resolve, though no data is lost.
    // Every conflict left must be exactly that one: an I/O error or a drop at
    // the rename of `<tmp>` to the item, right after the stash.
    for c in &conflicts {
        let ConflictKind::ChangedAndDeleted { deleted_on } = c.kind else {
            panic!("unexpected conflict: {c:#?}");
        };
        let (s, p) = (if deleted_on == Side::Left { "L" } else { "R" }, &c.path);
        assert!(
            matches!(c.fault, Fault::Io | Fault::Drop)
                && c.call == format!("rename {s}:<tmp> -> {s}:{p}")
                && c.before == format!("rename {s}:{p} -> {s}:<restore>/{p}"),
            "unexpected conflict: {c:#?}"
        );
    }
    // a.txt and b.txt, each after an I/O error and after a drop.
    assert_eq!(conflicts.len(), 4, "{conflicts:#?}");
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
    let (log, _) = calls_of(Mode::Update, update_with_deletions);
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
