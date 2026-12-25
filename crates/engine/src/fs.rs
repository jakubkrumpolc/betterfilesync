//! The side-effecting seam: every file operation the executor performs goes
//! through [`Fs`], so tests can swap in fault-injecting fakes.

use crate::model::{Kind, Meta};
use crate::paths::long_path;
use crate::platform;
use crate::scan::meta_of;
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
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
    /// Whether `copy` holds the same bytes as `original`, as far as `extent`
    /// goes. `go_on` gets the bytes compared so far; returning false stops
    /// with `Interrupted`.
    fn same_bytes(
        &self,
        original: &Path,
        copy: &Path,
        extent: Extent,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool>;
}

/// How much of two files [`Fs::same_bytes`] compares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    /// Everything up to [`SAMPLED_FROM`] bytes, else [`SAMPLE`] bytes at the
    /// start, in the middle and at the end.
    Samples,
    /// Every byte. The copy is read from its drive, not from the system's
    /// cache, so what was really written is what is compared.
    Everything,
}

/// Files larger than this are only sampled by [`Extent::Samples`].
pub const SAMPLED_FROM: u64 = 1024 * 1024;
/// The length of each sample.
pub const SAMPLE: u64 = 256 * 1024;
/// How much is compared at a time: a multiple of any drive's sector size.
const COMPARE_CHUNK: usize = 1024 * 1024;

/// Drives read whole sectors; none are larger than this.
const SECTOR: usize = 4096;

/// A buffer an uncached read can use: it starts at a multiple of [`SECTOR`].
struct SectorBuf {
    bytes: Vec<u8>,
    start: usize,
}

impl SectorBuf {
    fn new(len: usize) -> SectorBuf {
        let bytes = vec![0u8; len + SECTOR];
        let start = bytes.as_ptr().align_offset(SECTOR);
        SectorBuf { bytes, start }
    }

    fn as_mut(&mut self) -> &mut [u8] {
        let end = self.start + self.bytes.len() - SECTOR;
        &mut self.bytes[self.start..end]
    }
}

/// Reads until `buf` is full or the file ends. Returns how much it read. A
/// read that ends inside a sector is the end of the file: an uncached read
/// can't go on from there.
fn read_full(f: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut at = 0;
    while at < buf.len() && at % SECTOR == 0 {
        match f.read(&mut buf[at..]) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(at)
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "check stopped")
}

fn same_samples(a: &mut File, b: &mut File, len: u64) -> io::Result<bool> {
    let (mut x, mut y) = (vec![0u8; SAMPLE as usize], vec![0u8; SAMPLE as usize]);
    for at in [0, (len - SAMPLE) / 2, len - SAMPLE] {
        a.seek(SeekFrom::Start(at))?;
        b.seek(SeekFrom::Start(at))?;
        let (n, m) = (read_full(a, &mut x)?, read_full(b, &mut y)?);
        if x[..n] != y[..m] {
            return Ok(false);
        }
    }
    Ok(true)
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

    fn same_bytes(
        &self,
        original: &Path,
        copy: &Path,
        extent: Extent,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        let mut a = File::open(long_path(original))?;
        let len = a.metadata()?.len();
        let mut b = match extent {
            Extent::Samples => File::open(long_path(copy))?,
            Extent::Everything => platform::open_uncached(&long_path(copy))?,
        };
        if b.metadata()?.len() != len {
            return Ok(false);
        }
        if extent == Extent::Samples && len > SAMPLED_FROM {
            return same_samples(&mut a, &mut b, len);
        }
        let mut x = vec![0u8; COMPARE_CHUNK];
        let mut y = SectorBuf::new(COMPARE_CHUNK);
        let mut left = len;
        while left > 0 {
            if !go_on(len - left) {
                return Err(stopped());
            }
            // An uncached read must ask for whole sectors, so both ask for a
            // full chunk and get less at the end of the file.
            let want = left.min(COMPARE_CHUNK as u64) as usize;
            let n = read_full(&mut a, &mut x)?;
            let m = read_full(&mut b, y.as_mut())?;
            if n != want || m != want || x[..n] != y.as_mut()[..m] {
                return Ok(false);
            }
            left -= want as u64;
        }
        Ok(true)
    }
}

/// A fresh temporary file name: `.~fs` + 8 hex digits + `.filesync-tmp`.
pub fn tmp_name() -> String {
    format!(".~fs{:08x}.filesync-tmp", fastrand::u32(..))
}
