//! The "always leave out" names the user added, the theme and how to compare
//! and copy, saved as `settings.json`.

use crate::takeover;
use crate::views::{SettingsError, SettingsProblem, SettingsView, ThemeChoice};
use filesync_engine::excludes::DEFAULT_EXCLUDES;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Writes `<path>.tmp`, then renames it over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Without the sync, a power cut can leave the new name with nothing in it.
    let write = || {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()
    };
    let result = write().and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Whether the file at `path` is missing since a start that found it damaged.
/// The start after that one must not take it for a new app.
pub(crate) fn was_damaged(path: &Path) -> Option<SettingsProblem> {
    let mut bad = path.as_os_str().to_owned();
    bad.push(".bad");
    (!path.exists() && Path::new(&bad).exists()).then_some(SettingsProblem::Damaged)
}

/// How often a file is read before giving up on it, and the wait between
/// tries: a virus scanner or a backup may hold it for a moment. Short, as the
/// window opens after this.
pub(crate) const READ_TRIES: u32 = 4;
pub(crate) const READ_WAIT: Duration = Duration::from_millis(50);

/// What [`load`] found.
pub(crate) struct Loaded<T> {
    /// `None` starts empty.
    pub data: Option<T>,
    /// Why the file must not be saved over: it is there, with contents that
    /// could not be read or kept.
    pub no_save: Option<String>,
    /// Why `data` is `None` although there was a file.
    pub problem: Option<SettingsProblem>,
}

/// Reads a JSON file. A missing file starts empty, and so does a damaged one
/// once it is renamed to `<path>.bad`.
pub(crate) fn load<T: DeserializeOwned>(path: &Path) -> Loaded<T> {
    load_with(path, || std::fs::read(path))
}

fn load_with<T: DeserializeOwned>(
    path: &Path,
    read: impl Fn() -> io::Result<Vec<u8>>,
) -> Loaded<T> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let empty = |no_save, problem| Loaded {
        data: None,
        no_save,
        problem,
    };
    let mut tries = 1;
    let bytes = loop {
        match read() {
            Ok(bytes) => break bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return empty(None, None),
            Err(_) if tries < READ_TRIES => {
                tries += 1;
                std::thread::sleep(READ_WAIT);
            }
            Err(e) => {
                return empty(
                    Some(format!("{name} couldn't be read ({e}).")),
                    Some(SettingsProblem::Unreadable),
                );
            }
        }
    };
    match serde_json::from_slice(&bytes) {
        Ok(data) => Loaded {
            data: Some(data),
            no_save: None,
            problem: None,
        },
        Err(_) => {
            let mut bad = path.as_os_str().to_owned();
            bad.push(".bad");
            empty(
                std::fs::rename(path, &bad).err().map(|e| {
                    format!("{name} is damaged and couldn't be renamed to {name}.bad ({e}).")
                }),
                Some(SettingsProblem::Damaged),
            )
        }
    }
}

/// Checks a name to leave out. Returns the trimmed name.
pub fn check_name(name: &str, existing: &[String]) -> Result<String, SettingsError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(SettingsError::Empty);
    }
    if name.contains(['/', '\\']) {
        return Err(SettingsError::IsPath);
    }
    if name.chars().all(|c| c == '*') {
        return Err(SettingsError::EverythingWildcard);
    }
    if name
        .chars()
        .any(|c| matches!(c, '<' | '>' | ':' | '"' | '|' | '?') || c.is_control())
    {
        return Err(SettingsError::BadCharacter);
    }
    if name.chars().count() > 255 {
        return Err(SettingsError::TooLong);
    }
    let folded = name.to_lowercase();
    let taken = existing
        .iter()
        .map(String::as_str)
        .chain(DEFAULT_EXCLUDES.iter().copied())
        .any(|n| n.to_lowercase() == folded);
    if taken {
        return Err(SettingsError::Duplicate);
    }
    Ok(name.to_string())
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct File {
    version: u32,
    always_leave_out: Vec<String>,
    /// Names were lost with a damaged file, and nobody has gone on without
    /// them or added others.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    names_lost: bool,
    #[serde(flatten)]
    choices: Choices,
}

/// Everything but the names. What a file from an earlier version lacks is as
/// in a new one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Choices {
    pub theme: ThemeChoice,
    /// Read every copy back and compare it with its original: how it was last
    /// set, for the next new pair of folders.
    pub check_copies: bool,
    /// Recognise moved and renamed files.
    pub find_moves: bool,
    /// Look for a new version of the app when it opens.
    pub check_updates: bool,
    /// Keep the screen on while a sync runs. The computer itself always stays
    /// awake.
    pub keep_screen_on: bool,
    /// Test the speed of both drives when comparing, for the time a sync
    /// takes.
    pub measure_speed: bool,
}

impl Default for Choices {
    fn default() -> Choices {
        Choices {
            theme: ThemeChoice::Auto,
            check_copies: false,
            find_moves: true,
            check_updates: true,
            keep_screen_on: false,
            measure_speed: false,
        }
    }
}

pub struct SettingsStore {
    path: PathBuf,
    names: Vec<String>,
    choices: Choices,
    no_save: Option<String>,
    problem: Option<SettingsProblem>,
    /// FileSync's settings, while they still have to be brought over.
    left_behind: Option<PathBuf>,
}

impl SettingsStore {
    /// Reads `settings.json`. A missing or damaged file starts empty. So does
    /// one that can't be read, but then nothing is saved over it.
    pub fn open(data_dir: &Path) -> SettingsStore {
        SettingsStore::read(data_dir.join("settings.json"))
    }

    fn read(path: PathBuf) -> SettingsStore {
        let loaded = load::<File>(&path);
        let (names, choices, lost) = loaded
            .data
            .map(|f| (f.always_leave_out, f.choices, f.names_lost))
            .unwrap_or_default();
        let lost = lost.then_some(SettingsProblem::Damaged);
        SettingsStore {
            problem: loaded.problem.or(lost).or(was_damaged(&path)),
            path,
            names,
            choices,
            no_save: loaded.no_save,
            left_behind: None,
        }
    }

    /// Reads the file again if it couldn't be read or kept before. Call it
    /// before using the names: whatever held the file may have let go of it.
    pub fn refresh(&mut self) {
        if let Some(old) = &self.left_behind
            && takeover::bring_file(old, &self.path).is_err()
        {
            return;
        }
        if self.no_save.is_some() {
            *self = SettingsStore::read(self.path.clone());
        }
    }

    /// FileSync's settings, at `old`, couldn't be brought over. Without this
    /// the names the user added would be missing without a word.
    pub fn left_behind(&mut self, old: PathBuf, why: &io::Error) {
        self.no_save = Some(format!("FileSync's settings couldn't be read ({why})."));
        self.problem = Some(SettingsProblem::Unreadable);
        self.left_behind = Some(old);
    }

    /// Why the names are missing, until they are read or saved again.
    pub fn problem(&self) -> Option<SettingsProblem> {
        self.problem
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn view(&self) -> SettingsView {
        SettingsView {
            always_leave_out: self.names.clone(),
            built_in: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
            problem: self.problem,
            theme: self.choices.theme,
            check_copies: self.choices.check_copies,
            find_moves: self.choices.find_moves,
            check_updates: self.choices.check_updates,
            keep_screen_on: self.choices.keep_screen_on,
            measure_speed: self.choices.measure_speed,
        }
    }

    pub fn choices(&self) -> Choices {
        self.choices
    }

    /// A problem with the names stays: they are still missing.
    pub fn choose(&mut self, change: impl FnOnce(&mut Choices)) -> Result<(), SettingsError> {
        self.refresh();
        let mut choices = self.choices;
        change(&mut choices);
        self.save(&self.names, choices, self.problem.is_some())?;
        self.choices = choices;
        Ok(())
    }

    /// Goes on without the names that were lost.
    pub fn accept_problem(&mut self) -> Result<(), SettingsError> {
        self.refresh();
        if self.problem.is_some() {
            self.save(&self.names, self.choices, false)?;
            self.problem = None;
        }
        Ok(())
    }

    pub fn add(&mut self, name: &str) -> Result<(), SettingsError> {
        self.refresh();
        let name = check_name(name, &self.names)?;
        let mut names = self.names.clone();
        names.push(name);
        self.save(&names, self.choices, false)?;
        self.names = names;
        self.problem = None;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), SettingsError> {
        self.refresh();
        let folded = name.trim().to_lowercase();
        let names: Vec<String> = self
            .names
            .iter()
            .filter(|n| n.to_lowercase() != folded)
            .cloned()
            .collect();
        if names.len() == self.names.len() {
            return Ok(());
        }
        self.save(&names, self.choices, false)?;
        self.names = names;
        self.problem = None;
        Ok(())
    }

    fn save(
        &self,
        names: &[String],
        choices: Choices,
        names_lost: bool,
    ) -> Result<(), SettingsError> {
        if let Some(why) = &self.no_save {
            return Err(SettingsError::CouldNotSave {
                detail: why.clone(),
            });
        }
        let file = File {
            version: 1,
            always_leave_out: names.to_vec(),
            names_lost,
            choices,
        };
        let bytes = serde_json::to_vec_pretty(&file).expect("settings serialize");
        write_atomic(&self.path, &bytes).map_err(|e| SettingsError::CouldNotSave {
            detail: e.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::SettingsError as E;

    #[test]
    fn check_name_rules() {
        let long = "a".repeat(256);
        let cases: Vec<(&str, Result<String, E>)> = vec![
            ("  node_modules ", Ok("node_modules".into())),
            ("", Err(E::Empty)),
            ("   ", Err(E::Empty)),
            ("a/b", Err(E::IsPath)),
            ("a\\b", Err(E::IsPath)),
            ("**", Err(E::EverythingWildcard)),
            ("a?b", Err(E::BadCharacter)),
            ("a\tb", Err(E::BadCharacter)),
            (long.as_str(), Err(E::TooLong)),
            ("THUMBS.DB", Err(E::Duplicate)),
            ("*.tmp", Ok("*.tmp".into())),
        ];
        for (input, want) in cases {
            assert_eq!(check_name(input, &[]), want, "input {input:?}");
        }
        assert_eq!(
            check_name("Build", &["build".to_string()]),
            Err(E::Duplicate)
        );
    }

    #[test]
    fn added_names_survive_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = SettingsStore::open(dir.path());
        s.add(" node_modules ").unwrap();
        s.add("*.tmp").unwrap();
        let s = SettingsStore::open(dir.path());
        assert_eq!(s.names(), ["node_modules", "*.tmp"]);
        assert_eq!(s.view().always_leave_out, ["node_modules", "*.tmp"]);
        assert!(s.view().built_in.iter().any(|n| n == "Thumbs.db"));
        let text = std::fs::read_to_string(dir.path().join("settings.json")).unwrap();
        assert!(text.contains("\"alwaysLeaveOut\""));
        assert!(text.contains("\"version\""));
    }

    #[test]
    fn the_theme_is_kept_with_the_names() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = SettingsStore::open(dir.path());
        assert_eq!(s.view().theme, ThemeChoice::Auto);
        s.add("keep").unwrap();
        s.choose(|c| c.theme = ThemeChoice::Dark).unwrap();
        s.add("new").unwrap();
        s.remove("keep").unwrap();
        let s = SettingsStore::open(dir.path());
        assert_eq!(
            (s.choices().theme, s.names()),
            (ThemeChoice::Dark, &["new".to_string()][..])
        );
    }

    #[test]
    fn a_file_from_before_the_theme_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, r#"{"version":1,"alwaysLeaveOut":["keep"]}"#).unwrap();
        let s = SettingsStore::open(dir.path());
        assert_eq!((s.choices(), s.problem()), (Choices::default(), None));
        assert!(s.choices().find_moves && !s.choices().check_copies);
        assert_eq!(s.names(), ["keep"]);
    }

    #[test]
    fn a_theme_that_could_not_be_saved_is_not_taken() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = SettingsStore::open(dir.path());
        std::fs::create_dir(dir.path().join("settings.json")).unwrap();
        let got = s.choose(|c| c.theme = ThemeChoice::Light);
        assert!(matches!(got, Err(E::CouldNotSave { .. })));
        assert_eq!(s.choices(), Choices::default());
    }

    #[test]
    fn a_file_of_0_2_keeps_its_theme() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        let old = r#"{"version":1,"alwaysLeaveOut":["keep"],"theme":"dark"}"#;
        std::fs::write(&file, old).unwrap();
        let mut s = SettingsStore::open(dir.path());
        s.choose(|c| c.check_copies = true).unwrap();
        s.choose(|c| c.find_moves = false).unwrap();
        let s = SettingsStore::open(dir.path());
        assert_eq!(
            s.choices(),
            Choices {
                check_updates: true,
                theme: ThemeChoice::Dark,
                check_copies: true,
                find_moves: false,
                keep_screen_on: false,
                measure_speed: false,
            }
        );
        assert_eq!(s.names(), ["keep"]);
    }

    /// The names are still lost, so the message about them stays.
    #[test]
    fn saving_a_theme_does_not_hide_that_names_were_lost() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), "{not json").unwrap();
        let mut s = SettingsStore::open(dir.path());
        s.choose(|c| c.theme = ThemeChoice::Dark).unwrap();
        assert_eq!(s.view().problem, Some(SettingsProblem::Damaged));
    }

    #[test]
    fn remove_ignores_case() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = SettingsStore::open(dir.path());
        s.add("Node_Modules").unwrap();
        s.remove("node_modules").unwrap();
        assert!(s.names().is_empty());
        assert!(SettingsStore::open(dir.path()).names().is_empty());
    }

    #[test]
    fn save_failure_leaves_the_list_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let mut s = SettingsStore::open(dir.path());
        s.add("keep").unwrap();
        // Make the target unwritable: a directory cannot be replaced by a file.
        std::fs::remove_file(dir.path().join("settings.json")).unwrap();
        std::fs::create_dir(dir.path().join("settings.json")).unwrap();
        assert!(matches!(s.add("new"), Err(E::CouldNotSave { .. })));
        assert_eq!(s.names(), ["keep"]);
        assert!(matches!(s.remove("keep"), Err(E::CouldNotSave { .. })));
        assert_eq!(s.names(), ["keep"]);
    }

    /// Opens `path` so that nobody else can read or replace it.
    #[cfg(windows)]
    fn hold(path: &Path) -> std::fs::File {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(path)
            .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_could_not_be_read_is_never_saved_over() {
        let dir = tempfile::tempdir().unwrap();
        SettingsStore::open(dir.path()).add("keep").unwrap();
        let file = dir.path().join("settings.json");
        let before = std::fs::read(&file).unwrap();
        let held = hold(&file);
        let mut s = SettingsStore::open(dir.path());
        assert!(s.names().is_empty());
        assert_eq!(s.problem(), Some(SettingsProblem::Unreadable));
        assert_eq!(s.view().problem, Some(SettingsProblem::Unreadable));
        assert!(matches!(s.add("new"), Err(E::CouldNotSave { .. })));
        drop(held);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert!(!dir.path().join("settings.json.bad").exists());
        assert_eq!(SettingsStore::open(dir.path()).names(), ["keep"]);
    }

    #[cfg(windows)]
    #[test]
    fn settings_that_were_left_behind_are_missed_until_they_come() {
        let (old, new) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        SettingsStore::open(old.path()).add("keep").unwrap();
        let from = old.path().join("settings.json");
        let held = hold(&from);
        let mut s = SettingsStore::open(new.path());
        s.left_behind(from, &io::Error::other("held"));
        s.refresh();
        assert_eq!(s.problem(), Some(SettingsProblem::Unreadable));
        assert!(matches!(s.add("new"), Err(E::CouldNotSave { .. })));
        drop(held);
        s.refresh();
        assert_eq!(s.names(), ["keep"]);
        assert_eq!(s.problem(), None);
        s.add("new").unwrap();
        s.refresh();
        assert_eq!(s.names(), ["keep", "new"]);
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_can_be_read_again_is_used_again() {
        let dir = tempfile::tempdir().unwrap();
        SettingsStore::open(dir.path()).add("keep").unwrap();
        let held = hold(&dir.path().join("settings.json"));
        let mut refreshed = SettingsStore::open(dir.path());
        let mut added = SettingsStore::open(dir.path());
        drop(held);
        refreshed.refresh();
        assert_eq!(
            (refreshed.names(), refreshed.problem()),
            (&["keep".to_string()][..], None)
        );
        // Adding reads it first too, so no name is lost.
        added.add("new").unwrap();
        assert_eq!(added.names(), ["keep", "new"]);
        assert_eq!(added.problem(), None);
    }

    #[test]
    fn a_read_that_fails_at_first_is_tried_again() {
        let tries = std::cell::Cell::new(0);
        let read = || {
            tries.set(tries.get() + 1);
            if tries.get() < READ_TRIES {
                Err(io::ErrorKind::PermissionDenied.into())
            } else {
                Ok(b"[1]".to_vec())
            }
        };
        let got = load_with::<Vec<u8>>(Path::new("unused.json"), read);
        assert_eq!((got.data, got.no_save), (Some(vec![1]), None));
    }

    #[test]
    fn a_damaged_file_is_kept_as_bad() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("settings.json");
        std::fs::write(&file, "{not json").unwrap();
        let mut s = SettingsStore::open(dir.path());
        assert!(s.names().is_empty() && !file.exists());
        // Reading again finds no file; the names are still lost.
        s.refresh();
        assert_eq!(s.problem(), Some(SettingsProblem::Damaged));
        s.add("new").unwrap();
        assert_eq!(s.problem(), None);
        let bad = dir.path().join("settings.json.bad");
        assert_eq!(std::fs::read(&bad).unwrap(), b"{not json");
        assert_eq!(SettingsStore::open(dir.path()).names(), ["new"]);
    }

    #[test]
    fn write_atomic_replaces_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("x.json");
        write_atomic(&p, b"one").unwrap();
        write_atomic(&p, b"two").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"two");
        assert!(!dir.path().join("x.json.tmp").exists());
    }
}
