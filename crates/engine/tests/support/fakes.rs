//! `Fs` wrappers that inject behaviour into the real filesystem.

use filesync_engine::fs::{Fs, RealFs};
use filesync_engine::model::{Kind, Meta};
use std::io;
use std::path::Path;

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
