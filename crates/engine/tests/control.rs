mod support;

use filesync_engine::exec::{Control, Event, ExecOptions, NullSink, OpOutcome, RunEnd};
use filesync_engine::fs::{ProblemKind, RealFs};
use filesync_engine::model::{Mode, Side};
use filesync_engine::plan::OpKind;
use filesync_engine::selection::{Resolution, Selection};
use std::collections::BTreeSet;
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use support::fakes::{Fault, FaultyFs, HookFs, SlowFs, UnpluggedFs};
use support::run::*;
use support::*;
use tempfile::TempDir;

/// `n` files on the left, named `f00`, `f01`..., and an empty right.
fn new_files(n: usize) -> (TempDir, TempDir) {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    for i in 0..n {
        write_file(
            l.path(),
            &format!("f{i:02}"),
            format!("content {i}").as_bytes(),
            T0,
        );
    }
    (l, r)
}
fn twenty_files() -> (TempDir, TempDir) {
    new_files(20)
}
/// `parallel` workers, and a lost connection is checked again only on
/// `retry_now`.
fn retry_only_when_asked(parallel: usize) -> ExecOptions {
    ExecOptions {
        parallel_copies: parallel,
        retry_every: Duration::from_secs(60),
        ..ExecOptions::default()
    }
}
/// Asserts that the right folder has each of the first `n` files of [`new_files`].
fn assert_copied(r: &TempDir, n: usize) {
    for i in 0..n {
        assert_eq!(
            read(r.path(), &format!("f{i:02}")),
            format!("content {i}").as_bytes()
        );
    }
}
fn opts(parallel: usize) -> ExecOptions {
    ExecOptions {
        parallel_copies: parallel,
        retry_every: Duration::from_millis(50),
        ..ExecOptions::default()
    }
}
fn byte_counts(rec: &Recorder) -> Vec<u64> {
    rec.events()
        .iter()
        .filter_map(|e| match e {
            Event::Bytes { done, .. } => Some(*done),
            _ => None,
        })
        .collect()
}
/// Waits up to 10 s for an event matching `pred`.
fn wait_for(rec: &Recorder, pred: impl Fn(&Event) -> bool) {
    let t = Instant::now();
    while rec.count(&pred) == 0 {
        assert!(t.elapsed() < Duration::from_secs(10), "no matching event");
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// A recorder that calls `reconnect` 200 ms after each `ConnectionLost`.
fn reconnecting(reconnect: impl Fn() + Send + Sync + 'static) -> Recorder {
    let reconnect = Arc::new(reconnect);
    Recorder::with_hook(move |e| {
        if matches!(e, Event::ConnectionLost { .. }) {
            let f = reconnect.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                f()
            });
        }
    })
}
#[test]
fn copies_run_in_parallel_up_to_the_limit() {
    // Small files, and files that count as large.
    for (parallel, len, range) in [
        (1, 10, 1..=1),
        (1, 1 << 20, 1..=1),
        (2, 10, 3..=16),
        (2, 1 << 20, 2..=2),
    ] {
        let (l, r) = twenty_files();
        if len > 10 {
            for i in 0..20 {
                std::fs::remove_file(l.path().join(format!("f{i:02}"))).unwrap();
            }
            for i in 0..6 {
                write_file(l.path(), &format!("big{i}"), &vec![1; len], T0);
            }
        }
        let (_, plan) = plan_for(
            l.path(),
            r.path(),
            Mode::Mirror,
            &Selection::default(),
            None,
        );
        let fs = SlowFs::new(Duration::from_millis(50));
        exec(
            l.path(),
            r.path(),
            &plan,
            &fs,
            &opts(parallel),
            &Control::default(),
            &NullSink,
        );
        let most = fs.max_active.load(Ordering::SeqCst);
        assert!(range.contains(&most), "{parallel} x {len}: {most}");
    }
}
#[test]
fn cancel_stops_and_leaves_no_temporary_files() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let ctrl = Arc::new(Control::default());
    let c2 = ctrl.clone();
    let rec = Recorder::with_hook(move |e| {
        if matches!(e, Event::OpFinished { .. }) {
            c2.cancel()
        }
    });
    let rep = exec(l.path(), r.path(), &plan, &RealFs, &opts(1), &ctrl, &rec);
    assert_eq!(rep.end, RunEnd::Cancelled);
    assert_eq!(rep.outcomes[0], OpOutcome::Done);
    assert!(rep.outcomes[1..].iter().all(|o| *o == OpOutcome::NotRun));
    assert!(tmp_files(r.path()).is_empty());
}
#[test]
fn pause_holds_until_resumed() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let ctrl = Arc::new(Control::default());
    let c2 = ctrl.clone();
    let rec = Arc::new(Recorder::with_hook(move |e| {
        if matches!(e, Event::OpFinished { op: 0, .. }) {
            c2.pause()
        }
    }));
    let (l2, r2, rec2, ctrl2) = (
        l.path().to_path_buf(),
        r.path().to_path_buf(),
        rec.clone(),
        ctrl.clone(),
    );
    let h = std::thread::spawn(move || exec(&l2, &r2, &plan, &RealFs, &opts(1), &ctrl2, &*rec2));
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(rec.count(|e| matches!(e, Event::OpFinished { .. })), 1);
    ctrl.resume();
    assert_eq!(h.join().unwrap().end, RunEnd::Completed);
}
#[test]
fn lost_connection_waits_and_resumes() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let fs = Arc::new(FaultyFs::new(12, Fault::Drop));
    let fs2 = fs.clone();
    let rec = Recorder::with_hook(move |e| {
        if matches!(e, Event::ConnectionLost { .. }) {
            let f = fs2.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                f.reconnect()
            });
        }
    });
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &*fs,
        &opts(4),
        &Control::default(),
        &rec,
    );
    assert_eq!(rep.end, RunEnd::Completed);
    for i in 0..20 {
        assert_eq!(
            read(r.path(), &format!("f{i:02}")),
            format!("content {i}").as_bytes()
        );
    }
    assert!(
        rec.position(|e| *e == Event::ConnectionLost { side: Side::Right })
            < rec.position(|e| *e == Event::ConnectionBack { side: Side::Right })
    );
}
#[test]
fn cancel_while_waiting_for_the_connection() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let ctrl = Arc::new(Control::default());
    let c2 = ctrl.clone();
    let rec = Recorder::with_hook(move |e| {
        if matches!(e, Event::ConnectionLost { .. }) {
            c2.cancel()
        }
    });
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &FaultyFs::new(5, Fault::Drop),
        &opts(1),
        &ctrl,
        &rec,
    );
    assert_eq!(rep.end, RunEnd::Cancelled);
}
#[test]
fn full_disk_stops_the_run_cleanly() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &FaultyFs::new(0, Fault::DiskFull),
        &opts(1),
        &Control::default(),
        &NullSink,
    );
    assert_eq!(rep.end, RunEnd::DiskFull { side: Side::Right });
    assert!(tmp_files(r.path()).is_empty());
    assert!(rep.outcomes.iter().skip(1).all(|o| *o == OpOutcome::NotRun));
}
#[test]
fn byte_events_add_up_to_the_plan_total() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let rec = Recorder::default();
    exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &opts(4),
        &Control::default(),
        &rec,
    );
    let done: Vec<u64> = rec
        .events()
        .iter()
        .filter_map(|e| match e {
            Event::Bytes { done, .. } => Some(*done),
            _ => None,
        })
        .collect();
    assert!(done.windows(2).all(|w| w[0] <= w[1]));
    assert_eq!(*done.last().unwrap(), plan.bytes_total);
}
#[test]
fn ops_of_one_item_run_in_order_on_one_worker() {
    // Ruling R9 with parallel copies: a keep-both item's R->L copy fails
    // slowly, so a pool that handed out the item's copies separately would
    // start its L->R copy in the meantime.
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_file(l.path(), "a.txt", b"left", T0 + 100);
    write_file(r.path(), "a.txt", b"right", T0 + 200);
    let mut sel = Selection::default();
    sel.resolutions.insert(key("a.txt"), Resolution::KeepBoth);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::TwoWay, &sel, None);
    let lines: Vec<String> = plan.ops.iter().map(|o| o.kind.to_string()).collect();
    assert_eq!(
        lines,
        [
            "rename R a.txt -> a (from HOMENAS).txt",
            "copy R->L a (from HOMENAS).txt",
            "copy L->R a.txt"
        ]
    );
    let fs = HookFs::default().after_copy(|src, _| {
        if src.ends_with("a (from HOMENAS).txt") {
            std::thread::sleep(Duration::from_millis(200));
            std::fs::write(src, b"right, changed").unwrap();
        }
    });
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &fs,
        &opts(4),
        &Control::default(),
        &rec,
    );
    assert!(matches!(
        &rep.outcomes[1],
        OpOutcome::Skipped {
            kind: ProblemKind::SourceChanged,
            ..
        }
    ));
    assert_eq!(rep.outcomes[2], OpOutcome::NotRun);
    // The held-back copy closes its row without ever starting.
    assert_eq!(
        rec.count(|e| *e
            == Event::OpFinished {
                op: 2,
                outcome: OpOutcome::NotRun
            }),
        1
    );
    assert_eq!(
        rec.count(|e| matches!(e, Event::OpStarted { op: 2, .. })),
        0
    );
    assert!(!r.path().join("a.txt").exists());
    assert_eq!(read(l.path(), "a.txt"), b"left");
    assert!(tmp_files(l.path()).is_empty());
}
#[test]
fn bytes_never_go_back_or_past_the_total_when_copies_are_retried() {
    // A copy retried after a lost connection counts from 0 again; the run's
    // total keeps each op's high-water mark. With one worker, call 2 is the
    // first copy, which writes half its file before the connection drops.
    for (parallel, fail_at) in [(1, 2), (4, 12)] {
        let (l, r) = twenty_files();
        let (_, plan) = plan_for(
            l.path(),
            r.path(),
            Mode::Mirror,
            &Selection::default(),
            None,
        );
        let fs = Arc::new(FaultyFs::new(fail_at, Fault::Drop));
        let fs2 = fs.clone();
        let rec = reconnecting(move || fs2.reconnect());
        let rep = exec(
            l.path(),
            r.path(),
            &plan,
            &*fs,
            &opts(parallel),
            &Control::default(),
            &rec,
        );
        assert_eq!(rep.end, RunEnd::Completed);
        let done = byte_counts(&rec);
        assert!(done.windows(2).all(|w| w[0] < w[1]), "{done:?}");
        assert_eq!(done.last(), Some(&plan.bytes_total));
        // One lost-and-back, however many workers ran into it.
        assert_eq!(rec.count(|e| matches!(e, Event::ConnectionLost { .. })), 1);
        assert_eq!(rec.count(|e| matches!(e, Event::ConnectionBack { .. })), 1);
        // Temporary files that could not be removed offline are removed
        // once the connection is back.
        assert!(tmp_files(r.path()).is_empty());
    }
}
#[test]
fn bytes_name_their_op() {
    // The second case drops the connection halfway through the first copy.
    for drop_at in [usize::MAX, 2] {
        let (l, r) = twenty_files();
        let (_, plan) = plan_for(
            l.path(),
            r.path(),
            Mode::Mirror,
            &Selection::default(),
            None,
        );
        let fs = Arc::new(FaultyFs::new(drop_at, Fault::Drop));
        let fs2 = fs.clone();
        let rec = reconnecting(move || fs2.reconnect());
        exec(
            l.path(),
            r.path(),
            &plan,
            &*fs,
            &opts(4),
            &Control::default(),
            &rec,
        );
        let mut per_op = vec![0; plan.ops.len()];
        for e in rec.events() {
            if let Event::Bytes { op, op_done, done } = e {
                assert!(op_done > per_op[op], "op {op}: {op_done}");
                per_op[op] = op_done;
                assert_eq!(per_op.iter().sum::<u64>(), done);
            }
        }
        for op in &plan.ops {
            let OpKind::Copy { expect, .. } = &op.kind else {
                panic!("only copies are planned");
            };
            assert_eq!(per_op[op.id], expect.size);
        }
    }
}
#[test]
fn only_a_folder_kept_for_its_own_sake_is_no_problem() {
    let skipped = |kind| OpOutcome::Skipped {
        kind,
        detail: "why".into(),
    };
    assert!(skipped(ProblemKind::InUse).is_problem());
    assert!(!skipped(ProblemKind::NotEmpty).is_problem());
    assert!(!OpOutcome::Done.is_problem());
    assert!(!OpOutcome::NotRun.is_problem());
}
#[test]
fn retry_now_checks_the_connection_at_once() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let fs = Arc::new(FaultyFs::new(2, Fault::Drop));
    let ctrl = Arc::new(Control::default());
    let (fs2, c2) = (fs.clone(), ctrl.clone());
    let rec = Recorder::with_hook(move |e| {
        if matches!(e, Event::ConnectionLost { .. }) {
            let (f, c) = (fs2.clone(), c2.clone());
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(100));
                f.reconnect();
                c.retry_now();
            });
        }
    });
    let slow = ExecOptions {
        parallel_copies: 1,
        retry_every: Duration::from_secs(60),
        ..ExecOptions::default()
    };
    let t = Instant::now();
    let rep = exec(l.path(), r.path(), &plan, &*fs, &slow, &ctrl, &rec);
    assert_eq!(rep.end, RunEnd::Completed);
    assert!(rep.outcomes.iter().all(|o| *o == OpOutcome::Done));
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
}
#[test]
fn resume_rechecks_both_folders() {
    // Review focus 2: while the run is paused, the To drive is swapped for
    // another with the same letter. On resume the run must wait as for a lost
    // connection, and start nothing until the folder is the right one again.
    let (l, r) = new_files(4);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    assert_eq!(plan.ops.len(), 4);
    let swapped = Arc::new(AtomicBool::new(false));
    let fs = {
        let (swapped, right) = (swapped.clone(), r.path().to_path_buf());
        HookFs::default().reachable(move |root| !(root == right && swapped.load(Ordering::SeqCst)))
    };
    let ctrl = Arc::new(Control::default());
    let c2 = ctrl.clone();
    let rec = Arc::new(Recorder::with_hook(move |e| {
        if matches!(e, Event::OpFinished { op: 0, .. }) {
            c2.pause()
        }
    }));
    let (l2, r2, rec2, ctrl2) = (
        l.path().to_path_buf(),
        r.path().to_path_buf(),
        rec.clone(),
        ctrl.clone(),
    );
    let h = std::thread::spawn(move || {
        exec(
            &l2,
            &r2,
            &plan,
            &fs,
            &retry_only_when_asked(1),
            &ctrl2,
            &*rec2,
        )
    });
    wait_for(&rec, |e| *e == Event::Paused);
    swapped.store(true, Ordering::SeqCst);
    ctrl.resume();
    wait_for(&rec, |e| *e == Event::ConnectionLost { side: Side::Right });
    swapped.store(false, Ordering::SeqCst);
    let t = Instant::now();
    ctrl.retry_now();
    let rep = h.join().unwrap();
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!(rep.outcomes, vec![OpOutcome::Done; 4]);
    assert_copied(&r, 4);
    let events = rec.events();
    let resumed = rec.position(|e| *e == Event::Resumed);
    assert_eq!(
        events[resumed + 1],
        Event::ConnectionLost { side: Side::Right }
    );
    let back = rec.position(|e| *e == Event::ConnectionBack { side: Side::Right });
    assert!(
        !events[resumed..back]
            .iter()
            .any(|e| matches!(e, Event::OpStarted { .. })),
        "{events:?}"
    );
}
#[test]
fn connection_back_rechecks_the_other_folder() {
    // The right folder is lost; while the run waits for it, the left goes
    // too. When the right comes back, the left must be found lost before any
    // op runs again.
    let (l, r) = new_files(4);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let left_lost = Arc::new(AtomicBool::new(false));
    let right_lost = Arc::new(AtomicBool::new(false));
    let fs = {
        let (left_lost, right_lost, right) = (
            left_lost.clone(),
            right_lost.clone(),
            r.path().to_path_buf(),
        );
        let (drop_right, dropped) = (right_lost.clone(), AtomicBool::new(false));
        HookFs::default()
            // The first copy loses the connection to the right.
            .before_copy(move |_, _| {
                if !dropped.swap(true, Ordering::SeqCst) {
                    drop_right.store(true, Ordering::SeqCst);
                    return Err(io::Error::from(io::ErrorKind::NotConnected));
                }
                Ok(())
            })
            .reachable(move |root| {
                let lost = if root == right {
                    &right_lost
                } else {
                    &left_lost
                };
                !lost.load(Ordering::SeqCst)
            })
    };
    let ctrl = Arc::new(Control::default());
    let rec = Arc::new(Recorder::default());
    let (l2, r2, rec2, ctrl2) = (
        l.path().to_path_buf(),
        r.path().to_path_buf(),
        rec.clone(),
        ctrl.clone(),
    );
    let h = std::thread::spawn(move || {
        exec(
            &l2,
            &r2,
            &plan,
            &fs,
            &retry_only_when_asked(1),
            &ctrl2,
            &*rec2,
        )
    });
    wait_for(&rec, |e| *e == Event::ConnectionLost { side: Side::Right });
    left_lost.store(true, Ordering::SeqCst);
    right_lost.store(false, Ordering::SeqCst);
    ctrl.retry_now();
    wait_for(&rec, |e| *e == Event::ConnectionLost { side: Side::Left });
    left_lost.store(false, Ordering::SeqCst);
    let t = Instant::now();
    ctrl.retry_now();
    let rep = h.join().unwrap();
    assert!(t.elapsed() < Duration::from_secs(10), "{:?}", t.elapsed());
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!(rep.outcomes, vec![OpOutcome::Done; 4]);
    assert_copied(&r, 4);
    let events = rec.events();
    let back = rec.position(|e| *e == Event::ConnectionBack { side: Side::Right });
    assert_eq!(
        events[back + 1],
        Event::ConnectionLost { side: Side::Left },
        "{events:?}"
    );
    assert!(
        rec.position(|e| *e == Event::ConnectionBack { side: Side::Left }) > back + 1,
        "{events:?}"
    );
}
#[test]
fn after_a_pause_one_worker_rechecks_while_the_others_hold() {
    // Paused before the run starts, so every worker waits at the gate when
    // the drive is swapped. On resume exactly one of them checks the folders.
    // The swapped drive is slow to answer, so the others wake at least once
    // while the check runs.
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let swapped = Arc::new(AtomicBool::new(false));
    let fs = {
        let (swapped, right) = (swapped.clone(), r.path().to_path_buf());
        HookFs::default().reachable(move |root| {
            let gone = root == right && swapped.load(Ordering::SeqCst);
            if gone {
                std::thread::sleep(Duration::from_millis(300));
            }
            !gone
        })
    };
    let ctrl = Arc::new(Control::default());
    ctrl.pause();
    let rec = Arc::new(Recorder::default());
    let (l2, r2, rec2, ctrl2) = (
        l.path().to_path_buf(),
        r.path().to_path_buf(),
        rec.clone(),
        ctrl.clone(),
    );
    let h = std::thread::spawn(move || {
        exec(
            &l2,
            &r2,
            &plan,
            &fs,
            &retry_only_when_asked(4),
            &ctrl2,
            &*rec2,
        )
    });
    wait_for(&rec, |e| *e == Event::Paused);
    swapped.store(true, Ordering::SeqCst);
    ctrl.resume();
    wait_for(&rec, |e| *e == Event::ConnectionLost { side: Side::Right });
    swapped.store(false, Ordering::SeqCst);
    ctrl.retry_now();
    let rep = h.join().unwrap();
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!(rep.outcomes, vec![OpOutcome::Done; 20]);
    assert_copied(&r, 20);
    let events = rec.events();
    let count = |want: Event| events.iter().filter(|e| **e == want).count();
    assert_eq!(
        [
            count(Event::Resumed),
            count(Event::ConnectionLost { side: Side::Right }),
            count(Event::ConnectionBack { side: Side::Right }),
        ],
        [1, 1, 1],
        "{events:?}"
    );
    let resumed = rec.position(|e| *e == Event::Resumed);
    assert_eq!(
        events[resumed + 1],
        Event::ConnectionLost { side: Side::Right }
    );
    let back = rec.position(|e| *e == Event::ConnectionBack { side: Side::Right });
    let first_op = rec.position(|e| matches!(e, Event::OpStarted { .. }));
    assert!(back < first_op, "{events:?}");
}
#[test]
fn a_failure_with_both_folders_reachable_skips_only_that_file() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &FaultyFs::new(2, Fault::Io),
        &opts(1),
        &Control::default(),
        &rec,
    );
    assert_eq!(rep.end, RunEnd::Completed);
    assert!(matches!(
        &rep.outcomes[0],
        OpOutcome::Skipped {
            kind: ProblemKind::Other,
            ..
        }
    ));
    assert!(rep.outcomes[1..].iter().all(|o| *o == OpOutcome::Done));
    assert_eq!(rec.count(|e| matches!(e, Event::ConnectionLost { .. })), 0);
}
#[test]
fn cancel_during_a_copy_removes_its_temporary_file() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let ctrl = Arc::new(Control::default());
    let c2 = ctrl.clone();
    let rec = Recorder::with_hook(move |e| {
        if matches!(e, Event::Bytes { .. }) {
            c2.cancel()
        }
    });
    let rep = exec(l.path(), r.path(), &plan, &RealFs, &opts(1), &ctrl, &rec);
    assert_eq!(rep.end, RunEnd::Cancelled);
    assert!(rep.outcomes.iter().all(|o| *o == OpOutcome::NotRun));
    assert!(tmp_files(r.path()).is_empty());
    assert!(!r.path().join("f00").exists());
    // The stopped copy still closes the row it opened.
    assert_eq!(rec.count(|e| matches!(e, Event::OpStarted { .. })), 1);
    assert_eq!(
        rec.count(|e| *e
            == Event::OpFinished {
                op: 0,
                outcome: OpOutcome::NotRun
            }),
        1
    );
}
#[test]
fn pause_is_reported_once_and_holds_copies_in_progress() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let ctrl = Arc::new(Control::default());
    let c2 = ctrl.clone();
    let first = AtomicBool::new(false);
    let rec = Arc::new(Recorder::with_hook(move |e| {
        if matches!(e, Event::Bytes { .. }) && !first.swap(true, Ordering::SeqCst) {
            c2.pause()
        }
    }));
    let (l2, r2, rec2, ctrl2) = (
        l.path().to_path_buf(),
        r.path().to_path_buf(),
        rec.clone(),
        ctrl.clone(),
    );
    let h = std::thread::spawn(move || exec(&l2, &r2, &plan, &RealFs, &opts(4), &ctrl2, &*rec2));
    wait_for(&rec, |e| *e == Event::Paused);
    // Let the other workers reach the gate.
    std::thread::sleep(Duration::from_millis(200));
    let started = rec.count(|e| matches!(e, Event::OpStarted { .. }));
    let finished = rec.count(|e| matches!(e, Event::OpFinished { .. }));
    // The copy that sent the first byte count is held in the middle.
    assert!(finished < started, "{finished} of {started} finished");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(
        rec.count(|e| matches!(e, Event::OpFinished { .. })),
        finished
    );
    ctrl.resume();
    assert_eq!(h.join().unwrap().end, RunEnd::Completed);
    assert_eq!(
        (
            rec.count(|e| *e == Event::Paused),
            rec.count(|e| *e == Event::Resumed)
        ),
        (1, 1)
    );
    assert!(rec.position(|e| *e == Event::Paused) < rec.position(|e| *e == Event::Resumed));
}
#[test]
fn full_disk_with_parallel_copies_stops_every_worker_cleanly() {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &FaultyFs::new(0, Fault::DiskFull),
        &opts(4),
        &Control::default(),
        &rec,
    );
    assert_eq!(rep.end, RunEnd::DiskFull { side: Side::Right });
    assert!(tmp_files(r.path()).is_empty());
    let full = |o: &OpOutcome| {
        matches!(
            o,
            OpOutcome::Skipped {
                kind: ProblemKind::DiskFull,
                ..
            }
        )
    };
    assert_eq!(rep.outcomes.iter().filter(|o| full(o)).count(), 1);
    assert!(
        rep.outcomes
            .iter()
            .all(|o| full(o) || matches!(o, OpOutcome::Done | OpOutcome::NotRun))
    );
    assert!(rep.outcomes.contains(&OpOutcome::NotRun));
    // Every op that started was closed; the ones never started sent nothing.
    assert_eq!(
        rec.count(|e| matches!(e, Event::OpStarted { .. })),
        rec.count(|e| matches!(e, Event::OpFinished { .. }))
    );
}
#[test]
fn a_copy_already_in_place_before_the_drop_only_sets_its_attributes() {
    // Ruling R12. One copy makes 6 counted calls: stat, copy, stat, stat,
    // rename, set_attributes. The connection drops at the last.
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_file(l.path(), "a.txt", b"new", T0);
    set_attrs(l.path(), "a.txt", false, true);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let fs = Arc::new(FaultyFs::new(5, Fault::Drop));
    let fs2 = fs.clone();
    let rec = reconnecting(move || fs2.reconnect());
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &*fs,
        &opts(1),
        &Control::default(),
        &rec,
    );
    assert_eq!(rec.count(|e| matches!(e, Event::ConnectionBack { .. })), 1);
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!(rep.outcomes, [OpOutcome::Done]);
    assert_eq!(read(r.path(), "a.txt"), b"new");
    assert_eq!(attrs(r.path(), "a.txt"), (false, true));
    // The copy already in place was not moved into the restore folder.
    assert!(!r.path().join(".filesync-restore").exists());
    assert!(tmp_files(r.path()).is_empty());
}
#[test]
fn an_unplugged_source_is_waited_for_not_reported_as_changed() {
    // Ruling R13: on an unplugged drive every file looks missing. With one
    // worker, call 8 is the second copy's step-1 stat and call 11 its
    // step-4 stat; with four, the drive goes wherever call 12 falls.
    for (parallel, fail_at) in [(1, 8), (1, 11), (4, 12)] {
        let (l, r) = twenty_files();
        let (_, plan) = plan_for(
            l.path(),
            r.path(),
            Mode::Mirror,
            &Selection::default(),
            None,
        );
        let fs = Arc::new(UnpluggedFs::new(l.path(), fail_at));
        let fs2 = fs.clone();
        let rec = reconnecting(move || fs2.reconnect());
        let rep = exec(
            l.path(),
            r.path(),
            &plan,
            &*fs,
            &opts(parallel),
            &Control::default(),
            &rec,
        );
        assert!(
            rec.position(|e| *e == Event::ConnectionLost { side: Side::Left })
                < rec.position(|e| *e == Event::ConnectionBack { side: Side::Left })
        );
        assert_eq!(rep.end, RunEnd::Completed);
        assert!(
            rep.outcomes.iter().all(|o| *o == OpOutcome::Done),
            "{parallel} workers, drive gone at call {fail_at}: {:?}",
            rep.outcomes
        );
        for i in 0..20 {
            assert_eq!(
                read(r.path(), &format!("f{i:02}")),
                format!("content {i}").as_bytes()
            );
        }
    }
}
#[test]
fn a_remove_on_an_unplugged_target_waits_and_then_stashes() {
    // Ruling R13: a Remove whose target looks missing is not done while the
    // target's folder is unreachable.
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_file(r.path(), "old.txt", b"old", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let lines: Vec<String> = plan.ops.iter().map(|o| o.kind.to_string()).collect();
    assert_eq!(lines, ["remove R old.txt"]);
    let fs = Arc::new(UnpluggedFs::new(r.path(), 0));
    let fs2 = fs.clone();
    let rec = reconnecting(move || fs2.reconnect());
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &*fs,
        &opts(1),
        &Control::default(),
        &rec,
    );
    let finished = rec.position(|e| matches!(e, Event::OpFinished { op: 0, .. }));
    assert!(rec.position(|e| *e == Event::ConnectionLost { side: Side::Right }) < finished);
    assert!(rec.position(|e| *e == Event::ConnectionBack { side: Side::Right }) < finished);
    assert_eq!(
        (rep.end, &rep.outcomes[..]),
        (RunEnd::Completed, &[OpOutcome::Done][..])
    );
    assert!(!r.path().join("old.txt").exists());
    assert_eq!(restore_files(r.path()), ["old.txt"]);
}
#[test]
fn a_source_deleted_after_the_comparison_is_skipped_without_waiting() {
    // Ruling R13: with the folder reachable, a missing source is a change.
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_file(l.path(), "a.txt", b"a", T0);
    write_file(l.path(), "b.txt", b"b", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    std::fs::remove_file(l.path().join("a.txt")).unwrap();
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &opts(1),
        &Control::default(),
        &rec,
    );
    assert_eq!(rep.end, RunEnd::Completed);
    assert!(matches!(
        &rep.outcomes[0],
        OpOutcome::Skipped {
            kind: ProblemKind::SourceChanged,
            ..
        }
    ));
    assert_eq!(rep.outcomes[1], OpOutcome::Done);
    assert_eq!(rec.count(|e| matches!(e, Event::ConnectionLost { .. })), 0);
}
#[test]
fn a_remove_target_already_gone_is_done_without_waiting() {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_file(r.path(), "old.txt", b"old", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    std::fs::remove_file(r.path().join("old.txt")).unwrap();
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &opts(1),
        &Control::default(),
        &rec,
    );
    assert_eq!(
        (rep.end, &rep.outcomes[..]),
        (RunEnd::Completed, &[OpOutcome::Done][..])
    );
    assert_eq!(rec.count(|e| matches!(e, Event::ConnectionLost { .. })), 0);
}
/// `RealFs`, except that the first rename of a temporary file (step 7)
/// fails as a dropped connection does: the folder is unreachable when next
/// asked, then back. `on_copy(n)` runs before the `n`th copy, from 0.
fn drops_at_the_first_final_rename(on_copy: impl Fn(usize) + Send + Sync + 'static) -> HookFs {
    let lost = Arc::new(AtomicBool::new(false));
    let (lost2, dropped, copies) = (lost.clone(), AtomicBool::new(false), AtomicUsize::new(0));
    HookFs::default()
        .before_rename(move |from, _| {
            let tmp = from.to_string_lossy().ends_with(".filesync-tmp");
            if tmp && !dropped.swap(true, Ordering::SeqCst) {
                lost2.store(true, Ordering::SeqCst);
                return Err(io::Error::from(io::ErrorKind::NotConnected));
            }
            Ok(())
        })
        .reachable(move |_| !lost.swap(false, Ordering::SeqCst))
        .before_copy(move |_, _| {
            on_copy(copies.fetch_add(1, Ordering::SeqCst));
            Ok(())
        })
}
/// A replace of `a.txt` on the right, planned.
fn one_replace() -> (TempDir, TempDir, filesync_engine::plan::Plan) {
    let (l, r) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write_file(l.path(), "a.txt", b"v2", T0 + 100);
    write_file(r.path(), "a.txt", b"v1", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    (l, r, plan)
}
#[test]
fn a_copy_that_moved_its_target_aside_and_finished_on_a_rerun_is_not_listed() {
    // Ruling R14. The first attempt moved v1 aside, then lost the connection
    // at step 7; the run after the reconnect put v2 in place.
    let (l, r, plan) = one_replace();
    let fs = drops_at_the_first_final_rename(|_| {});
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &fs,
        &opts(1),
        &Control::default(),
        &rec,
    );
    assert_eq!(rec.count(|e| matches!(e, Event::ConnectionBack { .. })), 1);
    assert_eq!(
        (rep.end, &rep.outcomes[..]),
        (RunEnd::Completed, &[OpOutcome::Done][..])
    );
    assert!(rep.moved_aside.is_empty());
    assert_eq!(read(r.path(), "a.txt"), b"v2");
    assert_eq!(std::fs::read(restored(r.path(), "a.txt")).unwrap(), b"v1");
    assert!(tmp_files(r.path()).is_empty());
}
#[test]
fn a_copy_that_moved_its_target_aside_and_was_cancelled_on_its_rerun_is_listed() {
    // Ruling R14 with `NotRun`: the user cancels while the copy runs again.
    let (l, r, plan) = one_replace();
    let ctrl = Arc::new(Control::default());
    let c2 = ctrl.clone();
    let fs = drops_at_the_first_final_rename(move |n| {
        if n == 1 {
            c2.cancel()
        }
    });
    let rec = Recorder::default();
    let rep = exec(l.path(), r.path(), &plan, &fs, &opts(1), &ctrl, &rec);
    assert_eq!(rec.count(|e| matches!(e, Event::ConnectionBack { .. })), 1);
    assert_eq!(
        (rep.end, &rep.outcomes[..]),
        (RunEnd::Cancelled, &[OpOutcome::NotRun][..])
    );
    assert_eq!(rep.moved_aside, BTreeSet::from([0]));
    assert!(!r.path().join("a.txt").exists());
    assert_eq!(std::fs::read(restored(r.path(), "a.txt")).unwrap(), b"v1");
    assert!(tmp_files(r.path()).is_empty());
}
/// Blocks the first caller of `pass` until the test opens it.
#[derive(Default)]
struct Turnstile {
    state: std::sync::Mutex<(bool, bool)>,
    changed: std::sync::Condvar,
}
impl Turnstile {
    fn pass(&self) {
        let mut s = self.state.lock().unwrap();
        if s.0 {
            return;
        }
        s.0 = true;
        self.changed.notify_all();
        while !s.1 {
            s = self.changed.wait(s).unwrap();
        }
    }
    fn wait_entered(&self) {
        let s = self.state.lock().unwrap();
        let (s, _) = self
            .changed
            .wait_timeout_while(s, Duration::from_secs(10), |s| !s.0)
            .unwrap();
        assert!(s.0, "nobody checked the left folder");
    }
    fn open(&self) {
        self.state.lock().unwrap().1 = true;
        self.changed.notify_all();
    }
}
/// Resumes; while the check that follows waits for a slow left folder, after
/// the right one has answered, pauses, swaps the right drive and resumes
/// again. Nothing may be written to the swapped drive. `seen` waits for a
/// worker to see the second pause and resume; without it they may pass
/// unseen, and then nothing but the count of resumes tells.
fn swapped_during_the_resume_check(seen: bool) {
    let (l, r) = twenty_files();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let swapped = Arc::new(AtomicBool::new(false));
    let left_slow = Arc::new(Turnstile::default());
    let fs = {
        let (swapped, right) = (swapped.clone(), r.path().to_path_buf());
        let left_slow = left_slow.clone();
        HookFs::default().reachable(move |root| {
            if root == right {
                return !swapped.load(Ordering::SeqCst);
            }
            left_slow.pass();
            true
        })
    };
    let ctrl = Arc::new(Control::default());
    ctrl.pause();
    let rec = Arc::new(Recorder::default());
    let (l2, r2, rec2, ctrl2) = (
        l.path().to_path_buf(),
        r.path().to_path_buf(),
        rec.clone(),
        ctrl.clone(),
    );
    let h = std::thread::spawn(move || {
        exec(
            &l2,
            &r2,
            &plan,
            &fs,
            &retry_only_when_asked(4),
            &ctrl2,
            &*rec2,
        )
    });
    let wait_count = |want: Event, n: usize| {
        let t = Instant::now();
        while rec.count(|e| *e == want) < n {
            assert!(t.elapsed() < Duration::from_secs(10), "no {want:?} {n}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_count(Event::Paused, 1);
    ctrl.resume();
    // The right folder has answered; the left is being asked.
    left_slow.wait_entered();
    ctrl.pause();
    if seen {
        wait_count(Event::Paused, 2);
    }
    swapped.store(true, Ordering::SeqCst);
    ctrl.resume();
    if seen {
        wait_count(Event::Resumed, 2);
    }
    left_slow.open();
    wait_for(&rec, |e| {
        *e == Event::ConnectionLost { side: Side::Right } || matches!(e, Event::Finished { .. })
    });
    let events = rec.events();
    assert!(
        !events.iter().any(|e| matches!(e, Event::OpStarted { .. })),
        "an op ran on the swapped drive: {events:?}"
    );
    assert_eq!(std::fs::read_dir(r.path()).unwrap().count(), 0);
    // The right drive is back: the run finishes.
    swapped.store(false, Ordering::SeqCst);
    ctrl.retry_now();
    let rep = h.join().unwrap();
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!(rep.outcomes, vec![OpOutcome::Done; 20]);
    assert_copied(&r, 20);
}
#[test]
fn a_drive_swapped_during_the_resume_check_is_never_written_to() {
    swapped_during_the_resume_check(true);
}
#[test]
fn a_pause_and_resume_no_worker_saw_still_checks_the_folders_again() {
    swapped_during_the_resume_check(false);
}
#[test]
fn a_resume_without_a_seen_pause_checks_the_folders_before_the_next_op() {
    // Between two ops, the user pauses, swaps the drive and resumes before
    // any worker looks: no `Paused` or `Resumed` event, but the next op may
    // not start on the swapped drive.
    let (l, r) = new_files(4);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let swapped = Arc::new(AtomicBool::new(false));
    let fs = {
        let (swapped, right) = (swapped.clone(), r.path().to_path_buf());
        HookFs::default().reachable(move |root| !(root == right && swapped.load(Ordering::SeqCst)))
    };
    let ctrl = Arc::new(Control::default());
    let rec = {
        let (ctrl, swapped) = (ctrl.clone(), swapped.clone());
        Recorder::with_hook(move |e| match e {
            Event::OpFinished { op: 0, .. } => {
                ctrl.pause();
                swapped.store(true, Ordering::SeqCst);
                ctrl.resume();
            }
            Event::ConnectionLost { .. } => ctrl.cancel(),
            _ => {}
        })
    };
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &fs,
        &retry_only_when_asked(1),
        &ctrl,
        &rec,
    );
    assert_eq!(rep.end, RunEnd::Cancelled, "{:?}", rec.events());
    assert_eq!(rec.count(|e| *e == Event::Paused), 0);
    assert_eq!(std::fs::read_dir(r.path()).unwrap().count(), 1);
}
