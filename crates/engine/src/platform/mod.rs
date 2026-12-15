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
