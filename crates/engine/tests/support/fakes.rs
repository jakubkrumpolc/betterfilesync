//! `Fs` wrappers that inject behaviour into the real filesystem, and
//! `Platform` wrappers that fake free space or a swapped drive.

use filesync_engine::fs::{ContentHash, Extent, Fs, RealFs};
use filesync_engine::model::{Kind, Meta};
use filesync_engine::paths::long_path;
use filesync_engine::platform::{
    AwakeGuard, Device, EjectError, FolderRef, Location, Platform, Space,
};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type PathHook = Box<dyn Fn(&Path) -> io::Result<()> + Send + Sync>;
type PathsHook = Box<dyn Fn(&Path, &Path) -> io::Result<()> + Send + Sync>;
type AfterCopyHook = Box<dyn Fn(&Path, &Path) + Send + Sync>;
type ReachableHook = Box<dyn Fn(&Path) -> bool + Send + Sync>;

/// `RealFs` with hooks around some calls. A `before_` hook runs first; when
/// it returns an error, the call fails with it and does nothing. Every hook
/// does nothing until it is set.
pub struct HookFs {
    inner: RealFs,
    before_copy: PathsHook,
    after_copy: AfterCopyHook,
    before_rename: PathsHook,
    before_set_attributes: PathHook,
    before_same_bytes: PathsHook,
    reachable: ReachableHook,
}

impl Default for HookFs {
    fn default() -> HookFs {
        HookFs {
            inner: RealFs,
            before_copy: Box::new(|_, _| Ok(())),
            after_copy: Box::new(|_, _| {}),
            before_rename: Box::new(|_, _| Ok(())),
            before_set_attributes: Box::new(|_| Ok(())),
            before_same_bytes: Box::new(|_, _| Ok(())),
            reachable: Box::new(|_| true),
        }
    }
}

impl HookFs {
    /// `f(src, tmp)` runs before each `copy_to_tmp`.
    pub fn before_copy(
        mut self,
        f: impl Fn(&Path, &Path) -> io::Result<()> + Send + Sync + 'static,
    ) -> HookFs {
        self.before_copy = Box::new(f);
        self
    }

    /// `f(src, tmp)` runs right after each `copy_to_tmp`, whatever its result.
    pub fn after_copy(mut self, f: impl Fn(&Path, &Path) + Send + Sync + 'static) -> HookFs {
        self.after_copy = Box::new(f);
        self
    }

    /// `f(from, to)` runs before each `rename`.
    pub fn before_rename(
        mut self,
        f: impl Fn(&Path, &Path) -> io::Result<()> + Send + Sync + 'static,
    ) -> HookFs {
        self.before_rename = Box::new(f);
        self
    }

    /// `f(path)` runs before each `set_attributes`.
    pub fn before_set_attributes(
        mut self,
        f: impl Fn(&Path) -> io::Result<()> + Send + Sync + 'static,
    ) -> HookFs {
        self.before_set_attributes = Box::new(f);
        self
    }

    /// `f(original, copy)` runs before each `same_bytes`.
    pub fn before_same_bytes(
        mut self,
        f: impl Fn(&Path, &Path) -> io::Result<()> + Send + Sync + 'static,
    ) -> HookFs {
        self.before_same_bytes = Box::new(f);
        self
    }

    /// `f(root)` runs on each `reachable`; the root is reachable only when
    /// `f` says so too.
    pub fn reachable(mut self, f: impl Fn(&Path) -> bool + Send + Sync + 'static) -> HookFs {
        self.reachable = Box::new(f);
        self
    }
}

impl Fs for HookFs {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        self.inner.stat(p)
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        hash: bool,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Option<ContentHash>> {
        (self.before_copy)(src, tmp)?;
        let result = self.inner.copy_to_tmp(src, tmp, hash, on_bytes);
        (self.after_copy)(src, tmp);
        result
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        (self.before_rename)(from, to)?;
        self.inner.rename(from, to)
    }

    fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.inner.replace(from, to)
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
        (self.before_set_attributes)(p)?;
        self.inner.set_attributes(p, readonly, hidden)
    }

    fn reachable(&self, root: &Path) -> bool {
        (self.reachable)(root) && self.inner.reachable(root)
    }

    fn holds(
        &self,
        copy: &Path,
        hash: &ContentHash,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.inner.holds(copy, hash, go_on)
    }

    fn same_bytes(
        &self,
        original: &Path,
        copy: &Path,
        extent: Extent,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        (self.before_same_bytes)(original, copy)?;
        self.inner.same_bytes(original, copy, extent, go_on)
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
/// `reachable` are counted from 0, and logged.
pub struct FaultyFs {
    inner: RealFs,
    fail_at: usize,
    fault: Fault,
    dropped: AtomicBool,
    disk_full_done: AtomicBool,
    log: Mutex<Vec<Call>>,
    /// The number of the call the fault was injected at.
    fired: Mutex<Option<usize>>,
}

/// One counted call of a [`FaultyFs`]: the method and its paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Call {
    pub method: &'static str,
    pub paths: Vec<PathBuf>,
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
            dropped: AtomicBool::new(false),
            disk_full_done: AtomicBool::new(false),
            log: Mutex::default(),
            fired: Mutex::default(),
        }
    }

    /// Ends a `Drop`: calls succeed again and the roots are reachable.
    pub fn reconnect(&self) {
        self.dropped.store(false, Ordering::SeqCst);
    }

    pub fn calls(&self) -> usize {
        self.log.lock().unwrap().len()
    }

    /// Every counted call so far, in order.
    pub fn log(&self) -> Vec<Call> {
        self.log.lock().unwrap().clone()
    }

    /// The number of the call the fault was injected at, once it was.
    pub fn fired(&self) -> Option<usize> {
        *self.fired.lock().unwrap()
    }

    /// Counts and logs one call, and says what it does.
    fn next_call(&self, method: &'static str, paths: &[&Path]) -> Inject {
        let n = {
            let mut log = self.log.lock().unwrap();
            log.push(Call {
                method,
                paths: paths.iter().map(|p| p.to_path_buf()).collect(),
            });
            log.len() - 1
        };
        let is_copy = method == "copy_to_tmp";
        let half_or_fail = |kind| {
            if is_copy {
                Inject::HalfThenFail(kind)
            } else {
                Inject::Fail(kind)
            }
        };
        let fire = || *self.fired.lock().unwrap() = Some(n);
        match self.fault {
            Fault::Drop if n == self.fail_at => {
                fire();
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
                fire();
                Inject::HalfThenFail(io::ErrorKind::StorageFull)
            }
            Fault::Io if n == self.fail_at => {
                fire();
                Inject::Fail(io::ErrorKind::Other)
            }
            _ => Inject::Pass,
        }
    }

    /// Runs `f` unless this call fails.
    fn call<T>(
        &self,
        method: &'static str,
        paths: &[&Path],
        f: impl FnOnce() -> io::Result<T>,
    ) -> io::Result<T> {
        match self.next_call(method, paths) {
            Inject::Pass => f(),
            Inject::Fail(kind) | Inject::HalfThenFail(kind) => Err(injected(kind)),
        }
    }
}

impl Fs for FaultyFs {
    fn stat(&self, p: &Path) -> io::Result<Option<(Kind, Meta)>> {
        self.call("stat", &[p], || self.inner.stat(p))
    }

    fn copy_to_tmp(
        &self,
        src: &Path,
        tmp: &Path,
        hash: bool,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Option<ContentHash>> {
        match self.next_call("copy_to_tmp", &[src, tmp]) {
            Inject::Pass => self.inner.copy_to_tmp(src, tmp, hash, on_bytes),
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
        self.call("rename", &[from, to], || self.inner.rename(from, to))
    }

    fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.call("replace", &[from, to], || self.inner.replace(from, to))
    }

    fn create_dir_all(&self, p: &Path) -> io::Result<()> {
        self.call("create_dir_all", &[p], || self.inner.create_dir_all(p))
    }

    fn remove_empty_dir(&self, p: &Path) -> io::Result<()> {
        self.call("remove_empty_dir", &[p], || self.inner.remove_empty_dir(p))
    }

    fn remove_file(&self, p: &Path) -> io::Result<()> {
        self.call("remove_file", &[p], || self.inner.remove_file(p))
    }

    fn set_attributes(&self, p: &Path, readonly: bool, hidden: bool) -> io::Result<()> {
        self.call("set_attributes", &[p], || {
            self.inner.set_attributes(p, readonly, hidden)
        })
    }

    fn reachable(&self, root: &Path) -> bool {
        !self.dropped.load(Ordering::SeqCst) && self.inner.reachable(root)
    }

    fn holds(
        &self,
        copy: &Path,
        hash: &ContentHash,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.call("holds", &[copy], || self.inner.holds(copy, hash, go_on))
    }

    fn same_bytes(
        &self,
        original: &Path,
        copy: &Path,
        extent: Extent,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.call("same_bytes", &[original, copy], || {
            self.inner.same_bytes(original, copy, extent, go_on)
        })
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
        hash: bool,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Option<ContentHash>> {
        let now = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(now, Ordering::SeqCst);
        std::thread::sleep(self.delay);
        let result = self.inner.copy_to_tmp(src, tmp, hash, on_bytes);
        self.active.fetch_sub(1, Ordering::SeqCst);
        result
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.inner.rename(from, to)
    }

    fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.inner.replace(from, to)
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

    fn holds(
        &self,
        copy: &Path,
        hash: &ContentHash,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.inner.holds(copy, hash, go_on)
    }

    fn same_bytes(
        &self,
        original: &Path,
        copy: &Path,
        extent: Extent,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.inner.same_bytes(original, copy, extent, go_on)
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
        hash: bool,
        on_bytes: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<Option<ContentHash>> {
        self.call(&[src, tmp], || {
            self.inner.copy_to_tmp(src, tmp, hash, on_bytes)
        })
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.call(&[from, to], || self.inner.rename(from, to))
    }

    fn replace(&self, from: &Path, to: &Path) -> io::Result<()> {
        self.call(&[from, to], || self.inner.replace(from, to))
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

    fn holds(
        &self,
        copy: &Path,
        hash: &ContentHash,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.call(&[copy], || self.inner.holds(copy, hash, go_on))
    }

    fn same_bytes(
        &self,
        original: &Path,
        copy: &Path,
        extent: Extent,
        go_on: &mut dyn FnMut(u64) -> bool,
    ) -> io::Result<bool> {
        self.call(&[original, copy], || {
            self.inner.same_bytes(original, copy, extent, go_on)
        })
    }
}

/// `inner`, except that after [`SwapPlatform::swap`] the folder at that root
/// resolves to another volume (or another server), as when a different
/// drive takes the drive letter of the one that was compared.
pub struct SwapPlatform {
    inner: Arc<dyn Platform>,
    impostor: Mutex<Option<PathBuf>>,
    /// How many times the swapped folder was resolved after the swap.
    impostor_checks: AtomicUsize,
}

impl SwapPlatform {
    pub fn new(inner: Arc<dyn Platform>) -> SwapPlatform {
        SwapPlatform {
            inner,
            impostor: Mutex::default(),
            impostor_checks: AtomicUsize::new(0),
        }
    }

    /// From now on, `root` is on a different device.
    pub fn swap(&self, root: &Path) {
        *self.impostor.lock().unwrap() = Some(long_path(root));
    }

    pub fn impostor_checks(&self) -> usize {
        self.impostor_checks.load(Ordering::SeqCst)
    }
}

impl Platform for SwapPlatform {
    fn resolve(&self, path: &Path) -> io::Result<FolderRef> {
        let mut f = self.inner.resolve(path)?;
        let swapped = self.impostor.lock().unwrap().as_deref() == Some(&*long_path(path));
        if swapped {
            self.impostor_checks.fetch_add(1, Ordering::SeqCst);
            f.location = match f.location {
                Location::Volume { serial, rel } => Location::Volume {
                    serial: !serial,
                    rel,
                },
                Location::Network { server, share, rel } => Location::Network {
                    server: format!("{server}-impostor"),
                    share,
                    rel,
                },
            };
        }
        Ok(f)
    }

    fn locate(&self, loc: &Location) -> Option<PathBuf> {
        self.inner.locate(loc)
    }

    fn space(&self, path: &Path) -> io::Result<Space> {
        self.inner.space(path)
    }

    fn devices(&self) -> Vec<Device> {
        self.inner.devices()
    }

    fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard> {
        self.inner.keep_awake(screen)
    }

    fn eject(&self, path: &Path) -> Result<(), EjectError> {
        self.inner.eject(path)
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

    fn keep_awake(&self, screen: bool) -> io::Result<AwakeGuard> {
        self.inner.keep_awake(screen)
    }

    fn eject(&self, path: &Path) -> Result<(), EjectError> {
        self.inner.eject(path)
    }
}
