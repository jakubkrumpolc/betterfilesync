use super::*;
use crate::views::{LiveFolderState, LiveFolderView, LogFilter, LogPage, LogQuery, LogRowView};
use filesync_engine::model::Meta;
use filesync_engine::plan::Op;
use filesync_engine::{Kind, OpOutcome, RelPath};

fn op(id: usize, key: &str, kind: OpKind) -> Op {
    Op {
        id,
        key: RelPath::new(key).key(),
        kind,
        old: None,
    }
}

fn copy(path: &str, size: u64) -> OpKind {
    OpKind::Copy {
        from: Side::Left,
        path: RelPath::new(path),
        replace: None,
        expect: Meta {
            size,
            mtime_ns: 0,
            readonly: false,
            hidden: false,
        },
    }
}

fn moved(from: &str, path: &str, size: u64) -> OpKind {
    let OpKind::Copy { path, expect, .. } = copy(path, size) else {
        unreachable!();
    };
    OpKind::Move {
        on: Side::Right,
        from: RelPath::new(from),
        path,
        expect,
        remove_old: true,
    }
}

fn remove(path: &str, kind: Kind) -> OpKind {
    OpKind::Remove {
        on: Side::Right,
        path: RelPath::new(path),
        kind,
    }
}

fn mkdir(path: &str) -> OpKind {
    OpKind::CreateDir {
        on: Side::Right,
        path: RelPath::new(path),
    }
}

fn plan(kinds: Vec<OpKind>) -> Arc<Plan> {
    let ops: Vec<Op> = kinds
        .into_iter()
        .enumerate()
        .map(|(id, kind)| {
            let key = kind.path().as_str().to_string();
            op(id, &key, kind)
        })
        .collect();
    let bytes_total = ops.iter().map(|o| copy_size(&o.kind).unwrap_or(0)).sum();
    Arc::new(Plan { ops, bytes_total })
}

/// A run on a clock set by hand.
struct Probe {
    live: LiveRun,
    now: Instant,
    done: u64,
}

impl Probe {
    fn new(plan: Arc<Plan>) -> Probe {
        Probe::checking(plan, 0)
    }

    fn checking(plan: Arc<Plan>, check_total: u64) -> Probe {
        let live = LiveRun::default();
        let now = Instant::now();
        live.planned(&plan);
        let mut p = Probe { live, now, done: 0 };
        p.send(Event::Started {
            ops: plan.ops.len(),
            bytes_total: plan.bytes_total,
            check_total,
        });
        p
    }

    fn send(&mut self, e: Event) {
        self.live.lock().apply(e, self.now);
    }

    fn start(&mut self, op: usize) {
        self.send(Event::OpStarted {
            op,
            path: RelPath::new("unused"),
        });
    }

    /// `op` has now written `op_done`, `more` of them new.
    fn bytes(&mut self, op: usize, op_done: u64, more: u64) {
        self.done += more;
        self.send(Event::Bytes {
            op,
            op_done,
            done: self.done,
        });
    }

    fn end(&mut self, op: usize, outcome: OpOutcome) {
        self.send(Event::OpFinished { op, outcome });
    }

    /// Copies all of `op`, which has `size` bytes.
    fn copied(&mut self, op: usize, size: u64) {
        self.start(op);
        self.bytes(op, size, size);
        self.end(op, OpOutcome::Done);
    }

    fn wait(&mut self, seconds: u64) {
        self.now += Duration::from_secs(seconds);
    }

    fn view(&self) -> ProgressView {
        self.live.lock().view(self.now)
    }

    fn folders(&self, open: &[&str]) -> Vec<LiveFolderView> {
        let open: Vec<RelPath> = open.iter().map(|p| RelPath::new(p)).collect();
        self.live.folders(&open, 0, 100).rows
    }

    fn log(&self, search: &str, filter: LogFilter) -> LogPage {
        self.live.log(&LogQuery {
            search: search.into(),
            filter,
            offset: Some(0),
            limit: 100,
        })
    }
}

fn skipped(kind: ProblemKind) -> OpOutcome {
    OpOutcome::Skipped {
        kind,
        detail: "why".into(),
    }
}

fn paths(rows: &[LogRowView]) -> Vec<&str> {
    rows.iter().map(|r| r.path.as_str()).collect()
}

/// `docs` (new), two files in it, one in `docs/old`, one in `Assets`, one at
/// the top.
fn tree_plan() -> Arc<Plan> {
    plan(vec![
        mkdir("docs"),
        copy("Assets/logo.png", 40),
        copy("docs/a.txt", 10),
        copy("docs/b.txt", 20),
        copy("docs/old/c.txt", 30),
        copy("readme.md", 5),
    ])
}

#[test]
fn folders_come_in_order_with_their_totals() {
    let p = Probe::new(tree_plan());
    let rows = p.folders(&[]);
    let seen: Vec<_> = rows
        .iter()
        .map(|r| {
            (
                r.name.as_str(),
                r.files,
                r.bytes,
                r.has_subfolders,
                r.loose_files,
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("Assets", 1, 40, false, false),
            ("docs", 3, 60, true, false),
            ("", 1, 5, false, true),
        ]
    );
    assert!(rows.iter().all(|r| r.state == LiveFolderState::Waiting));
    assert_eq!(rows[1].path, "docs");
}

#[test]
fn an_open_folder_shows_what_is_in_it() {
    let p = Probe::new(tree_plan());
    // However it is spelled.
    let rows = p.folders(&["DOCS"]);
    let seen: Vec<_> = rows
        .iter()
        .map(|r| (r.path.as_str(), r.level, r.loose_files, r.open, r.files))
        .collect();
    assert_eq!(
        seen,
        [
            ("Assets", 1, false, false, 1),
            ("docs", 1, false, true, 3),
            (r"docs\old", 2, false, false, 1),
            ("docs", 2, true, false, 2),
            ("", 1, true, false, 1),
        ]
    );
}

#[test]
fn folder_pages_are_cut_from_the_open_list() {
    let p = Probe::new(tree_plan());
    let open = [RelPath::new("docs")];
    let all = p.live.folders(&open, 0, 100);
    assert_eq!(all.total, 5);
    for offset in 0..6 {
        let page = p.live.folders(&open, offset, 2);
        assert_eq!(page.total, 5);
        let to = (offset + 2).min(5) as usize;
        assert_eq!(page.rows, all.rows[(offset as usize).min(to)..to]);
    }
}

#[test]
fn progress_goes_up_the_tree() {
    let mut p = Probe::new(tree_plan());
    p.start(4);
    p.bytes(4, 12, 12);
    let docs = &p.folders(&["docs"])[1..3];
    assert_eq!((docs[0].bytes_done, docs[0].files_done), (12, 0));
    assert_eq!((docs[1].bytes_done, docs[1].files_done), (12, 0));
    assert_eq!(docs[1].state, LiveFolderState::Running);
    p.bytes(4, 30, 18);
    p.end(4, OpOutcome::Done);
    let docs = &p.folders(&["docs"])[1..3];
    assert_eq!((docs[0].bytes_done, docs[0].files_done), (30, 1));
    assert_eq!(docs[0].state, LiveFolderState::Running);
    assert_eq!(docs[1].state, LiveFolderState::Done);
    p.start(0);
    p.end(0, OpOutcome::Done);
    p.copied(2, 10);
    p.copied(3, 20);
    let docs = &p.folders(&[])[1];
    assert_eq!((docs.bytes_done, docs.files_done), (60, 3));
    assert_eq!(docs.state, LiveFolderState::Done);
}

#[test]
fn a_new_folder_waits_until_its_files_are_reached() {
    // All folders are created before the first copy.
    let mut p = Probe::new(plan(vec![
        mkdir("a"),
        mkdir("b"),
        mkdir("empty"),
        copy("a/1", 10),
        copy("b/2", 10),
    ]));
    let states = |p: &Probe| p.folders(&[]).iter().map(|f| f.state).collect::<Vec<_>>();
    use LiveFolderState::{Done, Running, Waiting};
    p.start(0);
    assert_eq!(states(&p), [Waiting, Waiting, Waiting]);
    p.end(0, OpOutcome::Done);
    for op in [1, 2] {
        p.start(op);
        p.end(op, OpOutcome::Done);
    }
    assert_eq!(states(&p), [Waiting, Waiting, Done]);
    p.start(3);
    assert_eq!(states(&p), [Running, Waiting, Done]);
    p.bytes(3, 10, 10);
    p.end(3, OpOutcome::Done);
    assert_eq!(states(&p), [Done, Waiting, Done]);
}

#[test]
fn bytes_never_count_twice() {
    // A copy that runs again reports nothing until it passes its mark.
    let mut p = Probe::new(plan(vec![copy("a/x", 100)]));
    p.start(0);
    p.bytes(0, 60, 60);
    p.send(Event::ConnectionLost { side: Side::Right });
    p.send(Event::ConnectionBack { side: Side::Right });
    p.bytes(0, 100, 40);
    p.end(0, OpOutcome::Done);
    assert_eq!(p.folders(&[])[0].bytes_done, 100);
    assert_eq!((p.view().bytes_done, p.view().bytes_left), (100, 0));
}

#[test]
fn checking_is_work_of_its_own() {
    let mut p = Probe::checking(plan(vec![copy("a/x", 100), copy("a/y", 50)]), 150);
    let checks = |p: &Probe| {
        let v = p.view();
        (v.check_total, v.check_done, v.check_left)
    };
    let file = |p: &Probe| {
        let f = p.view().active.remove(0);
        (f.done, f.size, f.checking)
    };
    p.start(0);
    p.bytes(0, 100, 100);
    assert_eq!((checks(&p), file(&p)), ((150, 0, 150), (100, 100, false)));
    p.send(Event::Checking { op: 0, done: 0 });
    assert_eq!(file(&p), (0, 100, true));
    p.send(Event::Checking { op: 0, done: 60 });
    assert_eq!((checks(&p), file(&p)), ((150, 60, 90), (60, 100, true)));
    p.end(0, OpOutcome::Done);
    assert_eq!(checks(&p), (150, 100, 50));
    // What a skipped file is not checked for is not left to do either.
    p.start(1);
    p.end(1, skipped(ProblemKind::InUse));
    assert_eq!(checks(&p), (150, 100, 0));
}

#[test]
fn a_file_is_checked_before_it_is_moved() {
    let mut p = Probe::checking(plan(vec![moved("a/x", "b/x", 100)]), 100);
    p.start(0);
    p.send(Event::Checking { op: 0, done: 40 });
    let f = &p.view().active[0];
    assert_eq!(
        (f.action, f.done, f.size, f.checking),
        (LogAction::Move, 40, 100, true)
    );
    // It was another file.
    p.send(Event::CopiesInstead { op: 0 });
    let f = &p.view().active[0];
    assert_eq!((f.action, f.size, f.checking), (LogAction::Copy, 0, false));
}

#[test]
fn a_skipped_file_settles_its_bytes() {
    let mut p = Probe::new(plan(vec![copy("a/x", 100), copy("a/y", 50)]));
    p.start(0);
    p.bytes(0, 30, 30);
    assert_eq!(p.view().bytes_left, 120);
    p.end(0, skipped(ProblemKind::InUse));
    let v = p.view();
    assert_eq!(
        (v.bytes_left, v.bytes_done, v.files_done, v.problems),
        (50, 30, 1, 1)
    );
    p.copied(1, 50);
    let row = &p.folders(&[])[0];
    assert_eq!(row.state, LiveFolderState::Done);
    assert_eq!((row.problems, row.files_done, row.bytes_done), (1, 2, 80));
    assert_eq!(p.view().bytes_left, 0);
}

#[test]
fn files_count_copies_and_removed_files_only() {
    let mut p = Probe::new(plan(vec![
        remove("old/x", Kind::File),
        remove("old", Kind::Dir),
        mkdir("new"),
        copy("new/y", 1),
    ]));
    assert_eq!((p.view().files_total, p.view().ops_total), (2, 4));
    p.start(0);
    p.end(0, OpOutcome::Done);
    p.start(1);
    p.end(1, OpOutcome::Done);
    assert_eq!((p.view().files_done, p.view().ops_done), (1, 2));
    let old = &p.folders(&[])[1];
    assert_eq!((old.name.as_str(), old.files), ("old", 1));
    assert_eq!(old.state, LiveFolderState::Done);
}

#[test]
fn the_log_is_in_the_order_things_finish() {
    let mut p = Probe::new(tree_plan());
    assert_eq!(p.log("", LogFilter::All).total, 0);
    p.start(0);
    p.end(0, OpOutcome::Done);
    p.start(1);
    p.start(2);
    p.end(2, OpOutcome::Done);
    p.end(1, skipped(ProblemKind::AccessDenied));
    let page = p.log("", LogFilter::All);
    assert_eq!(
        paths(&page.rows),
        ["docs", r"docs\a.txt", r"Assets\logo.png"]
    );
    assert_eq!((page.total, page.problems, page.not_done), (3, 1, 0));
    assert_eq!(page.rows[0].action, LogAction::CreateFolder);
    assert_eq!((page.rows[0].size, page.rows[1].size), (None, Some(10)));
    assert_eq!(page.rows[1].result, LogResult::Done);
    assert_eq!(page.rows[1].to, Side::Right);
    assert_eq!(
        page.rows[2].result,
        LogResult::Skipped {
            kind: ProblemKind::AccessDenied,
            detail: "why".into()
        }
    );
}

#[test]
fn the_log_can_be_searched_and_filtered_while_it_grows() {
    let mut p = Probe::new(tree_plan());
    p.start(2);
    p.end(2, OpOutcome::Done);
    assert_eq!(
        paths(&p.log(r"DOCS\", LogFilter::All).rows),
        [r"docs\a.txt"]
    );
    assert_eq!(p.log("", LogFilter::Problems).total, 0);
    p.start(5);
    p.end(5, skipped(ProblemKind::InUse));
    p.start(3);
    p.end(3, skipped(ProblemKind::InUse));
    assert_eq!(
        paths(&p.log("docs", LogFilter::All).rows),
        [r"docs\a.txt", r"docs\b.txt"]
    );
    assert_eq!(
        paths(&p.log("", LogFilter::Problems).rows),
        ["readme.md", r"docs\b.txt"]
    );
    for _ in 0..2 {
        // Asked again, it finds the same and not everything twice.
        assert_eq!(
            paths(&p.log("read", LogFilter::Problems).rows),
            ["readme.md"]
        );
    }
    let page = p.live.log(&LogQuery {
        search: "docs".into(),
        filter: LogFilter::All,
        offset: Some(1),
        limit: 5,
    });
    assert_eq!((page.total, paths(&page.rows)), (2, vec![r"docs\b.txt"]));
}

#[test]
fn the_newest_log_rows_can_be_asked_for() {
    let mut p = Probe::new(tree_plan());
    for op in 0..4 {
        p.start(op);
        p.end(op, OpOutcome::Done);
    }
    let all = p.log("", LogFilter::All);
    let newest = |limit| {
        p.live.log(&LogQuery {
            search: String::new(),
            filter: LogFilter::All,
            offset: None,
            limit,
        })
    };
    let page = newest(2);
    assert_eq!(page.offset, all.total - 2);
    assert_eq!(page.rows, all.rows[all.rows.len() - 2..]);
    let page = newest(100);
    assert_eq!((page.offset, page.rows), (0, all.rows));
}

#[test]
fn a_keep_both_copy_is_found_by_the_name_it_shows() {
    let named = op(0, "a.txt", copy("a (from HOMENAS).txt", 1));
    let mut p = Probe::new(Arc::new(Plan {
        ops: vec![named],
        bytes_total: 1,
    }));
    p.copied(0, 1);
    assert_eq!(p.log("homenas", LogFilter::All).total, 1);
}

#[test]
fn a_stopped_run_lists_the_rest_as_not_done() {
    let mut p = Probe::new(tree_plan());
    p.start(0);
    p.end(0, OpOutcome::Done);
    p.copied(1, 40);
    p.start(2);
    // Cancelled halfway.
    p.end(2, OpOutcome::NotRun);
    assert_eq!(p.view().files_done, 1);
    p.send(Event::Finished {
        end: RunEnd::Cancelled,
    });
    let all = p.log("", LogFilter::All);
    assert_eq!((all.total, all.not_done), (6, 4));
    assert_eq!(
        paths(&p.log("", LogFilter::NotDone).rows),
        [r"docs\a.txt", r"docs\b.txt", r"docs\old\c.txt", "readme.md"]
    );
    let states: Vec<_> = p.folders(&[]).iter().map(|r| r.state).collect();
    use LiveFolderState::{Done, NotDone};
    assert_eq!(states, [Done, NotDone, NotDone]);
}

#[test]
fn a_file_held_back_by_an_earlier_problem_counts_as_handled() {
    let mut p = Probe::new(plan(vec![
        remove("a", Kind::Dir),
        copy("a", 10),
        copy("b", 1),
    ]));
    p.start(0);
    p.end(0, skipped(ProblemKind::InUse));
    // Never started.
    p.end(1, OpOutcome::NotRun);
    p.copied(2, 1);
    p.send(Event::Finished {
        end: RunEnd::Completed,
    });
    assert_eq!((p.view().files_done, p.view().files_total), (2, 2));
    let page = p.log("", LogFilter::NotDone);
    assert_eq!((page.total, page.problems), (1, 1));
}

#[test]
fn a_folder_with_a_held_back_file_is_not_done() {
    let mut p = Probe::new(plan(vec![
        remove("x/a", Kind::Dir),
        copy("x/a", 10),
        copy("x/b", 1),
    ]));
    p.start(0);
    p.end(0, skipped(ProblemKind::InUse));
    p.end(1, OpOutcome::NotRun);
    p.copied(2, 1);
    p.send(Event::Finished {
        end: RunEnd::Completed,
    });
    let rows: Vec<_> = p
        .folders(&["x"])
        .into_iter()
        .map(|f| (f.path, f.loose_files, f.problems, f.state))
        .collect();
    use LiveFolderState::{Done, NotDone};
    assert_eq!(
        rows,
        [
            // Its problem says it already.
            ("x".to_string(), false, 1, Done),
            ("x\\a".to_string(), false, 1, Done),
            ("x".to_string(), true, 0, NotDone),
        ]
    );
}

#[test]
fn a_folder_kept_because_it_holds_something_is_no_problem() {
    let mut p = Probe::new(plan(vec![remove("a", Kind::Dir)]));
    p.start(0);
    p.end(0, skipped(ProblemKind::NotEmpty));
    let page = p.log("", LogFilter::All);
    assert_eq!((page.problems, p.view().problems), (0, 0));
    assert_eq!(page.rows[0].result, LogResult::Kept);
    assert_eq!(page.rows[0].action, LogAction::RemoveFolder);
}

#[test]
fn each_file_being_copied_keeps_its_place() {
    let mut p = Probe::new(tree_plan());
    let shown = |p: &Probe| -> Vec<(u32, String, u64, u64)> {
        let active = p.view().active;
        active
            .into_iter()
            .map(|a| (a.slot, a.path, a.done, a.size))
            .collect()
    };
    p.start(1);
    p.start(2);
    p.bytes(2, 4, 4);
    let b = (1, r"docs\a.txt".to_string(), 4, 10);
    assert_eq!(
        shown(&p),
        [(0, r"Assets\logo.png".to_string(), 0, 40), b.clone()]
    );
    p.end(1, OpOutcome::Done);
    assert_eq!(shown(&p), std::slice::from_ref(&b));
    p.start(3);
    assert_eq!(shown(&p), [(0, r"docs\b.txt".to_string(), 0, 20), b]);
}

#[test]
fn of_many_files_at_once_the_largest_are_shown() {
    let sizes = [1, 2, 3, 4, 5, 900, 6];
    let files = sizes.iter().map(|&s| copy(&format!("f{s}"), s)).collect();
    let mut p = Probe::new(plan(files));
    let shown = |p: &Probe| -> Vec<(u32, u64)> {
        let active = p.view().active;
        active.into_iter().map(|a| (a.slot, a.size)).collect()
    };
    (0..7).for_each(|op| p.start(op));
    assert_eq!(shown(&p), [(0, 1), (1, 2), (2, 3), (3, 4)]);
    // The large one takes the first place that is free, and keeps it.
    p.end(1, OpOutcome::Done);
    assert_eq!(shown(&p), [(0, 1), (1, 900), (2, 3), (3, 4)]);
    // One that ended before it was shown never is.
    p.end(6, OpOutcome::Done);
    p.end(0, OpOutcome::Done);
    p.end(2, OpOutcome::Done);
    assert_eq!(shown(&p), [(0, 5), (1, 900), (3, 4)]);
    p.end(5, OpOutcome::Done);
    assert_eq!(shown(&p), [(0, 5), (3, 4)]);
}

#[test]
fn time_leaves_out_pauses_and_waits() {
    let mut p = Probe::new(plan(vec![copy("a", 10)]));
    p.wait(3);
    p.send(Event::Paused);
    p.wait(100);
    assert_eq!(p.view().seconds, 3.0);
    p.send(Event::Resumed);
    p.wait(2);
    p.send(Event::ConnectionLost { side: Side::Right });
    p.wait(50);
    // Paused and resumed during the wait: still waiting.
    p.send(Event::Paused);
    p.send(Event::Resumed);
    p.wait(50);
    p.send(Event::ConnectionBack { side: Side::Right });
    p.wait(1);
    p.send(Event::Finished {
        end: RunEnd::Completed,
    });
    p.wait(9);
    assert_eq!(p.view().seconds, 6.0);
}

#[test]
fn speed_is_kept_in_whole_buckets() {
    let mut p = Probe::new(plan(vec![copy("a", 1_000_000)]));
    assert_eq!(p.live.speed(p.now).bytes, Vec::<u64>::new());
    p.bytes(0, 5, 5);
    p.wait(1);
    p.bytes(0, 12, 7);
    // The second under way is not shown yet.
    assert_eq!(p.live.speed(p.now).bytes, [5]);
    // Nothing for two seconds is a speed of 0.
    p.wait(3);
    let v = p.live.speed(p.now);
    assert_eq!((v.bucket_seconds, v.bytes), (1, vec![5, 7, 0, 0]));
}

#[test]
fn a_long_run_gets_wider_buckets() {
    let mut p = Probe::new(plan(vec![copy("a", 1_000_000)]));
    for i in 1..=300 {
        p.bytes(0, i, 1);
        p.wait(1);
    }
    let v = p.live.speed(p.now);
    assert_eq!(v.bucket_seconds, 4);
    assert_eq!(v.bytes, vec![4; 75]);
    // A day without a byte, as during a very slow copy, still fits.
    p.wait(86_400);
    let v = p.live.speed(p.now);
    assert!(v.bytes.len() <= 120, "{}", v.bytes.len());
    assert_eq!(v.bytes.iter().sum::<u64>(), 300);
}

#[test]
fn before_a_plan_there_is_nothing_to_show() {
    let live = LiveRun::default();
    assert_eq!(live.folders(&[], 0, 10).total, 0);
    assert_eq!(live.speed(Instant::now()).bytes, Vec::<u64>::new());
    let q = LogQuery {
        search: "x".into(),
        filter: LogFilter::Problems,
        offset: Some(0),
        limit: 10,
    };
    assert_eq!(live.log(&q).total, 0);
}
