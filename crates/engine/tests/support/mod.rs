#![allow(dead_code)]

pub mod fakes;
pub mod fixtures;
pub mod invariants;
pub mod run;

use filesync_engine::compare::{Action, Comparison, Note};
use filesync_engine::excludes::Excludes;
use filesync_engine::paths::{Key, RelPath};
use filesync_engine::scan::{Tree, scan};
use std::fs::{self, File, FileTimes};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub const T0: i64 = 1_700_000_000;

fn time_of(secs: i64) -> SystemTime {
    if secs >= 0 {
        UNIX_EPOCH + Duration::from_secs(secs as u64)
    } else {
        UNIX_EPOCH - Duration::from_secs(secs.unsigned_abs())
    }
}

pub fn write_file(root: &Path, rel: &str, bytes: &[u8], mtime_s: i64) {
    let p = RelPath::new(rel).to_os(root);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, bytes).unwrap();
    let f = File::options().write(true).open(&p).unwrap();
    f.set_times(FileTimes::new().set_modified(time_of(mtime_s)))
        .unwrap();
}

pub fn mkdir(root: &Path, rel: &str) {
    fs::create_dir_all(RelPath::new(rel).to_os(root)).unwrap();
}

pub fn read(root: &Path, rel: &str) -> Vec<u8> {
    fs::read(RelPath::new(rel).to_os(root)).unwrap()
}

pub fn mtime_s(root: &Path, rel: &str) -> i64 {
    let m = fs::metadata(RelPath::new(rel).to_os(root))
        .unwrap()
        .modified()
        .unwrap();
    match m.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_secs() as i64,
        Err(e) => -(e.duration().as_secs() as i64),
    }
}

pub fn key(rel: &str) -> Key {
    RelPath::new(rel).key()
}

/// The action and note of the item at `path`. Panics when there is none.
pub fn act(c: &Comparison, path: &str) -> (Action, Option<Note>) {
    let it = c
        .items
        .get(&key(path))
        .unwrap_or_else(|| panic!("no item for {path}"));
    (it.action, it.note.clone())
}

pub fn scan_ok(root: &Path) -> Tree {
    scan(root, &Excludes::new(&[]), &|_| {}, &AtomicBool::new(false)).unwrap()
}

#[cfg(windows)]
pub fn make_junction(link: &Path, target: &Path) {
    let out = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .arg(link)
        .arg(target)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "mklink failed: {}",
        String::from_utf8_lossy(&out.stdout)
    );
}

/// Denies listing of a folder for everyone until dropped.
#[cfg(windows)]
pub struct DenyGuard(std::path::PathBuf);

#[cfg(windows)]
pub fn deny_listing(dir: &Path) -> DenyGuard {
    let out = std::process::Command::new("icacls")
        .arg(dir)
        .args(["/deny", "*S-1-1-0:(RD)"])
        .output()
        .unwrap();
    assert!(out.status.success(), "icacls deny failed");
    DenyGuard(dir.to_path_buf())
}

#[cfg(windows)]
impl Drop for DenyGuard {
    fn drop(&mut self) {
        let _ = std::process::Command::new("icacls")
            .arg(&self.0)
            .args(["/remove:d", "*S-1-1-0"])
            .output();
    }
}

/// Files under the single run folder of the restore folder, relative to it, sorted.
pub fn restore_files(root: &Path) -> Vec<String> {
    let bin = RelPath::new(".filesync-restore").to_os(root);
    let runs: Vec<_> = fs::read_dir(&bin)
        .unwrap()
        .map(|e| e.unwrap().path())
        .collect();
    assert_eq!(runs.len(), 1, "expected exactly one run folder: {runs:?}");
    let mut out = Vec::new();
    collect_files(&runs[0], &runs[0], &mut out);
    out.sort();
    out
}

fn collect_files(base: &Path, dir: &Path, out: &mut Vec<String>) {
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            collect_files(base, &p, out);
        } else {
            let rel = p.strip_prefix(base).unwrap();
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// Path of `rel` inside the single run folder of the restore folder.
pub fn restored(root: &Path, rel: &str) -> PathBuf {
    let bin = RelPath::new(".filesync-restore").to_os(root);
    let run = fs::read_dir(&bin).unwrap().next().unwrap().unwrap().path();
    RelPath::new(rel).to_os(&run)
}

/// Every leftover `*.filesync-tmp` file under `root`.
pub fn tmp_files(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        for e in fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.to_string_lossy().ends_with(".filesync-tmp") {
                out.push(p);
            }
        }
    }
    let mut out = Vec::new();
    walk(&filesync_engine::paths::long_path(root), &mut out);
    out.sort();
    out
}

pub fn set_attrs(root: &Path, rel: &str, readonly: bool, hidden: bool) {
    filesync_engine::platform::set_attributes(&RelPath::new(rel).to_os(root), readonly, hidden)
        .unwrap();
}

/// `(readonly, hidden)` of `rel`.
pub fn attrs(root: &Path, rel: &str) -> (bool, bool) {
    let md = fs::symlink_metadata(RelPath::new(rel).to_os(root)).unwrap();
    (
        md.permissions().readonly(),
        filesync_engine::platform::is_hidden(&md),
    )
}

/// Opens `path` with no sharing, so other opens fail with a sharing violation.
#[cfg(windows)]
pub fn lock_file(path: &Path) -> File {
    use std::os::windows::fs::OpenOptionsExt;
    File::options()
        .read(true)
        .share_mode(0)
        .open(filesync_engine::paths::long_path(path))
        .unwrap()
}
