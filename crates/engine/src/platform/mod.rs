//! Platform API. The only place with OS-specific code.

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
