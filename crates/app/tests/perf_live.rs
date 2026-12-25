//! How much watching a large sync costs. Ignored by default; run in release
//! mode:
//! `cargo test -p filesync-app --release --test perf_live -- --ignored --nocapture`

use filesync_app::live::LiveRun;
use filesync_app::progress::ProgressSink;
use filesync_app::views::{LogFilter, LogQuery};
use filesync_engine::model::Meta;
use filesync_engine::plan::Op;
use filesync_engine::{Event, EventSink, OpKind, OpOutcome, Plan, RelPath, RunEnd, Side};
use std::sync::Arc;
use std::time::{Duration, Instant};

const OPS: usize = 1_000_000;
const FOLDERS: usize = 20_000;

/// Runs `f`, prints how long it took, and returns that.
fn timed<T>(what: &str, f: impl FnOnce() -> T) -> (T, Duration) {
    let t = Instant::now();
    let out = f();
    let took = t.elapsed();
    println!("{what}: {took:?}");
    (out, took)
}

#[test]
#[ignore]
fn a_million_files_can_be_watched() {
    let size = 10_000;
    let ops = (0..OPS)
        .map(|id| {
            let folder = id * FOLDERS / OPS;
            let path = RelPath::new(&format!(
                "area {:02}/project {folder:05}/files/file {id:07}.txt",
                folder % 40
            ));
            Op {
                id,
                key: path.key(),
                old: None,
                kind: OpKind::Copy {
                    from: Side::Left,
                    path,
                    replace: None,
                    expect: Meta {
                        size,
                        mtime_ns: 0,
                        readonly: false,
                        hidden: false,
                    },
                },
            }
        })
        .collect();
    let plan = Arc::new(Plan {
        ops,
        bytes_total: OPS as u64 * size,
    });
    let live = Arc::new(LiveRun::default());
    let sink = ProgressSink::new(Arc::clone(&live), Box::new(|_| {}));
    let (_, took) = timed("taking the plan", || sink.planned(&plan));
    assert!(took < Duration::from_secs(5), "{took:?}");
    sink.emit(Event::Started {
        ops: OPS,
        bytes_total: plan.bytes_total,
        check_total: 0,
    });

    let half = OPS / 2;
    let copy = |ids: std::ops::Range<usize>| {
        for op in ids {
            sink.emit(Event::OpStarted {
                op,
                path: plan.ops[op].kind.path().clone(),
            });
            sink.emit(Event::Bytes {
                op,
                op_done: size,
                done: (op as u64 + 1) * size,
            });
            sink.emit(Event::OpFinished {
                op,
                outcome: OpOutcome::Done,
            });
        }
    };
    let (_, first) = timed("events of 500,000 files", || copy(0..half));
    let search = |search: &str, filter| LogQuery {
        search: search.into(),
        filter,
        offset: Some(100_000),
        limit: 500,
    };
    let open: Vec<RelPath> = (0..40)
        .map(|n| RelPath::new(&format!("area {n:02}")))
        .collect();
    let slowest = [
        timed("folders, 40 of 500 open", || {
            live.folders(&open, 10_000, 500)
        })
        .1,
        timed("log", || live.log(&search("", LogFilter::All))).1,
        timed("new search", || live.log(&search("file", LogFilter::All))).1,
        timed("same search", || live.log(&search("file", LogFilter::All))).1,
        timed("speed", || live.speed(Instant::now())).1,
    ]
    .into_iter()
    .max()
    .unwrap();
    assert!(slowest < Duration::from_millis(100), "{slowest:?}");
    let (_, second) = timed("events of the other 500,000", || copy(half..OPS));
    assert!(first + second < Duration::from_secs(5));
    let (_, took) = timed("the end", || {
        sink.emit(Event::Finished {
            end: RunEnd::Completed,
        })
    });
    assert!(took < Duration::from_millis(100), "{took:?}");
    assert_eq!(live.log(&search("", LogFilter::All)).total as usize, OPS);
}
