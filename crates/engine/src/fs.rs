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
use std::sync::mpsc;
use std::thread;

/// How much is copied or compared at a time: a multiple of any drive's
/// sector size.
pub(crate) const CHUNK: usize = 1024 * 1024;

/// How many chunks a file is read ahead of its copy. Files with no more
/// than that are read and written in turn.
const AHEAD: usize = 8;

/// The contents of a file, as a BLAKE3 hash.
pub type ContentHash = [u8; 32];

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
    /// Creates `tmp` (it must not exist) and copies `src` into it in 1 MiB
    /// chunks. `on_bytes(chunk_len)` returning false stops with `Interrupted`.
    /// Then sets the modification time from `src` and syncs to disk.
    /// `Interrupted` means only that stop: interrupted reads and writes are retried.
    /// With `hash`, returns the hash of what was read.
    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        hash: bool,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Option<ContentHash>>;
    /// Whether the file at `copy` holds what `hash` is of. It is read from
    /// its drive, not from the system's cache, so what was really written is
    /// what counts. `go_on` as in [`Fs::same_bytes`].
    fn holds(
        &self,
        copy: &Path,
        hash: &ContentHash,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool>;
    /// Never replaces an existing `to` (`AlreadyExists`).
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    /// Renames `from` over the file at `to`, which is gone then. If it fails,
    /// both are as they were.
    fn replace(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn create_dir_all(&self, p: &Path) -> io::Result<()>;
    /// `DirectoryNotEmpty` when the folder has contents.
    fn remove_empty_dir(&self, p: &Path) -> io::Result<()>;
    /// For the engine's own temporary files, and for the user's only when old
    /// versions aren't kept.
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
/// Drives read whole sectors; none are larger than this.
const SECTOR: usize = 4096;

/// A buffer an uncached read can use: it starts at a multiple of [`SECTOR`].
pub(crate) struct SectorBuf {
    bytes: Vec<u8>,
    start: usize,
}

impl SectorBuf {
    pub(crate) fn new(len: usize) -> SectorBuf {
        let bytes = vec![0u8; len + SECTOR];
        let start = bytes.as_ptr().align_offset(SECTOR);
        SectorBuf { bytes, start }
    }

    pub(crate) fn as_mut(&mut self) -> &mut [u8] {
        let end = self.start + self.bytes.len() - SECTOR;
        &mut self.bytes[self.start..end]
    }
}

/// How a file was opened: read through the system's cache, or past it.
#[derive(Clone, Copy, PartialEq)]
enum Reads {
    Cached,
    Uncached,
}

/// Reads until `buf` is full or the file ends. Returns how much it read. An
/// uncached read that ends inside a sector is the end of the file, and could
/// not go on from there.
fn read_full(f: &mut File, reads: Reads, buf: &mut [u8]) -> io::Result<usize> {
    let mut at = 0;
    while at < buf.len() && (reads == Reads::Cached || at % SECTOR == 0) {
        match f.read(&mut buf[at..]) {
            Ok(0) => break,
            Ok(n) => at += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(at)
}

/// Ends a comparison early.
fn different() -> io::Error {
    io::Error::other("not the same")
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "check stopped")
}

/// How much to read at a time from a file of `len` bytes. One byte more than
/// a small file has finds its end at the first read.
fn chunk_for(len: u64) -> usize {
    (len.min(CHUNK as u64) as usize + 1)
        .next_multiple_of(SECTOR)
        .min(CHUNK)
}

/// Passes all of `f` to `each`, a chunk at a time. A file longer than `len`
/// says is read to its end too. Large files are read on a thread of their
/// own, a few chunks ahead: `each` often waits for another drive, and that
/// time is used. The buffers can be used for uncached reads.
fn read_ahead(
    f: &mut File,
    reads: Reads,
    len: u64,
    mut hasher: Option<&mut blake3::Hasher>,
    each: &mut dyn FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    if len <= (AHEAD * CHUNK) as u64 {
        let size = chunk_for(len);
        let mut buf = SectorBuf::new(size);
        loop {
            let n = read_full(f, reads, buf.as_mut())?;
            let read = &buf.as_mut()[..n];
            if let Some(h) = hasher.as_mut() {
                h.update(read);
            }
            if n > 0 {
                each(read)?;
            }
            if n < size {
                return Ok(());
            }
        }
    }
    thread::scope(|s| {
        let (full_tx, full_rx) = mpsc::channel::<io::Result<(SectorBuf, usize)>>();
        let (free_tx, free_rx) = mpsc::channel::<SectorBuf>();
        for _ in 0..AHEAD {
            let _ = free_tx.send(SectorBuf::new(CHUNK));
        }
        // Ends when the other end of a channel is dropped, at the latest.
        s.spawn(move || {
            for mut buf in free_rx {
                let read = read_full(f, reads, buf.as_mut());
                if let (Ok(n), Some(h)) = (&read, hasher.as_mut()) {
                    h.update(&buf.as_mut()[..*n]);
                }
                let last = !matches!(read, Ok(CHUNK));
                if full_tx.send(read.map(|n| (buf, n))).is_err() || last {
                    return;
                }
            }
        });
        for read in full_rx {
            let (mut buf, n) = read?;
            if n > 0 {
                each(&buf.as_mut()[..n])?;
            }
            let _ = free_tx.send(buf);
        }
        Ok(())
    })
}

fn same_samples(a: &mut File, b: &mut File, len: u64) -> io::Result<bool> {
    let (mut x, mut y) = (vec![0u8; SAMPLE as usize], vec![0u8; SAMPLE as usize]);
    for at in [0, (len - SAMPLE) / 2, len - SAMPLE] {
        a.seek(SeekFrom::Start(at))?;
        b.seek(SeekFrom::Start(at))?;
        let (n, m) = (
            read_full(a, Reads::Cached, &mut x)?,
            read_full(b, Reads::Cached, &mut y)?,
        );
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
        hash: bool,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Option<ContentHash>> {
        let mut input = File::open(long_path(src))?;
        let source = input.metadata()?;
        let modified = source.modified()?;
        let mut out = File::options()
            .write(true)
            .create_new(true)
            .open(long_path(tmp))?;
        let mut hasher = hash.then(blake3::Hasher::new);
        read_ahead(
            &mut input,
            Reads::Cached,
            source.len(),
            hasher.as_mut(),
            &mut |read| {
                // write_all retries `Interrupted` itself.
                out.write_all(read)?;
                match on_bytes(read.len() as u64) {
                    true => Ok(()),
                    false => Err(io::Error::new(io::ErrorKind::Interrupted, "copy stopped")),
                }
            },
        )?;
        out.set_modified(modified)?;
        out.sync_all()?;
        Ok(hasher.map(|h| *h.finalize().as_bytes()))
    }

    fn holds(
        &self,
        copy: &Path,
        hash: &ContentHash,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        let mut f = platform::open_uncached(&long_path(copy))?;
        let len = f.metadata()?.len();
        let mut hasher = blake3::Hasher::new();
        let mut done = 0;
        if !go_on(0) {
            return Err(stopped());
        }
        read_ahead(
            &mut f,
            Reads::Uncached,
            len,
            Some(&mut hasher),
            &mut |read| {
                done += read.len() as u64;
                // The end is for the caller to tell.
                match done == len || go_on(done) {
                    true => Ok(()),
                    false => Err(stopped()),
                }
            },
        )?;
        Ok(hasher.finalize().as_bytes() == hash)
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        platform::rename_no_replace(&long_path(from), &long_path(to))
    }

    fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        platform::rename_over(&long_path(from), &long_path(to))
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
        let (mut b, reads) = match extent {
            Extent::Samples => (File::open(long_path(copy))?, Reads::Cached),
            Extent::Everything => (platform::open_uncached(&long_path(copy))?, Reads::Uncached),
        };
        if b.metadata()?.len() != len {
            return Ok(false);
        }
        if extent == Extent::Samples && len > SAMPLED_FROM {
            return same_samples(&mut a, &mut b, len);
        }
        // `a` is read ahead, so both drives read at the same time.
        let mut y = SectorBuf::new(chunk_for(len));
        let (mut done, mut same) = (0, true);
        let compared = read_ahead(&mut a, Reads::Cached, len, None, &mut |x| {
            if !go_on(done) {
                return Err(stopped());
            }
            // An uncached read must ask for whole sectors, so it asks for a
            // full chunk and gets less at the end of the file.
            let m = read_full(&mut b, reads, y.as_mut())?;
            same = *x == y.as_mut()[..m];
            done += x.len() as u64;
            match same {
                true => Ok(()),
                false => Err(different()),
            }
        });
        match compared {
            Err(_) if !same => Ok(false),
            Err(e) => Err(e),
            Ok(()) => Ok(done == len),
        }
    }
}

/// A fresh temporary file name: `.~fs` + 8 hex digits + `.filesync-tmp`.
pub fn tmp_name() -> String {
    format!(".~fs{:08x}.filesync-tmp", fastrand::u32(..))
}
