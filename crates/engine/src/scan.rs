//! Directory walk producing a [`Tree`] of one side.

use crate::excludes::Excludes;
use crate::model::{Entry, Kind, Meta};
use crate::paths::{Key, RelPath, long_path};
use crate::platform;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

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

/// The path a walk error blocks, as unreadable. `None` when the error is at
/// the root, or names no path: walkdir gives no path when a folder's listing
/// breaks off partway, and the folder can't be told from the error. The
/// scan then fails closed (Review Focus 1), since carrying on would show
/// that folder with fewer entries than it has.
fn walk_error_path(depth: usize, path: Option<&Path>) -> Option<&Path> {
    path.filter(|_| depth > 0)
}

/// Walks `root`. Links are never followed; unreadable folders are blocked,
/// never treated as empty; names that clash after folding are blocked. A
/// walk error that can't be pinned to a path below `root` fails the whole
/// scan as unreachable.
pub fn scan(
    root: &Path,
    excludes: &Excludes,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<Tree, ScanError> {
    let os_root = long_path(root);
    let unreachable = |detail: String| ScanError::RootUnreachable { detail };
    match std::fs::metadata(&os_root) {
        Ok(m) if m.is_dir() => {}
        Ok(_) => return Err(unreachable(format!("{} is not a folder", root.display()))),
        Err(e) => return Err(unreachable(format!("{}: {e}", root.display()))),
    }
    std::fs::read_dir(&os_root).map_err(|e| unreachable(format!("{}: {e}", root.display())))?;

    let mut found: Vec<Entry> = Vec::new();
    let mut blocked: Vec<Blocked> = Vec::new();
    let mut tmp_leftovers = Vec::new();
    let mut holds_excluded = BTreeSet::new();
    let mut count = 0u64;

    let rel_of = |p: &Path| -> RelPath {
        let rest = p.strip_prefix(&os_root).unwrap_or(p);
        RelPath::new(&rest.to_string_lossy())
    };
    let block = |blocked: &mut Vec<Blocked>, path: RelPath, reason: BlockReason| {
        blocked.push(Blocked { path, reason });
    };

    let mut it = WalkDir::new(&os_root)
        .follow_links(false)
        .min_depth(1)
        .into_iter();
    while let Some(item) = it.next() {
        if cancel.load(Ordering::Relaxed) {
            return Err(ScanError::Cancelled);
        }
        let de = match item {
            Ok(de) => de,
            Err(err) => {
                let Some(p) = walk_error_path(err.depth(), err.path()) else {
                    return Err(unreachable(format!("{}: {err}", root.display())));
                };
                block(
                    &mut blocked,
                    rel_of(p),
                    BlockReason::Unreadable {
                        detail: err.to_string(),
                    },
                );
                continue;
            }
        };
        let name = de.file_name().to_string_lossy();
        if excludes.is_excluded(&name) {
            if Excludes::is_tmp(&name) && de.file_type().is_file() {
                tmp_leftovers.push(rel_of(de.path()));
            } else if let Some(folder) = rel_of(de.path()).parent() {
                holds_excluded.insert(folder.key());
            }
            if de.file_type().is_dir() {
                it.skip_current_dir();
            }
            continue;
        }
        let rel = rel_of(de.path());
        if de.file_type().is_symlink() {
            block(&mut blocked, rel, BlockReason::Link);
            continue;
        }
        let md = match std::fs::symlink_metadata(de.path()) {
            Ok(md) => md,
            Err(e) => {
                block(
                    &mut blocked,
                    rel,
                    BlockReason::Unreadable {
                        detail: e.to_string(),
                    },
                );
                continue;
            }
        };
        let kind = if md.is_dir() { Kind::Dir } else { Kind::File };
        found.push(Entry {
            path: rel,
            kind,
            meta: meta_of(&md, kind),
        });
        count += 1;
        if count.is_multiple_of(1000) {
            progress(count);
        }
    }
    progress(count);

    // Name clashes: every entry sharing a key is dropped, and so is anything inside.
    let mut seen: HashMap<Key, u32> = HashMap::new();
    for e in &found {
        *seen.entry(e.path.key()).or_default() += 1;
    }
    let clashes: Vec<Key> = seen
        .into_iter()
        .filter(|&(_, n)| n > 1)
        .map(|(k, _)| k)
        .collect();
    let inside_clash = |k: &Key| clashes.iter().any(|c| k.is_within(c));

    let mut tree = Tree {
        root: root.to_path_buf(),
        entries: BTreeMap::new(),
        blocked: BTreeMap::new(),
        tmp_leftovers,
        holds_excluded,
    };
    for c in &clashes {
        let path = found
            .iter()
            .find(|e| e.path.key() == *c)
            .map(|e| e.path.clone())
            .unwrap_or_else(RelPath::root);
        tree.blocked.insert(
            c.clone(),
            Blocked {
                path,
                reason: BlockReason::NameClash,
            },
        );
    }
    for e in found {
        let k = e.path.key();
        if !inside_clash(&k) {
            tree.entries.insert(k, e);
        }
    }
    for b in blocked {
        let k = b.path.key();
        if !inside_clash(&k) {
            tree.blocked.insert(k, b);
        }
    }
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_error_blocks_its_path_or_fails_the_scan() {
        // Review Focus 1: an error that names no path (a listing that broke
        // off partway) can't be pinned to one folder, so the scan fails
        // closed instead of seeing a folder with fewer files than it has.
        let p = Path::new("x");
        assert_eq!(walk_error_path(2, Some(p)), Some(p));
        assert_eq!(walk_error_path(2, None), None);
        assert_eq!(walk_error_path(0, Some(p)), None);
    }
}
