//! The restore folder: removed and replaced versions are moved here, unless
//! the user chose not to keep them.

use crate::fs::Fs;
use crate::paths::{RelPath, long_path};
use crate::platform;
use chrono::{DateTime, Duration, Local, NaiveDateTime};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use walkdir::WalkDir;

pub const RESTORE_DIR: &str = ".filesync-restore";
pub const RETENTION_DAYS: i64 = 30;
const RUN_FORMAT: &str = "%Y-%m-%d %H-%M-%S";
const RUN_NAME_LEN: usize = 19;
const MAX_SUFFIX: u32 = 10_000;

/// `"2026-12-15 14-03-27"`.
pub fn run_folder_name(t: DateTime<Local>) -> String {
    t.format(RUN_FORMAT).to_string()
}

/// One sync's run folder inside a side's restore folder. Safe to share
/// between copy workers.
pub struct RestoreBin {
    root: PathBuf,
    started: DateTime<Local>,
    run: Mutex<Option<PathBuf>>,
}

impl RestoreBin {
    pub fn new(root: &Path, started: DateTime<Local>) -> RestoreBin {
        RestoreBin {
            root: root.to_path_buf(),
            started,
            run: Mutex::new(None),
        }
    }

    /// The run folder, once the first stash has created it.
    pub fn run_dir(&self) -> Option<PathBuf> {
        self.run.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn ensure_run_dir(&self, fs: &dyn Fs) -> io::Result<PathBuf> {
        let mut run = self.run.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = run.as_ref() {
            return Ok(p.clone());
        }
        let bin = long_path(&self.root).join(RESTORE_DIR);
        fs.create_dir_all(&bin)?;
        let _ = fs.set_attributes(&bin, false, true);
        let name = run_folder_name(self.started);
        for n in 1..=MAX_SUFFIX {
            let candidate = if n == 1 {
                bin.join(&name)
            } else {
                bin.join(format!("{name} ({n})"))
            };
            // create_dir is the atomic claim: it fails if the name is taken.
            match std::fs::create_dir(&candidate) {
                Ok(()) => {
                    *run = Some(candidate.clone());
                    return Ok(candidate);
                }
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free restore folder name",
        ))
    }

    /// Moves the file to `<run>\<rel>`, creating parent folders. A taken name
    /// becomes `stem (2).ext`, `stem (3).ext`, and so on.
    pub fn stash_file(&self, fs: &dyn Fs, rel: &RelPath) -> io::Result<()> {
        let run = self.ensure_run_dir(fs)?;
        let from = rel.to_os(&self.root);
        let dest = rel.to_os(&run);
        let mut has_folder = false;
        let name = rel.name();
        for n in 1..=MAX_SUFFIX {
            let target = if n == 1 {
                dest.clone()
            } else {
                dest.with_file_name(numbered(name, n))
            };
            let mut moved = fs.rename(&from, &target);
            if !has_folder && matches!(&moved, Err(e) if e.kind() == io::ErrorKind::NotFound) {
                has_folder = true;
                if let Some(parent) = dest.parent() {
                    fs.create_dir_all(parent)?;
                }
                moved = fs.rename(&from, &target);
            }
            match moved {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                other => return other,
            }
        }
        Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "no free name in the restore folder",
        ))
    }

    /// Recreates the empty folder in the run folder, then removes the original.
    pub fn stash_empty_dir(&self, fs: &dyn Fs, rel: &RelPath) -> io::Result<()> {
        let run = self.ensure_run_dir(fs)?;
        fs.create_dir_all(&rel.to_os(&run))?;
        fs.remove_empty_dir(&rel.to_os(&self.root))
    }
}

/// `x` -> `x (2)`, `a.txt` -> `a (2).txt`, `.hidden` -> `.hidden (2)`.
fn numbered(name: &str, n: u32) -> String {
    match name.rfind('.') {
        Some(i) if i > 0 => format!("{} ({n}){}", &name[..i], &name[i..]),
        _ => format!("{name} ({n})"),
    }
}

fn parse_run_time(name: &str) -> Option<DateTime<Local>> {
    let head = name.get(..RUN_NAME_LEN)?;
    let naive = NaiveDateTime::parse_from_str(head, RUN_FORMAT).ok()?;
    naive.and_local_timezone(Local).earliest()
}

/// The restore folder's own run folders that are more than
/// [`RETENTION_DAYS`] old. Folders whose names don't parse are not among
/// them. Fails only when the restore folder itself can't be listed.
fn expired_runs(root: &Path, now: DateTime<Local>) -> io::Result<Vec<PathBuf>> {
    let bin = long_path(root).join(RESTORE_DIR);
    let entries = match std::fs::read_dir(&bin) {
        Ok(it) => it,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    Ok(entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
        .filter(|entry| {
            parse_run_time(&entry.file_name().to_string_lossy())
                .is_some_and(|made| now - made > Duration::days(RETENTION_DAYS))
        })
        .map(|entry| entry.path())
        .collect())
}

/// How many bytes [`purge_expired`] would free. What can't be read counts as
/// nothing.
pub fn expired_bytes(root: &Path, now: DateTime<Local>) -> u64 {
    expired_runs(root, now)
        .unwrap_or_default()
        .iter()
        .flat_map(|run| WalkDir::new(run).follow_links(false))
        .flatten()
        .filter(|item| item.file_type().is_file())
        .filter_map(|item| item.metadata().ok())
        .map(|md| md.len())
        .sum()
}

/// Deletes the expired run folders. One that can't be read or deleted is
/// skipped and the rest still go; it is tried again next time. Returns how
/// many went. Fails only when the restore folder itself can't be listed.
pub fn purge_expired(root: &Path, now: DateTime<Local>) -> io::Result<u32> {
    let mut deleted = 0;
    for dir in expired_runs(root, now)? {
        clear_readonly(&dir);
        if std::fs::remove_dir_all(&dir).is_ok() {
            deleted += 1;
        }
    }
    Ok(deleted)
}

/// Removes the read-only attribute from everything under `dir` (best effort).
fn clear_readonly(dir: &Path) {
    for item in WalkDir::new(dir).follow_links(false).into_iter().flatten() {
        if let Ok(md) = item.path().symlink_metadata()
            && md.permissions().readonly()
        {
            let _ = platform::set_attributes(item.path(), false, platform::is_hidden(&md));
        }
    }
}
