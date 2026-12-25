mod support;

use filesync_engine::excludes::Excludes;
use filesync_engine::fs::{Extent, Fs, ProblemKind, RealFs, tmp_name};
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
            false,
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
                false,
                &mut |_| true
            )
            .is_err()
    );
    let e = RealFs
        .copy_to_tmp(
            &d.path().join("src"),
            &d.path().join("u.filesync-tmp"),
            false,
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
            false,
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

const MB: usize = 1024 * 1024;

#[test]
fn a_copy_of_any_size_is_whole_and_its_hash_right() {
    let d = tempfile::tempdir().unwrap();
    let (src, tmp) = (d.path().join("src"), d.path().join("t.filesync-tmp"));
    // Around a sector, a chunk, and where reading ahead begins.
    for len in [
        0,
        1,
        4_095,
        4_096,
        4_097,
        MB - 1,
        MB,
        MB + 1,
        8 * MB - 1,
        8 * MB,
        8 * MB + 1,
        9_000_000,
        20 * MB,
    ] {
        let mut bytes = vec![0u8; len];
        fastrand::Rng::with_seed(len as u64).fill(&mut bytes);
        std::fs::write(&src, &bytes).unwrap();
        let mut seen = 0;
        let hash = RealFs
            .copy_to_tmp(&src, &tmp, true, &mut |n| {
                seen += n;
                true
            })
            .unwrap()
            .unwrap();
        assert!(std::fs::read(&tmp).unwrap() == bytes, "{len}");
        assert_eq!(seen, len as u64);
        assert_eq!(hash, *blake3::hash(&bytes).as_bytes(), "{len}");
        let mut marks = Vec::new();
        let mut mark = |n| {
            marks.push(n);
            true
        };
        assert!(RealFs.holds(&tmp, &hash, &mut mark).unwrap(), "{len}");
        assert!(marks.is_sorted() && marks[0] == 0 && *marks.last().unwrap() <= len as u64);
        let all = Extent::Everything;
        assert!(RealFs.same_bytes(&src, &tmp, all, &mut |_| true).unwrap());
        if len > 0 {
            for at in [0, len / 2, len - 1] {
                let mut bad = bytes.clone();
                bad[at] ^= 1;
                std::fs::write(&tmp, &bad).unwrap();
                assert!(
                    !RealFs.holds(&tmp, &hash, &mut |_| true).unwrap(),
                    "{len} at {at}"
                );
                assert!(!RealFs.same_bytes(&src, &tmp, all, &mut |_| true).unwrap());
            }
        }
        std::fs::remove_file(&tmp).unwrap();
    }
}

#[test]
fn copying_and_checking_a_large_file_can_be_stopped() {
    let d = tempfile::tempdir().unwrap();
    let (src, tmp) = (d.path().join("src"), d.path().join("t.filesync-tmp"));
    std::fs::write(&src, vec![3u8; 30 * MB]).unwrap();
    let after = |chunks: usize| {
        let mut seen = 0;
        move |_: u64| {
            seen += 1;
            seen < chunks
        }
    };
    let interrupted = |e: io::Error| assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    interrupted(
        RealFs
            .copy_to_tmp(&src, &tmp, true, &mut after(3))
            .unwrap_err(),
    );
    std::fs::remove_file(&tmp).unwrap();
    let hash = RealFs
        .copy_to_tmp(&src, &tmp, true, &mut |_| true)
        .unwrap()
        .unwrap();
    interrupted(RealFs.holds(&tmp, &hash, &mut after(3)).unwrap_err());
    let all = Extent::Everything;
    interrupted(
        RealFs
            .same_bytes(&src, &tmp, all, &mut after(3))
            .unwrap_err(),
    );
}
