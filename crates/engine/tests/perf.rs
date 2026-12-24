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

#[test]
#[ignore]
fn a_million_files_are_listed_quickly() {
    use filesync_engine::compare::compare;
    use filesync_engine::model::{Entry, Kind, Meta};
    use filesync_engine::scan::Tree;
    use filesync_engine::tree::{TreeQuery, query_tree};
    use filesync_engine::{Mode, RelPath, Selection};

    let empty = || Tree {
        root: Default::default(),
        entries: Default::default(),
        blocked: Default::default(),
        tmp_leftovers: Vec::new(),
        holds_excluded: Default::default(),
    };
    let mut left = empty();
    let mut add = |path: &str, kind| {
        let path = RelPath::new(path);
        let meta = Meta {
            size: 1,
            mtime_ns: 0,
            readonly: false,
            hidden: false,
        };
        left.entries.insert(path.key(), Entry { path, kind, meta });
    };
    for f in 0..20_000 {
        let area = format!("Area {:02}", f % 40);
        add(&area, Kind::Dir);
        add(&format!("{area}/Project {f:05}"), Kind::Dir);
        for i in 0..50 {
            let file = format!("{area}/Project {f:05}/File {i:02}.txt");
            add(&file, Kind::File);
        }
    }
    let cmp = compare(Mode::Mirror, left, empty(), None);
    let mut sel = Selection::default();
    sel.left_out.insert(RelPath::new("Area 07").key());

    let list = |what: &str, q: TreeQuery, total: usize| {
        let q = TreeQuery { limit: 200, ..q };
        let t = Instant::now();
        let page = query_tree(&cmp, &sel, &q);
        let took = t.elapsed();
        println!("{what}: {took:?}");
        assert_eq!(page.total, total);
        assert!(took < Duration::from_secs(1), "{took:?}");
    };
    let open = || TreeQuery {
        open: true,
        ..TreeQuery::default()
    };
    list("open, first page", open(), 1_020_040);
    let last = TreeQuery {
        offset: 1_019_900,
        ..open()
    };
    list("open, last page", last, 1_020_040);
    list("closed", TreeQuery::default(), 40);
    let search = TreeQuery {
        search: "file 07".into(),
        ..open()
    };
    list("search", search, 40_040);
}
