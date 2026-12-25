//! Platform API. The only place with OS-specific code.

use crate::model::{Kind, Meta};
use crate::paths::{RelPath, fold, long_path};
use crate::scan::meta_of;
use serde::{Deserialize, Serialize};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::Duration;

#[cfg(windows)]
mod windows;

/// True when the file or folder has the hidden attribute.
#[cfg(windows)]
pub fn is_hidden(md: &std::fs::Metadata) -> bool {
    windows::is_hidden(md)
}

/// Hidden files are a Windows attribute; elsewhere nothing counts as hidden.
#[cfg(not(windows))]
pub fn is_hidden(_md: &std::fs::Metadata) -> bool {
    false
}

/// Whether `path` is on a network share. Looks at the path and local data only.
#[cfg(windows)]
pub fn is_network(path: &Path) -> bool {
    windows::is_network(path)
}

#[cfg(not(windows))]
pub fn is_network(_path: &Path) -> bool {
    false
}

/// Whether the sizes and times in a folder's listing can be out of date, so
/// that each file must be asked ([`file_meta`]). NTFS updates only the name a
/// file is changed through, so a file with a second name keeps its old size
/// in that name's folder, and a Windows PC that shares its drive passes that
/// on. So only a share without hard links is trusted: there each question
/// takes a while. On a local drive it takes next to nothing.
#[cfg(windows)]
pub fn listing_can_be_stale(root: &Path) -> bool {
    windows::listing_can_be_stale(root)
}

/// Elsewhere a listing has no sizes; the standard library asks each file.
#[cfg(not(windows))]
pub fn listing_can_be_stale(_root: &Path) -> bool {
    false
}

/// The file's own size, time and attributes. Links are not followed.
pub fn file_meta(path: &Path) -> io::Result<Meta> {
    #[cfg(windows)]
    if let Some(meta) = windows::file_meta(path) {
        return Ok(meta);
    }
    std::fs::symlink_metadata(path).map(|md| meta_of(&md, Kind::File))
}

/// The drive letters in use as a bit mask (bit 0 is A:). Never touches a network share.
#[cfg(windows)]
pub fn drive_mask() -> u32 {
    windows::drive_mask()
}

#[cfg(not(windows))]
pub fn drive_mask() -> u32 {
    0
}

/// Renames `from` to `to`, failing with `AlreadyExists` rather than replacing.
#[cfg(windows)]
pub fn rename_no_replace(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    windows::rename_no_replace(from, to)
}

#[cfg(not(windows))]
pub fn rename_no_replace(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

/// Renames `from` over the file at `to`.
#[cfg(windows)]
pub fn rename_over(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    windows::rename_over(from, to)
}

#[cfg(not(windows))]
pub fn rename_over(from: &std::path::Path, to: &std::path::Path) -> std::io::Result<()> {
    std::fs::rename(from, to)
}

/// Sets the read-only and hidden attributes.
#[cfg(windows)]
pub fn set_attributes(path: &std::path::Path, readonly: bool, hidden: bool) -> std::io::Result<()> {
    windows::set_attributes(path, readonly, hidden)
}

/// Elsewhere only read-only is supported; hidden is not an attribute.
#[cfg(not(windows))]
pub fn set_attributes(
    path: &std::path::Path,
    readonly: bool,
    _hidden: bool,
) -> std::io::Result<()> {
    let mut perm = std::fs::metadata(path)?.permissions();
    perm.set_readonly(readonly);
    std::fs::set_permissions(path, perm)
}

/// Opens a file to read what is on the drive itself, past the system's
/// cache. Reads must be of whole sectors into an aligned buffer.
#[cfg(windows)]
pub fn open_uncached(path: &Path) -> io::Result<std::fs::File> {
    windows::open_uncached(path)
}

/// Elsewhere it reads through the cache for now.
#[cfg(not(windows))]
pub fn open_uncached(path: &Path) -> io::Result<std::fs::File> {
    std::fs::File::open(path)
}

/// Opens an existing file to write past the system's cache, in whole sectors
/// from an aligned buffer.
#[cfg(windows)]
pub(crate) fn open_uncached_to_write(path: &Path) -> io::Result<std::fs::File> {
    windows::open_uncached_to_write(path)
}

#[cfg(not(windows))]
pub(crate) fn open_uncached_to_write(path: &Path) -> io::Result<std::fs::File> {
    std::fs::File::options().write(true).open(path)
}

/// Creates a file that goes away when it is closed, even in a crash.
#[cfg(windows)]
pub(crate) fn create_doomed(path: &Path) -> io::Result<std::fs::File> {
    windows::create_doomed(path)
}

/// Elsewhere the caller has to delete it.
#[cfg(not(windows))]
pub(crate) fn create_doomed(path: &Path) -> io::Result<std::fs::File> {
    std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(path)
}

/// Writes all of `bytes` at `at`.
pub(crate) fn write_at(f: &std::fs::File, bytes: &[u8], at: u64) -> io::Result<()> {
    #[cfg(windows)]
    let n = std::os::windows::fs::FileExt::seek_write(f, bytes, at)?;
    #[cfg(not(windows))]
    let n = std::os::unix::fs::FileExt::write_at(f, bytes, at)?;
    match n == bytes.len() {
        true => Ok(()),
        false => Err(io::ErrorKind::WriteZero.into()),
    }
}

/// Reads at `at` until `buf` is full or the file ends, at one go.
pub(crate) fn read_at(f: &std::fs::File, buf: &mut [u8], at: u64) -> io::Result<u64> {
    #[cfg(windows)]
    let n = std::os::windows::fs::FileExt::seek_read(f, buf, at)?;
    #[cfg(not(windows))]
    let n = std::os::unix::fs::FileExt::read_at(f, buf, at)?;
    Ok(n as u64)
}

/// Maps an I/O error to the problem kind shown to the user.
#[cfg(windows)]
pub fn classify(e: &std::io::Error) -> crate::fs::ProblemKind {
    windows::classify(e)
}

#[cfg(not(windows))]
pub fn classify(e: &std::io::Error) -> crate::fs::ProblemKind {
    use crate::fs::ProblemKind;
    use std::io::ErrorKind;
    match e.kind() {
        ErrorKind::PermissionDenied => ProblemKind::AccessDenied,
        ErrorKind::StorageFull | ErrorKind::QuotaExceeded => ProblemKind::DiskFull,
        ErrorKind::DirectoryNotEmpty => ProblemKind::NotEmpty,
        _ => ProblemKind::Other,
    }
}

/// How long the reachability probe waits so a NAS can wake its disks.
pub const WAKE_TIMEOUT: Duration = Duration::from_secs(60);

/// A folder's stable identity, independent of drive letters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Location {
    /// A folder on a local volume. `rel` is `/`-separated, no leading slash.
    Volume { serial: u32, rel: String },
    /// A folder on a network share.
    Network {
        server: String,
        share: String,
        rel: String,
    },
}

impl Location {
    /// Storage key: equal for folders that are the same place, whatever their spelling.
    pub fn id(&self) -> String {
        match self {
            Location::Volume { serial, rel } => {
                format!("vol:{serial:08X}/{}", RelPath::new(rel).key().as_str())
            }
            Location::Network { server, share, rel } => format!(
                "net:{}/{}/{}",
                fold(server),
                fold(share),
                RelPath::new(rel).key().as_str()
            ),
        }
    }

    /// What it is on: the volume, or the share. Equal for all folders there.
    pub fn drive(&self) -> String {
        match self {
            Location::Volume { serial, .. } => format!("vol:{serial:08X}"),
            Location::Network { server, share, .. } => {
                format!("net:{}/{}", fold(server), fold(share))
            }
        }
    }

    fn rel(&self) -> &str {
        match self {
            Location::Volume { rel, .. } | Location::Network { rel, .. } => rel,
        }
    }
}

/// True when both are on the same volume (or the same share) and one folder
/// is the other or lies inside it.
pub fn overlaps(a: &Location, b: &Location) -> bool {
    let same_place = match (a, b) {
        (Location::Volume { serial: x, .. }, Location::Volume { serial: y, .. }) => x == y,
        (
            Location::Network {
                server: s1,
                share: h1,
                ..
            },
            Location::Network {
                server: s2,
                share: h2,
                ..
            },
        ) => fold(s1) == fold(s2) && fold(h1) == fold(h2),
        _ => false,
    };
    if !same_place {
        return false;
    }
    let (ka, kb) = (RelPath::new(a.rel()).key(), RelPath::new(b.rel()).key());
    ka.is_within(&kb) || kb.is_within(&ka)
}

/// Splits `\\server\share\rest` or `\\?\UNC\server\share\rest` into
/// (server, share, `/`-separated rest).
pub fn parse_unc(p: &Path) -> Option<(String, String, String)> {
    let s = p.to_string_lossy().replace('/', "\\");
    let body = if let Some(r) = s.strip_prefix(r"\\?\UNC\") {
        r
    } else if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        return None;
    } else {
        s.strip_prefix(r"\\")?
    };
    let mut parts = body.split('\\').filter(|x| !x.is_empty());
    let server = parts.next()?;
    let share = parts.next()?;
    let rest: Vec<&str> = parts.collect();
    Some((server.into(), share.into(), rest.join("/")))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum DeviceKind {
    Internal,
    External,
    Network,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub kind: DeviceKind,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Space {
    pub free: u64,
    pub total: u64,
}

/// A drive the user can pick a folder on. Network drives are listed without
/// touching the network, so `space` is `None` for them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub info: DeviceInfo,
    pub root: PathBuf,
    pub space: Option<Space>,
}

/// A folder the user chose, resolved to its identity.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderRef {
    /// The usable path. A mapped drive becomes its `\\server\share\...` form.
    pub path: PathBuf,
    pub location: Location,
    pub device: DeviceInfo,
}

/// Keeps the computer awake while alive; releases the request on drop.
pub struct AwakeGuard {
    _request: Box<dyn Send>,
}

impl std::fmt::Debug for AwakeGuard {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AwakeGuard")
    }
}

pub trait Platform: Send + Sync {
    /// Identifies `path`. Fails with `NotFound` when the folder doesn't exist.
    fn resolve(&self, path: &Path) -> io::Result<FolderRef>;
    /// Finds where `loc` is now (drive letters change). Never touches the network.
    fn locate(&self, loc: &Location) -> Option<PathBuf>;
    fn space(&self, path: &Path) -> io::Result<Space>;
    /// Lists drives without touching any network share.
    fn devices(&self) -> Vec<Device>;
    /// Keeps the computer awake until the guard is dropped, and with `screen`
    /// its screen on.
    fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard>;
    /// Makes the external drive with the folder `path` safe to unplug. Every
    /// volume on that drive goes. Can take a few seconds.
    fn eject(&self, path: &Path) -> Result<(), EjectError>;
    /// How the drive at `root` (of a local volume) is doing. Only asks, and
    /// never for administrator rights. `None` when it can't be asked.
    fn health(&self, _root: &Path) -> Option<DriveHealth> {
        None
    }
}

/// From better to worse, but for `Unknown`, which says nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum HealthLevel {
    #[default]
    Unknown,
    Healthy,
    /// It works, but is near the end of the life it was made for.
    Wearing,
    /// It says itself that it can't be relied on.
    Failing,
}

/// What a drive tells about itself; `None` for what it doesn't.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DriveHealth {
    pub model: Option<String>,
    pub level: HealthLevel,
    pub celsius: Option<i32>,
    /// How much of its rated life is used; can go over 100.
    pub used_percent: Option<u32>,
    pub spare_percent: Option<u32>,
    pub bytes_written: Option<u64>,
    pub hours_on: Option<u64>,
    /// Data it couldn't read or write.
    pub media_errors: Option<u64>,
}

/// Why a drive can't be unplugged safely yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EjectError {
    /// A program still has something on it open.
    InUse,
    /// Not a drive that can be removed.
    NotRemovable,
    Other(String),
}

/// The platform implementation for this operating system.
pub fn current() -> Arc<dyn Platform> {
    #[cfg(windows)]
    {
        Arc::new(windows::WindowsPlatform)
    }
    #[cfg(not(windows))]
    {
        Arc::new(Unsupported)
    }
}

/// Placeholder until other platforms are implemented.
#[cfg(not(windows))]
struct Unsupported;

#[cfg(not(windows))]
impl Platform for Unsupported {
    fn resolve(&self, _path: &Path) -> io::Result<FolderRef> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn locate(&self, _loc: &Location) -> Option<PathBuf> {
        None
    }
    fn space(&self, _path: &Path) -> io::Result<Space> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn devices(&self) -> Vec<Device> {
        Vec::new()
    }
    fn keep_awake(&self, _screen: bool) -> io::Result<AwakeGuard> {
        Err(io::ErrorKind::Unsupported.into())
    }
    fn eject(&self, _path: &Path) -> Result<(), EjectError> {
        Err(EjectError::NotRemovable)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Reachability {
    Reachable,
    Unreachable { detail: String },
    TimedOut,
}

/// Lists the folder on a helper thread and waits up to `timeout`.
pub fn probe(path: &Path, timeout: Duration) -> Reachability {
    let p = long_path(path);
    probe_with(move || std::fs::read_dir(p).map(|_| ()), timeout)
}

/// Runs `check` on a detached helper thread and waits up to `timeout`. A check
/// that hangs past the timeout is left running; it cannot be cancelled.
pub fn probe_with(
    check: impl FnOnce() -> io::Result<()> + Send + 'static,
    timeout: Duration,
) -> Reachability {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(check());
    });
    match rx.recv_timeout(timeout) {
        Ok(Ok(())) => Reachability::Reachable,
        Ok(Err(e)) => Reachability::Unreachable {
            detail: e.to_string(),
        },
        Err(mpsc::RecvTimeoutError::Timeout) => Reachability::TimedOut,
        Err(mpsc::RecvTimeoutError::Disconnected) => Reachability::Unreachable {
            detail: "the check stopped unexpectedly".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::Duration;

    fn net(server: &str, share: &str, rel: &str) -> Location {
        Location::Network {
            server: server.into(),
            share: share.into(),
            rel: rel.into(),
        }
    }

    #[test]
    fn location_ids_ignore_case() {
        assert_eq!(
            net("HOMENAS", "Photos", "2024").id(),
            net("homenas", "photos", "2024").id()
        );
        assert_ne!(
            net("homenas", "photos", "2024").id(),
            net("homenas", "photos", "2025").id()
        );
    }

    #[test]
    fn volume_ids_use_uppercase_hex_serial() {
        let v = Location::Volume {
            serial: 0xAB12,
            rel: "Users/X".into(),
        };
        assert_eq!(v.id(), "vol:0000AB12/users/x");
    }

    #[test]
    fn overlap_detects_same_or_nested_folders() {
        // Review Focus 5
        assert!(overlaps(
            &net("HOMENAS", "photos", ""),
            &net("homenas", "Photos", "2024/jan")
        ));
        assert!(overlaps(&net("nas", "s", "a"), &net("nas", "s", "a")));
        assert!(!overlaps(
            &net("nas", "s", "Photos"),
            &net("nas", "s", "Photos2")
        ));
        assert!(!overlaps(&net("nas", "s", ""), &net("nas", "t", "")));
        let vol = |serial, rel: &str| Location::Volume {
            serial,
            rel: rel.into(),
        };
        assert!(overlaps(&vol(7, "Users/x"), &vol(7, "users/X/Docs")));
        assert!(!overlaps(&vol(7, "a"), &vol(8, "a")));
        assert!(!overlaps(&vol(7, "a"), &net("nas", "s", "a")));
    }

    #[test]
    fn parses_unc_paths() {
        assert_eq!(
            parse_unc(Path::new(r"\\HOMENAS\photos\2024\jan")),
            Some(("HOMENAS".into(), "photos".into(), "2024/jan".into()))
        );
        assert_eq!(
            parse_unc(Path::new(r"\\?\UNC\nas\s\x")),
            Some(("nas".into(), "s".into(), "x".into()))
        );
        assert_eq!(parse_unc(Path::new(r"C:\x")), None);
        assert_eq!(parse_unc(Path::new(r"\\?\C:\x")), None);
    }

    #[test]
    fn probe_times_out_while_a_nas_wakes() {
        let slow = probe_with(
            || {
                std::thread::sleep(Duration::from_millis(300));
                Ok(())
            },
            Duration::from_millis(50),
        );
        assert_eq!(slow, Reachability::TimedOut);
    }

    #[test]
    fn probe_with_reports_results() {
        assert_eq!(
            probe_with(|| Ok(()), Duration::from_secs(5)),
            Reachability::Reachable
        );
        let bad = probe_with(
            || Err(std::io::Error::other("gone")),
            Duration::from_secs(5),
        );
        assert_eq!(
            bad,
            Reachability::Unreachable {
                detail: "gone".into()
            }
        );
    }
}
