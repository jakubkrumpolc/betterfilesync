mod support;

use filesync_engine::compare::compare;
use filesync_engine::exec::{
    Control, DoneCounts, Event, ExecOptions, NullSink, OpOutcome, RunEnd, RunReport,
};
use filesync_engine::fs::{Fs, ProblemKind, RealFs};
use filesync_engine::model::{Mode, PerSide};
use filesync_engine::moves::pair_moves;
use filesync_engine::paths::RelPath;
use filesync_engine::plan::{OpKind, Plan, PlanOptions, build_plan};
use filesync_engine::selection::{Resolution, Selection};
use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};
use support::fakes::{Fault, FaultyFs, HookFs};
use support::run::*;
use support::*;
use tempfile::TempDir;

fn dirs() -> (TempDir, TempDir) {
    (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap())
}
/// The Mirror plan from `l` to `r` as they are now.
fn mirror_plan(l: &TempDir, r: &TempDir) -> Plan {
    plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    )
    .1
}
/// Runs `plan` from `l` to `r` on `fs` with the default options.
fn run(l: &TempDir, r: &TempDir, plan: &Plan, fs: &dyn Fs) -> RunReport {
    exec(
        l.path(),
        r.path(),
        plan,
        fs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    )
}
fn is_tmp(p: &Path) -> bool {
    p.to_string_lossy().ends_with(".filesync-tmp")
}
#[test]
fn mirror_copies_with_times_and_keeps_old_versions_restorable() {
    let (l, r) = dirs();
    write_file(l.path(), "new.txt", b"new", T0);
    write_file(l.path(), "chg.txt", b"v2", T0 + 100);
    write_file(r.path(), "chg.txt", b"v1", T0);
    write_file(r.path(), "old.txt", b"old", T0);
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
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!(
        (read(r.path(), "new.txt"), mtime_s(r.path(), "new.txt")),
        (b"new".to_vec(), T0)
    );
    assert_eq!(read(r.path(), "chg.txt"), b"v2");
    assert!(!r.path().join("old.txt").exists());
    assert_eq!(restore_files(r.path()), ["chg.txt", "old.txt"]);
    assert_eq!(std::fs::read(restored(r.path(), "chg.txt")).unwrap(), b"v1");
    assert!(tmp_files(r.path()).is_empty());
    assert_eq!(
        rep.counts,
        DoneCounts {
            copied: 1,
            replaced: 1,
            removed: 1,
            removed_folders: 0,
            renamed: 0,
            moved: 0,
            created_folders: 0,
            skipped: 0
        }
    );
    assert!(rep.problems.is_empty());
}
#[test]
fn removed_counts_files_and_folders_apart() {
    // M1: the removal warning and the guards count files, so `removed` does
    // too, and folders get their own count.
    let (l, r) = dirs();
    write_file(l.path(), "keep.txt", b"k", T0);
    write_file(r.path(), "old/a/b/one.txt", b"1", T0);
    write_file(r.path(), "old/two.txt", b"2", T0);
    mkdir(r.path(), "empty");
    let rep = sync_simple(l.path(), r.path(), Mode::Mirror);
    assert_eq!(
        rep.counts,
        DoneCounts {
            copied: 1,
            removed: 2,
            removed_folders: 4,
            ..DoneCounts::default()
        }
    );
}
#[test]
fn attributes_are_copied_and_read_only_targets_replaced() {
    let (l, r) = dirs();
    write_file(l.path(), "ro.txt", b"new", T0 + 100);
    set_attrs(l.path(), "ro.txt", true, true);
    write_file(r.path(), "ro.txt", b"old", T0);
    set_attrs(r.path(), "ro.txt", true, false);
    sync_simple(l.path(), r.path(), Mode::Mirror);
    assert_eq!(
        (read(r.path(), "ro.txt"), attrs(r.path(), "ro.txt")),
        (b"new".to_vec(), (true, true))
    );
    assert_eq!(std::fs::read(restored(r.path(), "ro.txt")).unwrap(), b"old");
}
#[test]
fn source_changed_after_compare_is_skipped() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"v2", T0 + 100);
    write_file(r.path(), "a.txt", b"v1", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    write_file(l.path(), "a.txt", b"v3 changed", T0 + 500);
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    assert!(matches!(
        &rep.outcomes[0],
        OpOutcome::Skipped {
            kind: ProblemKind::SourceChanged,
            ..
        }
    ));
    assert_eq!(read(r.path(), "a.txt"), b"v1");
}
#[test]
fn source_changing_during_copy_is_skipped() {
    // Review Focus 3
    let (l, r) = dirs();
    write_file(l.path(), "rec.wav", b"part 1", T0 + 100);
    write_file(r.path(), "rec.wav", b"old", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let fs =
        HookFs::default().after_copy(|src, _| std::fs::write(src, b"part 1 + part 2").unwrap());
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &fs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    assert!(matches!(
        &rep.outcomes[0],
        OpOutcome::Skipped {
            kind: ProblemKind::SourceChanged,
            ..
        }
    ));
    assert_eq!(read(r.path(), "rec.wav"), b"old");
    assert!(tmp_files(r.path()).is_empty());
}
#[cfg(windows)]
#[test]
fn locked_file_is_skipped_and_the_rest_continue() {
    let (l, r) = dirs();
    write_file(l.path(), "locked.txt", b"x", T0);
    write_file(l.path(), "free.txt", b"y", T0);
    let _lock = lock_file(&l.path().join("locked.txt"));
    let rep = sync_simple(l.path(), r.path(), Mode::Mirror);
    assert_eq!(rep.end, RunEnd::Completed);
    assert!(rep.outcomes.iter().any(|o| matches!(
        o,
        OpOutcome::Skipped {
            kind: ProblemKind::InUse,
            ..
        }
    )));
    assert_eq!(read(r.path(), "free.txt"), b"y");
}
#[test]
fn case_only_rename_is_a_rename() {
    let (l, r) = dirs();
    write_file(l.path(), "Photo.JPG", b"p", T0);
    write_file(r.path(), "photo.jpg", b"p", T0);
    sync_simple(l.path(), r.path(), Mode::Mirror);
    let names: Vec<_> = std::fs::read_dir(r.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["Photo.JPG"]);
}
#[test]
fn unicode_names_and_long_paths_work() {
    let (l, r) = dirs();
    let long = format!(
        "{}/na\u{ef}ve caf\u{e9} \u{65e5}\u{672c} \u{1f4f7}.jpg",
        vec!["d".repeat(60); 4].join("/")
    );
    write_file(l.path(), &long, b"u", T0);
    write_file(r.path(), &long, b"old", T0 - 100);
    sync_simple(l.path(), r.path(), Mode::Mirror);
    assert_eq!(read(r.path(), &long), b"u");
    assert_eq!(std::fs::read(restored(r.path(), &long)).unwrap(), b"old");
}
#[test]
fn empty_folders_are_created_and_removed_but_not_with_leftovers() {
    let (l, r) = dirs();
    mkdir(l.path(), "keep/empty");
    write_file(l.path(), "x.txt", b"x", T0);
    mkdir(r.path(), "gone/empty");
    write_file(r.path(), "old/Thumbs.db", b"t", T0);
    write_file(r.path(), "old/a.txt", b"a", T0);
    let rep = sync_simple(l.path(), r.path(), Mode::Mirror);
    assert!(r.path().join("keep/empty").is_dir() && !r.path().join("gone").exists());
    assert!(restored(r.path(), "gone/empty").is_dir());
    assert!(r.path().join("old/Thumbs.db").exists());
    assert_eq!(restore_files(r.path()), ["old/a.txt"]);
    // "old" keeps its Thumbs.db, so its removal isn't even tried.
    assert!(rep.outcomes.iter().all(|o| *o == OpOutcome::Done));
}
#[test]
fn two_way_keeps_each_sides_old_versions_on_that_side() {
    let (l, r) = dirs();
    for d in [l.path(), r.path()] {
        write_file(d, "a.txt", b"v1", T0);
        write_file(d, "b.txt", b"v1", T0);
    }
    let st = state_from_scan(l.path(), r.path());
    write_file(l.path(), "a.txt", b"v2", T0 + 100);
    std::fs::remove_file(r.path().join("b.txt")).unwrap();
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::TwoWay,
        &Selection::default(),
        Some(&st),
    );
    exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    assert_eq!(std::fs::read(restored(r.path(), "a.txt")).unwrap(), b"v1");
    assert_eq!(std::fs::read(restored(l.path(), "b.txt")).unwrap(), b"v1");
}
#[test]
fn keep_both_leaves_both_versions_on_both_sides() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"left", T0 + 100);
    write_file(r.path(), "a.txt", b"right", T0 + 200);
    let mut sel = Selection::default();
    sel.resolutions.insert(key("a.txt"), Resolution::KeepBoth);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::TwoWay, &sel, None);
    exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    for d in [l.path(), r.path()] {
        assert_eq!(
            (read(d, "a.txt"), read(d, "a (from HOMENAS).txt")),
            (b"left".to_vec(), b"right".to_vec())
        );
    }
}
#[cfg(windows)]
#[test]
fn a_skipped_op_stops_the_later_ops_of_its_item() {
    // Ruling R9, with the keep-both rename failing on a locked file.
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"left", T0 + 100);
    write_file(r.path(), "a.txt", b"right", T0 + 200);
    let mut sel = Selection::default();
    sel.resolutions.insert(key("a.txt"), Resolution::KeepBoth);
    let (_, plan) = plan_for(l.path(), r.path(), Mode::TwoWay, &sel, None);
    assert!(
        matches!(
            plan.ops[0].kind,
            filesync_engine::plan::OpKind::Rename { .. }
        ) && plan.ops.len() == 3
    );
    let lock = lock_file(&r.path().join("a.txt"));
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &rec,
    );
    drop(lock);
    assert!(matches!(
        &rep.outcomes[0],
        OpOutcome::Skipped {
            kind: ProblemKind::InUse,
            ..
        }
    ));
    assert_eq!(rep.outcomes[1..], [OpOutcome::NotRun, OpOutcome::NotRun]);
    assert_eq!(rec.count(|e| matches!(e, Event::OpStarted { .. })), 1);
    assert_eq!(
        (read(l.path(), "a.txt"), read(r.path(), "a.txt")),
        (b"left".to_vec(), b"right".to_vec())
    );
    // Nothing was stashed, so neither side has a restore folder at all.
    for d in [l.path(), r.path()] {
        assert!(!d.join(".filesync-restore").exists());
    }
    assert_eq!(rep.problems.len(), 1);
}
#[test]
fn target_appearing_after_compare_is_stashed_not_overwritten() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    write_file(r.path(), "a.txt", b"surprise", T0 + 999);
    exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    assert_eq!(read(r.path(), "a.txt"), b"new");
    assert_eq!(
        std::fs::read(restored(r.path(), "a.txt")).unwrap(),
        b"surprise"
    );
}
#[test]
fn events_report_each_op_and_the_running_byte_total() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"abc", T0);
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
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &rec,
    );
    assert_eq!(
        rec.events(),
        [
            Event::Started {
                check_total: 0,
                ops: 1,
                bytes_total: 3
            },
            Event::OpStarted {
                op: 0,
                path: RelPath::new("a.txt")
            },
            Event::Bytes {
                op: 0,
                op_done: 3,
                done: 3
            },
            Event::OpFinished {
                op: 0,
                outcome: OpOutcome::Done
            },
            Event::Finished {
                end: RunEnd::Completed
            },
        ]
    );
    assert_eq!(
        (rep.bytes_copied, rep.restore_dirs),
        (3, PerSide::new(None, None))
    );
}
#[test]
fn problems_leave_out_folders_kept_for_excluded_files() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"v2", T0 + 100);
    write_file(r.path(), "a.txt", b"v1", T0);
    mkdir(r.path(), "old");
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    // Windows writes one when a folder is looked at.
    write_file(r.path(), "old/Thumbs.db", b"t", T0);
    write_file(l.path(), "a.txt", b"v3 changed", T0 + 500);
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    let problems: Vec<_> = rep
        .problems
        .iter()
        .map(|p| (p.path.clone(), p.kind))
        .collect();
    assert_eq!(
        problems,
        [(RelPath::new("a.txt"), ProblemKind::SourceChanged)]
    );
    assert_eq!(
        rep.counts,
        DoneCounts {
            skipped: 1,
            ..DoneCounts::default()
        }
    );
    assert!(rep.restore_dirs.left.is_none() && !l.path().join(".filesync-restore").exists());
}
#[test]
fn a_folder_kept_for_left_out_files_that_holds_back_a_copy_is_reported() {
    // Ruling R9 (a): this NotEmpty held back the item's copy, so it is a problem.
    let (l, r) = dirs();
    write_file(l.path(), "x", b"file", T0);
    write_file(r.path(), "x/Thumbs.db", b"t", T0);
    let (_, plan) = plan_for(
        l.path(),
        r.path(),
        Mode::Mirror,
        &Selection::default(),
        None,
    );
    let lines: Vec<String> = plan.ops.iter().map(|o| o.kind.to_string()).collect();
    assert_eq!(lines, ["remove R x/", "copy L->R x"]);
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    assert!(matches!(
        &rep.outcomes[0],
        OpOutcome::Skipped {
            kind: ProblemKind::NotEmpty,
            ..
        }
    ));
    assert_eq!(rep.outcomes[1], OpOutcome::NotRun);
    let problems = &rep.problems;
    assert_eq!(
        problems
            .iter()
            .map(|p| (p.path.clone(), p.kind))
            .collect::<Vec<_>>(),
        [(RelPath::new("x"), ProblemKind::NotEmpty)]
    );
    assert!(
        problems[0].detail.contains("always left out"),
        "{}",
        problems[0].detail
    );
    assert_eq!(
        rep.counts,
        DoneCounts {
            skipped: 1,
            ..DoneCounts::default()
        }
    );
    assert_eq!(read(r.path(), "x/Thumbs.db"), b"t");
    assert_eq!(read(l.path(), "x"), b"file");
    assert!(!l.path().join(".filesync-restore").exists());
}
#[test]
fn a_copy_that_fails_verification_is_discarded() {
    // Step 5: the temporary file must have the source's size, and its time
    // within the tolerance.
    fn longer(tmp: &Path) {
        let mut f = std::fs::OpenOptions::new().append(true).open(tmp).unwrap();
        f.write_all(b", and more").unwrap();
    }
    fn older(tmp: &Path) {
        let f = std::fs::File::options().write(true).open(tmp).unwrap();
        let t = UNIX_EPOCH + Duration::from_secs(T0 as u64 - 100);
        f.set_modified(t).unwrap();
    }
    for alter in [longer as fn(&Path), older] {
        let (l, r) = dirs();
        write_file(l.path(), "a.txt", b"v2", T0 + 100);
        write_file(r.path(), "a.txt", b"v1", T0);
        let plan = mirror_plan(&l, &r);
        let fs = HookFs::default().after_copy(move |_, tmp| alter(tmp));
        let rep = run(&l, &r, &plan, &fs);
        assert!(
            matches!(
                &rep.outcomes[0],
                OpOutcome::Skipped {
                    kind: ProblemKind::VerifyFailed,
                    ..
                }
            ),
            "{:?}",
            rep.outcomes
        );
        // Verification comes before the stash, so the old version stays.
        assert_eq!(read(r.path(), "a.txt"), b"v1");
        assert!(!r.path().join(".filesync-restore").exists());
        assert!(tmp_files(r.path()).is_empty());
    }
}
#[test]
fn a_folder_in_the_way_of_a_copy_is_left_alone() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"a", T0);
    let plan = mirror_plan(&l, &r);
    mkdir(r.path(), "a.txt");
    write_file(r.path(), "a.txt/inside.txt", b"inside", T0);
    let rep = run(&l, &r, &plan, &RealFs);
    assert!(
        matches!(
            &rep.outcomes[0],
            OpOutcome::Skipped {
                kind: ProblemKind::InTheWay,
                ..
            }
        ),
        "{:?}",
        rep.outcomes
    );
    assert_eq!(read(r.path(), "a.txt/inside.txt"), b"inside");
    assert!(!r.path().join(".filesync-restore").exists());
    assert!(tmp_files(r.path()).is_empty());
}
#[test]
fn a_file_appearing_just_before_the_final_rename_is_stashed() {
    // Step 7 never replaces: a file that appears at the target between steps
    // 6 and 7 moves into the restore folder too, and the rename runs again.
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0);
    let plan = mirror_plan(&l, &r);
    let appeared = Arc::new(AtomicBool::new(false));
    let a2 = appeared.clone();
    let fs = HookFs::default().before_rename(move |from, to| {
        if is_tmp(from) && !a2.swap(true, Ordering::SeqCst) {
            std::fs::write(to, b"surprise")?;
        }
        Ok(())
    });
    let rep = run(&l, &r, &plan, &fs);
    assert!(appeared.load(Ordering::SeqCst));
    assert_eq!(rep.outcomes, [OpOutcome::Done]);
    assert_eq!(read(r.path(), "a.txt"), b"new");
    assert_eq!(restore_files(r.path()), ["a.txt"]);
    assert_eq!(
        std::fs::read(restored(r.path(), "a.txt")).unwrap(),
        b"surprise"
    );
    assert!(tmp_files(r.path()).is_empty());
}
#[test]
fn a_temporary_name_already_taken_is_left_alone() {
    // Ruling R10: a file already at the temporary name isn't the engine's.
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0);
    let plan = mirror_plan(&l, &r);
    let fs = HookFs::default().before_copy(|_, tmp| std::fs::write(tmp, b"not ours"));
    let rep = run(&l, &r, &plan, &fs);
    assert!(
        matches!(
            &rep.outcomes[0],
            OpOutcome::Skipped {
                kind: ProblemKind::Other,
                ..
            }
        ),
        "{:?}",
        rep.outcomes
    );
    assert!(!r.path().join("a.txt").exists());
    let tmp = tmp_files(r.path());
    assert_eq!(tmp.len(), 1, "{tmp:?}");
    assert_eq!(std::fs::read(&tmp[0]).unwrap(), b"not ours");
}
#[test]
fn a_copy_whose_attributes_cannot_be_set_is_in_place_but_reported() {
    // Step 8.
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0);
    set_attrs(l.path(), "a.txt", false, true);
    let plan = mirror_plan(&l, &r);
    let fs = HookFs::default()
        .before_set_attributes(|_| Err(io::Error::from(io::ErrorKind::PermissionDenied)));
    let rep = run(&l, &r, &plan, &fs);
    match &rep.outcomes[0] {
        OpOutcome::Skipped {
            kind: ProblemKind::AccessDenied,
            detail,
        } => assert!(
            detail.starts_with("copied, but its attributes could not be set"),
            "{detail}"
        ),
        other => panic!("{other:?}"),
    }
    assert_eq!(rep.problems.len(), 1);
    assert_eq!(read(r.path(), "a.txt"), b"new");
    assert_eq!(attrs(r.path(), "a.txt"), (false, false));
    assert!(tmp_files(r.path()).is_empty());
}
#[test]
fn removing_what_is_already_gone_is_done() {
    // Ruling R13: with the side's folder reachable, a file or folder that is
    // already gone needs no removing.
    let (l, r) = dirs();
    write_file(r.path(), "old.txt", b"old", T0);
    mkdir(r.path(), "old-dir");
    let plan = mirror_plan(&l, &r);
    let mut lines: Vec<String> = plan.ops.iter().map(|o| o.kind.to_string()).collect();
    lines.sort();
    assert_eq!(lines, ["remove R old-dir/", "remove R old.txt"]);
    std::fs::remove_file(r.path().join("old.txt")).unwrap();
    std::fs::remove_dir(r.path().join("old-dir")).unwrap();
    let rep = run(&l, &r, &plan, &RealFs);
    assert_eq!(
        (rep.end, &rep.outcomes[..]),
        (RunEnd::Completed, &[OpOutcome::Done, OpOutcome::Done][..])
    );
    assert!(!r.path().join(".filesync-restore").exists());
    assert!(tmp_files(r.path()).is_empty());
}
/// Fails every rename of a temporary file: step 7, and its retry.
fn final_rename_fails(from: &Path, _: &Path) -> io::Result<()> {
    if is_tmp(from) {
        Err(io::Error::other("the final rename fails"))
    } else {
        Ok(())
    }
}
#[test]
fn a_copy_that_moved_its_target_aside_but_did_not_finish_is_listed() {
    // Ruling R14: the target may now have no file.
    let replace = || {
        let (l, r) = dirs();
        write_file(l.path(), "a.txt", b"v2", T0 + 100);
        write_file(r.path(), "a.txt", b"v1", T0);
        let plan = mirror_plan(&l, &r);
        (l, r, plan)
    };
    // Step 6 moved the old version aside, then step 7 failed.
    let (l, r, plan) = replace();
    let rep = run(
        &l,
        &r,
        &plan,
        &HookFs::default().before_rename(final_rename_fails),
    );
    assert!(matches!(rep.outcomes[..], [OpOutcome::Skipped { .. }]));
    assert_eq!(rep.moved_aside, BTreeSet::from([0]));
    assert!(!r.path().join("a.txt").exists());
    assert_eq!(std::fs::read(restored(r.path(), "a.txt")).unwrap(), b"v1");
    assert!(tmp_files(r.path()).is_empty());

    // Step 8 failed after step 6 moved the old version aside. Listed too,
    // though the copy is in place: the next compare finds both sides the same.
    let (l, r, mut plan) = replace();
    // Only attributes the copy doesn't have yet are set.
    let OpKind::Copy { expect, .. } = &mut plan.ops[0].kind else {
        panic!("not a copy");
    };
    expect.hidden = true;
    let fs = HookFs::default()
        .before_set_attributes(|_| Err(io::Error::from(io::ErrorKind::PermissionDenied)));
    let rep = run(&l, &r, &plan, &fs);
    assert!(matches!(rep.outcomes[..], [OpOutcome::Skipped { .. }]));
    assert_eq!(rep.moved_aside, BTreeSet::from([0]));
    assert_eq!(read(r.path(), "a.txt"), b"v2");
    assert!(tmp_files(r.path()).is_empty());

    // The step-7 retry moved a file that appeared at the target aside, then
    // the rename failed again.
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0);
    let plan = mirror_plan(&l, &r);
    let renames = AtomicUsize::new(0);
    let fs = HookFs::default().before_rename(move |from, to| {
        if is_tmp(from) && renames.fetch_add(1, Ordering::SeqCst) == 0 {
            return std::fs::write(to, b"surprise");
        }
        final_rename_fails(from, to)
    });
    let rep = run(&l, &r, &plan, &fs);
    assert!(matches!(rep.outcomes[..], [OpOutcome::Skipped { .. }]));
    assert_eq!(rep.moved_aside, BTreeSet::from([0]));
    assert!(!r.path().join("a.txt").exists());
    assert_eq!(
        std::fs::read(restored(r.path(), "a.txt")).unwrap(),
        b"surprise"
    );
    assert!(tmp_files(r.path()).is_empty());
}
#[test]
fn copies_that_moved_nothing_aside_or_finished_are_not_listed() {
    // Ruling R14. Nothing was at the target, so step 7's failure moved
    // nothing aside.
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0);
    let plan = mirror_plan(&l, &r);
    let rep = run(
        &l,
        &r,
        &plan,
        &HookFs::default().before_rename(final_rename_fails),
    );
    assert!(matches!(rep.outcomes[..], [OpOutcome::Skipped { .. }]));
    assert!(rep.moved_aside.is_empty());
    assert!(!r.path().join(".filesync-restore").exists());
    // A replace that ends `Done` moved the old version aside, as it should.
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"v2", T0 + 100);
    write_file(r.path(), "a.txt", b"v1", T0);
    let plan = mirror_plan(&l, &r);
    let rep = run(&l, &r, &plan, &RealFs);
    assert_eq!(rep.outcomes, [OpOutcome::Done]);
    assert!(rep.moved_aside.is_empty());
    assert_eq!(restore_files(r.path()), ["a.txt"]);
}

/// A Mirror plan that may move files, from `l` to `r` as they are now.
fn moving_plan(l: &TempDir, r: &TempDir) -> Plan {
    let mut cmp = compare(Mode::Mirror, scan_ok(l.path()), scan_ok(r.path()), None);
    pair_moves(&mut cmp, None);
    let opts = PlanOptions {
        labels: PerSide::new("This PC".into(), "T7".into()),
    };
    build_plan(&cmp, &Selection::default(), &opts)
}
fn no_copies() -> HookFs {
    HookFs::default().before_copy(|src, _| panic!("copied {}", src.display()))
}
fn checking() -> ExecOptions {
    ExecOptions {
        check_copies: true,
        ..ExecOptions::default()
    }
}

#[test]
fn a_moved_file_is_renamed_on_the_target_and_nothing_is_copied() {
    let (l, r) = dirs();
    let big: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
    write_file(l.path(), "new/sub/big.bin", &big, T0);
    write_file(l.path(), "new/ro.txt", b"read-only", T0);
    set_attrs(l.path(), "new/ro.txt", true, true);
    write_file(r.path(), "old/sub/big.bin", &big, T0);
    write_file(r.path(), "old/ro.txt", b"read-only", T0);
    let plan = moving_plan(&l, &r);
    let rep = run(&l, &r, &plan, &no_copies());
    assert_eq!(rep.problems, []);
    assert_eq!(
        rep.counts,
        DoneCounts {
            moved: 2,
            created_folders: 2,
            removed_folders: 2,
            ..DoneCounts::default()
        }
    );
    assert_eq!((rep.bytes_copied, rep.checked), (0, 0));
    assert_eq!(read(r.path(), "new/sub/big.bin"), big);
    assert_eq!(mtime_s(r.path(), "new/sub/big.bin"), T0);
    assert_eq!(attrs(r.path(), "new/ro.txt"), (true, true));
    assert!(!r.path().join("old").exists());
}

/// Two files with one size and time, whose contents differ at `at`.
fn lookalikes(l: &TempDir, r: &TempDir, len: usize, at: usize) -> (Vec<u8>, Vec<u8>) {
    let new = vec![7u8; len];
    let mut old = new.clone();
    old[at] = 8;
    write_file(l.path(), "b.bin", &new, T0);
    write_file(r.path(), "a.bin", &old, T0);
    (new, old)
}

#[test]
fn a_file_that_only_looks_moved_is_copied_and_the_old_one_restorable() {
    const MB: usize = 1024 * 1024;
    // Small files are compared whole, large ones at three places.
    for (len, at) in [
        (10, 9),
        (MB, MB / 3),
        (3 * MB, 0),
        (3 * MB, 3 * MB / 2),
        (3 * MB, 3 * MB - 1),
    ] {
        let (l, r) = dirs();
        let (new, old) = lookalikes(&l, &r, len, at);
        let plan = moving_plan(&l, &r);
        assert_eq!(plan.ops[0].kind.to_string(), "move R a.bin -> b.bin");
        let rep = run(&l, &r, &plan, &RealFs);
        assert_eq!(rep.problems, []);
        assert_eq!(
            rep.counts,
            DoneCounts {
                copied: 1,
                removed: 1,
                ..DoneCounts::default()
            },
            "{len} bytes, other at {at}"
        );
        assert_eq!(rep.bytes_copied, len as u64);
        assert_eq!(rep.copied_instead, BTreeSet::from([0]));
        assert!(read(r.path(), "b.bin") == new);
        assert!(!r.path().join("a.bin").exists());
        assert!(std::fs::read(restored(r.path(), "a.bin")).unwrap() == old);
    }
}

#[test]
fn checking_copies_compares_a_moved_file_whole() {
    let (l, r) = dirs();
    // Between the samples of a file this size.
    let (new, _) = lookalikes(&l, &r, 3 * 1024 * 1024, 700_000);
    let rep = exec(
        l.path(),
        r.path(),
        &moving_plan(&l, &r),
        &RealFs,
        &checking(),
        &Control::default(),
        &NullSink,
    );
    assert_eq!(
        (rep.counts.copied, rep.counts.moved, rep.checked),
        (1, 0, 1)
    );
    assert!(read(r.path(), "b.bin") == new);
}

#[test]
fn a_file_that_cannot_be_moved_is_copied() {
    // Open in another program, or on a bad sector: the old copy can't be
    // renamed or read, but the source can.
    let error = |code| move || std::io::Error::from_raw_os_error(code);
    let (in_use, bad_sector) = (error(32), error(23));
    let unreadable = HookFs::default().before_same_bytes(move |_, _| Err(bad_sector()));
    let held = HookFs::default().before_rename(move |from, _| match from.ends_with("a.txt") {
        true => Err(in_use()),
        false => Ok(()),
    });
    for (fs, old_goes) in [(unreadable, true), (held, false)] {
        let (l, r) = dirs();
        write_file(l.path(), "b.txt", b"moved", T0);
        write_file(r.path(), "a.txt", b"moved", T0);
        let rep = run(&l, &r, &moving_plan(&l, &r), &fs);
        assert_eq!(read(r.path(), "b.txt"), b"moved");
        assert_eq!((rep.counts.copied, rep.bytes_copied), (1, 5));
        assert_eq!(r.path().join("a.txt").exists(), !old_goes);
        // What went wrong is about the old file, not the one that was copied.
        let problems: Vec<_> = rep.problems.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(problems, if old_goes { vec![] } else { vec!["a.txt"] });
        assert_eq!(rep.counts.removed, u64::from(old_goes));
    }
}

#[test]
fn a_move_whose_new_name_is_taken_meanwhile_keeps_both_files_restorable() {
    let (l, r) = dirs();
    write_file(l.path(), "b.txt", b"moved", T0);
    write_file(r.path(), "a.txt", b"moved", T0);
    let plan = moving_plan(&l, &r);
    write_file(r.path(), "b.txt", b"someone else's", T0 + 9);
    let rep = run(&l, &r, &plan, &RealFs);
    assert_eq!(rep.problems, []);
    assert_eq!(read(r.path(), "b.txt"), b"moved");
    assert_eq!(restore_files(r.path()), ["a.txt", "b.txt"]);
    assert_eq!(
        std::fs::read(restored(r.path(), "b.txt")).unwrap(),
        b"someone else's"
    );
}

#[test]
fn a_move_whose_source_changed_is_skipped_and_the_old_file_stays() {
    let (l, r) = dirs();
    write_file(l.path(), "b.txt", b"moved", T0);
    write_file(r.path(), "a.txt", b"moved", T0);
    let plan = moving_plan(&l, &r);
    write_file(l.path(), "b.txt", b"edited since", T0 + 50);
    let rep = run(&l, &r, &plan, &no_copies());
    assert_eq!(rep.problems.len(), 1);
    assert_eq!(rep.problems[0].kind, ProblemKind::SourceChanged);
    assert_eq!(read(r.path(), "a.txt"), b"moved");
    assert!(!r.path().join("b.txt").exists());
}

/// Writes other bytes into each copy, keeping its size and time: what a bad
/// cable or a worn-out drive does.
fn corrupting() -> HookFs {
    HookFs::default().after_copy(|src, tmp| {
        let time = std::fs::metadata(src).unwrap().modified().unwrap();
        let mut bytes = std::fs::read(tmp).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(tmp, bytes).unwrap();
        let f = std::fs::File::options().write(true).open(tmp).unwrap();
        f.set_modified(time).unwrap();
    })
}

#[test]
fn a_corrupted_copy_is_caught_and_the_old_version_stays() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"version 2", T0 + 100);
    write_file(r.path(), "a.txt", b"version 1", T0);
    write_file(l.path(), "new.txt", b"new", T0);
    let plan = mirror_plan(&l, &r);
    let rep = exec(
        l.path(),
        r.path(),
        &plan,
        &corrupting(),
        &checking(),
        &Control::default(),
        &NullSink,
    );
    assert_eq!(rep.end, RunEnd::Completed);
    let kinds: Vec<_> = rep.problems.iter().map(|p| p.kind).collect();
    assert_eq!(
        kinds,
        [ProblemKind::VerifyFailed, ProblemKind::VerifyFailed]
    );
    assert_eq!(read(r.path(), "a.txt"), b"version 1");
    assert!(!r.path().join("new.txt").exists());
    assert!(tmp_files(r.path()).is_empty());
    assert_eq!(rep.checked, 0);
    // Only the check can tell: size and time are right.
    let rep = run(&l, &r, &plan, &corrupting());
    assert_eq!(rep.problems, []);
}

#[test]
fn checking_says_so_and_counts_what_it_checked() {
    let (l, r) = dirs();
    // Around a sector, a chunk and nothing at all.
    let sizes = [
        0,
        1,
        4095,
        4096,
        4097,
        1 << 20,
        (1 << 20) + 1,
        (2 << 20) + 5000,
    ];
    for (i, len) in sizes.into_iter().enumerate() {
        let bytes: Vec<u8> = (0..len).map(|b| (b % 253) as u8).collect();
        write_file(l.path(), &format!("f{i}"), &bytes, T0);
    }
    let rec = Recorder::default();
    let rep = exec(
        l.path(),
        r.path(),
        &mirror_plan(&l, &r),
        &RealFs,
        &checking(),
        &Control::default(),
        &rec,
    );
    assert_eq!(rep.problems, []);
    assert_eq!((rep.counts.copied, rep.checked), (8, 8));
    assert_eq!(
        rec.count(|e| matches!(e, Event::Checking { done: 0, .. })),
        8
    );
    // After a full chunk with more to come.
    let far: Vec<_> = rec
        .events()
        .into_iter()
        .filter_map(|e| match e {
            Event::Checking { done, .. } if done > 0 => Some(done >> 20),
            _ => None,
        })
        .collect();
    assert_eq!(far.iter().sum::<u64>(), 1 + 1 + 2);
    let rec = Recorder::default();
    write_file(l.path(), "more", b"x", T0);
    let rep = exec(
        l.path(),
        r.path(),
        &mirror_plan(&l, &r),
        &RealFs,
        &ExecOptions::default(),
        &Control::default(),
        &rec,
    );
    assert_eq!((rep.counts.copied, rep.checked), (1, 0));
    assert_eq!(rec.count(|e| matches!(e, Event::Checking { .. })), 0);
}

#[test]
fn a_cancel_while_checking_leaves_the_old_version_and_no_temporary_file() {
    let (l, r) = dirs();
    write_file(l.path(), "a.bin", &vec![1; 3 << 20], T0 + 100);
    write_file(r.path(), "a.bin", b"version 1", T0);
    let control = Arc::new(Control::default());
    let c2 = control.clone();
    let rec = Recorder::with_hook(move |e| {
        if matches!(e, Event::Checking { .. }) {
            c2.cancel();
        }
    });
    let rep = exec(
        l.path(),
        r.path(),
        &mirror_plan(&l, &r),
        &RealFs,
        &checking(),
        &control,
        &rec,
    );
    assert_eq!(
        (rep.end, rep.outcomes),
        (RunEnd::Cancelled, vec![OpOutcome::NotRun])
    );
    assert_eq!(read(r.path(), "a.bin"), b"version 1");
    assert!(tmp_files(r.path()).is_empty());
}

/// Every call is a question to a NAS and back.
#[test]
fn a_file_costs_few_calls() {
    let (l, r) = dirs();
    write_file(l.path(), "d/new.txt", b"new", T0);
    write_file(l.path(), "d/changed.txt", b"v2", T0 + 60);
    write_file(r.path(), "d/changed.txt", b"v1", T0);
    write_file(l.path(), "d/to.txt", b"moved", T0);
    write_file(r.path(), "d/from.txt", b"moved", T0);
    let fs = FaultyFs::new(usize::MAX, Fault::Io);
    let one = ExecOptions {
        parallel_copies: 1,
        ..ExecOptions::default()
    };
    let (plan, ctrl) = (moving_plan(&l, &r), Control::default());
    let rep = exec(l.path(), r.path(), &plan, &fs, &one, &ctrl, &NullSink);
    assert_eq!((rep.counts.moved, rep.bytes_copied), (1, 5));
    let methods: Vec<_> = fs.log().iter().map(|c| c.method).collect();
    let moved = ["stat", "stat", "same_bytes", "rename", "set_attributes"];
    let copied = ["stat", "copy_to_tmp", "stat", "stat", "rename"];
    // The first file set aside makes the restore folder and, in it, `d`.
    let replaced = ["stat", "copy_to_tmp", "stat", "stat", "stat"];
    let aside = [
        "create_dir_all",
        "set_attributes",
        "rename",
        "create_dir_all",
    ];
    let all = [
        &moved[..],
        &replaced,
        &aside,
        &["rename", "rename"],
        &copied,
    ]
    .concat();
    assert_eq!(methods, all);
}

/// Samba shows names that start with a dot as hidden, such as the temporary
/// file's.
#[test]
fn a_hidden_file_stays_hidden_when_its_temporary_file_already_looked_so() {
    let (l, r) = dirs();
    write_file(l.path(), "h.txt", b"hidden", T0);
    RealFs
        .set_attributes(&l.path().join("h.txt"), false, true)
        .unwrap();
    let hide = |p: &Path, hidden| RealFs.set_attributes(p, false, hidden);
    let fs = HookFs::default()
        .after_copy(move |_, tmp| hide(tmp, true).unwrap())
        .before_rename(move |tmp, _| hide(tmp, false));
    let rep = run(&l, &r, &mirror_plan(&l, &r), &fs);
    assert_eq!(rep.problems, []);
    let (_, there) = RealFs.stat(&r.path().join("h.txt")).unwrap().unwrap();
    assert!(there.hidden);
}

/// Windows says "network path not found" for a lost share, which looks like a
/// missing folder.
#[test]
fn a_copy_that_starts_again_leaves_nothing_of_the_first_try() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"all of it", T0);
    let first = AtomicBool::new(true);
    let fs = HookFs::default().before_copy(move |_, tmp| {
        if !first.swap(false, Ordering::SeqCst) {
            return Ok(());
        }
        std::fs::write(tmp, b"all")?;
        Err(io::ErrorKind::NotFound.into())
    });
    let rep = run(&l, &r, &mirror_plan(&l, &r), &fs);
    assert_eq!(rep.problems, []);
    assert_eq!(std::fs::read(r.path().join("a.txt")).unwrap(), b"all of it");
    assert_eq!(tmp_files(r.path()), Vec::<std::path::PathBuf>::new());
}

/// Windows takes many times longer for renames on one drive that overlap.
#[test]
fn files_moved_or_set_aside_on_one_drive_take_turns() {
    let (l, r) = dirs();
    for i in 0..30 {
        write_file(r.path(), &format!("gone/{i}"), b"gone", T0);
        write_file(r.path(), &format!("changed/{i}"), b"v1", T0);
        write_file(l.path(), &format!("changed/{i}"), b"v2", T0 + 60);
        let bytes = format!("moved {i}");
        write_file(r.path(), &format!("a/{i}"), bytes.as_bytes(), T0);
        write_file(l.path(), &format!("b/{i}"), bytes.as_bytes(), T0);
    }
    let (now, overlaps) = (Arc::new(AtomicUsize::new(0)), Arc::default());
    let seen: Arc<AtomicUsize> = Arc::clone(&overlaps);
    let fs = HookFs::default().before_rename(move |from, _| {
        // A copy getting its name.
        if is_tmp(from) {
            return Ok(());
        }
        if now.fetch_add(1, Ordering::SeqCst) > 0 {
            seen.fetch_add(1, Ordering::SeqCst);
        }
        std::thread::sleep(Duration::from_millis(2));
        now.fetch_sub(1, Ordering::SeqCst);
        Ok(())
    });
    let rep = run(&l, &r, &moving_plan(&l, &r), &fs);
    let c = rep.counts;
    assert_eq!((c.moved, c.removed, c.replaced), (30, 30, 30));
    assert_eq!(overlaps.load(Ordering::SeqCst), 0);
}

#[test]
fn many_removed_and_moved_files_and_folders_all_get_there() {
    let (l, r) = dirs();
    let gone = |i: usize| format!("gone {}/sub {}/f{i}.txt", i % 5, i % 9);
    for i in 0..200 {
        write_file(r.path(), &gone(i), format!("gone {i}").as_bytes(), T0);
        let bytes = format!("moved {i}");
        write_file(
            r.path(),
            &format!("a/{}/m{i}", i % 11),
            bytes.as_bytes(),
            T0,
        );
        write_file(
            l.path(),
            &format!("b/{}/m{i}", i % 13),
            bytes.as_bytes(),
            T0,
        );
        mkdir(l.path(), &format!("made/{}/{i}", i % 7));
    }
    let rep = run(&l, &r, &moving_plan(&l, &r), &no_copies());
    assert_eq!(rep.problems, []);
    let c = rep.counts;
    assert_eq!(
        (c.moved, c.removed, c.removed_folders),
        (200, 200, 5 + 45 + 12)
    );
    let left = mirror_plan(&l, &r);
    assert_eq!(left.ops, [], "nothing is left to do");
    for i in 0..200 {
        let aside = std::fs::read(restored(r.path(), &gone(i))).unwrap();
        assert_eq!(aside, format!("gone {i}").as_bytes());
    }
}

/// Runs `plan` from `l` to `r` without keeping old versions.
fn overwrite(l: &TempDir, r: &TempDir, plan: &Plan, fs: &dyn Fs) -> RunReport {
    let opts = ExecOptions {
        keep_old: false,
        ..ExecOptions::default()
    };
    let control = Control::default();
    exec(l.path(), r.path(), plan, fs, &opts, &control, &NullSink)
}
fn has_restore_folder(root: &TempDir) -> bool {
    root.path().join(".filesync-restore").exists()
}
#[test]
fn overwriting_keeps_no_old_versions() {
    let (l, r) = dirs();
    for (name, readonly) in [("chg.txt", false), ("ro.txt", true)] {
        write_file(l.path(), name, b"new", T0 + 100);
        write_file(r.path(), name, b"old", T0);
        write_file(r.path(), &format!("gone/{name}"), b"gone", T0);
        set_attrs(r.path(), name, readonly, false);
        set_attrs(r.path(), &format!("gone/{name}"), readonly, true);
    }
    // The name is written in other capitals.
    write_file(l.path(), "Photo.JPG", b"new", T0 + 100);
    write_file(r.path(), "photo.jpg", b"old", T0);
    let rep = overwrite(&l, &r, &mirror_plan(&l, &r), &RealFs);
    assert!(
        rep.outcomes.iter().all(|o| *o == OpOutcome::Done),
        "{:?}",
        rep.outcomes
    );
    let counts = &rep.counts;
    assert_eq!(
        (counts.replaced, counts.removed, counts.removed_folders),
        (3, 2, 1)
    );
    let mut names: Vec<_> = std::fs::read_dir(r.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["Photo.JPG", "chg.txt", "ro.txt"]);
    for name in names {
        assert_eq!(read(r.path(), &name), b"new");
        assert_eq!(attrs(r.path(), &name), (false, false));
    }
    assert_eq!(rep.restore_dirs, PerSide::new(None, None));
    assert_eq!(rep.kept_anyway, 0);
}
/// A file reported as skipped is still the old one.
#[cfg(windows)]
#[test]
fn overwriting_loses_nothing_when_the_new_capitals_fail() {
    let (l, r) = dirs();
    write_file(l.path(), "Photo.JPG", b"new", T0 + 100);
    write_file(r.path(), "photo.jpg", b"old", T0);
    let fs = HookFs::default().before_rename(|_, _| Err(io::Error::other("no")));
    let rep = overwrite(&l, &r, &mirror_plan(&l, &r), &fs);
    assert_eq!(rep.problems.len(), 1);
    assert_eq!(read(r.path(), "photo.jpg"), b"old");
}
/// The user agreed to replace or remove the file that the comparison showed,
/// not one that someone has worked on since. A sync from the queue can come
/// hours later.
#[test]
fn a_file_that_changed_after_the_comparison_is_left_alone() {
    for keep_old in [true, false] {
        let (l, r) = dirs();
        write_file(l.path(), "chg.txt", b"new", T0 + 100);
        for name in ["chg.txt", "gone.txt", "same.txt"] {
            write_file(r.path(), name, b"old", T0);
        }
        write_file(l.path(), "same.txt", b"new", T0 + 100);
        let plan = mirror_plan(&l, &r);
        for name in ["chg.txt", "gone.txt"] {
            write_file(r.path(), name, b"edited", T0 + 500);
        }
        let rep = match keep_old {
            true => run(&l, &r, &plan, &RealFs),
            false => overwrite(&l, &r, &plan, &RealFs),
        };
        let mut problems: Vec<_> = rep
            .problems
            .iter()
            .map(|p| (p.path.as_str(), p.kind))
            .collect();
        problems.sort_by_key(|p| p.0);
        assert_eq!(
            problems,
            ["chg.txt", "gone.txt"].map(|name| (name, ProblemKind::SourceChanged))
        );
        for name in ["chg.txt", "gone.txt"] {
            assert_eq!(read(r.path(), name), b"edited");
        }
        assert_eq!(read(r.path(), "same.txt"), b"new");
        assert_eq!(rep.kept_anyway, 0);
        assert!(tmp_files(r.path()).is_empty());
    }
}
/// The comparison hadn't seen it, so nobody agreed to lose it.
#[test]
fn overwriting_keeps_a_file_that_appeared_after_the_comparison() {
    let (l, r) = dirs();
    write_file(l.path(), "new.txt", b"new", T0);
    let plan = mirror_plan(&l, &r);
    write_file(r.path(), "new.txt", b"someone's", T0 + 500);
    let rep = overwrite(&l, &r, &plan, &RealFs);
    assert_eq!(rep.kept_anyway, 1);
    assert_eq!(read(r.path(), "new.txt"), b"new");
    assert_eq!(restore_files(r.path()), ["new.txt"]);
}
#[test]
fn the_old_file_of_a_move_stays_if_it_changed_after_the_comparison() {
    let (l, r) = dirs();
    write_file(l.path(), "b.txt", b"moved", T0);
    write_file(r.path(), "a.txt", b"moved", T0);
    let plan = moving_plan(&l, &r);
    write_file(r.path(), "a.txt", b"edited since", T0 + 50);
    let rep = run(&l, &r, &plan, &RealFs);
    assert_eq!(read(r.path(), "b.txt"), b"moved");
    assert_eq!(read(r.path(), "a.txt"), b"edited since");
    let problems: Vec<_> = rep.problems.iter().map(|p| p.path.as_str()).collect();
    assert_eq!(problems, ["a.txt"]);
    assert!(!has_restore_folder(&r));
}
#[cfg(windows)]
#[test]
fn overwriting_leaves_a_file_in_use_as_it_was() {
    let (l, r) = dirs();
    write_file(l.path(), "chg.txt", b"new", T0 + 100);
    for name in ["chg.txt", "gone.txt"] {
        write_file(r.path(), name, b"old", T0);
        set_attrs(r.path(), name, true, false);
    }
    let plan = mirror_plan(&l, &r);
    let locks = ["chg.txt", "gone.txt"].map(|name| lock_file(&r.path().join(name)));
    let rep = overwrite(&l, &r, &plan, &RealFs);
    drop(locks);
    for outcome in &rep.outcomes {
        assert!(
            matches!(
                outcome,
                OpOutcome::Skipped {
                    kind: ProblemKind::InUse,
                    ..
                }
            ),
            "{outcome:?}"
        );
    }
    for name in ["chg.txt", "gone.txt"] {
        assert_eq!(read(r.path(), name), b"old");
        assert_eq!(attrs(r.path(), name), (true, false));
    }
    assert!(!has_restore_folder(&r) && tmp_files(r.path()).is_empty());
}
/// A copy that doesn't match its original never takes the old file's place.
#[test]
fn overwriting_waits_for_a_good_copy() {
    let (l, r) = dirs();
    write_file(l.path(), "a.txt", b"new", T0 + 100);
    write_file(r.path(), "a.txt", b"old", T0);
    let plan = mirror_plan(&l, &r);
    let fs = HookFs::default().after_copy(|_, tmp| std::fs::write(tmp, b"ne").unwrap());
    let rep = overwrite(&l, &r, &plan, &fs);
    assert!(matches!(rep.outcomes[..], [OpOutcome::Skipped { .. }]));
    assert_eq!(read(r.path(), "a.txt"), b"old");
    assert!(!has_restore_folder(&r) && tmp_files(r.path()).is_empty());
}
