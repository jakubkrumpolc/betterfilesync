mod support;

use filesync_engine::exec::{Control, DoneCounts, Event, ExecOptions, NullSink, OpOutcome, RunEnd};
use filesync_engine::fs::{ProblemKind, RealFs};
use filesync_engine::model::{Mode, PerSide};
use filesync_engine::paths::RelPath;
use filesync_engine::selection::{Resolution, Selection};
use support::fakes::HookFs;
use support::run::*;
use support::*;
use tempfile::TempDir;

fn dirs() -> (TempDir, TempDir) {
    (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap())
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
        rep.counts(&plan),
        DoneCounts {
            copied: 1,
            replaced: 1,
            removed: 1,
            renamed: 0,
            skipped: 0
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
    let fs = HookFs {
        inner: RealFs,
        after_copy: Box::new(|src| std::fs::write(src, b"part 1 + part 2").unwrap()),
    };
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
    assert!(rep.outcomes.iter().any(|o| matches!(
        o,
        OpOutcome::Skipped {
            kind: ProblemKind::NotEmpty,
            ..
        }
    )));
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
    assert_eq!(rep.problems(&plan).len(), 1);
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
                ops: 1,
                bytes_total: 3
            },
            Event::OpStarted {
                op: 0,
                path: RelPath::new("a.txt")
            },
            Event::Bytes { done: 3 },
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
    write_file(r.path(), "old/Thumbs.db", b"t", T0);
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
    let problems: Vec<_> = rep
        .problems(&plan)
        .into_iter()
        .map(|(p, k, _)| (p, k))
        .collect();
    assert_eq!(
        problems,
        [(RelPath::new("a.txt"), ProblemKind::SourceChanged)]
    );
    assert_eq!(
        rep.counts(&plan),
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
    let problems = rep.problems(&plan);
    assert_eq!(
        problems
            .iter()
            .map(|(p, k, _)| (p.clone(), *k))
            .collect::<Vec<_>>(),
        [(RelPath::new("x"), ProblemKind::NotEmpty)]
    );
    assert!(
        problems[0].2.contains("always left out"),
        "{}",
        problems[0].2
    );
    assert_eq!(
        rep.counts(&plan),
        DoneCounts {
            skipped: 1,
            ..DoneCounts::default()
        }
    );
    assert_eq!(read(r.path(), "x/Thumbs.db"), b"t");
    assert_eq!(read(l.path(), "x"), b"file");
    assert!(!l.path().join(".filesync-restore").exists());
}
