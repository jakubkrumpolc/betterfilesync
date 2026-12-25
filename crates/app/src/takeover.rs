//! Brings over what the app kept while it was still called FileSync: its
//! folder pairs, logs, History, Recent and settings.

use crate::settings::{READ_TRIES, READ_WAIT};
use std::io;
use std::path::{Path, PathBuf};

/// The folder's name up to 0.3.0, beside today's.
pub const OLD_NAME: &str = "FileSync";
const FOLDERS: [&str; 2] = ["pairs", "logs"];
/// Only the app writes these; the command-line tool leaves them alone.
const FILES: [&str; 3] = ["history.json", "recent.json", SETTINGS];
pub const SETTINGS: &str = "settings.json";
/// Written once everything has been copied.
const DONE: &str = "taken-over";

/// Whether `old` has data that `new` still lacks.
pub fn is_due(old: &Path, new: &Path) -> bool {
    old.is_dir() && !new.join(DONE).exists()
}

/// Copies the data in `old` to `new`, once. Nothing in `old` changes and
/// nothing in `new` is replaced.
///
/// What can't be copied is returned, and the next start tries again. Until
/// then a missing pair counts as never synced, which removes nothing.
pub fn bring_over(old: &Path, new: &Path) -> Vec<(PathBuf, io::Error)> {
    let mut failed = Vec::new();
    if !is_due(old, new) {
        return failed;
    }
    for folder in FOLDERS {
        // Missing when nothing has been synced yet.
        let Ok(entries) = std::fs::read_dir(old.join(folder)) else {
            continue;
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let to = new.join(folder).join(entry.file_name());
            if let Err(e) = bring_file(&entry.path(), &to) {
                failed.push((entry.path(), e));
            }
        }
    }
    for file in FILES {
        let from = old.join(file);
        if let Err(e) = bring_file(&from, &new.join(file)) {
            failed.push((from, e));
        }
    }
    if failed.is_empty() {
        let done = new.join(DONE);
        if let Err(e) = std::fs::create_dir_all(new).and_then(|()| std::fs::write(&done, "")) {
            failed.push((done, e));
        }
    }
    failed
}

/// Copies one file, unless `to` is there already or `from` isn't. Never
/// leaves a part of it under its real name. Tries again for a while: a virus
/// scanner or a backup may hold the file for a moment.
pub fn bring_file(from: &Path, to: &Path) -> io::Result<()> {
    let mut tries = 1;
    loop {
        if to.exists() {
            return Ok(());
        }
        match copy_whole(from, to) {
            Err(e) if e.kind() == io::ErrorKind::NotFound && !from.exists() => return Ok(()),
            Err(_) if tries < READ_TRIES => {
                tries += 1;
                std::thread::sleep(READ_WAIT);
            }
            result => return result,
        }
    }
}

fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = to.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::copy(from, &tmp)
        .and_then(|_| std::fs::rename(&tmp, to))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
}

/// What it copies while the old app still syncs would soon be out of date, so
/// this asks to close that first. `false` when the user would rather not.
#[cfg(windows)]
pub fn old_app_is_closed() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        IDRETRY, MB_ICONINFORMATION, MB_RETRYCANCEL, MB_SETFOREGROUND, MessageBoxW,
    };
    use windows::core::w;
    while is_open(OLD_MUTEX) {
        let text = w!(
            "FileSync is still open. Close it, then choose Retry.\n\nFastFileSync then brings over your settings, Recent list and History."
        );
        let style = MB_RETRYCANCEL | MB_ICONINFORMATION | MB_SETFOREGROUND;
        // SAFETY: both texts are constants that end in a zero.
        if unsafe { MessageBoxW(None, text, w!("FastFileSync"), style) } != IDRETRY {
            return false;
        }
    }
    true
}

#[cfg(not(windows))]
pub fn old_app_is_closed() -> bool {
    true
}

/// What the old app holds while it is open, so that it only opens once.
#[cfg(windows)]
const OLD_MUTEX: windows::core::PCWSTR = windows::core::w!("com.filesync.desktop-sim");

#[cfg(windows)]
fn is_open(mutex: windows::core::PCWSTR) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    // SAFETY: the name ends in a zero, and the handle is closed once.
    unsafe {
        OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, mutex)
            .map(|handle| CloseHandle(handle))
            .is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(dir: &Path, rel: &str, text: &str) {
        let path = dir.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn read(dir: &Path, rel: &str) -> String {
        fs::read_to_string(dir.join(rel)).unwrap()
    }

    /// The old folder also holds the old program.
    fn old_data() -> tempfile::TempDir {
        let old = tempfile::tempdir().unwrap();
        for (rel, text) in [
            ("pairs/ab.json", "pair"),
            ("logs/2026-12-20 18.04.05.log", "log"),
            ("history.json", "history"),
            ("recent.json", "recent"),
            ("settings.json", "settings"),
            ("filesync-app.exe", "program"),
            ("uninstall.exe", "program"),
        ] {
            write(old.path(), rel, text);
        }
        old
    }

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn everything_but_the_program_comes_along_and_the_old_folder_stays() {
        let (old, new) = (old_data(), tempfile::tempdir().unwrap());
        let before = names(old.path());
        assert!(bring_over(old.path(), new.path()).is_empty());
        assert_eq!(
            names(new.path()),
            [
                "history.json",
                "logs",
                "pairs",
                "recent.json",
                "settings.json",
                "taken-over"
            ]
        );
        assert_eq!(read(new.path(), "pairs/ab.json"), "pair");
        assert_eq!(read(new.path(), "logs/2026-12-20 18.04.05.log"), "log");
        assert_eq!(read(new.path(), "settings.json"), "settings");
        assert_eq!(names(old.path()), before);
    }

    #[test]
    fn it_happens_once() {
        let (old, new) = (old_data(), tempfile::tempdir().unwrap());
        assert!(bring_over(old.path(), new.path()).is_empty());
        fs::remove_file(new.path().join("recent.json")).unwrap();
        write(old.path(), "pairs/later.json", "pair");
        assert!(bring_over(old.path(), new.path()).is_empty());
        assert!(!new.path().join("recent.json").exists());
        assert_eq!(names(&new.path().join("pairs")), ["ab.json"]);
    }

    #[test]
    fn what_is_newer_is_never_replaced() {
        let (old, new) = (old_data(), tempfile::tempdir().unwrap());
        write(new.path(), "settings.json", "newer");
        assert!(bring_over(old.path(), new.path()).is_empty());
        assert_eq!(read(new.path(), "settings.json"), "newer");
        assert_eq!(read(new.path(), "recent.json"), "recent");
    }

    /// The command-line tool may have synced here first.
    #[test]
    fn a_pair_that_is_there_already_is_kept() {
        let (old, new) = (old_data(), tempfile::tempdir().unwrap());
        write(new.path(), "pairs/ab.json", "newer");
        assert!(bring_over(old.path(), new.path()).is_empty());
        assert_eq!(read(new.path(), "pairs/ab.json"), "newer");
        assert_eq!(read(new.path(), "recent.json"), "recent");
    }

    #[test]
    fn a_start_that_broke_off_is_made_up_for() {
        let (old, new) = (old_data(), tempfile::tempdir().unwrap());
        write(new.path(), "pairs/ab.json.tmp", "pa");
        write(new.path(), "settings.json.tmp", "set");
        assert!(bring_over(old.path(), new.path()).is_empty());
        assert_eq!(names(&new.path().join("pairs")), ["ab.json"]);
        assert_eq!(read(new.path(), "settings.json"), "settings");
    }

    #[test]
    fn without_old_data_nothing_happens() {
        let new = tempfile::tempdir().unwrap();
        assert!(bring_over(&new.path().join("none"), new.path()).is_empty());
        assert!(names(new.path()).is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn an_open_app_is_seen() {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Threading::CreateMutexW;
        use windows::core::w;
        let name = w!("com.fastfilesync.takeover-test-sim");
        assert!(!is_open(name));
        let held = unsafe { CreateMutexW(None, true, name) }.unwrap();
        assert!(is_open(name));
        unsafe { CloseHandle(held) }.unwrap();
        assert!(!is_open(name));
    }

    #[cfg(windows)]
    #[test]
    fn a_locked_file_is_reported_and_comes_along_the_next_time() {
        use std::os::windows::fs::OpenOptionsExt;
        let (old, new) = (old_data(), tempfile::tempdir().unwrap());
        let locked = old.path().join("recent.json");
        let open = fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();
        let failed = bring_over(old.path(), new.path());
        assert_eq!(failed.iter().map(|f| &f.0).collect::<Vec<_>>(), [&locked]);
        assert_eq!(
            names(new.path()),
            ["history.json", "logs", "pairs", "settings.json"]
        );
        drop(open);
        assert!(bring_over(old.path(), new.path()).is_empty());
        assert_eq!(read(new.path(), "recent.json"), "recent");
        assert!(!is_due(old.path(), new.path()));
    }
}
