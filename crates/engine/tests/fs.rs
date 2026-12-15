mod support;

use filesync_engine::excludes::Excludes;
use filesync_engine::fs::{Fs, ProblemKind, RealFs, tmp_name};
use filesync_engine::model::Kind;
use filesync_engine::platform;
use std::io;
use support::*;

#[test]
fn rename_never_replaces_an_existing_file() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "a", b"A", T0);
    write_file(d.path(), "b", b"B", T0);
    let e = RealFs
        .rename(&d.path().join("a"), &d.path().join("b"))
        .unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(
        (read(d.path(), "a"), read(d.path(), "b")),
        (b"A".to_vec(), b"B".to_vec())
    );
}

#[test]
fn rename_can_change_only_letter_case_and_moves_read_only_files() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "photo.jpg", b"p", T0);
    set_attrs(d.path(), "photo.jpg", true, false);
    RealFs
        .rename(&d.path().join("photo.jpg"), &d.path().join("Photo.jpg"))
        .unwrap();
    assert_eq!(
        std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect::<Vec<_>>(),
        ["Photo.jpg"]
    );
}

#[test]
fn copy_to_tmp_copies_bytes_and_time() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "src", &vec![7u8; 9_000_000], T0);
    let mut seen = 0;
    RealFs
        .copy_to_tmp(
            &d.path().join("src"),
            &d.path().join("t.filesync-tmp"),
            &mut |n| {
                seen += n;
                true
            },
        )
        .unwrap();
    assert_eq!(
        (
            seen,
            read(d.path(), "t.filesync-tmp").len() as u64,
            mtime_s(d.path(), "t.filesync-tmp")
        ),
        (9_000_000, 9_000_000, T0)
    );
    assert!(
        RealFs
            .copy_to_tmp(
                &d.path().join("src"),
                &d.path().join("t.filesync-tmp"),
                &mut |_| true
            )
            .is_err()
    );
    let e = RealFs
        .copy_to_tmp(
            &d.path().join("src"),
            &d.path().join("u.filesync-tmp"),
            &mut |_| false,
        )
        .unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::Interrupted);
}

#[test]
fn attributes_round_trip_and_stat() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "f", b"x", T0);
    RealFs
        .set_attributes(&d.path().join("f"), true, true)
        .unwrap();
    let (kind, meta) = RealFs.stat(&d.path().join("f")).unwrap().unwrap();
    assert_eq!(
        (kind, meta.readonly, meta.hidden, meta.size),
        (Kind::File, true, true, 1)
    );
    assert!(RealFs.stat(&d.path().join("missing")).unwrap().is_none());
}

#[cfg(windows)]
#[test]
fn locked_file_is_classified_in_use() {
    let d = tempfile::tempdir().unwrap();
    write_file(d.path(), "f", b"x", T0);
    let _lock = lock_file(&d.path().join("f"));
    let e = RealFs
        .copy_to_tmp(
            &d.path().join("f"),
            &d.path().join("t.filesync-tmp"),
            &mut |_| true,
        )
        .unwrap_err();
    assert_eq!(platform::classify(&e), ProblemKind::InUse);
}

#[test]
fn tmp_names_match_the_exclude_pattern() {
    let n = tmp_name();
    assert!(
        Excludes::is_tmp(&n)
            && n.starts_with(".~fs")
            && n.len() == ".~fs".len() + 8 + ".filesync-tmp".len()
    );
}
