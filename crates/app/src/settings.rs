//! The "always leave out" names the user added, saved as `settings.json`.

use crate::views::{SettingsError, SettingsView};
use filesync_engine::excludes::DEFAULT_EXCLUDES;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

/// Writes `<path>.tmp`, then renames it over `path`.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let result = std::fs::write(&tmp, bytes).and_then(|()| std::fs::rename(&tmp, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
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
}

pub struct SettingsStore {
    path: PathBuf,
    names: Vec<String>,
}

impl SettingsStore {
    /// Reads `settings.json`. A missing or damaged file starts empty.
    pub fn open(data_dir: &Path) -> SettingsStore {
        let path = data_dir.join("settings.json");
        let names = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<File>(&b).ok())
            .map(|f| f.always_leave_out)
            .unwrap_or_default();
        SettingsStore { path, names }
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn view(&self) -> SettingsView {
        SettingsView {
            always_leave_out: self.names.clone(),
            built_in: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn add(&mut self, name: &str) -> Result<(), SettingsError> {
        let name = check_name(name, &self.names)?;
        let mut names = self.names.clone();
        names.push(name);
        self.save(&names)?;
        self.names = names;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), SettingsError> {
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
        self.save(&names)?;
        self.names = names;
        Ok(())
    }

    fn save(&self, names: &[String]) -> Result<(), SettingsError> {
        let file = File {
            version: 1,
            always_leave_out: names.to_vec(),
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
