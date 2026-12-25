mod support;

use chrono::TimeDelta;
use filesync_engine::fs::tmp_name;
use filesync_engine::plan::{PlanOptions, build_plan};
use filesync_engine::platform::{
    self, AwakeGuard, Device, EjectError, FolderRef, Location, Platform, Space,
};
use filesync_engine::restore::run_folder_name;
use filesync_engine::{
    Action, CompareError, CompareRequest, Compared, Control, Engine, Event, EventSink, ExecOptions,
    Guard, LoggedAction, LoggedRun, Mode, Note, NullSink, OpOutcome, PerSide, Plan, RelPath,
    Resolution, RunEnd, ScanProgress, Selection, Side, SyncError, Way, wait_until_reachable,
};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use support::fakes::{Fault, FaultyFs, HookFs, SpacePlatform, SwapPlatform};
use support::fixtures::{all_differences, random};
use support::invariants::*;
use support::run::{Env, Recorder};
use support::*;

/// Notes when the plan came, among the events.
#[derive(Default)]
struct PlanWatcher(Mutex<Vec<String>>);

impl EventSink for PlanWatcher {
    fn planned(&self, plan: &Arc<Plan>) {
        self.0
            .lock()
            .unwrap()
            .push(format!("plan of {}", plan.ops.len()));
    }

    fn emit(&self, e: Event) {
        if let Event::Started { ops, .. } = e {
            self.0.lock().unwrap().push(format!("started {ops}"));
        }
    }
}

#[test]
fn the_sink_gets_the_plan_first() {
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    write_file(env.left(), "docs/b.txt", b"b", T0);
    let c = env.compare(Mode::Mirror);
    let watcher = PlanWatcher::default();
    env.engine
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &Control::default(),
            &watcher,
        )
        .unwrap();
    // The folder and the two files.
    assert_eq!(*watcher.0.lock().unwrap(), ["plan of 3", "started 3"]);
}

#[test]
fn mirror_end_to_end() {
    let env = Env::new();
    all_differences(env.left(), env.right());
    let (bl, br) = (Snapshot::take(env.left()), Snapshot::take(env.right()));
    let c = env.compare(Mode::Mirror);
    env.sync(&c, &Selection::default());
    assert_mirrored(env.left(), env.right(), &[]);
    assert_eq!(Snapshot::take(env.left()), bl);
    assert_no_data_lost(&br, env.right());
    env.assert_nothing_left_to_do(Mode::Mirror);
}

#[test]
fn mirror_leaves_left_out_folders_untouched() {
    let env = Env::new();
    write_file(env.left(), "keep/a", b"a", T0);
    write_file(env.left(), "skip/b", b"b", T0);
    write_file(env.right(), "skip/old", b"o", T0);
    let c = env.compare(Mode::Mirror);
    let mut sel = Selection::default();
    sel.left_out.insert(key("skip"));
    env.sync(&c, &sel);
    assert!(
        env.right().join("keep/a").exists()
            && env.right().join("skip/old").exists()
            && !env.right().join("skip/b").exists()
    );
    assert_mirrored(env.left(), env.right(), &["skip"]);
}

#[test]
fn update_does_not_bring_back_deleted_files() {
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    write_file(env.left(), "b.txt", b"b", T0);
    let c = env.compare(Mode::Update);
    env.sync(&c, &Selection::default());
    std::fs::remove_file(env.right().join("b.txt")).unwrap();
    let c = env.compare(Mode::Update);
    let (s, _) = env.engine.check(&c, &Selection::default());
    assert_eq!((s.deleted_on_right, s.totals.new.files), (1, 0));
    env.sync(&c, &Selection::default());
    assert!(!env.right().join("b.txt").exists());
    let mut sel = Selection::default();
    sel.opted_in.insert(key("b.txt"));
    env.sync(&env.compare(Mode::Update), &sel);
    assert_eq!(read(env.right(), "b.txt"), b"b");
}

#[test]
fn update_without_stored_state_copies_everything_missing() {
    let env = Env::new();
    write_file(env.left(), "b.txt", b"b", T0);
    env.sync(&env.compare(Mode::Update), &Selection::default());
    std::fs::remove_file(env.right().join("b.txt")).unwrap();
    std::fs::remove_dir_all(env.data().join("pairs")).unwrap();
    assert_eq!(
        act(&env.compare(Mode::Update).comparison, "b.txt").0,
        Action::Copy(Way::ToRight)
    );
}

#[test]
fn two_way_end_to_end() {
    let env = Env::new();
    write_file(env.left(), "a", b"a1", T0);
    write_file(env.right(), "b", b"b1", T0);
    write_file(env.left(), "c", b"c1", T0);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    write_file(env.left(), "a", b"a2", T0 + 100);
    write_file(env.right(), "b", b"b2", T0 + 100);
    std::fs::remove_file(env.right().join("c")).unwrap();
    let before = (Snapshot::take(env.left()), Snapshot::take(env.right()));
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    for d in [env.left(), env.right()] {
        assert_eq!(
            (read(d, "a"), read(d, "b")),
            (b"a2".to_vec(), b"b2".to_vec())
        );
        assert!(!d.join("c").exists());
    }
    assert_no_data_lost(&before.0, env.left());
    assert_no_data_lost(&before.1, env.right());
    env.assert_nothing_left_to_do(Mode::TwoWay);
}

#[test]
fn two_way_conflicts_are_left_alone_until_resolved() {
    let env = Env::new();
    write_file(env.left(), "a", b"left", T0);
    write_file(env.right(), "a", b"right", T0 + 100);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    assert_eq!(
        (read(env.left(), "a"), read(env.right(), "a")),
        (b"left".to_vec(), b"right".to_vec())
    );
    let mut sel = Selection::default();
    sel.resolutions.insert(key("a"), Resolution::KeepRight);
    env.sync(&env.compare(Mode::TwoWay), &sel);
    assert_eq!(read(env.left(), "a"), b"right");
    assert_eq!(std::fs::read(restored(env.left(), "a")).unwrap(), b"left");
}

#[test]
fn two_way_after_update_removes_nothing_from_the_left() {
    // Ruling R18: Update PC -> NAS, prune the NAS, then Two-way. The pruned
    // file must not be removed from the PC.
    let env = Env::new();
    write_file(env.left(), "junk.jpg", b"junk", T0);
    write_file(env.left(), "keep.jpg", b"keep", T0);
    env.sync(&env.compare(Mode::Update), &Selection::default());
    std::fs::remove_file(env.right().join("junk.jpg")).unwrap();
    let c = env.compare(Mode::TwoWay);
    assert!(c.state.is_none() && !c.comparison.had_state);
    assert_eq!(
        act(&c.comparison, "junk.jpg"),
        (Action::Copy(Way::ToRight), None)
    );
    assert!(
        c.comparison
            .items
            .values()
            .all(|i| !matches!(i.action, Action::Remove(_)))
    );
    // The copy back fails. The Update record must not come back with it.
    let fs = HookFs::default().before_copy(|src, _| {
        if src.ends_with("junk.jpg") {
            Err(io::Error::other("the copy fails"))
        } else {
            Ok(())
        }
    });
    let engine = Engine::with_parts(env.data().to_path_buf(), platform::current(), Arc::new(fs));
    let rep = engine
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &Control::default(),
            &NullSink,
        )
        .unwrap();
    assert!(
        matches!(rep.outcomes[..], [OpOutcome::Skipped { .. }]),
        "{:?}",
        rep.outcomes
    );
    let c = env.compare(Mode::TwoWay);
    assert_eq!(
        act(&c.comparison, "junk.jpg"),
        (Action::Copy(Way::ToRight), None)
    );
    env.sync(&c, &Selection::default());
    for d in [env.left(), env.right()] {
        assert_eq!(read(d, "junk.jpg"), b"junk");
    }
    assert!(!env.left().join(".filesync-restore").exists());
    env.assert_nothing_left_to_do(Mode::TwoWay);
}

#[test]
fn update_after_two_way_still_sees_deletions_on_the_right() {
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    std::fs::remove_file(env.right().join("a.txt")).unwrap();
    let c = env.compare(Mode::Update);
    assert_eq!(
        act(&c.comparison, "a.txt"),
        (Action::Nothing, Some(Note::DeletedOnRight))
    );
    env.sync(&c, &Selection::default());
    assert!(!env.right().join("a.txt").exists());
    assert_eq!(read(env.left(), "a.txt"), b"a");
}

#[test]
fn swapping_sides_reuses_two_way_state() {
    let env = Env::new();
    write_file(env.left(), "a", b"a", T0);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    std::fs::remove_file(env.left().join("a")).unwrap();
    let c = env.compare_swapped(Mode::TwoWay); // left = env.right(), right = env.left()
    assert_eq!(act(&c.comparison, "a").0, Action::Remove(Side::Left));
}

#[test]
fn random_scenarios_keep_every_invariant() {
    for seed in 0..30 {
        for mode in [Mode::Mirror, Mode::Update, Mode::TwoWay] {
            let env = Env::new();
            random(seed, env.left(), env.right());
            let (bl, br) = (Snapshot::take(env.left()), Snapshot::take(env.right()));
            env.sync(&env.compare(mode), &Selection::default());
            if mode != Mode::TwoWay {
                assert_eq!(Snapshot::take(env.left()), bl, "seed {seed} {mode:?}");
                // `Snapshot` leaves the engine's own files out.
                assert_no_engine_files(env.left());
            } else {
                assert_no_data_lost(&bl, env.left());
            }
            assert_no_data_lost(&br, env.right());
            if mode == Mode::Mirror {
                assert_mirrored(env.left(), env.right(), &[]);
            }
            env.assert_nothing_left_to_do(mode);
        }
    }
}

/// Without old versions, only what was to be replaced or removed is gone.
#[test]
fn random_scenarios_overwrite_nothing_else() {
    for seed in 0..30 {
        for mode in [Mode::Mirror, Mode::Update, Mode::TwoWay] {
            let env = Env::new().overwriting();
            random(seed, env.left(), env.right());
            let before = PerSide::new(Snapshot::take(env.left()), Snapshot::take(env.right()));
            let c = env.compare(mode);
            env.sync(&c, &Selection::default());
            for (side, root) in [(Side::Left, env.left()), (Side::Right, env.right())] {
                assert_no_engine_files(root);
                let now = Snapshot::take(root);
                for (key, (path, hash)) in &before.get(side).files {
                    let goes = c.comparison.items.get(key).is_some_and(|i| match i.action {
                        Action::Replace(way) => way.target() == side,
                        Action::Remove(on) => on == side,
                        _ => false,
                    });
                    let same = now.files.get(key).is_some_and(|(_, h)| h == hash);
                    assert!(goes || same, "seed {seed} {mode:?}: {path} on the {side:?}");
                }
            }
            if mode == Mode::Mirror {
                assert_mirrored(env.left(), env.right(), &[]);
            }
            env.assert_nothing_left_to_do(mode);
        }
    }
}

/// Old versions that go before the sync starts are room it can use.
#[test]
fn expired_versions_count_as_room() {
    let env = Env::with_platform(Arc::new(SpacePlatform {
        inner: platform::current(),
        free: 1,
    }));
    write_file(env.left(), "big", b"12345", T0);
    let blocked = |env: &Env| {
        let guards = env
            .engine
            .check(&env.compare(Mode::Mirror), &Selection::default())
            .1;
        !guards.is_empty()
    };
    // On the side that isn't written nothing is cleaned up.
    write_file(
        env.left(),
        ".filesync-restore/2020-01-01 00-00-00/x",
        b"1234",
        T0,
    );
    let young = chrono::Local::now().format(".filesync-restore/%Y-%m-%d %H-%M-%S/x");
    write_file(env.right(), &young.to_string(), b"1234", T0);
    assert!(blocked(&env));
    write_file(
        env.right(),
        ".filesync-restore/2020-01-01 00-00-00/a/x",
        b"1234",
        T0,
    );
    assert!(!blocked(&env));
    env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert_eq!(read(env.right(), "big"), b"12345");
    assert_eq!(read(env.right(), &young.to_string()), b"1234");
}

/// Replacing a file in place needs room for the new one beside the old one;
/// what is removed first makes room.
#[test]
fn overwriting_needs_less_room() {
    let room = |free| {
        let inner = platform::current();
        Env::with_platform(Arc::new(SpacePlatform { inner, free }))
    };
    for (env, fits) in [
        (room(4), false),
        (room(4).overwriting(), true),
        (room(3).overwriting(), false),
    ] {
        write_file(env.left(), "chg", b"123456789", T0 + 100);
        write_file(env.right(), "chg", b"12345678", T0);
        write_file(env.right(), "gone", b"12345", T0);
        let (_, guards) = env
            .engine
            .check(&env.compare(Mode::Mirror), &Selection::default());
        let space = |g: &Guard| matches!(g, Guard::NotEnoughSpace { .. });
        assert_eq!(!guards.iter().any(space), fits, "{guards:?}");
    }
}

/// Large files start first, so what small ones free can't be counted on for
/// them, whatever their names.
#[test]
fn overwriting_a_large_file_does_not_wait_for_what_small_ones_free() {
    const BIG: usize = 3 << 20;
    for (free, fits) in [(BIG as u64 - 1, false), (2 * BIG as u64, true)] {
        let inner = platform::current();
        let env = Env::with_platform(Arc::new(SpacePlatform { inner, free })).overwriting();
        write_file(env.left(), "z-new", &vec![1; BIG], T0);
        for i in 0..40 {
            write_file(env.left(), &format!("a-{i}"), &[1; 10], T0 + 100);
            write_file(env.right(), &format!("a-{i}"), &[1; 100_000], T0);
        }
        let c = env.compare(Mode::Mirror);
        let (_, guards) = env.engine.check(&c, &Selection::default());
        assert_eq!(guards.is_empty(), fits, "{free}: {guards:?}");
    }
}

/// What a broken-off run left behind is deleted before the next one starts,
/// so it must not block that one.
#[test]
fn leftovers_of_a_crash_count_as_room() {
    let env = Env::with_platform(Arc::new(SpacePlatform {
        inner: platform::current(),
        free: 1,
    }));
    write_file(env.left(), "sub/big", b"12345", T0);
    let left_behind = format!("sub/{}", tmp_name());
    write_file(env.right(), &left_behind, b"1234", T0);
    env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert_eq!(read(env.right(), "sub/big"), b"12345");
    assert!(!env.right().join(&left_behind).exists());
}

/// Only folders that will be empty are offered for removal, and all of them.
#[test]
fn random_mirrors_remove_exactly_the_folders_they_offer() {
    for seed in 0..40 {
        let env = Env::new();
        let mut rng = fastrand::Rng::with_seed(seed);
        write_file(env.left(), "seed.txt", b"seed", T0);
        let mut sel = Selection::default();
        for i in 0..rng.usize(5..=25) {
            let depth = rng.usize(1..=3);
            let dir = (0..depth)
                .map(|_| format!("d{}", rng.usize(0..3)))
                .collect::<Vec<_>>()
                .join("/");
            let side = if rng.u8(0..5) == 0 {
                env.left()
            } else {
                env.right()
            };
            match rng.u8(0..6) {
                0 => write_file(side, &format!("{dir}/Thumbs.db"), b"t", T0),
                1 | 2 => mkdir(side, &dir),
                _ => write_file(side, &format!("{dir}/f{i}"), b"f", T0),
            }
            match rng.u8(0..12) {
                0 => _ = sel.left_out.insert(key(&dir)),
                1 => _ = sel.left_out.insert(key(&format!("{dir}/f{i}"))),
                _ => {}
            }
        }
        let c = env.compare(Mode::Mirror);
        let (sum, _) = env.engine.check(&c, &sel);
        let rep = env.sync(&c, &sel);
        assert!(
            rep.outcomes.iter().all(|o| *o == OpOutcome::Done),
            "seed {seed}: {:?}",
            rep.outcomes
        );
        assert_eq!(
            (rep.counts.removed, rep.counts.removed_folders),
            (sum.remove_files.right, sum.remove_folders.right),
            "seed {seed}"
        );
        let c = env.compare(Mode::Mirror);
        assert!(c.plan(&sel).ops.is_empty(), "seed {seed}");
        // Whatever stays for its contents does have some.
        for (k, item) in &c.comparison.items {
            if item.action == Action::Remove(Side::Right) && !sel.is_left_out(k) {
                let left = std::fs::read_dir(item.path.to_os(env.right())).unwrap();
                assert!(left.count() > 0, "seed {seed}: {k:?} is empty");
            }
        }
    }
}

#[test]
fn a_two_way_replace_whose_final_rename_failed_is_copied_next_time() {
    // Ruling R14. The old version moved into the restore folder, but the new
    // one never reached its place. The next compare must copy it again, not
    // read the missing file as deleted on the right.
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a v1", T0);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    write_file(env.left(), "a.txt", b"a v2, edited on the left", T0 + 100);
    let c = env.compare(Mode::TwoWay);
    assert_eq!(act(&c.comparison, "a.txt").0, Action::Replace(Way::ToRight));
    let fs = HookFs::default().before_rename(|from, _| {
        if from.to_string_lossy().ends_with(".filesync-tmp") {
            Err(io::Error::other("the final rename fails"))
        } else {
            Ok(())
        }
    });
    let engine = Engine::with_parts(env.data().to_path_buf(), platform::current(), Arc::new(fs));
    let rep = engine
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &Control::default(),
            &NullSink,
        )
        .unwrap();
    assert!(
        matches!(rep.outcomes[..], [OpOutcome::Skipped { .. }]),
        "{:?}",
        rep.outcomes
    );
    assert!(!env.right().join("a.txt").exists());
    assert_eq!(
        std::fs::read(restored(env.right(), "a.txt")).unwrap(),
        b"a v1"
    );
    let c = env.compare(Mode::TwoWay);
    assert_eq!(
        act(&c.comparison, "a.txt"),
        (Action::Copy(Way::ToRight), None)
    );
    env.sync(&c, &Selection::default());
    assert_eq!(read(env.right(), "a.txt"), b"a v2, edited on the left");
    env.assert_nothing_left_to_do(Mode::TwoWay);
}

#[test]
fn a_folder_swapped_after_the_compare_is_refused() {
    // I3 (a): SSD A is swapped for SSD B, with the same letter and layout,
    // between Compare and Sync. The plan made for A must not run on B.
    for side in [Side::Left, Side::Right] {
        let platform = Arc::new(SwapPlatform::new(platform::current()));
        let env = Env::with_platform(platform.clone());
        write_file(env.left(), "a.txt", b"a", T0);
        write_file(env.right(), "b.txt", b"b", T0);
        for d in [env.left(), env.right()] {
            write_file(d, ".filesync-restore/2020-01-01 00-00-00/x", b"x", T0);
            write_file(d, ".~fs00000000.filesync-tmp", b"partial", T0);
        }
        let c = env.compare(Mode::TwoWay);
        let before = (everything(env.left()), everything(env.right()));
        platform.swap(c.sides.get(side).path.as_path());
        let r = env.engine.sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &Control::default(),
            &NullSink,
        );
        assert!(
            matches!(r, Err(SyncError::FolderChanged { side: s }) if s == side),
            "{side:?}: {r:?}"
        );
        // Nothing written, nothing purged, no state, no log.
        assert_eq!((everything(env.left()), everything(env.right())), before);
        assert_eq!(std::fs::read_dir(env.data()).unwrap().count(), 0);
    }
}

#[test]
fn a_folder_gone_after_the_compare_is_refused() {
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    let c = env.compare(Mode::Mirror);
    let moved = env.right().with_extension("moved");
    std::fs::rename(env.right(), &moved).unwrap();
    let r = env.engine.sync(
        &c,
        &Selection::default(),
        true,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    std::fs::rename(&moved, env.right()).unwrap();
    assert!(
        matches!(r, Err(SyncError::FolderGone { side: Side::Right })),
        "{r:?}"
    );
    assert!(everything(env.right()).is_empty());
}

#[test]
fn sync_reports_a_deleted_folder_as_gone() {
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    let c = env.compare(Mode::Mirror);
    std::fs::remove_dir_all(env.left()).unwrap();
    let r = env.engine.sync(
        &c,
        &Selection::default(),
        true,
        &ExecOptions::default(),
        &Control::default(),
        &NullSink,
    );
    assert!(
        matches!(r, Err(SyncError::FolderGone { side: Side::Left })),
        "{r:?}"
    );
    // Nothing written, no log.
    assert!(everything(env.right()).is_empty());
    assert_eq!(std::fs::read_dir(env.data()).unwrap().count(), 0);
}

#[test]
fn wait_until_reachable_reports_the_missing_side() {
    let env = Env::new();
    let cancel = AtomicBool::new(false);
    let both = PerSide::new(env.left().to_path_buf(), env.right().to_path_buf());
    assert_eq!(wait_until_reachable(&both, &cancel), Ok(()));
    let missing = PerSide::new(env.left().to_path_buf(), env.right().join("missing"));
    let r = wait_until_reachable(&missing, &cancel);
    assert!(
        matches!(
            r,
            Err(CompareError::Unreachable {
                side: Side::Right,
                ..
            })
        ),
        "{r:?}"
    );
}

#[test]
fn a_different_drive_reconnected_in_place_is_still_lost() {
    // I3 (b): the connection drops before anything is written, and another
    // volume answers at the same path. That must read as "still lost": the
    // run keeps waiting, and a cancel ends it with nothing written.
    let platform = Arc::new(SwapPlatform::new(platform::current()));
    let env = Env::with_platform(platform.clone());
    for i in 0..3 {
        write_file(env.left(), &format!("f{i}.txt"), b"f", T0);
    }
    let c = env.compare(Mode::Mirror);
    // Call 0 is the first copy's look at its source.
    let fs = Arc::new(FaultyFs::new(0, Fault::Drop));
    let engine = Engine::with_parts(env.data().to_path_buf(), platform.clone(), fs.clone());
    let control = Arc::new(Control::default());
    let hook = {
        let (fs, platform, control) = (fs.clone(), platform.clone(), control.clone());
        let right = c.sides.right.path.clone();
        move |e: &Event| {
            if matches!(e, Event::ConnectionLost { .. }) {
                let (fs, platform, control) = (fs.clone(), platform.clone(), control.clone());
                let right = right.clone();
                std::thread::spawn(move || {
                    // Another drive takes the folder's place, and answers.
                    platform.swap(&right);
                    fs.reconnect();
                    std::thread::sleep(Duration::from_millis(500));
                    control.cancel();
                });
            }
        }
    };
    let rec = Recorder::with_hook(hook);
    let opts = ExecOptions {
        parallel_copies: 1,
        retry_every: Duration::from_millis(20),
        ..ExecOptions::default()
    };
    let rep = engine
        .sync(&c, &Selection::default(), true, &opts, &control, &rec)
        .unwrap();
    assert_eq!(rep.end, RunEnd::Cancelled);
    assert_eq!(
        rec.count(|e| *e == Event::ConnectionLost { side: Side::Right }),
        1
    );
    assert_eq!(rec.count(|e| matches!(e, Event::ConnectionBack { .. })), 0);
    assert!(
        platform.impostor_checks() > 1,
        "the identity was not checked"
    );
    assert!(everything(env.right()).is_empty());
}

fn request(l: &Path, r: &Path) -> CompareRequest {
    CompareRequest {
        left: l.into(),
        right: r.into(),
        mode: Mode::Mirror,
        always_leave_out: vec![],
        find_moves: false,
        keep_old: true,
    }
}

#[test]
fn overlapping_or_unreachable_folders_are_refused() {
    let env = Env::new();
    mkdir(env.left(), "inner");
    let cmp = |r: CompareRequest| env.engine.compare(&r, &|_| {}, &AtomicBool::new(false));
    assert!(matches!(
        cmp(request(env.left(), env.left())),
        Err(CompareError::Overlap)
    ));
    assert!(matches!(
        cmp(request(env.left(), &env.left().join("inner"))),
        Err(CompareError::Overlap)
    ));
    assert!(matches!(
        cmp(request(env.left(), &env.right().join("missing"))),
        Err(CompareError::Unreachable {
            side: Side::Right,
            ..
        })
    ));
    // When both are missing, the left one is reported.
    assert!(matches!(
        cmp(request(
            &env.left().join("gone"),
            &env.right().join("missing")
        )),
        Err(CompareError::Unreachable {
            side: Side::Left,
            ..
        })
    ));
}

#[test]
fn compare_can_be_cancelled() {
    let env = Env::new();
    write_file(env.left(), "a", b"a", T0);
    let r = env.engine.compare(
        &request(env.left(), env.right()),
        &|_| {},
        &AtomicBool::new(true),
    );
    assert!(matches!(r, Err(CompareError::Cancelled)));
}

#[test]
fn compare_reports_scan_progress_for_both_sides() {
    let env = Env::new();
    write_file(env.left(), "a", b"a", T0);
    write_file(env.left(), "b", b"b", T0);
    let seen = Mutex::new(Vec::new());
    let c = env
        .engine
        .compare(
            &request(env.left(), env.right()),
            &|p: ScanProgress| seen.lock().unwrap().push((p.side, p.entries)),
            &AtomicBool::new(false),
        )
        .unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(seen.contains(&(Side::Left, 2)) && seen.contains(&(Side::Right, 0)));
    assert_eq!(c.mode, Mode::Mirror);
}

#[test]
fn always_left_out_names_are_not_compared() {
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    write_file(env.left(), "cache/x", b"x", T0);
    let mut req = request(env.left(), env.right());
    req.always_leave_out = vec!["cache".into()];
    let c = env
        .engine
        .compare(&req, &|_| {}, &AtomicBool::new(false))
        .unwrap();
    assert!(c.comparison.items.contains_key(&key("a.txt")));
    assert!(!c.comparison.items.contains_key(&key("cache")));
}

#[test]
fn a_folder_that_holds_left_out_names_is_never_offered_for_removal() {
    let env = Env::new();
    for d in [env.left(), env.right()] {
        write_file(d, "a.txt", b"a", T0);
    }
    write_file(env.right(), "old/Thumbs.db", b"t", T0);
    write_file(env.right(), "deep/in/cache/x", b"x", T0);
    write_file(env.right(), "tmp/.~fs1234abcd.filesync-tmp", b"partial", T0);
    let mut req = request(env.left(), env.right());
    req.always_leave_out = vec!["cache".into()];
    let compare = || {
        env.engine
            .compare(&req, &|_| {}, &AtomicBool::new(false))
            .unwrap()
    };
    let c = compare();
    let (sum, _) = env.engine.check(&c, &Selection::default());
    // Only "tmp" goes: the sync deletes its own temporary files first.
    assert_eq!(sum.remove_folders.right, 1);
    let rep = env.sync(&c, &Selection::default());
    assert_eq!(rep.counts.removed_folders, 1);
    assert!(rep.outcomes.iter().all(|o| *o == OpOutcome::Done));
    assert!(!env.right().join("tmp").exists());
    assert_eq!(read(env.right(), "old/Thumbs.db"), b"t");
    assert_eq!(read(env.right(), "deep/in/cache/x"), b"x");
    // The next compare has nothing left to offer.
    let c = compare();
    assert!(c.plan(&Selection::default()).ops.is_empty());
    let (sum, _) = env.engine.check(&c, &Selection::default());
    assert_eq!((sum.remove_folders.right, sum.warnings.len()), (0, 0));
}

#[test]
fn guard_rails_stop_sync() {
    let env = Env::new();
    write_file(env.right(), "a", b"a", T0);
    let run = |c: &Compared, confirmed| {
        env.engine.sync(
            c,
            &Selection::default(),
            confirmed,
            &ExecOptions::default(),
            &Control::default(),
            &NullSink,
        )
    };
    assert!(
        matches!(run(&env.compare(Mode::Mirror), true), Err(SyncError::Blocked(g)) if g == [Guard::EmptySourceMirror])
    );
    write_file(env.left(), "k", b"k", T0);
    assert!(matches!(
        run(&env.compare(Mode::Mirror), false),
        Err(SyncError::NeedsConfirmation(_))
    ));
    assert!(run(&env.compare(Mode::Mirror), true).is_ok());
    let tight = Env::with_platform(Arc::new(SpacePlatform {
        inner: platform::current(),
        free: 0,
    }));
    write_file(tight.left(), "big", b"12345", T0);
    assert!(
        matches!(tight.engine.sync(&tight.compare(Mode::Mirror), &Selection::default(), true, &ExecOptions::default(), &Control::default(), &NullSink),
        Err(SyncError::Blocked(g)) if matches!(g[..], [Guard::NotEnoughSpace { side: Side::Right, need: 5, free: 0 }]))
    );
}

#[test]
fn only_written_sides_are_cleaned() {
    let env = Env::new();
    for d in [env.left(), env.right()] {
        write_file(d, ".filesync-restore/2020-01-01 00-00-00/x", b"x", T0);
        write_file(d, ".~fs00000000.filesync-tmp", b"partial", T0);
    }
    write_file(env.left(), "f", b"f", T0);
    env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert!(
        env.left()
            .join(".filesync-restore/2020-01-01 00-00-00/x")
            .exists()
            && env.left().join(".~fs00000000.filesync-tmp").exists()
    );
    assert!(
        !env.right()
            .join(".filesync-restore/2020-01-01 00-00-00")
            .exists()
            && !env.right().join(".~fs00000000.filesync-tmp").exists()
    );
}

#[test]
fn a_users_file_with_the_temp_suffix_survives_a_sync() {
    // M3: never synced, but never deleted either.
    let env = Env::new();
    write_file(env.right(), "notes.filesync-tmp", b"mine", T0);
    write_file(env.right(), "sub/.~FSABCDEF01.FILESYNC-TMP", b"mine", T0);
    write_file(env.right(), "sub/.~fs0000abcd.filesync-tmp", b"partial", T0);
    write_file(env.left(), "sub/f", b"f", T0);
    let c = env.compare(Mode::Mirror);
    assert_eq!(
        c.tmp_leftovers.right,
        [RelPath::new("sub/.~fs0000abcd.filesync-tmp")]
    );
    env.sync(&c, &Selection::default());
    assert_eq!(read(env.right(), "notes.filesync-tmp"), b"mine");
    assert_eq!(read(env.right(), "sub/.~FSABCDEF01.FILESYNC-TMP"), b"mine");
    assert!(!env.right().join("sub/.~fs0000abcd.filesync-tmp").exists());
    assert_eq!(read(env.right(), "sub/f"), b"f");
}

#[test]
fn sync_deletes_only_temporary_names_whatever_the_comparison_lists() {
    // M3: a `Compared` can come from outside the engine, so the sync checks
    // each leftover's name before deleting it.
    let env = Env::new();
    for d in [env.left(), env.right()] {
        write_file(d, "keep.txt", b"keep", T0);
    }
    let mut c = env.compare(Mode::Mirror);
    c.tmp_leftovers.right.push(RelPath::new("keep.txt"));
    env.sync(&c, &Selection::default());
    assert_eq!(read(env.right(), "keep.txt"), b"keep");
}

#[test]
fn two_way_cleans_both_sides() {
    let env = Env::new();
    for d in [env.left(), env.right()] {
        write_file(d, ".filesync-restore/2020-01-01 00-00-00/x", b"x", T0);
        write_file(d, "sub/.~fs0000abcd.filesync-tmp", b"partial", T0);
    }
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    for d in [env.left(), env.right()] {
        assert!(!d.join(".filesync-restore/2020-01-01 00-00-00").exists());
        assert!(tmp_files(d).is_empty());
    }
}

#[cfg(windows)]
#[test]
fn sync_runs_even_when_cleanup_fails() {
    let env = Env::new();
    write_file(
        env.right(),
        ".filesync-restore/2020-01-01 00-00-00/x",
        b"x",
        T0,
    );
    write_file(env.right(), ".~fs00000000.filesync-tmp", b"partial", T0);
    write_file(env.left(), "f", b"f", T0);
    let c = env.compare(Mode::Mirror);
    // Open files can't be deleted, so neither the old run folder nor the
    // leftover can go.
    let _a = lock_file(&env.right().join(".filesync-restore/2020-01-01 00-00-00/x"));
    let _b = lock_file(&env.right().join(".~fs00000000.filesync-tmp"));
    assert_eq!(env.sync(&c, &Selection::default()).end, RunEnd::Completed);
    assert_eq!(read(env.right(), "f"), b"f");
    // Nor when the restore folder can't even be listed.
    write_file(env.left(), "g", b"g", T0);
    let c = env.compare(Mode::Mirror);
    let _deny = deny_listing(&env.right().join(".filesync-restore"));
    assert_eq!(env.sync(&c, &Selection::default()).end, RunEnd::Completed);
    assert_eq!(read(env.right(), "g"), b"g");
}

#[cfg(windows)]
#[test]
fn an_unreadable_left_folder_is_skipped_not_mirrored_as_empty() {
    // Review Focus 1, through the facade.
    let env = Env::new();
    write_file(env.left(), "keep.txt", b"keep", T0);
    write_file(env.left(), "locked/x.txt", b"x", T0);
    write_file(env.right(), "locked/x.txt", b"x, older", T0 - 100);
    write_file(
        env.right(),
        "locked/only-right.txt",
        b"only on the right",
        T0,
    );
    write_file(env.right(), "locked/sub/deep.txt", b"deep", T0);
    let before = everything(env.right());
    let _deny = deny_listing(&env.left().join("locked"));
    let c = env.compare(Mode::Mirror);
    let (summary, _) = env.engine.check(&c, &Selection::default());
    assert_eq!(
        summary
            .skipped
            .iter()
            .map(|b| b.path.as_str())
            .collect::<Vec<_>>(),
        ["locked"]
    );
    let under: Vec<String> = c
        .plan(&Selection::default())
        .ops
        .iter()
        .filter(|op| op.key.is_within(&key("locked")))
        .map(|op| op.kind.to_string())
        .collect();
    assert!(under.is_empty(), "{under:?}");
    assert_eq!(env.sync(&c, &Selection::default()).end, RunEnd::Completed);
    let mut after = everything(env.right());
    assert!(after.remove("keep.txt").is_some());
    assert_eq!(after, before);
}

#[test]
fn a_state_that_cannot_be_saved_is_reported() {
    // M2: a data folder whose `pairs` is a file.
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    std::fs::write(env.data().join("pairs"), b"in the way").unwrap();
    let rep = env.sync(&env.compare(Mode::Update), &Selection::default());
    assert_eq!(rep.end, RunEnd::Completed);
    assert!(rep.state_error.is_some());
    assert_eq!(read(env.right(), "a.txt"), b"a");
    // No state applies to Mirror, so there is nothing to report.
    write_file(env.left(), "b.txt", b"b", T0);
    let rep = env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert_eq!(rep.state_error, None);
    // A state that was saved is no error.
    std::fs::remove_file(env.data().join("pairs")).unwrap();
    let rep = env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    assert_eq!(rep.state_error, None);
    assert!(env.compare(Mode::TwoWay).state.is_some());
}

#[test]
fn a_sync_cancelled_before_it_starts_cleans_nothing() {
    // M6: the purge and the temporary-file cleanup belong to a sync that runs.
    let env = Env::new();
    for d in [env.left(), env.right()] {
        write_file(d, ".filesync-restore/2020-01-01 00-00-00/x", b"x", T0);
        write_file(d, ".~fs00000000.filesync-tmp", b"partial", T0);
    }
    write_file(env.left(), "f", b"f", T0);
    let c = env.compare(Mode::TwoWay);
    let before = (everything(env.left()), everything(env.right()));
    let control = Control::default();
    control.cancel();
    let rep = env
        .engine
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &control,
            &NullSink,
        )
        .unwrap();
    assert_eq!(rep.end, RunEnd::Cancelled);
    assert_eq!((everything(env.left()), everything(env.right())), before);
}

#[test]
fn mirror_neither_loads_nor_stores_state() {
    let env = Env::new();
    write_file(env.left(), "a", b"a", T0);
    env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert!(!env.data().join("pairs").exists());
    env.sync(&env.compare(Mode::Update), &Selection::default());
    assert!(env.compare(Mode::Update).state.is_some());
    let c = env.compare(Mode::Mirror);
    assert!(c.state.is_none() && !c.comparison.had_state);
}

#[test]
fn log_lists_every_operation() {
    let env = Env::new();
    write_file(env.left(), "new.txt", b"n", T0);
    let rep = env.sync(&env.compare(Mode::Mirror), &Selection::default());
    let log = std::fs::read_to_string(rep.log_path.unwrap()).unwrap();
    assert!(
        log.contains("Mode: Mirror")
            && log.contains("copy L->R new.txt\tdone")
            && log.trim_end().ends_with("Result: Completed")
    );
}

#[test]
fn a_cancelled_run_is_logged_too() {
    let env = Env::new();
    write_file(env.left(), "a.txt", b"a", T0);
    let c = env.compare(Mode::TwoWay);
    let control = Control::default();
    control.cancel();
    let rep = env
        .engine
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &control,
            &NullSink,
        )
        .unwrap();
    assert_eq!(rep.end, RunEnd::Cancelled);
    let path = rep.log_path.unwrap();
    assert!(path.starts_with(env.data().join("logs")));
    let log = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(
        lines[..3],
        [
            format!("From: {}", c.sides.left.path.display()),
            format!("To: {}", c.sides.right.path.display()),
            "Mode: TwoWay".to_string(),
        ]
    );
    assert!(lines[3].starts_with("Started: "));
    assert_eq!(
        lines[4..],
        ["copy L->R a.txt\tnot run\t1", "Result: Cancelled"]
    );
}

#[test]
fn a_log_reads_back_as_it_was_written() {
    let env = Env::new().finding_moves();
    write_file(env.left(), "old/moved.txt", b"moved", T0);
    write_file(env.left(), "alike-1.bin", b"one", T0 + 9);
    write_file(env.left(), "changed.txt", b"v1", T0);
    write_file(env.left(), "locked.txt", b"v1", T0);
    write_file(env.left(), "gone.txt", b"gone", T0 + 3);
    env.sync(&env.compare(Mode::Mirror), &Selection::default());
    std::fs::rename(env.left().join("old"), env.left().join("new")).unwrap();
    std::fs::remove_file(env.left().join("alike-1.bin")).unwrap();
    write_file(env.left(), "alike-2.bin", b"two", T0 + 9);
    write_file(env.left(), "changed.txt", b"version 2", T0 + 100);
    write_file(env.left(), "locked.txt", b"version 2", T0 + 100);
    std::fs::remove_file(env.left().join("gone.txt")).unwrap();
    let c = env.compare(Mode::Mirror);
    let held = lock_file(&env.right().join("locked.txt"));
    let rep = env.sync(&c, &Selection::default());
    drop(held);

    let log = LoggedRun::read(rep.log_path.as_ref().unwrap()).unwrap();
    assert_eq!(log.left, c.sides.left.path);
    assert_eq!(log.right, c.sides.right.path);
    assert_eq!(
        (log.mode, log.end),
        (Some(Mode::Mirror), Some(RunEnd::Completed))
    );
    assert_eq!(
        log.started.unwrap().timestamp(),
        rep.started.timestamp(),
        "to the second"
    );
    let shown: Vec<String> = log
        .ops
        .iter()
        .map(|o| {
            let from = o.moved_from.as_ref().map(|p| p.as_str());
            let outcome = match &o.outcome {
                OpOutcome::Skipped { kind, .. } => format!("{kind:?}"),
                other => format!("{other:?}"),
            };
            format!(
                "{:?} {} {from:?} {:?} {outcome}",
                o.action,
                o.path.as_str(),
                o.size
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            "Remove gone.txt None None Done",
            // Another file after all, so it was copied.
            "Copy alike-2.bin None Some(3) Done",
            "Move new/moved.txt Some(\"old/moved.txt\") Some(5) Done",
            "RemoveFolder old None None Done",
            "CreateFolder new None None Done",
            "Replace changed.txt None Some(9) Done",
            "Replace locked.txt None Some(9) InUse",
        ]
    );
    assert_eq!(log.ops.len(), rep.outcomes.len());
    assert!(log.ops.iter().all(|o| o.on == Side::Right));
}

#[test]
fn logs_are_never_overwritten() {
    let env = Env::new();
    write_file(env.left(), "a", b"a", T0);
    let c = env.compare(Mode::Mirror);
    // Take the names of the next ten seconds, so the run's own name is taken.
    let logs = env.data().join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let now = chrono::Local::now();
    let taken: Vec<PathBuf> = (0..10)
        .map(|s| {
            logs.join(format!(
                "{}.log",
                run_folder_name(now + TimeDelta::seconds(s))
            ))
        })
        .collect();
    for p in &taken {
        std::fs::write(p, "an older log").unwrap();
    }
    let path = env.sync(&c, &Selection::default()).log_path.unwrap();
    assert!(path.to_string_lossy().ends_with(" (2).log"), "{path:?}");
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("copy L->R a\tdone")
    );
    for p in &taken {
        assert_eq!(std::fs::read_to_string(p).unwrap(), "an older log");
    }
}

/// The real platform, except that every device has the same name and
/// keep-awake can be made to fail.
struct NamedPlatform {
    inner: Arc<dyn Platform>,
    name: &'static str,
    awake_fails: bool,
    /// What keep-awake was asked about the screen.
    screen: Mutex<Vec<bool>>,
}

impl Platform for NamedPlatform {
    fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
        let mut f = self.inner.resolve(path)?;
        f.device.name = self.name.into();
        Ok(f)
    }
    fn locate(&self, loc: &Location) -> Option<PathBuf> {
        self.inner.locate(loc)
    }
    fn space(&self, path: &Path) -> io::Result<Space> {
        self.inner.space(path)
    }
    fn devices(&self) -> Vec<Device> {
        self.inner.devices()
    }
    fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard> {
        self.screen.lock().unwrap().push(screen);
        if self.awake_fails {
            return Err(io::Error::other("no power requests here"));
        }
        self.inner.keep_awake(screen)
    }
    fn eject(&self, path: &Path) -> Result<(), EjectError> {
        self.inner.eject(path)
    }
}

#[test]
fn keep_both_names_are_safe_for_any_device_name() {
    let env = Env::with_platform(Arc::new(NamedPlatform {
        inner: platform::current(),
        name: "Local Disk (D:)",
        awake_fails: false,
        screen: Mutex::default(),
    }));
    write_file(env.left(), "a.txt", b"left", T0);
    write_file(env.right(), "a.txt", b"right", T0 + 100);
    let mut sel = Selection::default();
    sel.resolutions.insert(key("a.txt"), Resolution::KeepBoth);
    let rep = env.sync(&env.compare(Mode::TwoWay), &sel);
    assert_eq!(rep.end, RunEnd::Completed);
    for d in [env.left(), env.right()] {
        assert_eq!(read(d, "a.txt"), b"left");
        assert_eq!(read(d, "a (from Local Disk (D-)).txt"), b"right");
    }
}

#[test]
fn sync_runs_without_keep_awake() {
    let env = Env::with_platform(Arc::new(NamedPlatform {
        inner: platform::current(),
        name: "This PC",
        awake_fails: true,
        screen: Mutex::default(),
    }));
    write_file(env.left(), "a", b"a", T0);
    let rep = env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert_eq!(rep.end, RunEnd::Completed);
    assert_eq!(read(env.right(), "a"), b"a");
}

/// `old/` renamed to `new/` on the left after a sync, with a file of the
/// right's own beside it.
fn renamed_after_a_sync(mode: Mode) -> Env {
    let env = Env::new().finding_moves();
    for name in ["old/a.txt", "old/sub/b.txt", "keep.txt"] {
        write_file(env.left(), name, name.as_bytes(), T0);
    }
    env.sync(&env.compare(mode), &Selection::default());
    std::fs::rename(env.left().join("old"), env.left().join("new")).unwrap();
    env
}

#[test]
fn a_renamed_folder_is_moved_in_every_mode_and_then_nothing_is_left() {
    for mode in [Mode::Mirror, Mode::Update, Mode::TwoWay] {
        let env = renamed_after_a_sync(mode);
        let c = env.compare(mode);
        let (s, guards) = env.engine.check(&c, &Selection::default());
        assert_eq!(s.totals.moved.files, 2, "{mode:?}");
        assert_eq!((s.totals.new.files, s.totals.remove.files), (0, 0));
        assert!(guards.is_empty(), "{mode:?}: {guards:?}");
        let rep = env.sync(&c, &Selection::default());
        assert_eq!((rep.counts.moved, rep.counts.copied), (2, 0), "{mode:?}");
        assert_eq!(rep.problems, []);
        assert_eq!(
            everything(env.left()).keys().collect::<Vec<_>>(),
            everything(env.right())
                .keys()
                .filter(|p| !p.starts_with(".filesync-restore"))
                .collect::<Vec<_>>(),
            "{mode:?}"
        );
        env.assert_nothing_left_to_do(mode);
        // The new path is what counts as synced from now on.
        std::fs::rename(env.left().join("new"), env.left().join("newer")).unwrap();
        let rep = env.sync(&env.compare(mode), &Selection::default());
        assert_eq!(rep.counts.moved, 2, "{mode:?}, a second time");
        env.assert_nothing_left_to_do(mode);
    }
}

#[test]
fn update_never_removes_a_file_that_only_looked_moved() {
    let env = Env::new().finding_moves();
    write_file(env.left(), "old/a.bin", b"one content", T0);
    env.sync(&env.compare(Mode::Update), &Selection::default());
    std::fs::remove_dir_all(env.left().join("old")).unwrap();
    write_file(env.left(), "new/a.bin", b"two content", T0);
    let rep = env.sync(&env.compare(Mode::Update), &Selection::default());
    assert_eq!((rep.counts.copied, rep.counts.removed), (1, 0));
    assert_eq!(rep.problems, []);
    assert_eq!(read(env.right(), "old/a.bin"), b"one content");
    assert_eq!(read(env.right(), "new/a.bin"), b"two content");
    env.assert_nothing_left_to_do(Mode::Update);
}

/// What a plan would do, one line per op.
fn plan_lines(c: &Compared, sel: &Selection) -> Vec<String> {
    let opts = PlanOptions {
        labels: PerSide::new("L".into(), "R".into()),
    };
    let plan = build_plan(&c.comparison, sel, &opts);
    plan.ops.iter().map(|o| o.kind.to_string()).collect()
}

/// `2024/` is synced with Update, then deleted on the left only.
fn archived_on_the_right() -> Env {
    let env = Env::new().finding_moves();
    write_file(env.left(), "2024/Trip/a.jpg", b"photo", T0);
    write_file(env.left(), "keep.txt", b"k", T0);
    env.sync(&env.compare(Mode::Update), &Selection::default());
    std::fs::remove_dir_all(env.left().join("2024")).unwrap();
    env
}

#[test]
fn update_leaves_an_archive_alone_when_its_files_come_back_elsewhere() {
    let env = archived_on_the_right();
    write_file(env.left(), "work.txt", b"w", T0);
    env.sync(&env.compare(Mode::Update), &Selection::default());
    // Copied back from the right, for something else.
    write_file(env.left(), "ForPrint/a.jpg", b"photo", T0);
    let c = env.compare(Mode::Update);
    assert_eq!(
        plan_lines(&c, &Selection::default()),
        ["mkdir R ForPrint", "copy L->R ForPrint/a.jpg"]
    );
    env.sync(&c, &Selection::default());
    assert_eq!(read(env.right(), "2024/Trip/a.jpg"), b"photo");
}

#[test]
fn update_does_not_find_moves_by_a_state_from_before_0_3() {
    // Such a state also holds files that were deleted on the left long ago.
    let env = archived_on_the_right();
    let dir = env.data().join("pairs");
    let file = std::fs::read_dir(dir).unwrap().next().unwrap().unwrap();
    let mut bytes = std::fs::read(file.path()).unwrap();
    bytes[..4].copy_from_slice(b"FSS2");
    std::fs::write(file.path(), bytes).unwrap();
    write_file(env.left(), "ForPrint/a.jpg", b"photo", T0);
    let rep = env.sync(&env.compare(Mode::Update), &Selection::default());
    assert_eq!((rep.counts.moved, rep.counts.copied), (0, 1));
    assert_eq!(read(env.right(), "2024/Trip/a.jpg"), b"photo");
    // The state written now can be trusted.
    std::fs::rename(env.left().join("ForPrint"), env.left().join("Printed")).unwrap();
    let rep = env.sync(&env.compare(Mode::Update), &Selection::default());
    assert_eq!((rep.counts.moved, rep.counts.copied), (1, 0));
}

#[test]
fn a_move_left_out_once_is_still_a_move_the_next_time() {
    let env = renamed_after_a_sync(Mode::Update);
    let mut sel = Selection::default();
    sel.left_out.insert(key("new"));
    write_file(env.left(), "other.txt", b"o", T0);
    let rep = env.sync(&env.compare(Mode::Update), &sel);
    assert_eq!((rep.counts.moved, rep.counts.copied), (0, 1));
    let rep = env.sync(&env.compare(Mode::Update), &Selection::default());
    assert_eq!((rep.counts.moved, rep.counts.copied), (2, 0));
    env.assert_nothing_left_to_do(Mode::Update);
    assert!(!env.right().join("old").exists());
}

#[test]
fn update_removes_no_folder_when_the_move_is_left_out() {
    let env = Env::new().finding_moves();
    write_file(env.left(), "d/a.txt", b"abc", T0);
    mkdir(env.left(), "d/sub/deep");
    env.sync(&env.compare(Mode::Update), &Selection::default());
    std::fs::rename(env.left().join("d"), env.left().join("e")).unwrap();
    let c = env.compare(Mode::Update);
    assert_eq!(plan_lines(&c, &Selection::default()).len(), 7);
    let mut sel = Selection::default();
    sel.left_out.insert(key("e"));
    assert_eq!(plan_lines(&c, &sel), Vec::<String>::new());
}

#[test]
fn a_two_way_move_that_failed_halfway_does_not_bring_the_old_path_back() {
    let env = Env::new().finding_moves();
    write_file(env.left(), "d/a.txt", b"abc", T0);
    env.sync(&env.compare(Mode::TwoWay), &Selection::default());
    std::fs::rename(env.left().join("d"), env.left().join("e")).unwrap();
    let c = env.compare(Mode::TwoWay);
    write_file(env.right(), "e/a.txt", b"other", T0 + 60);
    // Once the other file is out of the way.
    let fs = HookFs::default().before_rename(|from, to| {
        let copied = from.extension().is_some_and(|e| e == "filesync-tmp");
        match copied && !to.exists() {
            true => Err(std::io::Error::from_raw_os_error(5)),
            false => Ok(()),
        }
    });
    let broken = Engine::with_parts(
        env.data().to_path_buf(),
        filesync_engine::platform::current(),
        Arc::new(fs),
    );
    let rep = broken
        .sync(
            &c,
            &Selection::default(),
            true,
            &ExecOptions::default(),
            &Control::default(),
            &NullSink,
        )
        .unwrap();
    assert_eq!((rep.problems.len(), rep.moved_aside.len()), (1, 1));
    let next = plan_lines(&env.compare(Mode::TwoWay), &Selection::default());
    assert!(next.iter().all(|op| !op.contains("R->L")), "{next:?}");
}

#[test]
fn odd_names_read_back_from_the_log() {
    let env = Env::new();
    write_file(env.left(), "notes (replace)", b"abc", T0);
    write_file(env.left(), "b.txt", b"new", T0 + 60);
    write_file(env.right(), "b.txt", b"old", T0);
    let rep = env.sync(&env.compare(Mode::Mirror), &Selection::default());
    let log = LoggedRun::read(rep.log_path.as_ref().unwrap()).unwrap();
    let ops: Vec<_> = log
        .ops
        .iter()
        .map(|o| (o.action, o.path.as_str()))
        .collect();
    assert_eq!(
        ops,
        [
            (LoggedAction::Replace, "b.txt"),
            (LoggedAction::Copy, "notes (replace)")
        ]
    );
}

#[test]
fn without_the_option_a_renamed_folder_is_copied_again() {
    let env = Env::new();
    write_file(env.left(), "old/a.txt", b"a", T0);
    env.sync(&env.compare(Mode::Mirror), &Selection::default());
    std::fs::rename(env.left().join("old"), env.left().join("new")).unwrap();
    let rep = env.sync(&env.compare(Mode::Mirror), &Selection::default());
    assert_eq!(
        (rep.counts.moved, rep.counts.copied, rep.counts.removed),
        (0, 1, 1)
    );
}

/// Random moves, edits, deletions and new files on the left, or on both
/// sides in Two-way: a sync that recognises moves ends as one that does not.
#[test]
fn recognising_moves_never_changes_the_outcome() {
    let mut moved = 0;
    for seed in 0..15 {
        for mode in [Mode::Mirror, Mode::Update, Mode::TwoWay] {
            let ends: Vec<_> = [false, true]
                .into_iter()
                .map(|moves| {
                    let env = if moves {
                        Env::new().finding_moves()
                    } else {
                        Env::new()
                    };
                    shuffled_after_a_sync(&env, mode, seed);
                    let rep = env.sync(&env.compare(mode), &Selection::default());
                    assert_eq!(rep.problems, [], "{mode:?} {seed}");
                    moved += rep.counts.moved;
                    env.assert_nothing_left_to_do(mode);
                    [Snapshot::take(env.left()), Snapshot::take(env.right())]
                        .map(|s| s.files.into_values().collect::<Vec<_>>())
                })
                .collect();
            let (without, with) = (&ends[0], &ends[1]);
            assert_eq!(with[0], without[0], "{mode:?} {seed}: the left");
            if mode == Mode::Update {
                // It leaves the old paths of moved files out, and nothing else.
                let paths = |files: &[(String, blake3::Hash)]| -> Vec<_> { files.to_vec() };
                let (w, wo) = (paths(&with[1]), paths(&without[1]));
                assert!(w.iter().all(|f| wo.contains(f)), "{seed}: {w:?} {wo:?}");
                for (path, h) in wo.iter().filter(|f| !w.contains(f)) {
                    assert!(
                        w.iter().any(|(p, x)| x == h && p != path),
                        "{seed}: {path} is lost"
                    );
                }
            } else {
                assert_eq!(with[1], without[1], "{mode:?} {seed}: the right");
            }
        }
    }
    assert!(moved > 40, "only {moved} moves");
}

fn shuffled_after_a_sync(env: &Env, mode: Mode, seed: u64) {
    let mut rng = fastrand::Rng::with_seed(seed);
    let name = |rng: &mut fastrand::Rng| {
        let dir = ["", "a/", "b/", "a/c/"][rng.usize(0..4)];
        format!("{dir}{}.txt", rng.u8(0..6))
    };
    for _ in 0..12 {
        // Few sizes and one time, so that files often look alike.
        let content = vec![rng.u8(b'0'..b'3'); rng.usize(1..12)];
        write_file(env.left(), &name(&mut rng), &content, T0);
    }
    write_file(env.left(), "stays.txt", b"stays", T0);
    env.sync(&env.compare(mode), &Selection::default());
    for _ in 0..12 {
        let on_right = mode == Mode::TwoWay && rng.bool();
        let root = if on_right { env.right() } else { env.left() };
        let there: Vec<String> = Snapshot::take(root)
            .files
            .into_values()
            .map(|(path, _)| path)
            .filter(|p| p != "stays.txt")
            .collect();
        let Some(from) = rng.choice(there) else { break };
        let to = match from.rsplit_once('/') {
            // Half the time only the folder changes.
            Some((_, file)) if rng.bool() => format!("moved/{file}"),
            _ => name(&mut rng),
        };
        let (from_p, to_p) = (root.join(&from), root.join(&to));
        match rng.u8(0..4) {
            0..=1 if from_p.exists() && !to_p.exists() => {
                std::fs::create_dir_all(to_p.parent().unwrap()).unwrap();
                std::fs::rename(from_p, to_p).unwrap();
            }
            2 if from_p.exists() => std::fs::remove_file(from_p).unwrap(),
            3 => write_file(root, &to, &[b'y', rng.u8(b'0'..b'4')], T0 + 100),
            _ => {}
        }
    }
}

#[test]
fn the_screen_is_kept_on_only_when_asked() {
    let platform = Arc::new(NamedPlatform {
        inner: platform::current(),
        name: "PC",
        awake_fails: false,
        screen: Mutex::default(),
    });
    let env = Env::with_platform(platform.clone());
    for keep_screen_on in [false, true] {
        let opts = ExecOptions {
            keep_screen_on,
            ..ExecOptions::default()
        };
        env.engine
            .sync(
                &env.compare(Mode::Mirror),
                &Selection::default(),
                true,
                &opts,
                &Control::default(),
                &NullSink,
            )
            .unwrap();
    }
    assert_eq!(*platform.screen.lock().unwrap(), [false, true]);
}
