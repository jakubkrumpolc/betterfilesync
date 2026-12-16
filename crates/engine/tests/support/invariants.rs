//! Checks that must hold after a sync, on the real folders.

use filesync_engine::paths::{Key, RelPath, long_path};
use filesync_engine::restore::RESTORE_DIR;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

/// What a folder holds for the user: each file's spelling and content hash
/// by key, and the folder keys. The restore folder and temporary files are
/// left out.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub files: BTreeMap<Key, (String, blake3::Hash)>,
    pub dirs: BTreeSet<Key>,
}

impl Snapshot {
    pub fn take(root: &Path) -> Snapshot {
        let mut snap = Snapshot {
            files: BTreeMap::new(),
            dirs: BTreeSet::new(),
        };
        for (rel, path, is_dir) in walk(root, true) {
            if is_dir {
                snap.dirs.insert(rel.key());
            } else {
                snap.files
                    .insert(rel.key(), (rel.as_str().to_string(), hash(&path)));
            }
        }
        snap
    }
}

/// The hash of every file under `root`, the restore folder's and temporary
/// files included.
pub fn all_hashes(root: &Path) -> HashSet<blake3::Hash> {
    walk(root, false)
        .into_iter()
        .filter(|(_, _, is_dir)| !is_dir)
        .map(|(_, path, _)| hash(&path))
        .collect()
}

/// Every file and folder under `root`, the engine's own included: each
/// relative path, with a file's content hash.
pub fn everything(root: &Path) -> BTreeMap<String, Option<blake3::Hash>> {
    walk(root, false)
        .into_iter()
        .map(|(rel, path, is_dir)| (rel.as_str().to_string(), (!is_dir).then(|| hash(&path))))
        .collect()
}

/// Both folders hold the same keys, and each file the same content. Keys at
/// or under a `left_out` path are not compared.
pub fn assert_mirrored(l: &Path, r: &Path, left_out: &[&str]) {
    let out: Vec<Key> = left_out.iter().map(|p| RelPath::new(p).key()).collect();
    let kept = |k: &Key| !out.iter().any(|o| k.is_within(o));
    let view = |s: Snapshot| {
        let files: BTreeMap<Key, blake3::Hash> = s
            .files
            .into_iter()
            .filter(|(k, _)| kept(k))
            .map(|(k, (_, h))| (k, h))
            .collect();
        let dirs: BTreeSet<Key> = s.dirs.into_iter().filter(|k| kept(k)).collect();
        (files, dirs)
    };
    assert_eq!(
        view(Snapshot::take(l)),
        view(Snapshot::take(r)),
        "{} and {} are not mirrored",
        l.display(),
        r.display()
    );
}

/// Every file content in `before` is still somewhere under `root`, if only
/// in the restore folder.
pub fn assert_no_data_lost(before: &Snapshot, root: &Path) {
    let now = all_hashes(root);
    let lost: Vec<&str> = before
        .files
        .values()
        .filter(|(_, h)| !now.contains(h))
        .map(|(p, _)| p.as_str())
        .collect();
    assert!(lost.is_empty(), "lost under {}: {lost:?}", root.display());
}

/// The engine wrote nothing of its own under `root`: no restore folder and
/// no temporary files. [`Snapshot`] leaves those out, so this is how to see
/// that Mirror and Update never wrote into the left side.
pub fn assert_no_engine_files(root: &Path) {
    let bin = RelPath::new(RESTORE_DIR).to_os(root);
    assert!(!bin.exists(), "{} exists", bin.display());
    let tmp = super::tmp_files(root);
    assert!(tmp.is_empty(), "temporary files: {tmp:?}");
}

fn hash(path: &Path) -> blake3::Hash {
    blake3::hash(&std::fs::read(path).unwrap())
}

/// The engine's own names: the restore folder and temporary files.
fn is_ours(name: &str) -> bool {
    let name = name.to_lowercase();
    name == ".filesync-restore" || name.ends_with(".filesync-tmp")
}

/// Every entry under `root` as (relative path, real path, is a folder),
/// without the engine's own names when `skip_ours` is set.
fn walk(root: &Path, skip_ours: bool) -> Vec<(RelPath, PathBuf, bool)> {
    let base = long_path(root);
    WalkDir::new(&base)
        .follow_links(false)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !(skip_ours && is_ours(&e.file_name().to_string_lossy())))
        .map(|e| {
            let e = e.unwrap();
            let rel = e.path().strip_prefix(&base).unwrap().to_string_lossy();
            (
                RelPath::new(&rel),
                e.path().to_path_buf(),
                e.file_type().is_dir(),
            )
        })
        .collect()
}
