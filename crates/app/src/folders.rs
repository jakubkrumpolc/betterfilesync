//! Checks a chosen folder and lists drives for the start screen.

use crate::views::{
    DeviceTile, FolderStatus, SpaceView, UnreachableReason, device_view, display_path,
};
use filesync_engine::paths::long_path;
use filesync_engine::platform::{self, parse_unc};
use filesync_engine::{DeviceKind, Platform};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// Maps an OS error (Windows codes) to the reason shown to the user.
pub fn reason_of(e: &io::Error) -> UnreachableReason {
    match e.raw_os_error() {
        Some(2 | 3) => UnreachableReason::NotFound,
        Some(5 | 1326 | 86) => UnreachableReason::NoAccess,
        Some(53 | 67 | 64 | 1231 | 1232 | 121) => UnreachableReason::CantReach,
        Some(15 | 21) => UnreachableReason::NotConnected,
        Some(267) => UnreachableReason::NotAFolder,
        Some(_) => other(e),
        None => match e.kind() {
            io::ErrorKind::NotFound => UnreachableReason::NotFound,
            io::ErrorKind::PermissionDenied => UnreachableReason::NoAccess,
            _ => other(e),
        },
    }
}

fn other(e: &io::Error) -> UnreachableReason {
    UnreachableReason::Other {
        detail: e.to_string(),
    }
}

/// True for a path on a drive letter that isn't there now. Windows reports
/// such a path the same way as a missing folder.
fn drive_is_missing(path: &str) -> bool {
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    match path.as_bytes() {
        [letter, b':', ..] if letter.is_ascii_alphabetic() => {
            let bit = letter.to_ascii_uppercase() - b'A';
            platform::drive_mask() & (1 << bit) == 0
        }
        _ => false,
    }
}

/// The UNC server of `path`, uppercased; `None` for local paths.
pub fn server_of(path: &str) -> Option<String> {
    parse_unc(Path::new(path)).map(|(server, _, _)| server.to_uppercase())
}

/// Checks that `path` is a readable folder. Only the std-fs work runs on a
/// helper thread, so a sleeping NAS cannot hold the caller past `timeout`.
pub fn inspect_folder(platform: &dyn Platform, path: &str, timeout: Duration) -> FolderStatus {
    let path = path.trim();
    let server = server_of(path);
    let unreachable = |reason| FolderStatus::Unreachable {
        path: path.to_string(),
        reason,
        server: server.clone(),
    };
    if path.is_empty() {
        return unreachable(UnreachableReason::NotFound);
    }
    let owned = PathBuf::from(path);
    let probe = long_path(&owned);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let result = match std::fs::metadata(&probe) {
            Err(e) => Err(reason_of(&e)),
            Ok(m) if !m.is_dir() => Err(UnreachableReason::NotAFolder),
            Ok(_) => std::fs::read_dir(&probe)
                .map(|_| ())
                .map_err(|e| reason_of(&e)),
        };
        let _ = tx.send(result);
    });
    match rx.recv_timeout(timeout) {
        Err(_) => return unreachable(UnreachableReason::TimedOut),
        Ok(Err(_)) if drive_is_missing(path) => {
            return unreachable(UnreachableReason::NotConnected);
        }
        Ok(Err(reason)) => return unreachable(reason),
        Ok(Ok(())) => {}
    }
    match platform.resolve(&owned) {
        Err(_) if drive_is_missing(path) => unreachable(UnreachableReason::NotConnected),
        Err(e) => unreachable(reason_of(&e)),
        Ok(folder) => FolderStatus::Ready {
            path: path.to_string(),
            place: folder.location.id(),
            device: device_view(&folder.device),
            space: platform.space(&owned).ok().map(|s| SpaceView {
                free: s.free,
                total: s.total,
            }),
        },
    }
}

/// Drives for the folder chooser, plus network shares used before. Never
/// touches the network.
pub fn device_tiles(
    platform: &dyn Platform,
    shares_used_before: &[(String, String)],
) -> Vec<DeviceTile> {
    let mut tiles: Vec<DeviceTile> = platform
        .devices()
        .into_iter()
        .map(|d| DeviceTile {
            device: device_view(&d.info),
            root: display_path(&d.root),
            space: d.space.map(|s| SpaceView {
                free: s.free,
                total: s.total,
            }),
            used_before: false,
        })
        .collect();
    for (server, share) in shares_used_before {
        let name = server.to_uppercase();
        tiles.push(DeviceTile {
            device: device_view(&filesync_engine::DeviceInfo {
                kind: DeviceKind::Network,
                name,
            }),
            root: format!(r"\\{server}\{share}"),
            space: None,
            used_before: true,
        });
    }
    let rank = |t: &DeviceTile| match t.device.kind {
        DeviceKind::Internal => 0,
        DeviceKind::External => 1,
        DeviceKind::Network => 2,
    };
    tiles.sort_by_key(rank);
    tiles
}

#[cfg(test)]
mod tests {
    use super::*;
    use filesync_engine::{Device, DeviceInfo, FolderRef, Location, Space};

    struct FakePlatform;

    impl Platform for FakePlatform {
        fn resolve(&self, _: &Path) -> io::Result<FolderRef> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn locate(&self, _: &Location) -> Option<PathBuf> {
            None
        }
        fn space(&self, _: &Path) -> io::Result<Space> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn devices(&self) -> Vec<Device> {
            let dev = |kind, name: &str, root: &str| Device {
                info: DeviceInfo {
                    kind,
                    name: name.into(),
                },
                root: PathBuf::from(root),
                space: None,
            };
            vec![
                dev(DeviceKind::Network, "Media", "Z:\\"),
                dev(DeviceKind::Internal, "This PC", "C:\\"),
                dev(DeviceKind::External, "Samsung T7", "E:\\"),
            ]
        }
        fn keep_awake(&self, _: bool) -> io::Result<filesync_engine::platform::AwakeGuard> {
            Err(io::ErrorKind::Unsupported.into())
        }
        fn eject(&self, _: &Path) -> Result<(), filesync_engine::EjectError> {
            Err(filesync_engine::EjectError::NotRemovable)
        }
    }

    const T: Duration = Duration::from_secs(10);

    #[test]
    fn reason_of_maps_os_errors() {
        let r = |c| reason_of(&io::Error::from_raw_os_error(c));
        for c in [2, 3] {
            assert_eq!(r(c), UnreachableReason::NotFound);
        }
        for c in [5, 1326, 86] {
            assert_eq!(r(c), UnreachableReason::NoAccess);
        }
        for c in [53, 67, 64, 1231, 1232, 121] {
            assert_eq!(r(c), UnreachableReason::CantReach);
        }
        for c in [15, 21] {
            assert_eq!(r(c), UnreachableReason::NotConnected);
        }
        assert_eq!(r(267), UnreachableReason::NotAFolder);
        assert!(matches!(r(9999), UnreachableReason::Other { .. }));
        assert_eq!(
            reason_of(&io::ErrorKind::NotFound.into()),
            UnreachableReason::NotFound
        );
        assert_eq!(
            reason_of(&io::ErrorKind::PermissionDenied.into()),
            UnreachableReason::NoAccess
        );
    }

    #[test]
    fn existing_folder_is_ready() {
        let dir = tempfile::tempdir().unwrap();
        let p = filesync_engine::platform::current();
        let s = inspect_folder(p.as_ref(), dir.path().to_str().unwrap(), T);
        match s {
            FolderStatus::Ready { device, space, .. } => {
                assert_eq!(device.kind, DeviceKind::Internal);
                assert!(space.is_some());
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn file_is_not_a_folder() {
        let dir = tempfile::tempdir().unwrap();
        let f = dir.path().join("a.txt");
        std::fs::write(&f, "x").unwrap();
        let p = filesync_engine::platform::current();
        let s = inspect_folder(p.as_ref(), f.to_str().unwrap(), T);
        assert!(matches!(
            s,
            FolderStatus::Unreachable {
                reason: UnreachableReason::NotAFolder,
                ..
            }
        ));
    }

    #[test]
    fn missing_folder_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let gone = dir.path().join("nope");
        let p = filesync_engine::platform::current();
        let s = inspect_folder(p.as_ref(), gone.to_str().unwrap(), T);
        assert!(matches!(
            s,
            FolderStatus::Unreachable {
                reason: UnreachableReason::NotFound,
                server: None,
                ..
            }
        ));
        let s = inspect_folder(p.as_ref(), "  ", T);
        assert!(matches!(
            s,
            FolderStatus::Unreachable {
                reason: UnreachableReason::NotFound,
                ..
            }
        ));
    }

    #[test]
    fn a_path_on_a_missing_drive_is_not_connected() {
        let mask = platform::drive_mask();
        let free = (b'D'..=b'Z')
            .find(|l| mask & (1 << (l - b'A')) == 0)
            .expect("a drive letter that is not in use") as char;
        let p = platform::current();
        for path in [
            format!(r"{free}:\"),
            format!(r"{free}:\Backup\Photos"),
            format!(r"\\?\{}:\Backup", free.to_ascii_lowercase()),
        ] {
            let s = inspect_folder(p.as_ref(), &path, T);
            assert!(
                matches!(
                    s,
                    FolderStatus::Unreachable {
                        reason: UnreachableReason::NotConnected,
                        server: None,
                        ..
                    }
                ),
                "{path}: {s:?}"
            );
        }
    }

    #[test]
    fn server_of_names_unc_servers() {
        assert_eq!(server_of(r"\\homenas\Backup\x"), Some("HOMENAS".into()));
        assert_eq!(server_of(r"\\?\UNC\nas\s"), Some("NAS".into()));
        assert_eq!(server_of(r"C:\x"), None);
    }

    #[test]
    fn tiles_sorted_with_shares_used_before() {
        let shares = [("homenas".to_string(), "Backup".to_string())];
        let tiles = device_tiles(&FakePlatform, &shares);
        let roots: Vec<&str> = tiles.iter().map(|t| t.root.as_str()).collect();
        assert_eq!(roots, ["C:\\", "E:\\", "Z:\\", "\\\\homenas\\Backup"]);
        let last = tiles.last().unwrap();
        assert_eq!(last.device.name, "HOMENAS");
        assert!(last.used_before && last.space.is_none());
        assert!(!tiles[0].used_before);
    }
}
