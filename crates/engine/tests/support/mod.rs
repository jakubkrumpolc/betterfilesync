#![allow(dead_code)]

use filesync_engine::excludes::Excludes;
use filesync_engine::paths::{Key, RelPath};
use filesync_engine::scan::{Tree, scan};
use std::fs::{self, File, FileTimes};
use std::path::Path;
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
