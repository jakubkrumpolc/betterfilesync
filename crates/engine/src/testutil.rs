//! In-memory tree and state builders for unit tests.

use crate::compare::{Action, Comparison, Note};
use crate::exec::{OpOutcome, RunEnd, RunReport};
use crate::model::{Entry, Kind, Meta, PerSide};
use crate::paths::{Key, RelPath};
use crate::plan::{Op, Plan};
use crate::scan::{BlockReason, Blocked, Tree};
use crate::state::{PairState, StateEntry};
use std::collections::BTreeMap;
use std::path::PathBuf;

pub type Spec = &'static [(&'static str, u64, i64)];

pub fn m(size: u64, secs: i64) -> Meta {
    Meta {
        size,
        mtime_ns: secs * 1_000_000_000,
        readonly: false,
        hidden: false,
    }
}

pub fn key(path: &str) -> Key {
    RelPath::new(path).key()
}

fn split(spec: &str) -> (RelPath, Kind) {
    let kind = if spec.ends_with('/') {
        Kind::Dir
    } else {
        Kind::File
    };
    (RelPath::new(spec), kind)
}

/// A trailing `/` means folder. Missing parent folders are added. Times are seconds.
pub fn tree_owned(spec: &[(String, u64, i64)]) -> Tree {
    let mut entries = BTreeMap::new();
    for (p, size, secs) in spec {
        let (path, kind) = split(p);
        entries.insert(
            path.key(),
            Entry {
                path,
                kind,
                meta: m(*size, *secs),
            },
        );
    }
    let paths: Vec<RelPath> = entries.values().map(|e| e.path.clone()).collect();
    for p in paths {
        let mut cur = p.parent();
        while let Some(dir) = cur.filter(|d| !d.as_str().is_empty()) {
            entries.entry(dir.key()).or_insert_with(|| Entry {
                path: dir.clone(),
                kind: Kind::Dir,
                meta: m(0, 0),
            });
            cur = dir.parent();
        }
    }
    Tree {
        root: PathBuf::from("root"),
        entries,
        blocked: BTreeMap::new(),
        tmp_leftovers: Vec::new(),
        holds_excluded: Default::default(),
    }
}

pub fn tree(spec: &[(&str, u64, i64)]) -> Tree {
    let owned: Vec<(String, u64, i64)> = spec.iter().map(|&(p, s, t)| (p.into(), s, t)).collect();
    tree_owned(&owned)
}

pub fn blocked(mut t: Tree, path: &str, reason: BlockReason) -> Tree {
    let path = RelPath::new(path);
    t.blocked.insert(path.key(), Blocked { path, reason });
    t
}

/// The same meta on both sides, written by Two-way, so every mode uses it.
pub fn state_of(spec: &[(&str, u64, i64)]) -> PairState {
    let t = tree(spec);
    PairState {
        written_by: crate::model::Mode::TwoWay,
        entries: t
            .entries
            .into_iter()
            .map(|(k, e)| {
                let entry = StateEntry {
                    path: e.path,
                    kind: e.kind,
                    left: e.meta,
                    right: e.meta,
                };
                (k, entry)
            })
            .collect(),
        exact: true,
    }
}

pub fn act(c: &Comparison, path: &str) -> (Action, Option<Note>) {
    let it = c
        .items
        .get(&key(path))
        .unwrap_or_else(|| panic!("no item for {path}"));
    (it.action, it.note.clone())
}

/// A run report whose outcome for each op comes from `f`.
pub fn report(plan: &Plan, f: impl Fn(&Op) -> OpOutcome) -> RunReport {
    let now = chrono::Local::now();
    RunReport {
        outcomes: plan.ops.iter().map(f).collect(),
        end: RunEnd::Completed,
        counts: Default::default(),
        problems: Vec::new(),
        bytes_copied: 0,
        restore_dirs: PerSide::new(None, None),
        moved_aside: Default::default(),
        copied_instead: Default::default(),
        old_stays: Default::default(),
        checked: 0,
        kept_anyway: 0,
        started: now,
        finished: now,
        log_path: None,
        state_error: None,
    }
}

/// The state's key strings, in order.
pub fn keys_of(s: &PairState) -> Vec<String> {
    s.entries.keys().map(|k| k.as_str().to_string()).collect()
}
