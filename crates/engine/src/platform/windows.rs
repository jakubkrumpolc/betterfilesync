//! Windows implementation of the platform API.

use std::os::windows::fs::MetadataExt;

mod health;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

/// The right to delete or rename a file.
const DELETE: u32 = 0x1_0000;

pub fn is_hidden(md: &std::fs::Metadata) -> bool {
    md.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

use super::parse_unc;
use crate::fs::ProblemKind;
use crate::model::Meta;
use std::fs::OpenOptions;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::OnceLock;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_FLAG_DELETE_ON_CLOSE,
    FILE_FLAG_NO_BUFFERING, FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
    MOVE_FILE_FLAGS, MoveFileExW, SetFileAttributesW,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::core::{PCWSTR, s, w};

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

/// Renames `from` over the file at `to`: at no moment is there no file at
/// `to`, or a part of one.
pub fn rename_over(from: &Path, to: &Path) -> io::Result<()> {
    std::fs::rename(from, to).map_err(|e| {
        // Windows says "access denied" for a file that a program has open
        // too. Asking for the right to delete it tells the two apart.
        if e.kind() != io::ErrorKind::PermissionDenied {
            return e;
        }
        let asked = OpenOptions::new().access_mode(DELETE).open(to);
        match asked {
            Err(why) if why.raw_os_error() == Some(ERROR_SHARING_VIOLATION) => why,
            _ => e,
        }
    })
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

pub fn open_uncached_to_write(path: &Path) -> io::Result<std::fs::File> {
    OpenOptions::new()
        .write(true)
        .custom_flags(FILE_FLAG_NO_BUFFERING.0)
        .open(path)
}

pub fn create_doomed(path: &Path) -> io::Result<std::fs::File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0)
        .open(path)
}

/// `FILE_STAT_BASIC_INFORMATION`, which the `windows` crate doesn't have yet.
#[repr(C)]
#[derive(Default)]
struct StatByName {
    file_id: i64,
    creation_time: i64,
    last_access_time: i64,
    last_write_time: i64,
    change_time: i64,
    allocation_size: i64,
    end_of_file: i64,
    attributes: u32,
    reparse_tag: u32,
    links: u32,
    device_type: u32,
    device_characteristics: u32,
    reserved: u32,
    volume_serial: i64,
    file_id_128: [u8; 16],
}

/// `FileStatBasicByNameInfo`, which fills in a [`StatByName`].
const STAT_BASIC_BY_NAME: i32 = 3;

/// `GetFileInformationByName`: asks about a file without opening it, which
/// takes a third of the time. Windows 11 24H2 and later have it.
type ByName =
    unsafe extern "system" fn(PCWSTR, i32, *mut std::ffi::c_void, u32) -> windows::core::BOOL;

fn by_name() -> Option<ByName> {
    static FOUND: OnceLock<Option<ByName>> = OnceLock::new();
    *FOUND.get_or_init(|| unsafe {
        let library = w!("api-ms-win-core-file-l2-1-4.dll");
        let library = LoadLibraryExW(library, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let found = GetProcAddress(library, s!("GetFileInformationByName"))?;
        Some(std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            ByName,
        >(found))
    })
}

/// `None` when Windows can't tell without opening the file.
pub fn file_meta(path: &Path) -> Option<Meta> {
    let ask = by_name()?;
    let name = wide(path);
    let mut out = StatByName::default();
    let len = std::mem::size_of_val(&out) as u32;
    unsafe {
        ask(
            PCWSTR(name.as_ptr()),
            STAT_BASIC_BY_NAME,
            &mut out as *mut _ as *mut _,
            len,
        )
    }
    .ok()
    .ok()?;
    let attributes = out.attributes;
    // Times count from 1601 in steps of 100 ns.
    let mtime_ns = (i128::from(out.last_write_time) - 116_444_736_000_000_000) * 100;
    Some(Meta {
        size: u64::try_from(out.end_of_file).ok()?,
        mtime_ns: mtime_ns.clamp(i64::MIN.into(), i64::MAX.into()) as i64,
        readonly: attributes & FILE_ATTRIBUTE_READONLY.0 != 0,
        hidden: attributes & FILE_ATTRIBUTE_HIDDEN != 0,
    })
}

pub fn is_network(path: &Path) -> bool {
    let text = path.to_string_lossy();
    if text.starts_with(r"\\?\UNC\") || (text.starts_with(r"\\") && !text.starts_with(r"\\?\")) {
        return true;
    }
    volume_root(path).is_ok_and(|root| drive_type(&root) == DRIVE_REMOTE)
}

pub fn listing_can_be_stale(root: &Path) -> bool {
    if !is_network(root) {
        return true;
    }
    let flags = || {
        let volume = wide(&volume_root(root).ok()?);
        let mut flags = 0u32;
        unsafe {
            GetVolumeInformationW(
                PCWSTR(volume.as_ptr()),
                None,
                None,
                None,
                Some(&mut flags),
                None,
            )
        }
        .ok()?;
        Some(flags)
    };
    flags().is_none_or(|f| f & FILE_SUPPORTS_HARD_LINKS != 0)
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

use super::{
    AwakeGuard, Device, DeviceInfo, DeviceKind, DriveHealth, EjectError, FolderRef, Location,
    Platform, Space,
};
use crate::paths::long_path;
use std::path::PathBuf;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_DEVCAP_REMOVABLE, CM_DRP_CAPABILITIES, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_Get_DevNode_Registry_PropertyW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_PropertyW, CM_Get_Parent,
    CM_LOCATE_DEVNODE_NORMAL, CM_Locate_DevNodeW, CM_Request_Device_EjectW, CONFIGRET,
    CR_REMOVE_VETOED, CR_SUCCESS, PNP_VETO_TYPE,
};
use windows::Win32::Devices::Properties::{DEVPKEY_Device_InstanceId, DEVPROPTYPE};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::NetworkManagement::WNet::WNetGetConnectionW;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    GetVolumePathNameW, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
    PropertyStandardQuery, STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER,
    STORAGE_PROPERTY_QUERY, StorageDeviceProperty,
};
use windows::Win32::System::Power::{
    PowerClearRequest, PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired,
    PowerSetRequest,
};
use windows::Win32::System::Threading::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, REASON_CONTEXT, REASON_CONTEXT_0,
};
use windows::core::PWSTR;

const FILE_SUPPORTS_HARD_LINKS: u32 = 0x0040_0000;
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
            let _ = PowerClearRequest(self.0, PowerRequestDisplayRequired);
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

/// Opens a drive or volume by its device name with no access rights: enough
/// to ask what it is, and no program is in its way.
fn open_device(name: &str) -> Option<OwnedHandle> {
    let name = wide_str(name);
    unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .ok()
    .map(OwnedHandle)
}

/// Which physical disk a volume or disk device is, by its kind and number.
fn disk_number(device: &OwnedHandle) -> Option<(u32, u32)> {
    let mut out = STORAGE_DEVICE_NUMBER::default();
    let mut returned = 0u32;
    unsafe {
        DeviceIoControl(
            device.0,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(&mut out as *mut _ as *mut _),
            std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut returned),
            None,
        )
    }
    .ok()?;
    Some((out.DeviceType, out.DeviceNumber))
}

fn cm(ret: CONFIGRET) -> Option<()> {
    (ret == CR_SUCCESS).then_some(())
}

/// The device names of every disk that is connected.
fn disk_devices() -> Option<Vec<String>> {
    let mut len = 0u32;
    cm(unsafe {
        CM_Get_Device_Interface_List_SizeW(
            &mut len,
            &GUID_DEVINTERFACE_DISK,
            PCWSTR::null(),
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    })?;
    // Room for a disk that is plugged in meanwhile.
    let mut buf = vec![0u16; len as usize + 1024];
    cm(unsafe {
        CM_Get_Device_Interface_ListW(
            &GUID_DEVINTERFACE_DISK,
            PCWSTR::null(),
            &mut buf,
            CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
        )
    })?;
    Some(
        buf.split(|&c| c == 0)
            .filter(|s| !s.is_empty())
            .map(String::from_utf16_lossy)
            .collect(),
    )
}

/// The node in the device tree of the disk that the volume `letter` is on.
fn disk_node(letter: char) -> Option<u32> {
    let wanted = disk_number(&open_device(&format!(r"\\.\{letter}:"))?)?;
    let device = disk_devices()?
        .into_iter()
        .find(|name| open_device(name).and_then(|device| disk_number(&device)) == Some(wanted))?;
    let name = wide_str(&device);
    let mut id = [0u16; 512];
    let mut bytes = std::mem::size_of_val(&id) as u32;
    let mut kind = DEVPROPTYPE::default();
    cm(unsafe {
        CM_Get_Device_Interface_PropertyW(
            PCWSTR(name.as_ptr()),
            &DEVPKEY_Device_InstanceId,
            &mut kind,
            Some(id.as_mut_ptr() as *mut u8),
            &mut bytes,
            0,
        )
    })?;
    let mut node = 0u32;
    cm(unsafe { CM_Locate_DevNodeW(&mut node, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) })?;
    Some(node)
}

/// What is unplugged with the disk `node`: the device it belongs to, if that
/// is one that can be.
fn removable_parent(node: u32) -> Option<u32> {
    let mut parent = 0u32;
    cm(unsafe { CM_Get_Parent(&mut parent, node, 0) })?;
    let mut capabilities = 0u32;
    let mut len = std::mem::size_of::<u32>() as u32;
    cm(unsafe {
        CM_Get_DevNode_Registry_PropertyW(
            parent,
            CM_DRP_CAPABILITIES,
            None,
            Some(&mut capabilities as *mut _ as *mut _),
            &mut len,
            0,
        )
    })?;
    (capabilities & CM_DEVCAP_REMOVABLE.0 != 0).then_some(parent)
}

/// The drive letter to eject for a folder at `path`. Never one of a drive
/// that is part of this computer, whatever the caller thinks it is.
fn ejectable(path: &Path) -> Result<char, EjectError> {
    let root = volume_root(path).map_err(|e| EjectError::Other(e.to_string()))?;
    drive_letter(&root)
        .filter(|&letter| !is_system_root(&root) && is_usb(letter))
        .ok_or(EjectError::NotRemovable)
}

/// How often Windows is asked: a virus scanner may still look at what was
/// just copied.
const EJECT_TRIES: u32 = 4;
const EJECT_WAIT: std::time::Duration = std::time::Duration::from_millis(500);

/// True when the drive sits on the USB bus.
fn is_usb(letter: char) -> bool {
    let Some(handle) = open_device(&format!(r"\\.\{letter}:")) else {
        return false;
    };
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

    fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard> {
        let mut reason = wide_str("FastFileSync is syncing folders");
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
        if screen {
            // Keeping the computer awake matters more than the screen.
            let _ = unsafe { PowerSetRequest(request.0, PowerRequestDisplayRequired) };
        }
        Ok(AwakeGuard {
            _request: Box::new(request),
        })
    }

    fn health(&self, root: &Path) -> Option<DriveHealth> {
        health::of_volume(drive_letter(root)?)
    }

    fn eject(&self, path: &Path) -> Result<(), EjectError> {
        let letter = ejectable(path)?;
        let device = disk_node(letter)
            .and_then(removable_parent)
            .ok_or(EjectError::NotRemovable)?;
        // A folder dialog leaves the last folder as this program's current
        // one, which would keep the drive in use.
        if let Some(home) = std::env::var_os("SystemRoot") {
            let _ = std::env::set_current_dir(home);
        }
        for attempt in 1.. {
            // With somewhere to put the reason, Windows shows no message.
            let mut veto = PNP_VETO_TYPE::default();
            let mut by = [0u16; 260];
            let ret =
                unsafe { CM_Request_Device_EjectW(device, Some(&mut veto), Some(&mut by), 0) };
            if ret == CR_SUCCESS && veto == PNP_VETO_TYPE::default() {
                return Ok(());
            }
            let in_use = ret == CR_SUCCESS || ret == CR_REMOVE_VETOED;
            if !in_use {
                return Err(EjectError::Other(format!("Windows error {}", ret.0)));
            }
            if attempt == EJECT_TRIES {
                break;
            }
            std::thread::sleep(EJECT_WAIT);
        }
        Err(EjectError::InUse)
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

    /// Never calls `eject`: whatever else goes wrong, this PC's own drive
    /// must not get that far.
    #[test]
    fn this_pcs_drive_is_found_but_never_ejectable() {
        let windows = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        assert_eq!(ejectable(&windows), Err(EjectError::NotRemovable));
        let letter = drive_letter(&windows).unwrap();
        assert!(disk_node(letter).is_some(), "{:?}", disk_devices());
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
