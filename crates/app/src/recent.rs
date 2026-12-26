//! Recently used folder pairs, saved as `recent.json`.

use crate::settings::{load, write_atomic};
use crate::views::{RecentSideView, RecentView, TransferOptions, device_view, display_path};
use filesync_engine::{DeviceInfo, FolderRef, Location, Mode, Platform};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};

pub const RECENT_MAX: usize = 10;

/// What we remember about one side of a pair.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SideMemo {
    pub location: Location,
    pub path: PathBuf,
    pub device: DeviceInfo,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentEntry {
    pub id: String,
    pub left: SideMemo,
    pub right: SideMemo,
    pub mode: Mode,
    /// Not there in a file from before 0.5.0.
    #[serde(default)]
    pub options: Option<TransferOptions>,
    pub left_out: Vec<String>,
    pub used_at_ms: i64,
}

#[derive(Serialize, Deserialize)]
struct File {
    version: u32,
    entries: Vec<RecentEntry>,
}

pub struct RecentStore {
    path: PathBuf,
    entries: Vec<RecentEntry>,
    no_save: Option<String>,
}

pub fn memo(folder: &FolderRef) -> SideMemo {
    SideMemo {
        location: folder.location.clone(),
        path: folder.path.clone(),
        device: folder.device.clone(),
    }
}

/// The folder's place on its device, with `\` separators.
pub fn short_path(loc: &Location) -> String {
    match loc {
        Location::Volume { rel, .. } => rel.replace('/', "\\"),
        Location::Network { share, rel, .. } if rel.is_empty() => share.clone(),
        Location::Network { share, rel, .. } => format!("{share}\\{}", rel.replace('/', "\\")),
    }
}

impl RecentStore {
    /// Reads `recent.json`. A missing or damaged file starts empty. So does
    /// one that can't be read, but then nothing is saved over it.
    pub fn open(data_dir: &Path) -> RecentStore {
        let path = data_dir.join("recent.json");
        let loaded = load::<File>(&path);
        RecentStore {
            path,
            entries: loaded.data.map(|f| f.entries).unwrap_or_default(),
            no_save: loaded.no_save,
        }
    }

    pub fn pair_id(left: &Location, right: &Location) -> String {
        format!("{}|{}", left.id(), right.id())
    }

    /// Most recent first.
    pub fn entries(&self) -> &[RecentEntry] {
        &self.entries
    }

    pub fn find(&self, id: &str) -> Option<&RecentEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    /// Puts the pair at the front, keeping what was left out. Returns its id.
    pub fn upsert(
        &mut self,
        left: &FolderRef,
        right: &FolderRef,
        mode: Mode,
        options: TransferOptions,
        now_ms: i64,
    ) -> io::Result<String> {
        let id = Self::pair_id(&left.location, &right.location);
        let left_out = self
            .find(&id)
            .map(|e| e.left_out.clone())
            .unwrap_or_default();
        let entry = RecentEntry {
            id: id.clone(),
            left: memo(left),
            right: memo(right),
            mode,
            options: Some(options),
            left_out,
            used_at_ms: now_ms,
        };
        let mut entries: Vec<RecentEntry> = std::iter::once(entry)
            .chain(self.entries.iter().filter(|e| e.id != id).cloned())
            .collect();
        entries.truncate(RECENT_MAX);
        self.commit(entries)?;
        Ok(id)
    }

    pub fn set_left_out(&mut self, id: &str, keys: Vec<String>) -> io::Result<()> {
        let mut entries = self.entries.clone();
        match entries.iter_mut().find(|e| e.id == id) {
            Some(e) => e.left_out = keys,
            None => return Ok(()),
        }
        self.commit(entries)
    }

    pub fn remove(&mut self, id: &str) -> io::Result<()> {
        let entries: Vec<RecentEntry> = self
            .entries
            .iter()
            .filter(|e| e.id != id)
            .cloned()
            .collect();
        if entries.len() == self.entries.len() {
            return Ok(());
        }
        self.commit(entries)
    }

    pub fn views(&self, platform: &dyn Platform) -> Vec<RecentView> {
        let side = |m: &SideMemo| RecentSideView {
            device: device_view(&m.device),
            place: m.location.id(),
            path: platform.locate(&m.location).map(|p| display_path(&p)),
            short_path: short_path(&m.location),
        };
        self.entries
            .iter()
            .map(|e| RecentView {
                id: e.id.clone(),
                left: side(&e.left),
                right: side(&e.right),
                mode: e.mode,
                options: e.options,
                used_at_ms: e.used_at_ms,
            })
            .collect()
    }

    /// Each (server, share) once, ignoring case, in first-seen order.
    pub fn network_shares(&self) -> Vec<(String, String)> {
        let mut seen: Vec<(String, String)> = Vec::new();
        let mut out = Vec::new();
        for m in self.entries.iter().flat_map(|e| [&e.left, &e.right]) {
            if let Location::Network { server, share, .. } = &m.location {
                let key = (server.to_lowercase(), share.to_lowercase());
                if !seen.contains(&key) {
                    seen.push(key);
                    out.push((server.clone(), share.clone()));
                }
            }
        }
        out
    }

    /// An error when the file couldn't be read, and so must not be replaced.
    pub fn can_save(&self) -> io::Result<()> {
        match &self.no_save {
            Some(why) => Err(io::Error::other(why.clone())),
            None => Ok(()),
        }
    }

    /// Saves `entries`, and only then replaces the in-memory list.
    fn commit(&mut self, entries: Vec<RecentEntry>) -> io::Result<()> {
        self.can_save()?;
        let file = File {
            version: 1,
            entries,
        };
        let bytes = serde_json::to_vec_pretty(&file).map_err(io::Error::other)?;
        write_atomic(&self.path, &bytes)?;
        self.entries = file.entries;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::SettingsStore;
    use filesync_engine::platform::{AwakeGuard, Device, EjectError, Space};
    use filesync_engine::{DeviceKind, Platform};
    use std::io;
    use std::path::Path;

    const KEEP: TransferOptions = TransferOptions {
        keep_old: true,
        check_copies: false,
    };

    struct FakePlatform;

    impl Platform for FakePlatform {
        fn resolve(&self, _: &Path) -> io::Result<FolderRef> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn locate(&self, loc: &Location) -> Option<PathBuf> {
            match loc {
                Location::Volume { serial: 0xAB, .. } => Some(PathBuf::from("F:\\Projects")),
                _ => None,
            }
        }
        fn space(&self, _: &Path) -> io::Result<Space> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn devices(&self) -> Vec<Device> {
            Vec::new()
        }
        fn keep_awake(&self, _: bool) -> io::Result<AwakeGuard> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn eject(&self, _: &Path) -> Result<(), EjectError> {
            Err(EjectError::NotRemovable)
        }
    }

    fn vol(serial: u32, rel: &str, name: &str) -> FolderRef {
        FolderRef {
            path: PathBuf::from(format!("X:\\{rel}")),
            location: Location::Volume {
                serial,
                rel: rel.into(),
            },
            device: DeviceInfo {
                kind: DeviceKind::External,
                name: name.into(),
            },
        }
    }

    fn net(server: &str, share: &str, rel: &str) -> FolderRef {
        FolderRef {
            path: PathBuf::from(format!("\\\\{server}\\{share}\\{rel}")),
            location: Location::Network {
                server: server.into(),
                share: share.into(),
                rel: rel.into(),
            },
            device: DeviceInfo {
                kind: DeviceKind::Network,
                name: server.into(),
            },
        }
    }

    #[test]
    fn upsert_moves_to_front_and_caps_at_ten() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = RecentStore::open(dir.path());
        let home = vol(1, "", "Home");
        let mut ids = Vec::new();
        for i in 0..11 {
            ids.push(
                r.upsert(
                    &home,
                    &vol(100 + i, "a", "T7"),
                    Mode::Update,
                    KEEP,
                    i as i64,
                )
                .unwrap(),
            );
        }
        assert_eq!(r.entries().len(), RECENT_MAX);
        assert_eq!(r.entries()[0].id, ids[10]);
        assert!(r.find(&ids[0]).is_none());
        // Reusing an old pair moves it to the front.
        r.upsert(&home, &vol(105, "a", "T7"), Mode::Update, KEEP, 50)
            .unwrap();
        assert_eq!(r.entries()[0].id, ids[5]);
        assert_eq!(r.entries().len(), RECENT_MAX);
        assert_eq!(RecentStore::open(dir.path()).entries().len(), RECENT_MAX);
    }

    #[test]
    fn upsert_keeps_left_out_and_updates_mode() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = RecentStore::open(dir.path());
        let (a, b) = (vol(1, "a", "A"), vol(2, "b", "B"));
        let id = r.upsert(&a, &b, Mode::Update, KEEP, 1).unwrap();
        assert_eq!(id, RecentStore::pair_id(&a.location, &b.location));
        r.set_left_out(&id, vec!["x".into(), "y/z".into()]).unwrap();
        let id2 = r.upsert(&a, &b, Mode::Mirror, KEEP, 9).unwrap();
        assert_eq!(id, id2);
        let e = r.find(&id).unwrap();
        assert_eq!(e.mode, Mode::Mirror);
        assert_eq!(e.left_out, ["x", "y/z"]);
        assert_eq!(e.used_at_ms, 9);
        let r = RecentStore::open(dir.path());
        assert_eq!(r.find(&id).unwrap().left_out, ["x", "y/z"]);
        assert_eq!(r.entries().len(), 1);
    }

    #[test]
    fn remove_deletes_the_entry() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = RecentStore::open(dir.path());
        let id = r
            .upsert(&vol(1, "a", "A"), &vol(2, "b", "B"), Mode::Update, KEEP, 1)
            .unwrap();
        r.remove(&id).unwrap();
        assert!(r.entries().is_empty());
        assert!(RecentStore::open(dir.path()).entries().is_empty());
    }

    #[test]
    fn save_failure_leaves_entries_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = RecentStore::open(dir.path());
        let (a, b, c) = (vol(1, "a", "A"), vol(2, "b", "B"), vol(3, "c", "C"));
        let id = r.upsert(&a, &b, Mode::Update, KEEP, 1).unwrap();
        std::fs::remove_file(dir.path().join("recent.json")).unwrap();
        std::fs::create_dir(dir.path().join("recent.json")).unwrap();
        assert!(r.upsert(&a, &c, Mode::Update, KEEP, 2).is_err());
        assert!(r.set_left_out(&id, vec!["x".into()]).is_err());
        assert!(r.remove(&id).is_err());
        assert_eq!(r.entries().len(), 1);
        assert_eq!(r.entries()[0].id, id);
        assert!(r.entries()[0].left_out.is_empty());
    }

    /// A file from before 0.5.0 says nothing about old versions.
    #[test]
    fn a_pair_from_an_earlier_version_has_no_options() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("recent.json");
        let mut r = RecentStore::open(dir.path());
        let id = r
            .upsert(&vol(1, "a", "A"), &vol(2, "b", "B"), Mode::Update, KEEP, 1)
            .unwrap();
        let mut saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        let entry = saved["entries"][0].as_object_mut().unwrap();
        assert!(entry.remove("options").is_some());
        std::fs::write(&file, saved.to_string()).unwrap();
        let r = RecentStore::open(dir.path());
        assert_eq!(r.find(&id).unwrap().options, None);
        assert_eq!(r.views(&FakePlatform)[0].options, None);
    }

    #[test]
    fn short_paths() {
        let v = |rel: &str| Location::Volume {
            serial: 1,
            rel: rel.into(),
        };
        let n = |rel: &str| Location::Network {
            server: "nas".into(),
            share: "Media".into(),
            rel: rel.into(),
        };
        assert_eq!(short_path(&v("Projects/Website")), "Projects\\Website");
        assert_eq!(short_path(&v("")), "");
        assert_eq!(short_path(&n("Photos")), "Media\\Photos");
        assert_eq!(short_path(&n("")), "Media");
    }

    #[test]
    fn recent_locates_by_identity() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = RecentStore::open(dir.path());
        r.upsert(
            &vol(0xAB, "Projects", "Samsung T7"),
            &vol(0xCD, "Backup/Projects", "Old disk"),
            Mode::TwoWay,
            KEEP,
            7,
        )
        .unwrap();
        let views = r.views(&FakePlatform);
        assert_eq!(views.len(), 1);
        let v = &views[0];
        assert_eq!(v.left.path.as_deref(), Some("F:\\Projects"));
        assert_eq!(v.right.path, None);
        assert_eq!(v.left.device.name, "Samsung T7");
        assert_eq!(v.right.device.name, "Old disk");
        assert_eq!(v.left.short_path, "Projects");
        assert_eq!(v.right.short_path, "Backup\\Projects");
        assert_eq!(v.mode, Mode::TwoWay);
        assert_eq!(v.used_at_ms, 7);
    }

    #[test]
    fn network_shares_are_unique() {
        let dir = tempfile::tempdir().unwrap();
        let mut r = RecentStore::open(dir.path());
        let home = vol(1, "", "Home");
        r.upsert(&home, &net("nas", "Media", "a"), Mode::Update, KEEP, 1)
            .unwrap();
        r.upsert(&home, &net("NAS", "media", "b"), Mode::Update, KEEP, 2)
            .unwrap();
        r.upsert(&net("nas2", "Docs", "c"), &home, Mode::Update, KEEP, 3)
            .unwrap();
        // Most recent first: nas2/Docs, then nas/Media.
        assert_eq!(
            r.network_shares(),
            [
                ("nas2".to_string(), "Docs".to_string()),
                ("NAS".to_string(), "media".to_string())
            ]
        );
    }

    #[cfg(windows)]
    #[test]
    fn a_file_that_could_not_be_read_is_never_saved_over() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (vol(1, "a", "A"), vol(2, "b", "B"));
        let id = RecentStore::open(dir.path())
            .upsert(&a, &b, Mode::Update, KEEP, 1)
            .unwrap();
        let file = dir.path().join("recent.json");
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&file)
            .unwrap();
        let mut r = RecentStore::open(dir.path());
        drop(held);
        assert!(r.entries().is_empty());
        assert!(r.upsert(&a, &a, Mode::Update, KEEP, 2).is_err());
        assert!(RecentStore::open(dir.path()).find(&id).is_some());
    }

    #[test]
    fn corrupt_files_start_empty() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("recent.json"), "{not json").unwrap();
        std::fs::write(dir.path().join("settings.json"), "{not json").unwrap();
        assert!(RecentStore::open(dir.path()).entries().is_empty());
        assert!(SettingsStore::open(dir.path()).names().is_empty());
        for name in ["recent.json", "settings.json"] {
            let bad = dir.path().join(format!("{name}.bad"));
            assert_eq!(std::fs::read(bad).unwrap(), b"{not json");
        }
    }
}
