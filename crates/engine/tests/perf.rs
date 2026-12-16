//! Performance checks. Ignored by default; run in release mode:
//! `cargo test -p filesync-engine --release --test perf -- --ignored --nocapture`

mod support;

use std::time::{Duration, Instant};
use support::*;

#[test]
#[ignore]
fn scan_100k_files_takes_seconds() {
    let d = tempfile::tempdir().unwrap();
    let t = Instant::now();
    for i in 0..100_000 {
        write_file(d.path(), &format!("d{}/f{i}", i / 1000), b"x", T0);
    }
    println!("created 100000 files in {:?}", t.elapsed());

    let t = Instant::now();
    let tree = scan_ok(d.path());
    let took = t.elapsed();
    println!("scan of 100000 files took {took:?}");
    assert_eq!(tree.file_count(), 100_000);
    assert!(took < Duration::from_secs(10), "{took:?}");
}
