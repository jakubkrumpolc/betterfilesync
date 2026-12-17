//! The side-effecting seam: every file operation the executor performs goes
//! through [`Fs`], so tests can swap in fault-injecting fakes.

use crate::model::{Kind, Meta};
use crate::paths::long_path;
use crate::platform;
use crate::scan::meta_of;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

const CHUNK: usize = 4 * 1024 * 1024;

/// What went wrong with one file, in terms the user can act on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum ProblemKind {
    SourceChanged,
    InUse,
    AccessDenied,
    VerifyFailed,
    NotEmpty,
    InTheWay,
    DiskFull,
    Other,
}

pub trait Fs: Send + Sync {
    /// `None` when missing. Links are not followed.
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>>;
    /// Creates `tmp` (it must not exist) and copies `src` into it in 4 MiB
    /// chunks. `on_bytes(chunk_len)` returning false stops with `Interrupted`.
    /// Then sets the modification time from `src` and syncs to disk.
    /// `Interrupted` means only that stop: interrupted reads and writes are retried.
    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<()>;
    /// Never replaces an existing `to` (`AlreadyExists`).
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    /// `DirectoryNotEmpty` when the folder has contents.
    fn remove_empty_dir(&self, p: &Path) -> io::Result<()>;
    /// Used only for the engine's own temporary files.
    fn remove_file(&self, p: &Path) -> io::Result<()>;
    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()>;
    fn reachable(&self, root: &Path) -> bool;
}

#[derive(Debug, Clone, Copy, Default)]
pub struct RealFs;

impl Fs for RealFs {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        match std::fs::symlink_metadata(long_path(p)) {
            Ok(md) => {
                let kind = if md.is_dir() { Kind::Dir } else { Kind::File };
                Ok(Some((kind, meta_of(&md, kind))))
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<()> {
        let mut input = File::open(long_path(src))?;
        let modified = input.metadata()?.modified()?;
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .open(long_path(tmp))?;
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = match input.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            };
            // write_all retries `Interrupted` itself.
            out.write_all(&buf[..n])?;
            if !on_bytes(n as u64) {
                return Err(io::Error::new(io::ErrorKind::Interrupted, "copy stopped"));
            }
        }
        out.set_modified(modified)?;
        out.sync_all()
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        platform::rename_no_replace(&long_path(from), &long_path(to))
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        std::fs::create_dir_all(long_path(p))
    }

    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        std::fs::remove_dir(long_path(p))
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        std::fs::remove_file(long_path(p))
    }

    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
        platform::set_attributes(&long_path(p), readonly, hidden)
    }

    fn reachable(&self, root: &Path) -> bool {
        std::fs::metadata(root).map(|m| m.is_dir()).unwrap_or(false)
    }
}

/// A fresh temporary file name: `.~fs` + 8 hex digits + `.filesync-tmp`.
pub fn tmp_name() -> String {
    format!(".~fs{:08x}.filesync-tmp", fastrand::u32(..))
}
