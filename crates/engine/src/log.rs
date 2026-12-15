//! The run log: one text file per sync, listing every operation and how it ended.

use crate::engine::Compared;
use crate::exec::{OpOutcome, RunReport};
use crate::plan::Plan;
use std::fmt::Write as _;
use std::io::{self, Write as _};
use std::path::Path;

/// Writes the log of one run to `path`:
///
/// ```text
/// From: <left folder>
/// To: <right folder>
/// Mode: Mirror
/// Started: 2026-12-15 14:03:27
/// <op><TAB><outcome>
/// Result: Completed
/// ```
///
/// One `<op><TAB><outcome>` line per op, in plan order. The op is as
/// `OpKind` displays it (`copy L->R a.txt`), the outcome `done`,
/// `skipped: InUse (<detail>)` or `not run`. Never replaces an existing file:
/// fails with `AlreadyExists` instead.
pub fn write_log(path: &Path, c: &Compared, plan: &Plan, report: &RunReport) -> io::Result<()> {
    let mut text = String::new();
    let _ = writeln!(text, "From: {}", c.sides.left.path.display());
    let _ = writeln!(text, "To: {}", c.sides.right.path.display());
    let _ = writeln!(text, "Mode: {:?}", c.mode);
    let _ = writeln!(
        text,
        "Started: {}",
        report.started.format("%Y-%m-%d %H:%M:%S")
    );
    for op in &plan.ops {
        let outcome = match &report.outcomes[op.id] {
            OpOutcome::Done => "done".to_string(),
            OpOutcome::Skipped { kind, detail } => format!("skipped: {kind:?} ({detail})"),
            OpOutcome::NotRun => "not run".to_string(),
        };
        let _ = writeln!(text, "{}\t{outcome}", op.kind);
    }
    let _ = writeln!(text, "Result: {:?}", report.end);
    let mut file = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()
}
