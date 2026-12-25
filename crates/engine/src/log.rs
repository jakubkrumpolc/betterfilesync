//! The run log: one text file per sync, listing every operation and how it
//! ended. It is made to be read by people; [`LoggedRun`] reads it back.

use crate::engine::Compared;
use crate::exec::{OpOutcome, RunEnd, RunReport};
use crate::fs::ProblemKind;
use crate::model::{Mode, Side};
use crate::paths::RelPath;
use crate::plan::{OpKind, Plan};
use chrono::{DateTime, Local, NaiveDateTime};
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const TIME_FORMAT: &str = "%Y-%m-%d %H:%M:%S";
const DONE: &str = "done";
/// A move that turned out to be another file.
const COPIED_INSTEAD: &str = "done (copied instead)";
const NOT_RUN: &str = "not run";
/// How a replacing copy ends in logs from before 0.3.0. They have no sizes.
/// Since then it is a `replace` line, as a file name can end like this too.
const REPLACE: &str = " (replace)";

/// Writes the log of one run to `path`:
///
/// ```text
/// From: <left folder>
/// To: <right folder>
/// Mode: Mirror
/// Started: 2026-12-15 14:03:27
/// <op><TAB><outcome>[<TAB><bytes>]
/// Result: Completed
/// ```
///
/// One line per op, in plan order. The op is as `OpKind` displays it
/// (`copy L->R a.txt`), but `replace L->R a.txt` for a copy that replaces, the
/// outcome `done`, `done (copied instead)`,
/// `skipped: InUse (<detail>)` or `not run`, and the bytes the size of the
/// file a copy or move is about. Never replaces an existing file: fails with
/// `AlreadyExists` instead.
pub fn write_log(path: &Path, c: &Compared, plan: &Plan, report: &RunReport) -> io::Result<()> {
    let mut text = String::new();
    let _ = writeln!(text, "From: {}", c.sides.left.path.display());
    let _ = writeln!(text, "To: {}", c.sides.right.path.display());
    let _ = writeln!(text, "Mode: {:?}", c.mode);
    let _ = writeln!(text, "Started: {}", report.started.format(TIME_FORMAT));
    for op in &plan.ops {
        let what = one_line(&op.kind.to_string());
        let what = match &op.kind {
            OpKind::Copy {
                replace: Some(_), ..
            } => what
                .strip_suffix(REPLACE)
                .unwrap_or(&what)
                .replacen("copy", "replace", 1),
            _ => what,
        };
        let _ = write!(text, "{what}\t");
        let _ = match &report.outcomes[op.id] {
            OpOutcome::Done if report.copied_instead.contains(&op.id) => {
                write!(text, "{COPIED_INSTEAD}")
            }
            OpOutcome::Done => write!(text, "{DONE}"),
            OpOutcome::Skipped { kind, detail } => {
                write!(text, "skipped: {kind:?} ({})", one_line(detail))
            }
            OpOutcome::NotRun => write!(text, "{NOT_RUN}"),
        };
        let _ = match &op.kind {
            OpKind::Copy { expect, .. } | OpKind::Move { expect, .. } => {
                writeln!(text, "\t{}", expect.size)
            }
            _ => writeln!(text),
        };
    }
    let _ = writeln!(text, "Result: {:?}", report.end);
    let mut file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}

/// A message from the system may hold line breaks, and so may a name that
/// Linux gave.
fn one_line(detail: &str) -> String {
    detail.replace(['\t', '\r', '\n'], " ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoggedAction {
    Copy,
    Replace,
    Move,
    Remove,
    RemoveFolder,
    CreateFolder,
    Rename,
}

/// One line of a log.
#[derive(Debug, Clone, PartialEq)]
pub struct LoggedOp {
    pub action: LoggedAction,
    /// The side it was done on.
    pub on: Side,
    /// As [`OpKind::path`]: the new path of a moved file.
    pub path: RelPath,
    /// For a moved file, the path it had.
    pub moved_from: Option<RelPath>,
    /// Copies and moves, in logs since 0.3.0.
    pub size: Option<u64>,
    pub outcome: OpOutcome,
}

/// A run as its log has it.
#[derive(Debug, Clone, PartialEq)]
pub struct LoggedRun {
    pub left: PathBuf,
    pub right: PathBuf,
    pub mode: Option<Mode>,
    pub started: Option<DateTime<Local>>,
    pub ops: Vec<LoggedOp>,
    /// `None` when the log ends before its last line.
    pub end: Option<RunEnd>,
}

impl LoggedRun {
    /// Fails with `InvalidData` for a file that is no run log.
    pub fn read(path: &Path) -> io::Result<LoggedRun> {
        let text = std::fs::read(path)?;
        LoggedRun::parse(&String::from_utf8_lossy(&text)).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "this is not a FastFileSync log")
        })
    }

    /// Lines it does not know are left out.
    fn parse(text: &str) -> Option<LoggedRun> {
        let mut lines = text.lines();
        let mut run = LoggedRun {
            left: lines.next()?.strip_prefix("From: ")?.into(),
            right: lines.next()?.strip_prefix("To: ")?.into(),
            mode: None,
            started: None,
            ops: Vec::new(),
            end: None,
        };
        for line in lines {
            if let Some((op, rest)) = line.split_once('\t') {
                run.ops.extend(parse_op(op, rest));
            } else if let Some(mode) = line.strip_prefix("Mode: ") {
                run.mode = [Mode::Mirror, Mode::Update, Mode::TwoWay]
                    .into_iter()
                    .find(|m| format!("{m:?}") == mode);
            } else if let Some(time) = line.strip_prefix("Started: ") {
                run.started = NaiveDateTime::parse_from_str(time, TIME_FORMAT)
                    .ok()
                    .and_then(|t| t.and_local_timezone(Local).earliest());
            } else if let Some(end) = line.strip_prefix("Result: ") {
                run.end = parse_end(end);
            }
        }
        Some(run)
    }
}

fn parse_end(end: &str) -> Option<RunEnd> {
    [
        RunEnd::Completed,
        RunEnd::Cancelled,
        RunEnd::DiskFull { side: Side::Left },
        RunEnd::DiskFull { side: Side::Right },
    ]
    .into_iter()
    .find(|e| format!("{e:?}") == end)
}

fn parse_side(letter: &str) -> Option<Side> {
    match letter {
        "L" => Some(Side::Left),
        "R" => Some(Side::Right),
        _ => None,
    }
}

/// `op` is what `OpKind` displays, `rest` the outcome and the size.
fn parse_op(op: &str, rest: &str) -> Option<LoggedOp> {
    let (verb, op) = op.split_once(' ')?;
    let (sides, path) = op.split_once(' ')?;
    let (outcome, size) = match rest.split_once('\t') {
        Some((outcome, size)) => (outcome, size.parse().ok()),
        None => (rest, None),
    };
    let (action, path, moved_from) = match verb {
        "copy" => match path.strip_suffix(REPLACE) {
            Some(path) if size.is_none() => (LoggedAction::Replace, path, None),
            _ => (LoggedAction::Copy, path, None),
        },
        "replace" => (LoggedAction::Replace, path, None),
        // No file name on Windows holds a `>`.
        "move" => {
            let (from, to) = path.split_once(" -> ")?;
            if outcome == COPIED_INSTEAD {
                (LoggedAction::Copy, to, None)
            } else {
                (LoggedAction::Move, to, Some(RelPath::new(from)))
            }
        }
        "rename" => (LoggedAction::Rename, path.split_once(" -> ")?.0, None),
        "mkdir" => (LoggedAction::CreateFolder, path, None),
        "remove" => match path.strip_suffix('/') {
            Some(path) => (LoggedAction::RemoveFolder, path, None),
            None => (LoggedAction::Remove, path, None),
        },
        _ => return None,
    };
    Some(LoggedOp {
        action,
        on: parse_side(sides.rsplit("->").next()?)?,
        path: RelPath::new(path),
        moved_from,
        size,
        outcome: parse_outcome(outcome)?,
    })
}

fn parse_outcome(outcome: &str) -> Option<OpOutcome> {
    match outcome {
        DONE | COPIED_INSTEAD => return Some(OpOutcome::Done),
        NOT_RUN => return Some(OpOutcome::NotRun),
        _ => {}
    }
    let (kind, detail) = outcome.strip_prefix("skipped: ")?.split_once(" (")?;
    let kind = [
        ProblemKind::SourceChanged,
        ProblemKind::InUse,
        ProblemKind::AccessDenied,
        ProblemKind::VerifyFailed,
        ProblemKind::NotEmpty,
        ProblemKind::InTheWay,
        ProblemKind::DiskFull,
    ]
    .into_iter()
    .find(|k| format!("{k:?}") == kind)
    .unwrap_or(ProblemKind::Other);
    Some(OpOutcome::Skipped {
        kind,
        detail: detail.strip_suffix(')').unwrap_or(detail).to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_from_before_0_3_still_reads() {
        let log = LoggedRun::parse(
            "From: C:\\Photos\nTo: \\\\nas\\media\\Photos\nMode: TwoWay\nStarted: 2026-12-20 18:04:05\n\
             rename R a.TXT -> A.txt\tdone\n\
             remove L old dir/\tskipped: NotEmpty (it (still) holds files)\n\
             copy R->L b (1).txt (replace)\tnot run\n\
             something new\twho knows\n\
             Result: DiskFull { side: Left }\n",
        )
        .unwrap();
        assert_eq!(log.left, Path::new("C:\\Photos"));
        assert_eq!(log.mode, Some(Mode::TwoWay));
        assert_eq!(log.end, Some(RunEnd::DiskFull { side: Side::Left }));
        assert_eq!(
            log.started.unwrap().format(TIME_FORMAT).to_string(),
            "2026-12-20 18:04:05"
        );
        let op = |action, on, path: &str, outcome| LoggedOp {
            action,
            on,
            path: RelPath::new(path),
            moved_from: None,
            size: None,
            outcome,
        };
        assert_eq!(
            log.ops,
            [
                op(LoggedAction::Rename, Side::Right, "a.TXT", OpOutcome::Done),
                op(
                    LoggedAction::RemoveFolder,
                    Side::Left,
                    "old dir",
                    OpOutcome::Skipped {
                        kind: ProblemKind::NotEmpty,
                        detail: "it (still) holds files".into()
                    }
                ),
                op(
                    LoggedAction::Replace,
                    Side::Left,
                    "b (1).txt",
                    OpOutcome::NotRun
                ),
            ]
        );
    }

    #[test]
    fn other_and_cut_off_files() {
        assert_eq!(LoggedRun::parse("an older log"), None);
        assert_eq!(LoggedRun::parse(""), None);
        let cut = LoggedRun::parse("From: a\nTo: b\nMode: Mirr").unwrap();
        assert_eq!((cut.mode, cut.end, cut.started), (None, None, None));
    }

    #[test]
    fn a_detail_never_breaks_the_line() {
        assert_eq!(one_line("a\r\nb\tc"), "a  b c");
    }
}
