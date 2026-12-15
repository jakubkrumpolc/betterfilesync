mod support;

use chrono::{DateTime, Local, TimeZone};
use filesync_engine::fs::RealFs;
use filesync_engine::paths::RelPath;
use filesync_engine::restore::{RestoreBin, purge_expired};
use support::*;

fn at(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Local> {
    Local.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap()
}

#[test]
fn stash_moves_into_a_dated_hidden_run_folder() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a/b.txt", b"old", T0);
    let bin = RestoreBin::new(d.path(), at(2026, 12, 15, 14, 3, 27));
    assert!(bin.run_dir().is_none());
    bin.stash_file(&RealFs, &RelPath::new("a/b.txt")).unwrap();
    assert!(!d.path().join("a/b.txt").exists());
    assert_eq!(
        std::fs::read(
            d.path()
                .join(".filesync-restore/2026-12-15 14-03-27/a/b.txt")
        )
        .unwrap(),
        b"old"
    );
    assert!(attrs(d.path(), ".filesync-restore").1);
}

#[test]
fn run_folder_and_file_name_collisions_get_numbers() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "x", b"1", T0);
    RestoreBin::new(d.path(), at(2026, 12, 15, 14, 3, 27))
        .stash_file(&RealFs, &RelPath::new("x"))
        .unwrap();
    let bin = RestoreBin::new(d.path(), at(2026, 12, 15, 14, 3, 27));
    write_file(d.path(), "x", b"2", T0);
    bin.stash_file(&RealFs, &RelPath::new("x")).unwrap();
    write_file(d.path(), "x", b"3", T0);
    bin.stash_file(&RealFs, &RelPath::new("x")).unwrap();
    let run = d.path().join(".filesync-restore/2026-12-15 14-03-27 (2)");
    assert_eq!(
        (
            std::fs::read(run.join("x")).unwrap(),
            std::fs::read(run.join("x (2)")).unwrap()
        ),
        (b"2".to_vec(), b"3".to_vec())
    );
}

#[test]
fn empty_folders_and_long_paths_can_be_stashed() {
    let d = tempfile::tempdir().unwrap();
    let long = format!("{}/f.txt", vec!["d".repeat(60); 4].join("/"));
    write_file(d.path(), &long, b"x", T0);
    mkdir(d.path(), "e/f");
    let bin = RestoreBin::new(d.path(), at(2026, 12, 15, 14, 3, 27));
    bin.stash_file(&RealFs, &RelPath::new(&long)).unwrap();
    bin.stash_empty_dir(&RealFs, &RelPath::new("e/f")).unwrap();
    bin.stash_empty_dir(&RealFs, &RelPath::new("e")).unwrap();
    assert!(!d.path().join("e").exists());
    assert_eq!(restore_files(d.path()), [long]);
}

#[test]
fn purge_deletes_only_run_folders_older_than_30_days() {
    let d = tempfile::tempdir().unwrap();
    for name in ["2026-11-15 10-00-00", "2026-11-15 10-00-01", "my notes"] {
        write_file(d.path(), &format!(".filesync-restore/{name}/f"), b"x", T0);
    }
    set_attrs(
        d.path(),
        ".filesync-restore/2026-11-15 10-00-00/f",
        true,
        false,
    );
    assert_eq!(
        purge_expired(d.path(), at(2026, 12, 15, 10, 0, 1)).unwrap(),
        1
    );
    let left: Vec<_> = std::fs::read_dir(d.path().join(".filesync-restore"))
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left, ["2026-11-15 10-00-01", "my notes"]);
}

#[cfg(windows)]
#[test]
fn purge_continues_past_a_run_folder_it_cannot_delete() {
    let d = tempfile::tempdir().unwrap();
    for name in ["2026-11-01 10-00-00", "2026-11-02 10-00-00"] {
        write_file(d.path(), &format!(".filesync-restore/{name}/f"), b"x", T0);
    }
    // An open file can't be deleted, so the first run folder can't go.
    let _open = lock_file(&d.path().join(".filesync-restore/2026-11-01 10-00-00/f"));
    assert_eq!(
        purge_expired(d.path(), at(2026, 12, 15, 10, 0, 0)).unwrap(),
        1
    );
    let bin = d.path().join(".filesync-restore");
    assert!(bin.join("2026-11-01 10-00-00").exists());
    assert!(!bin.join("2026-11-02 10-00-00").exists());
}

#[test]
fn concurrent_stashes_share_one_run_folder() {
    let d = tempfile::tempdir().unwrap();
    let bin = RestoreBin::new(d.path(), at(2026, 12, 15, 14, 3, 27));
    // Eight workers race to create the lazily made run folder.
    for i in 0..8 {
        write_file(d.path(), &format!("d{i}/x"), format!("{i}").as_bytes(), T0);
    }
    std::thread::scope(|s| {
        for i in 0..8 {
            let bin = &bin;
            s.spawn(move || {
                bin.stash_file(&RealFs, &RelPath::new(&format!("d{i}/x")))
                    .unwrap();
            });
        }
    });
    assert_eq!(restore_files(d.path()).len(), 8);
}
