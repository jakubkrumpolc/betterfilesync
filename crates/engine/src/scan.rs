//! Lists everything on one side into a [`Tree`].

use crate::excludes::Excludes;
use crate::model::{Entry, Kind, Meta};
use crate::paths::{Key, RelPath, fold, long_path};
use crate::platform;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BlockReason {
    /// A symlink or junction; never followed.
    Link,
    /// Two names on one side that differ only in case or Unicode form.
    NameClash,
    /// The folder (or file) could not be read; its contents are unknown.
    Unreadable { detail: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Blocked {
    pub path: RelPath,
    pub reason: BlockReason,
}

#[derive(Debug, Clone)]
pub struct Tree {
    pub root: std::path::PathBuf,
    pub entries: BTreeMap<Key, Entry>,
    pub blocked: BTreeMap<Key, Blocked>,
    pub tmp_leftovers: Vec<RelPath>,
    /// Folders directly holding a name that is always left out, so they can't
    /// be removed. `tmp_leftovers` don't count: a sync deletes those first.
    pub holds_excluded: BTreeSet<Key>,
}

impl Tree {
    /// The reason when `key` or any of its ancestors is blocked.
    pub fn blocked_reason(&self, key: &Key) -> Option<&BlockReason> {
        if let Some(b) = self.blocked.get(key) {
            return Some(&b.reason);
        }
        key.ancestors()
            .find_map(|k| self.blocked.get(&k))
            .map(|b| &b.reason)
    }

    pub fn file_count(&self) -> u64 {
        self.entries
            .values()
            .filter(|e| e.kind == Kind::File)
            .count() as u64
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScanError {
    #[error("folder can't be reached: {detail}")]
    RootUnreachable { detail: String },
    #[error("scan cancelled")]
    Cancelled,
}

/// The comparable metadata of an entry. Shared with `RealFs::stat` so a scan
/// and a direct stat of the same file always agree.
pub(crate) fn meta_of(md: &std::fs::Metadata, kind: Kind) -> Meta {
    Meta {
        size: if kind == Kind::File { md.len() } else { 0 },
        mtime_ns: mtime_ns(md),
        readonly: md.permissions().readonly(),
        hidden: platform::is_hidden(md),
    }
}

fn mtime_ns(md: &std::fs::Metadata) -> i64 {
    let Ok(t) = md.modified() else { return 0 };
    match t.duration_since(UNIX_EPOCH) {
        Ok(d) => i64::try_from(d.as_nanos()).unwrap_or(i64::MAX),
        Err(e) => i64::try_from(e.duration().as_nanos()).map_or(i64::MIN, |n| -n),
    }
}

/// How many folders are listed at the same time. A NAS answers each request
/// slowly, but many at once.
const LISTERS: usize = 4;
const NETWORK_LISTERS: usize = 8;

/// How many entries are found between two progress reports.
const REPORT_EVERY: u64 = 1_000;

/// A folder still to be listed.
struct Folder {
    os: PathBuf,
    path: RelPath,
    key: Key,
}

/// What one lister found.
#[derive(Default)]
struct Found {
    entries: Vec<(Key, Entry)>,
    blocked: Vec<(Key, Blocked)>,
    tmp_leftovers: Vec<RelPath>,
    holds_excluded: Vec<Key>,
}

impl Found {
    fn block(&mut self, key: Key, path: RelPath, reason: BlockReason) {
        self.blocked.push((key, Blocked { path, reason }));
    }

    fn unreadable(&mut self, key: Key, path: RelPath, e: &io::Error) {
        let detail = e.to_string();
        self.block(key, path, BlockReason::Unreadable { detail });
    }
}

/// The folders still to be listed, shared by the listers.
#[derive(Default)]
struct Queue {
    state: Mutex<QueueState>,
    changed: Condvar,
}

#[derive(Default)]
struct QueueState {
    folders: Vec<Folder>,
    /// How many listers are listing a folder, and so may add more.
    busy: usize,
    /// Nothing more is handed out: a lister failed, or panicked.
    stop: bool,
}

impl Queue {
    fn lock(&self) -> MutexGuard<'_, QueueState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The next folder. `None` once there is none and none can come.
    fn next(&self) -> Option<Folder> {
        let mut state = self.lock();
        loop {
            if state.stop {
                return None;
            }
            if let Some(folder) = state.folders.pop() {
                state.busy += 1;
                return Some(folder);
            }
            if state.busy == 0 {
                return None;
            }
            state = self.changed.wait(state).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The folder last taken is listed, and `inside` is to be listed next.
    fn listed(&self, inside: Vec<Folder>) {
        let mut state = self.lock();
        state.busy -= 1;
        state.folders.extend(inside);
        self.changed.notify_all();
    }

    fn stop(&self) {
        self.lock().stop = true;
        self.changed.notify_all();
    }
}

/// Stops the queue unless it is told that all went well, so that no lister
/// waits for one that failed or panicked.
struct StopUnlessDone<'a>(&'a Queue, bool);

impl Drop for StopUnlessDone<'_> {
    fn drop(&mut self) {
        if !self.1 {
            self.0.stop();
        }
    }
}

/// One scan, shared by its listers.
struct Walk<'a> {
    root: &'a Path,
    excludes: &'a Excludes,
    /// See [`platform::listing_can_be_stale`].
    look_at_files: bool,
    cancel: &'a AtomicBool,
    progress: &'a (dyn Fn(u64) + Sync),
    count: AtomicU64,
    /// The count last reported. Held while it is, so the counts only grow.
    reported: Mutex<u64>,
}

impl Walk<'_> {
    fn unreachable(&self, detail: impl std::fmt::Display) -> ScanError {
        ScanError::RootUnreachable {
            detail: format!("{}: {detail}", self.root.display()),
        }
    }

    fn counted(&self) {
        let count = self.count.fetch_add(1, Ordering::Relaxed) + 1;
        if count.is_multiple_of(REPORT_EVERY) {
            let mut reported = self.reported.lock().unwrap_or_else(|e| e.into_inner());
            if count > *reported {
                *reported = count;
                (self.progress)(count);
            }
        }
    }

    /// Lists folders until there are none left.
    fn run(&self, queue: &Queue) -> Result<Found, ScanError> {
        let mut found = Found::default();
        let mut stop = StopUnlessDone(queue, false);
        while let Some(folder) = queue.next() {
            let inside = self.list(folder, &mut found)?;
            queue.listed(inside);
        }
        stop.1 = true;
        Ok(found)
    }

    /// Adds what is directly in `folder` to `found`. Returns the folders
    /// among it. A folder that can't be listed is blocked. When its listing
    /// breaks off partway the whole scan fails (Review Focus 1), since
    /// carrying on would show it with fewer entries than it has.
    fn list(&self, folder: Folder, found: &mut Found) -> Result<Vec<Folder>, ScanError> {
        let mut inside = Vec::new();
        if self.cancel.load(Ordering::Relaxed) {
            return Err(ScanError::Cancelled);
        }
        let listing = match std::fs::read_dir(&folder.os) {
            Ok(listing) => listing,
            Err(e) if folder.path.as_str().is_empty() => return Err(self.unreachable(e)),
            Err(e) => {
                found.unreadable(folder.key, folder.path, &e);
                return Ok(inside);
            }
        };
        let mut holds_excluded = false;
        for item in listing {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(ScanError::Cancelled);
            }
            let item = item.map_err(|e| self.unreachable(e))?;
            let os_name = item.file_name();
            let name = os_name.to_string_lossy();
            let path = folder.path.join(&name);
            let folded = fold(&name);
            let kind = item.file_type();
            if self.excludes.is_excluded_folded(&folded) {
                if Excludes::is_tmp(&name) && kind.is_ok_and(|t| t.is_file()) {
                    found.tmp_leftovers.push(path);
                } else {
                    holds_excluded = true;
                }
                continue;
            }
            let key = folder.key.join_folded(&folded);
            let kind = match kind {
                Ok(t) if t.is_symlink() => {
                    found.block(key, path, BlockReason::Link);
                    continue;
                }
                Ok(t) if t.is_dir() => Kind::Dir,
                Ok(_) => Kind::File,
                Err(e) => {
                    found.unreadable(key, path, &e);
                    continue;
                }
            };
            let meta = if self.look_at_files && kind == Kind::File {
                platform::file_meta(&item.path())
            } else {
                item.metadata().map(|md| meta_of(&md, kind))
            };
            let meta = match meta {
                Ok(meta) => meta,
                Err(e) => {
                    found.unreadable(key, path, &e);
                    continue;
                }
            };
            if kind == Kind::Dir {
                inside.push(Folder {
                    os: item.path(),
                    path: path.clone(),
                    key: key.clone(),
                });
            }
            found.entries.push((key, Entry { path, kind, meta }));
            self.counted();
        }
        if holds_excluded && !folder.path.as_str().is_empty() {
            found.holds_excluded.push(folder.key);
        }
        Ok(inside)
    }
}

/// Lists everything below `root`, several folders at a time. Links are never
/// followed; unreadable folders are blocked, never treated as empty; names
/// that clash after folding are blocked. A folder whose listing breaks off
/// fails the whole scan as unreachable. `progress` gets counts that only grow.
pub fn scan(
    root: &Path,
    excludes: &Excludes,
    progress: &(dyn Fn(u64) + Sync),
    cancel: &AtomicBool,
) -> Result<Tree, ScanError> {
    let os = long_path(root);
    let network = platform::is_network(root);
    let walk = Walk {
        root,
        excludes,
        look_at_files: platform::listing_can_be_stale(root),
        cancel,
        progress,
        count: AtomicU64::new(0),
        reported: Mutex::new(0),
    };
    match std::fs::metadata(&os) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => {
            return Err(ScanError::RootUnreachable {
                detail: format!("{} is not a folder", root.display()),
            });
        }
        Err(e) => return Err(walk.unreachable(e)),
    }
    let queue = Queue::default();
    queue.lock().folders.push(Folder {
        os,
        path: RelPath::root(),
        key: RelPath::root().key(),
    });
    let listers = if network { NETWORK_LISTERS } else { LISTERS };
    let results: Vec<Result<Found, ScanError>> = thread::scope(|s| {
        let handles: Vec<_> = (0..listers).map(|_| s.spawn(|| walk.run(&queue))).collect();
        handles
            .into_iter()
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    let mut all = Found::default();
    for found in results {
        let mut found = found?;
        all.entries.append(&mut found.entries);
        all.blocked.append(&mut found.blocked);
        all.tmp_leftovers.append(&mut found.tmp_leftovers);
        all.holds_excluded.append(&mut found.holds_excluded);
    }
    let count = walk.count.into_inner();
    if count == 0 || !count.is_multiple_of(REPORT_EVERY) {
        progress(count);
    }
    Ok(tree_of(root, all))
}

/// Name clashes: every entry sharing a key is dropped, and so is anything inside.
fn tree_of(root: &Path, mut found: Found) -> Tree {
    // The listers' order changes from scan to scan; this one doesn't.
    found.tmp_leftovers.sort_unstable();
    found
        .entries
        .sort_unstable_by(|(a, x), (b, y)| a.cmp(b).then_with(|| x.path.cmp(&y.path)));
    let clashes: Vec<(Key, RelPath)> = found
        .entries
        .chunk_by(|(a, _), (b, _)| a == b)
        .filter(|same| same.len() > 1)
        .map(|same| (same[0].0.clone(), same[0].1.path.clone()))
        .collect();
    if !clashes.is_empty() {
        let outside = |k: &Key| !clashes.iter().any(|(c, _)| k.is_within(c));
        found.entries.retain(|(k, _)| outside(k));
        found.blocked.retain(|(k, _)| outside(k));
    }
    let clashes = clashes.into_iter().map(|(key, path)| {
        let reason = BlockReason::NameClash;
        (key, Blocked { path, reason })
    });
    Tree {
        root: root.to_path_buf(),
        blocked: clashes.chain(found.blocked).collect(),
        entries: found.entries.into_iter().collect(),
        tmp_leftovers: found.tmp_leftovers,
        holds_excluded: found.holds_excluded.into_iter().collect(),
    }
}
