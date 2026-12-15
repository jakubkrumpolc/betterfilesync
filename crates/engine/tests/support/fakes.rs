//! `Fs` wrappers that inject behaviour into the real filesystem, and a
//! `Platform` wrapper that fakes free space.

use filesync_engine::fs::{Fs, RealFs};
use filesync_engine::model::{Kind, Meta};
use filesync_engine::paths::long_path;
use filesync_engine::platform::{AwakeGuard, Device, FolderRef, Location, Platform, Space};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// `RealFs`, except that `after_copy(src)` runs right after each `copy_to_tmp`.
pub struct HookFs {
    pub inner: RealFs,
    pub after_copy: Box<dyn Fn(&Path) + Send + Sync>,
}

impl Fs for HookFs {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        self.inner.stat(p)
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<()> {
        let result = self.inner.copy_to_tmp(src, tmp, on_bytes);
        (self.after_copy)(src);
        result
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.inner.rename(from, to)
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.inner.create_dir_all(p)
    }

    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        self.inner.remove_empty_dir(p)
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.inner.remove_file(p)
    }

    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
        self.inner.set_attributes(p, readonly, hidden)
    }

    fn reachable(&self, root: &Path) -> bool {
        self.inner.reachable(root)
    }
}

/// The fault a [`FaultyFs`] injects.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// The first `copy_to_tmp` at or after `fail_at` writes half the source,
    /// then fails with `StorageFull`.
    DiskFull,
    /// The connection drops at call `fail_at`: a `copy_to_tmp` writes half
    /// the source first. From that call until `reconnect()`, every call fails
    /// with `NotConnected` and `reachable` is false.
    Drop,
    /// Call `fail_at` fails with `Other`.
    Io,
}

/// `RealFs` with one injected [`Fault`]. Calls to every method except
/// `reachable` are counted from 0.
pub struct FaultyFs {
    inner: RealFs,
    fail_at: usize,
    fault: Fault,
    calls: AtomicUsize,
    dropped: AtomicBool,
    disk_full_done: AtomicBool,
}

/// What a counted call does.
enum Inject {
    Pass,
    Fail(io::ErrorKind),
    /// A `copy_to_tmp` writes half the source, then fails.
    HalfThenFail(io::ErrorKind),
}

fn injected(kind: io::ErrorKind) -> io::Error {
    io::Error::new(kind, "injected fault")
}

impl FaultyFs {
    pub fn new(fail_at: usize, fault: Fault) -> FaultyFs {
        FaultyFs {
            inner: RealFs,
            fail_at,
            fault,
            calls: AtomicUsize::new(0),
            dropped: AtomicBool::new(false),
            disk_full_done: AtomicBool::new(false),
        }
    }

    /// Ends a `Drop`: calls succeed again and the roots are reachable.
    pub fn reconnect(&self) {
        self.dropped.store(false, Ordering::SeqCst);
    }

    pub fn calls(&self) -> usize {
        self.calls.load(Ordering::SeqCst)
    }

    /// Counts one call and says what it does.
    fn next_call(&self, is_copy: bool) -> Inject {
        let n = self.calls.fetch_add(1, Ordering::SeqCst);
        let half_or_fail = |kind| {
            if is_copy {
                Inject::HalfThenFail(kind)
            } else {
                Inject::Fail(kind)
            }
        };
        match self.fault {
            Fault::Drop if n == self.fail_at => {
                self.dropped.store(true, Ordering::SeqCst);
                half_or_fail(io::ErrorKind::NotConnected)
            }
            Fault::Drop if self.dropped.load(Ordering::SeqCst) => {
                Inject::Fail(io::ErrorKind::NotConnected)
            }
            Fault::DiskFull
                if is_copy
                    && n >= self.fail_at
                    && !self.disk_full_done.swap(true, Ordering::SeqCst) =>
            {
                Inject::HalfThenFail(io::ErrorKind::StorageFull)
            }
            Fault::Io if n == self.fail_at => Inject::Fail(io::ErrorKind::Other),
            _ => Inject::Pass,
        }
    }

    /// Runs `f` unless this call fails.
    fn call<T>(&self, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        match self.next_call(false) {
            Inject::Pass => f(),
            Inject::Fail(kind) | Inject::HalfThenFail(kind) => Err(injected(kind)),
        }
    }
}

impl Fs for FaultyFs {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        self.call(|| self.inner.stat(p))
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<()> {
        match self.next_call(true) {
            Inject::Pass => self.inner.copy_to_tmp(src, tmp, on_bytes),
            Inject::Fail(kind) => Err(injected(kind)),
            Inject::HalfThenFail(kind) => {
                let bytes = std::fs::read(long_path(src))?;
                let half = &bytes[..bytes.len() / 2];
                std::fs::File::create_new(long_path(tmp))?.write_all(half)?;
                if !half.is_empty() {
                    on_bytes(half.len() as u64);
                }
                Err(injected(kind))
            }
        }
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.call(|| self.inner.rename(from, to))
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.call(|| self.inner.create_dir_all(p))
    }

    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        self.call(|| self.inner.remove_empty_dir(p))
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.call(|| self.inner.remove_file(p))
    }

    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
        self.call(|| self.inner.set_attributes(p, readonly, hidden))
    }

    fn reachable(&self, root: &Path) -> bool {
        !self.dropped.load(Ordering::SeqCst) && self.inner.reachable(root)
    }
}

/// `RealFs` whose `copy_to_tmp` first sleeps for `delay`. `max_active` is
/// the most copies that ran at the same time.
pub struct SlowFs {
    pub inner: RealFs,
    delay: Duration,
    pub active: AtomicUsize,
    pub max_active: AtomicUsize,
}

impl SlowFs {
    pub fn new(delay: Duration) -> SlowFs {
        SlowFs {
            inner: RealFs,
            delay,
            active: AtomicUsize::new(0),
            max_active: AtomicUsize::new(0),
        }
    }
}

impl Fs for SlowFs {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        self.inner.stat(p)
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<()> {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(self.delay);
        let result = self.inner.copy_to_tmp(src, tmp, on_bytes);
        self.active.fetch_sub(1, Ordering::SeqCst);
        result
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.inner.rename(from, to)
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.inner.create_dir_all(p)
    }

    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        self.inner.remove_empty_dir(p)
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.inner.remove_file(p)
    }

    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
        self.inner.set_attributes(p, readonly, hidden)
    }

    fn reachable(&self, root: &Path) -> bool {
        self.inner.reachable(root)
    }
}

/// `RealFs`, except that the folder `root` disappears at call `fail_at`, as
/// an unplugged drive does. Calls to every method except `reachable` are
/// counted from 0. Until `reconnect()`, `stat` finds nothing under `root`,
/// other calls on paths under it fail with `NotFound`, and `root` is
/// unreachable.
pub struct UnpluggedFs {
    inner: RealFs,
    root: PathBuf,
    fail_at: usize,
    calls: AtomicUsize,
    gone: AtomicBool,
}

impl UnpluggedFs {
    pub fn new(root: &Path, fail_at: usize) -> UnpluggedFs {
        UnpluggedFs {
            inner: RealFs,
            root: long_path(root),
            fail_at,
            calls: AtomicUsize::new(0),
            gone: AtomicBool::new(false),
        }
    }

    /// Plugs the folder back in.
    pub fn reconnect(&self) {
        self.gone.store(false, Ordering::SeqCst);
    }

    /// Counts one call; true when one of `paths` is under the missing folder.
    fn missing(&self, paths: &[&Path]) -> bool {
        if self.calls.fetch_add(1, Ordering::SeqCst) == self.fail_at {
            self.gone.store(true, Ordering::SeqCst);
        }
        self.gone.load(Ordering::SeqCst)
            && paths.iter().any(|p| long_path(p).starts_with(&self.root))
    }

    /// Runs `f` unless one of `paths` is under the missing folder.
    fn call<T>(&self, paths: &[&Path], f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
        if self.missing(paths) {
            Err(io::Error::new(io::ErrorKind::NotFound, "the drive is gone"))
        } else {
            f()
        }
    }
}

impl Fs for UnpluggedFs {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        if self.missing(&[p]) {
            Ok(None)
        } else {
            self.inner.stat(p)
        }
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<()> {
        self.call(&[src, tmp], || self.inner.copy_to_tmp(src, tmp, on_bytes))
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.call(&[from, to], || self.inner.rename(from, to))
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.call(&[p], || self.inner.create_dir_all(p))
    }

    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        self.call(&[p], || self.inner.remove_empty_dir(p))
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.call(&[p], || self.inner.remove_file(p))
    }

    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
        self.call(&[p], || self.inner.set_attributes(p, readonly, hidden))
    }

    fn reachable(&self, root: &Path) -> bool {
        let gone = self.gone.load(Ordering::SeqCst) && long_path(root) == self.root;
        !gone && self.inner.reachable(root)
    }
}

/// `inner`, except that every folder has `free` bytes free.
pub struct SpacePlatform {
    pub inner: Arc<dyn Platform>,
    pub free: u64,
}

impl Platform for SpacePlatform {
    fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
        self.inner.resolve(path)
    }

    fn locate(&self, loc: &Location) -> Option<PathBuf> {
        self.inner.locate(loc)
    }

    fn space(&self, _path: &Path) -> io::Result<Space> {
        Ok(Space {
            free: self.free,
            total: self.free,
        })
    }

    fn devices(&self) -> Vec<Device> {
        self.inner.devices()
    }

    fn keep_awake(&self) -> io::Result<AwakeGuard> {
        self.inner.keep_awake()
    }
}
