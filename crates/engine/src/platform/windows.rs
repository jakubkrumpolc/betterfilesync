//! Windows implementation of the platform API.

use std::os::windows::fs::MetadataExt;

const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;

pub fn is_hidden(md: &std::fs::Metadata) -> bool {
    md.file_attributes() & FILE_ATTRIBUTE_HIDDEN != 0
}

use crate::fs::ProblemKind;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_FLAGS_AND_ATTRIBUTES, GetFileAttributesW,
    INVALID_FILE_ATTRIBUTES, MOVE_FILE_FLAGS, MoveFileExW, SetFileAttributesW,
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
