//! Brings over what the app kept while it was still called FileSync: its
//! folder pairs, logs, History, Recent and settings.

use std::io;
use std::path::{Path, PathBuf};

/// The folder's name up to 0.3.0, beside today's.
pub const OLD_NAME: &str = "FileSync";
const FOLDERS: [&str; 2] = ["pairs", "logs"];
/// Only the app writes these; the command-line tool leaves them alone.
const FILES: [&str; 3] = ["history.json", "recent.json", "settings.json"];

/// Copies the data in `old` to `new`, unless the app has been used there
/// already. Nothing in `old` changes and nothing in `new` is replaced.
///
/// The three files get their names last, so a start that breaks off is made
/// up for by the next one. What can't be copied is returned and left behind:
/// a pair that is missing counts as never synced, which removes nothing.
pub fn bring_over(old: &Path, new: &Path) -> Vec<(PathBuf, io::Error)> {
    let mut failed = Vec::new();
    if !old.is_dir() || FILES.iter().any(|f| new.join(f).exists()) {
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
            if to.exists() {
                continue;
            }
            if let Err(e) = copy_whole(&entry.path(), &to) {
                failed.push((entry.path(), e));
            }
        }
    }
    let mut ready = Vec::new();
    for file in FILES {
        let (from, to) = (old.join(file), new.join(file));
        if !from.is_file() {
            continue;
        }
        match copy_aside(&from, &to) {
            Ok(tmp) => ready.push((from, tmp, to)),
            Err(e) => failed.push((from, e)),
        }
    }
    for (from, tmp, to) in ready {
        if let Err(e) = std::fs::rename(&tmp, &to) {
            let _ = std::fs::remove_file(&tmp);
            failed.push((from, e));
        }
    }
    failed
}

/// Never leaves a part of a file under its real name.
fn copy_whole(from: &Path, to: &Path) -> io::Result<()> {
    let tmp = copy_aside(from, to)?;
    std::fs::rename(&tmp, to).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })
}

/// Copies `from` to `<to>.tmp`, and returns that path.
fn copy_aside(from: &Path, to: &Path) -> io::Result<PathBuf> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = to.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    match std::fs::copy(from, &tmp) {
        Ok(_) => Ok(tmp),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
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
                "settings.json"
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
        write(new.path(), "settings.json", "newer");
        assert!(bring_over(old.path(), new.path()).is_empty());
        assert_eq!(names(new.path()), ["settings.json"]);
        assert_eq!(read(new.path(), "settings.json"), "newer");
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
    fn a_locked_file_is_reported_and_the_rest_comes_along() {
        use std::os::windows::fs::OpenOptionsExt;
        let (old, new) = (old_data(), tempfile::tempdir().unwrap());
        let locked = old.path().join("recent.json");
        let _open = fs::OpenOptions::new()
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
    }
}
