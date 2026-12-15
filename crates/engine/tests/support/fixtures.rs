//! Folder contents for end-to-end tests. Every file's content is unique.

use super::{T0, mkdir, set_attrs, write_file};
use std::path::Path;

/// One of every kind of difference between `l` and `r`.
pub fn all_differences(l: &Path, r: &Path) {
    // New on the left.
    write_file(l, "new.txt", b"new on the left", T0);
    // Changed, the left newer.
    write_file(l, "docs/left-newer.txt", b"left newer v2", T0 + 100);
    write_file(r, "docs/left-newer.txt", b"left newer v1", T0);
    // Changed, the right newer.
    write_file(l, "docs/right-newer.txt", b"right newer v1", T0);
    write_file(r, "docs/right-newer.txt", b"right newer v2", T0 + 100);
    // Only on the right.
    write_file(r, "old/removed.txt", b"removed from the left", T0);
    // The same on both.
    write_file(l, "same.txt", b"the same", T0);
    write_file(r, "same.txt", b"the same", T0);
    // Renamed in case only.
    write_file(l, "Report.TXT", b"renamed in case", T0);
    write_file(r, "report.txt", b"renamed in case", T0);
    // An empty folder on each side.
    mkdir(l, "empty-left");
    mkdir(r, "empty-right");
    // Nested folders.
    write_file(l, "a/b/c/deep.txt", b"deep down", T0);
    // A read-only file on the right that the left replaces.
    write_file(l, "readonly.txt", b"read-only v2", T0 + 100);
    write_file(r, "readonly.txt", b"read-only v1", T0);
    set_attrs(r, "readonly.txt", true, false);
    // A hidden file on the left.
    write_file(l, "hidden.txt", b"hidden", T0);
    set_attrs(l, "hidden.txt", false, true);
    // A Unicode name.
    write_file(l, "Zürich/café ☕ 日本.txt", b"unicode", T0);
}

/// Up to 30 files across 3 folders, each only on the left, only on the
/// right, the same on both, or newer on the left or the right. The content is
/// `"{path}:{version}"`. A left-only `seed.txt` is always added, so a Mirror
/// never meets the empty-source guard.
pub fn random(seed: u64, l: &Path, r: &Path) {
    let mut rng = fastrand::Rng::with_seed(seed);
    write_file(l, "seed.txt", format!("seed.txt:{seed}").as_bytes(), T0);
    for i in 0..rng.usize(0..=30) {
        let path = format!("f{}/file{i}.txt", rng.usize(0..3));
        let v = |n: u32| format!("{path}:{n}").into_bytes();
        match rng.u8(0..5) {
            0 => write_file(l, &path, &v(1), T0),
            1 => write_file(r, &path, &v(1), T0),
            2 => {
                write_file(l, &path, &v(1), T0);
                write_file(r, &path, &v(1), T0);
            }
            3 => {
                write_file(l, &path, &v(2), T0 + 100);
                write_file(r, &path, &v(1), T0);
            }
            _ => {
                write_file(l, &path, &v(1), T0);
                write_file(r, &path, &v(2), T0 + 100);
            }
        }
    }
}
