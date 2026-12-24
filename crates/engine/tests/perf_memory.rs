//! Memory check for the compare step. Ignored by default; run in release mode:
//! `cargo test -p filesync-engine --release --test perf_memory -- --ignored --nocapture`
//! It has its own binary because it installs a counting global allocator.

use filesync_engine::Selection;
use filesync_engine::compare::compare;
use filesync_engine::model::{Entry, Kind, Meta, Mode};
use filesync_engine::paths::RelPath;
use filesync_engine::scan::Tree;
use filesync_engine::summary::summarize;
use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

struct Counting;

fn grow(by: usize) {
    let now = CURRENT.fetch_add(by, Ordering::SeqCst) + by;
    PEAK.fetch_max(now, Ordering::SeqCst);
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            grow(l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        CURRENT.fetch_sub(l.size(), Ordering::SeqCst);
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc_zeroed(l) };
        if !p.is_null() {
            grow(l.size());
        }
        p
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        let q = unsafe { System.realloc(p, l, new) };
        if !q.is_null() {
            if new >= l.size() {
                grow(new - l.size());
            } else {
                CURRENT.fetch_sub(l.size() - new, Ordering::SeqCst);
            }
        }
        q
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

/// A tree built from its public fields; `testutil` is not visible here.
fn tree_from(files: &[(String, u64, i64)]) -> Tree {
    let mut entries = BTreeMap::new();
    for (path, size, mtime_s) in files {
        let p = RelPath::new(path);
        let e = Entry {
            path: p.clone(),
            kind: Kind::File,
            meta: Meta {
                size: *size,
                mtime_ns: mtime_s * 1_000_000_000,
                readonly: false,
                hidden: false,
            },
        };
        entries.insert(p.key(), e);
    }
    Tree {
        root: "root".into(),
        entries,
        blocked: BTreeMap::new(),
        tmp_leftovers: Vec::new(),
        holds_excluded: Default::default(),
    }
}

#[test]
#[ignore]
fn compare_a_million_files_stays_under_1_gib() {
    let mk = |v: i64| {
        (0..1_000_000)
            .map(|i| (format!("d{}/f{i}.jpg", i / 1000), 1_000u64, v))
            .collect::<Vec<_>>()
    };
    // Measure the peak of the whole run, inputs included.
    let t = Instant::now();
    let c = compare(Mode::Mirror, tree_from(&mk(100)), tree_from(&mk(200)), None);
    let compared = t.elapsed();
    let t = Instant::now();
    let s = summarize(&c, &Selection::default());
    println!(
        "compare took {compared:?}, summarize took {:?}, {} items",
        t.elapsed(),
        c.items.len()
    );
    drop(s);
    let peak = PEAK.load(Ordering::SeqCst);
    println!("peak {peak} bytes ({:.0} MiB)", peak as f64 / 1048576.0);
    assert!(peak < 1 << 30, "peak {peak} bytes");
}
