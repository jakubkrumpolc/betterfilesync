//! Windows implementation of the platform API.

use std::os::windows::fs::MetadataExt;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

pub fn is_hidden(md: &std::fs::Metadata) -> bool {
    md.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

use super::parse_unc;
use crate::fs::ProblemKind;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_FLAG_NO_BUFFERING,
    FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, INVALID_FILE_ATTRIBUTES, MOVE_FILE_FLAGS,
    MoveFileExW, SetFileAttributesW,
};
use windows::core::PCWSTR;

fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain(Some(0)).collect()
}

/// A `windows` error carries an HRESULT; for Win32 failures the low 16 bits are the OS code.
fn to_io(e: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error(e.code().0 & 0xFFFF)
}

/// `MoveFileExW` with no flags: fails with `AlreadyExists` instead of replacing.
pub fn rename_no_replace(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide(from), wide(to));
    unsafe {
        MoveFileExW(
            PCWSTR(from.as_ptr()),
            PCWSTR(to.as_ptr()),
            MOVE_FILE_FLAGS(0),
        )
    }
    .map_err(to_io)
}

/// Sets the read-only and hidden attributes, leaving all others as they are.
pub fn set_attributes(path: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
    let w = wide(path);
    let cur = unsafe { GetFileAttributesW(PCWSTR(w.as_ptr())) };
    if cur == INVALID_FILE_ATTRIBUTES {
        return Err(io::Error::last_os_error());
    }
    let mut attrs = cur & !(FILE_ATTRIBUTE_READONLY.0 | FILE_ATTRIBUTE_HIDDEN);
    if readonly {
        attrs |= FILE_ATTRIBUTE_READONLY.0;
    }
    if hidden {
        attrs |= FILE_ATTRIBUTE_HIDDEN;
    }
    if attrs == 0 {
        attrs = FILE_ATTRIBUTE_NORMAL.0;
    }
    unsafe { SetFileAttributesW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(attrs)) }
        .map_err(to_io)
}

/// Reads bypass the system's cache.
pub fn open_uncached(path: &Path) -> io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::File::options()
        .read(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING.0)
        .open(path)
}

const ERROR_SHARING_VIOLATION: i32 = 32;
const ERROR_LOCK_VIOLATION: i32 = 33;

pub fn classify(e: &io::Error) -> ProblemKind {
    if matches!(
        e.raw_os_error(),
        Some(ERROR_SHARING_VIOLATION | ERROR_LOCK_VIOLATION)
    ) {
        return ProblemKind::InUse;
    }
    match e.kind() {
        io::ErrorKind::PermissionDenied => ProblemKind::AccessDenied,
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => ProblemKind::DiskFull,
        io::ErrorKind::DirectoryNotEmpty => ProblemKind::NotEmpty,
        _ => ProblemKind::Other,
    }
}

// ---- Device identity, space, devices, keep-awake ----

use super::{AwakeGuard, Device, DeviceInfo, DeviceKind, FolderRef, Location, Platform, Space};
use crate::paths::long_path;
use std::path::PathBuf;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    GetVolumePathNameW, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR,
    STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
};
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestSystemRequired, PowerSetRequest,
};
use windows::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};
use windows::core::PWSTR;

const DRIVE_UNKNOWN: u32 = 0;
const DRIVE_NO_ROOT_DIR: u32 = 1;
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_REMOTE: u32 = 4;
const DRIVE_CDROM: u32 = 5;
const BUS_TYPE_USB: i32 = 7;

pub struct WindowsPlatform;

/// Closes the handle when dropped.
struct OwnedHandle(HANDLE);

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// A power request that is cleared and closed on drop. The handle is only a
/// kernel object id, so moving it between threads is fine.
struct PowerRequest(HANDLE);

unsafe impl Send for PowerRequest {}

impl Drop for PowerRequest {
    fn drop(&mut self) {
        unsafe {
            let _ = PowerClearRequest(self.0, PowerRequestSystemRequired);
            let _ = CloseHandle(self.0);
        }
    }
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

/// The volume's mount point, e.g. `C:\`, for any path on it.
fn volume_root(path: &Path) -> io::Result<PathBuf> {
    let w = wide(path);
    let mut buf = vec![0u16; 1024];
    unsafe { GetVolumePathNameW(PCWSTR(w.as_ptr()), &mut buf) }.map_err(to_io)?;
    Ok(PathBuf::from(from_wide(&buf)))
}

struct VolumeInfo {
    serial: u32,
    label: String,
}

/// Reads the serial number and label. Touches the volume, so never call it for a network drive
/// from `devices`.
fn volume_info(root: &Path) -> io::Result<VolumeInfo> {
    let mut w = wide(root);
    if w.len() >= 2 && w[w.len() - 2] != u16::from(b'\\') {
        w.insert(w.len() - 1, u16::from(b'\\'));
    }
    let mut label = [0u16; 261];
    let mut serial = 0u32;
    unsafe {
        GetVolumeInformationW(
            PCWSTR(w.as_ptr()),
            Some(&mut label),
            Some(&mut serial),
            None,
            None,
            None,
        )
    }
    .map_err(to_io)?;
    Ok(VolumeInfo {
        serial,
        label: from_wide(&label),
    })
}

fn drive_type(root: &Path) -> u32 {
    let w = wide(root);
    unsafe { GetDriveTypeW(PCWSTR(w.as_ptr())) }
}

/// True when the drive sits on the USB bus. Opens `\\.\X:` with no access rights.
fn is_usb(letter: char) -> bool {
    let name = wide_str(&format!(r"\\.\{letter}:"));
    let handle = unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    };
    let Ok(handle) = handle else { return false };
    let handle = OwnedHandle(handle);
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // u64 elements keep the buffer aligned for the descriptor.
    let mut out = [0u64; 128];
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as *const _),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(out.as_mut_ptr() as *mut _),
            std::mem::size_of_val(&out) as u32,
            Some(&mut returned),
            None,
        )
    };
    if ok.is_err() || (returned as usize) < std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() {
        return false;
    }
    let desc = unsafe { &*(out.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR) };
    desc.BusType.0 == BUS_TYPE_USB
}

fn drive_letter(root: &Path) -> Option<char> {
    let s = root.to_string_lossy();
    let mut chars = s.chars();
    let c = chars.next()?;
    (chars.next() == Some(':') && c.is_ascii_alphabetic()).then(|| c.to_ascii_uppercase())
}

fn is_system_root(root: &Path) -> bool {
    let Some(sys) = std::env::var_os("SystemRoot") else {
        return false;
    };
    volume_root(Path::new(&sys))
        .map(|r| {
            r.to_string_lossy()
                .eq_ignore_ascii_case(&root.to_string_lossy())
        })
        .unwrap_or(false)
}

fn local_device_info(root: &Path, label: &str) -> DeviceInfo {
    let letter = drive_letter(root);
    let kind = match drive_type(root) {
        DRIVE_REMOVABLE => DeviceKind::External,
        _ if letter.is_some_and(is_usb) => DeviceKind::External,
        _ => DeviceKind::Internal,
    };
    let name = if is_system_root(root) {
        "This PC".to_string()
    } else if !label.is_empty() {
        label.to_string()
    } else if let Some(l) = letter {
        format!("Local Disk ({l}:)")
    } else {
        "Local Disk".to_string()
    };
    DeviceInfo { kind, name }
}

/// The `\\server\share` a mapped drive letter points at. Reads local connection data only.
fn mapped_unc(letter: char) -> Option<String> {
    let local = wide_str(&format!("{letter}:"));
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let err = unsafe {
        WNetGetConnectionW(
            PCWSTR(local.as_ptr()),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    };
    (err.0 == 0).then(|| from_wide(&buf))
}

fn network_info(server: &str) -> DeviceInfo {
    DeviceInfo {
        kind: DeviceKind::Network,
        name: server.to_uppercase(),
    }
}

/// Name of a mapped drive. An unknown server (the connection is down) gets a generic name.
fn mapped_drive_name(server: &str, letter: char) -> String {
    if server.is_empty() {
        format!("Network drive ({letter}:)")
    } else {
        network_info(server).name
    }
}

/// The bit mask of drive letters in use (bit 0 is A:). Local data only.
pub(super) fn drive_mask() -> u32 {
    unsafe { GetLogicalDrives() }
}

fn space_of(path: &Path) -> io::Result<Space> {
    let w = wide(path);
    let (mut free, mut total) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(PCWSTR(w.as_ptr()), Some(&mut free), Some(&mut total), None) }
        .map_err(to_io)?;
    Ok(Space { free, total })
}

/// `plain`'s path below its volume's `root`, with `/` between names. A path
/// the root doesn't contain is an error, which `resolve` reports as
/// unreachable: an empty `rel` would stand for the whole volume.
fn rel_under(plain: &Path, root: &Path) -> io::Result<String> {
    let rel = plain.strip_prefix(root).map_err(|_| {
        io::Error::other(format!(
            "{} is not on the volume at {}",
            plain.display(),
            root.display()
        ))
    })?;
    Ok(rel.to_string_lossy().replace('\\', "/"))
}

/// Removes `\\?\` and turns `\\?\UNC\` back into `\\`.
fn strip_verbatim(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(r) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{r}"))
    } else if let Some(r) = s.strip_prefix(r"\\?\") {
        PathBuf::from(r)
    } else {
        p.to_path_buf()
    }
}

impl Platform for WindowsPlatform {
    fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
        let abs = std::path::absolute(path)?;
        // The canonical form has the on-disk spelling, and shows a mapped drive as UNC.
        let canon = std::fs::canonicalize(long_path(&abs))?;
        if !std::fs::metadata(&canon)?.is_dir() {
            return Err(io::Error::new(io::ErrorKind::NotADirectory, "not a folder"));
        }
        let plain = strip_verbatim(&canon);
        if let Some((server, share, rel)) = parse_unc(&plain) {
            return Ok(FolderRef {
                path: plain,
                device: network_info(&server),
                location: Location::Network { server, share, rel },
            });
        }
        let root = volume_root(&plain)?;
        let info = volume_info(&root)?;
        let rel = rel_under(&plain, &root)?;
        Ok(FolderRef {
            path: abs,
            device: local_device_info(&root, &info.label),
            location: Location::Volume {
                serial: info.serial,
                rel,
            },
        })
    }

    fn locate(&self, loc: &Location) -> Option<PathBuf> {
        match loc {
            Location::Network { server, share, rel } => {
                let mut p = PathBuf::from(format!(r"\\{server}\{share}"));
                p.extend(rel.split('/').filter(|s| !s.is_empty()));
                Some(p)
            }
            Location::Volume { serial, rel } => {
                let mask = unsafe { GetLogicalDrives() };
                for i in 0..26u8 {
                    if mask & (1 << i) == 0 {
                        continue;
                    }
                    let root = PathBuf::from(format!("{}:\\", (b'A' + i) as char));
                    // Network drives are never touched here.
                    if matches!(
                        drive_type(&root),
                        DRIVE_UNKNOWN | DRIVE_NO_ROOT_DIR | DRIVE_REMOTE | DRIVE_CDROM
                    ) {
                        continue;
                    }
                    if volume_info(&root).is_ok_and(|v| v.serial == *serial) {
                        let mut p = root;
                        p.extend(rel.split('/').filter(|s| !s.is_empty()));
                        return Some(p);
                    }
                }
                None
            }
        }
    }

    fn space(&self, path: &Path) -> io::Result<Space> {
        space_of(&long_path(path))
    }

    fn devices(&self) -> Vec<Device> {
        let mask = unsafe { GetLogicalDrives() };
        let mut out = Vec::new();
        for i in 0..26u8 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let letter = (b'A' + i) as char;
            let root = PathBuf::from(format!("{letter}:\\"));
            match drive_type(&root) {
                DRIVE_UNKNOWN | DRIVE_NO_ROOT_DIR | DRIVE_CDROM => {}
                DRIVE_REMOTE => {
                    // Name from local connection data only: a share is never contacted here.
                    let server = mapped_unc(letter)
                        .and_then(|u| parse_unc(Path::new(&u)).map(|(s, _, _)| s))
                        .unwrap_or_default();
                    out.push(Device {
                        info: DeviceInfo {
                            kind: DeviceKind::Network,
                            name: mapped_drive_name(&server, letter),
                        },
                        root,
                        space: None,
                    });
                }
                _ => {
                    // An empty card reader has no volume; leave it out.
                    let Ok(info) = volume_info(&root) else {
                        continue;
                    };
                    out.push(Device {
                        info: local_device_info(&root, &info.label),
                        space: space_of(&root).ok(),
                        root,
                    });
                }
            }
        }
        out
    }

    fn keep_awake(&self) -> io::Result<AwakeGuard> {
        let mut reason = wide_str("FileSync is syncing folders");
        let ctx = REASON_CONTEXT {
            Version: 0, // POWER_REQUEST_CONTEXT_VERSION
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: PWSTR(reason.as_mut_ptr()),
            },
        };
        let handle = unsafe { PowerCreateRequest(&ctx) }.map_err(to_io)?;
        let request = PowerRequest(handle);
        unsafe { PowerSetRequest(request.0, PowerRequestSystemRequired) }.map_err(to_io)?;
        Ok(AwakeGuard {
            _request: Box::new(request),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapped_drive_names() {
        assert_eq!(mapped_drive_name("homenas", 'Z'), "HOMENAS");
        assert_eq!(mapped_drive_name("", 'Z'), "Network drive (Z:)");
    }

    #[test]
    fn a_folder_outside_its_volume_root_is_an_error() {
        // Task 12 minor (2): an empty `rel` would stand for the whole volume.
        let rel = |p: &str, root: &str| rel_under(Path::new(p), Path::new(root));
        assert_eq!(rel(r"C:\Users\x\Photos", r"C:\").unwrap(), "Users/x/Photos");
        assert_eq!(rel(r"C:\", r"C:\").unwrap(), "");
        assert_eq!(
            rel(r"C:\mnt\disk\Photos", r"C:\mnt\disk\").unwrap(),
            "Photos"
        );
        assert!(rel(r"D:\Photos", r"C:\").is_err());
        assert!(rel(r"C:\mnt\other\Photos", r"C:\mnt\disk\").is_err());
        assert!(rel(r"Volume{0b1c}\Photos", r"C:\mnt\disk\").is_err());
    }
}
