mod support;

use filesync_engine::excludes::Excludes;
use filesync_engine::fs::{Fs, RealFs};
use filesync_engine::model::Kind;
use filesync_engine::paths::RelPath;
use filesync_engine::scan::{BlockReason, ScanError, scan};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use support::*;

#[test]
fn scans_files_and_folders_with_metadata() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a/b.txt", b"hello", T0);
    mkdir(d.path(), "empty");
    let t = scan_ok(d.path());
    assert_eq!(t.entries.len(), 3);
    let e = &t.entries[&key("a/b.txt")];
    assert_eq!(
        (e.kind, e.meta.size, e.meta.mtime_ns),
        (Kind::File, 5, T0 * 1_000_000_000)
    );
    assert_eq!(t.entries[&key("empty")].kind, Kind::Dir);
    assert_eq!(t.file_count(), 1);
}

#[test]
fn skips_excluded_names_at_any_depth() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a/Thumbs.db", b"t", T0);
    write_file(
        d.path(),
        ".filesync-restore/2026-01-01 00-00-00/x",
        b"x",
        T0,
    );
    write_file(d.path(), "a/keep.txt", b"k", T0);
    assert_eq!(
        scan_ok(d.path())
            .entries
            .keys()
            .cloned()
            .collect::<Vec<_>>(),
        [key("a"), key("a/keep.txt")]
    );
}

#[test]
fn records_leftover_temp_files() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a/.~fs1234abcd.filesync-tmp", b"partial", T0);
    let t = scan_ok(d.path());
    assert_eq!(
        t.tmp_leftovers,
        [RelPath::new("a/.~fs1234abcd.filesync-tmp")]
    );
    assert!(!t.entries.contains_key(&key("a/.~fs1234abcd.filesync-tmp")));
}

#[test]
fn records_folders_that_hold_excluded_names() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "A/Thumbs.db", b"t", T0);
    write_file(d.path(), "b/in/@eaDir/x", b"x", T0);
    write_file(d.path(), "c/.~fs1234abcd.filesync-tmp", b"partial", T0);
    write_file(d.path(), "d/keep.txt", b"k", T0);
    assert_eq!(
        scan_ok(d.path()).holds_excluded,
        [key("a"), key("b/in")].into()
    );
}

#[test]
fn other_names_with_the_temp_suffix_are_left_out_but_kept() {
    // M3: only the engine's own temporary names are leftovers to delete.
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "notes.filesync-tmp", b"mine", T0);
    write_file(d.path(), "a/.~FSABCDEF01.FILESYNC-TMP", b"mine", T0);
    write_file(d.path(), "a/.~fs1234abcd.filesync-tmp", b"partial", T0);
    let t = scan_ok(d.path());
    assert_eq!(
        t.tmp_leftovers,
        [RelPath::new("a/.~fs1234abcd.filesync-tmp")]
    );
    assert!(!t.entries.contains_key(&key("notes.filesync-tmp")));
}

#[test]
fn missing_or_file_root_is_unreachable() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "f", b"x", T0);
    for root in [d.path().join("nope"), d.path().join("f")] {
        assert!(matches!(
            scan(&root, &Excludes::new(&[]), &|_| {}, &AtomicBool::new(false)),
            Err(ScanError::RootUnreachable { .. })
        ));
    }
}

#[cfg(windows)]
#[test]
fn junctions_are_blocked_not_followed() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "target/x.txt", b"x", T0);
    make_junction(&d.path().join("link"), &d.path().join("target"));
    let t = scan_ok(d.path());
    assert_eq!(t.blocked[&key("link")].reason, BlockReason::Link);
    assert!(!t.entries.contains_key(&key("link/x.txt")));
}

#[test]
fn unicode_twins_are_a_name_clash() {
    // Review Focus 2
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "Caf\u{e9}.txt", b"1", T0);
    write_file(d.path(), "Cafe\u{301}.txt", b"2", T0);
    let t = scan_ok(d.path());
    assert!(t.entries.is_empty());
    assert_eq!(
        t.blocked[&key("caf\u{e9}.txt")].reason,
        BlockReason::NameClash
    );
}

#[cfg(windows)]
#[test]
fn unreadable_folder_is_blocked_not_empty() {
    // Review Focus 1
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "locked/x.txt", b"x", T0);
    let _g = deny_listing(&d.path().join("locked"));
    let t = scan_ok(d.path());
    assert!(matches!(
        t.blocked_reason(&key("locked/x.txt")),
        Some(BlockReason::Unreadable { .. })
    ));
    assert!(t.entries.contains_key(&key("locked")));
}

#[test]
fn reports_progress_and_honours_cancel() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..50 {
        write_file(d.path(), &format!("f{i}"), b"x", T0);
    }
    let seen = AtomicU64::new(0);
    scan(
        d.path(),
        &Excludes::new(&[]),
        &|n| {
            seen.fetch_max(n, Ordering::SeqCst);
        },
        &AtomicBool::new(false),
    )
    .unwrap();
    assert_eq!(seen.load(Ordering::SeqCst), 50);
    assert!(matches!(
        scan(
            d.path(),
            &Excludes::new(&[]),
            &|_| {},
            &AtomicBool::new(true)
        ),
        Err(ScanError::Cancelled)
    ));
}

#[test]
fn clashing_folders_drop_their_contents_but_not_neighbours() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "Caf\u{e9}/x", b"1", T0);
    write_file(d.path(), "Cafe\u{301}/y", b"2", T0);
    write_file(d.path(), "other.txt", b"o", T0);
    let t = scan_ok(d.path());
    assert_eq!(
        t.entries.keys().cloned().collect::<Vec<_>>(),
        [key("other.txt")]
    );
    assert_eq!(
        t.blocked_reason(&key("caf\u{e9}/x")),
        Some(&BlockReason::NameClash)
    );
    assert_eq!(t.blocked.len(), 1);
}

#[cfg(windows)]
#[test]
fn a_file_changed_through_its_other_name_has_its_real_size() {
    // The folder listing still has the old size then: only the name it was
    // changed through is updated there.
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a.txt", b"one", T0);
    std::fs::create_dir(d.path().join("in")).unwrap();
    std::fs::hard_link(d.path().join("a.txt"), d.path().join("in/b.txt")).unwrap();
    write_file(d.path(), "a.txt", b"one and much more", T0 + 60);
    let t = scan_ok(d.path());
    let b = &t.entries[&key("in/b.txt")].meta;
    assert_eq!((b.size, b.mtime_ns), (17, (T0 + 60) * 1_000_000_000));
}

/// The share of another Windows PC passes on the listing of its NTFS drive.
#[cfg(windows)]
#[test]
fn a_file_changed_through_its_other_name_has_its_true_size_on_a_share() {
    let d = tempfile::tempdir().unwrap();
    let share = d.path().to_string_lossy().replacen(":\\", "$\\", 1);
    let share = std::path::PathBuf::from(format!(r"\\localhost\{share}"));
    write_file(d.path(), "a.txt", b"one", T0);
    if !share.join("a.txt").exists() {
        eprintln!("not tested: this PC doesn't share its drives with itself");
        return;
    }
    mkdir(d.path(), "in");
    std::fs::hard_link(d.path().join("a.txt"), d.path().join("in/b.txt")).unwrap();
    write_file(d.path(), "a.txt", b"one and much more", T0 + 60);
    let t = scan_ok(&share);
    let b = &t.entries[&key("in/b.txt")].meta;
    assert_eq!((b.size, b.mtime_ns), (17, (T0 + 60) * 1_000_000_000));
}

#[test]
fn cancel_is_noticed_in_a_folder_without_entries() {
    let d = tempfile::tempdir().unwrap();
    let ex = Excludes::new(&[]);
    let r = scan(d.path(), &ex, &|_| {}, &AtomicBool::new(true));
    assert!(matches!(r, Err(ScanError::Cancelled)));
}

#[test]
fn a_scan_agrees_with_a_look_at_each_file() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..300 {
        let path = format!("Area {}/Caf\u{e9} {}/File {i}.TXT", i % 7, i % 31);
        write_file(d.path(), &path, &vec![b'x'; i], T0 + i as i64);
    }
    let special = d.path().join("Area 0/Caf\u{e9} 0/File 0.TXT");
    RealFs.set_attributes(&special, true, true).unwrap();
    let t = scan_ok(d.path());
    assert_eq!(t.file_count(), 300);
    for (k, e) in &t.entries {
        assert_eq!(*k, e.path.key());
        let (kind, meta) = RealFs.stat(&e.path.to_os(d.path())).unwrap().unwrap();
        assert_eq!(kind, e.kind);
        if kind == Kind::File {
            assert_eq!(meta, e.meta, "{}", e.path.as_str());
        }
    }
    RealFs.set_attributes(&special, false, false).unwrap();
}

#[test]
fn progress_never_goes_back() {
    let d = tempfile::tempdir().unwrap();
    for i in 0..2_500 {
        write_file(d.path(), &format!("d{}/f{i}", i % 50), b"", T0);
    }
    let seen = std::sync::Mutex::new(Vec::new());
    let ex = Excludes::new(&[]);
    let report = |n| seen.lock().unwrap().push(n);
    scan(d.path(), &ex, &report, &AtomicBool::new(false)).unwrap();
    let seen = seen.into_inner().unwrap();
    assert!(seen.is_sorted(), "{seen:?}");
    assert_eq!(seen.last(), Some(&2_550));
    assert!((3..10).contains(&seen.len()), "{seen:?}");
}
