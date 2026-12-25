//! The text `filesync` prints: summary, warnings, guards and the closing block.

use crate::{fmt_bytes, plural};
use filesync_engine::{
    BlockReason, Compared, Guard, Mode, ProblemKind, RelPath, RunEnd, RunReport, Side, Summary,
    Warning,
};

/// The device's name, or `Unknown device` when the platform has none.
pub fn device_name(c: &Compared, side: Side) -> &str {
    let name = &c.sides.get(side).device.name;
    if name.is_empty() {
        "Unknown device"
    } else {
        name
    }
}

fn mode_label(mode: Mode) -> &'static str {
    match mode {
        Mode::Mirror => "Mirror",
        Mode::Update => "Update",
        Mode::TwoWay => "Two-way",
    }
}

/// `a, b, c` plus ` and N more` when `count` is more than the examples.
fn examples(first: &[RelPath], count: u64) -> String {
    let list: Vec<&str> = first.iter().map(RelPath::as_str).collect();
    let mut text = list.join(", ");
    let rest = count.saturating_sub(first.len() as u64);
    if rest > 0 {
        text.push_str(&format!(" and {rest} more"));
    }
    text
}

fn warning_line(c: &Compared, w: &Warning) -> String {
    match w {
        Warning::Removes {
            side,
            count,
            folders,
            first,
        } => {
            let mut what = Vec::new();
            if *count > 0 {
                what.push(plural(*count, "file", "files"));
            }
            if *folders > 0 {
                what.push(plural(*folders, "empty folder", "empty folders"));
            }
            format!(
                "Warning: {} will be removed from {}: {}",
                what.join(" and "),
                device_name(c, *side),
                examples(first, *count + *folders)
            )
        }
        Warning::ReplacesNewer { count, first } => format!(
            "Warning: {} on {} {} newer and will be replaced: {}",
            plural(*count, "file", "files"),
            device_name(c, Side::Right),
            if *count == 1 { "is" } else { "are" },
            examples(first, *count)
        ),
        Warning::Conflicts { count, first } => format!(
            "Warning: {} will be left alone: {}",
            plural(*count, "conflict", "conflicts"),
            examples(first, *count)
        ),
    }
}

fn skip_reason(reason: &BlockReason) -> String {
    match reason {
        BlockReason::Link => "a link; links are never followed".to_string(),
        BlockReason::NameClash => "another name here differs only in case or accents".to_string(),
        BlockReason::Unreadable { detail } => format!("can't be read: {detail}"),
    }
}

/// The compare result: both folders, the mode, the totals, the warnings and
/// the skipped paths.
pub fn summary_text(c: &Compared, s: &Summary) -> String {
    let t = &s.totals;
    let mut lines = vec![
        format!(
            "From: {}  {}",
            device_name(c, Side::Left),
            c.sides.left.path.display()
        ),
        format!(
            "To: {}  {}",
            device_name(c, Side::Right),
            c.sides.right.path.display()
        ),
        format!("Mode: {}", mode_label(c.mode)),
        format!("New: {} ({})", t.new.files, fmt_bytes(t.new.bytes)),
        format!(
            "Changed: {} ({})",
            t.changed.files,
            fmt_bytes(t.changed.bytes)
        ),
        format!("Remove: {} ({})", t.remove.files, fmt_bytes(t.remove.bytes)),
        format!("Same: {}", t.same.files),
    ];
    if t.moved.files > 0 {
        let line = format!("Moved: {} ({})", t.moved.files, fmt_bytes(t.moved.bytes));
        lines.insert(4, line);
    }
    let add = s.new_folders.left + s.new_folders.right;
    let remove = s.remove_folders.left + s.remove_folders.right;
    if add + remove > 0 {
        lines.push(format!("Folders: {add} to add, {remove} to remove"));
    }
    if c.mode == Mode::TwoWay {
        lines.push(format!("Conflicts: {}", t.conflicts));
    }
    lines.extend(s.warnings.iter().map(|w| warning_line(c, w)));
    let gone = s.old.left.files + s.old.right.files;
    if !c.keep_old && gone > 0 {
        let gone = plural(gone, "file", "files");
        lines.push(format!("Warning: {gone} will be deleted for good."));
    }
    if s.deleted_on_right > 0 {
        lines.push(format!(
            "Info: {} deleted on {} since last time won't be copied again.",
            plural(s.deleted_on_right, "file", "files"),
            device_name(c, Side::Right)
        ));
    }
    lines.extend(
        s.skipped
            .iter()
            .map(|b| format!("Skipped: {} ({})", b.path.as_str(), skip_reason(&b.reason))),
    );
    lines.join("\n")
}

/// One `Blocked:` line per blocking guard. Confirmation guards have none.
pub fn blocked_lines(c: &Compared, guards: &[Guard]) -> Vec<String> {
    guards
        .iter()
        .filter_map(|g| match g {
            Guard::EmptySourceMirror => Some(
                "Blocked: the From folder is empty. Mirroring it would remove everything in the To folder."
                    .to_string(),
            ),
            Guard::NotEnoughSpace { side, need, free } => Some(format!(
                "Blocked: not enough space on {}: needs {}, {} free.",
                device_name(c, *side),
                fmt_bytes(*need),
                fmt_bytes(*free)
            )),
            Guard::LargeRemoval { .. } => None,
        })
        .collect()
}

/// `From` for the left folder, `To` for the right one.
fn folder_label(side: Side) -> &'static str {
    if side == Side::Left { "From" } else { "To" }
}

/// The error when a folder is not the one that was compared.
pub fn folder_changed_text(side: Side) -> String {
    format!(
        "The {} folder is now on a different drive. Compare again.",
        folder_label(side)
    )
}

/// The error when a folder that was compared can't be found any more.
pub fn folder_gone_text(side: Side) -> String {
    format!(
        "The {} folder can't be found. Reconnect it and compare again.",
        folder_label(side)
    )
}

/// The error for `--copy-deleted <rel>` when `rel` was not deleted on the To side.
pub fn not_deleted_text(c: &Compared, rel: &str) -> String {
    format!("Not deleted on {}: {rel}", device_name(c, Side::Right))
}

/// The error for `--resolve <rel>=…` when `rel` is no conflict.
pub fn not_a_conflict_text(rel: &str) -> String {
    format!("Not a conflict: {rel}")
}

/// The error for `--resolve <rel>=…` when `rel` is a file on one side and a
/// folder on the other, a conflict the sync always leaves alone.
pub fn kind_mismatch_text(rel: &str) -> String {
    format!("Can't resolve {rel}: it is a file on one side and a folder on the other.")
}

/// The question asked before a large removal.
pub fn removal_prompt(c: &Compared, side: Side, count: u64) -> String {
    format!(
        "Type yes to remove {} from {}{}: ",
        plural(count, "file", "files"),
        device_name(c, side),
        if c.keep_old { "" } else { " for good" }
    )
}

fn problem_text(kind: ProblemKind, detail: &str) -> String {
    match kind {
        ProblemKind::SourceChanged => "changed while it was being copied".to_string(),
        ProblemKind::InUse => "in use by another program".to_string(),
        ProblemKind::AccessDenied => "access denied".to_string(),
        ProblemKind::VerifyFailed => "the copy didn't match the original".to_string(),
        ProblemKind::NotEmpty => "folder not empty".to_string(),
        ProblemKind::InTheWay => "something else is in the way".to_string(),
        ProblemKind::DiskFull => "disk full".to_string(),
        ProblemKind::Other => detail.to_string(),
    }
}

/// `Copied 3.0 GB in 31.2 s (96.2 MB/s).` Empty when nothing was copied.
pub fn copy_speed_line(bytes: u64, seconds: f64) -> Option<String> {
    if bytes == 0 {
        return None;
    }
    let rate = if seconds > 0.0 {
        (bytes as f64 / seconds).round() as u64
    } else {
        bytes
    };
    Some(format!(
        "Copied {} in {seconds:.1} s ({}/s).",
        fmt_bytes(bytes),
        fmt_bytes(rate)
    ))
}

/// The closing block: the end line, the copy speed, one line per problem, a
/// warning when the run's state could not be saved, and the log path.
pub fn closing_text(c: &Compared, r: &RunReport, speed: Option<String>) -> String {
    let counts = &r.counts;
    let head = match &r.end {
        RunEnd::Completed => "Done.".to_string(),
        RunEnd::Cancelled => "Cancelled.".to_string(),
        RunEnd::DiskFull { side } => format!("Stopped: {} is full.", device_name(c, *side)),
    };
    let mut lines = vec![format!(
        "{head} {} copied, {} replaced, {} removed{}.",
        counts.copied,
        counts.replaced,
        counts.removed,
        match (c.keep_old, r.kept_anyway) {
            (true, _) => " (restorable for 30 days)",
            (false, 0) => " for good",
            _ => "",
        }
    )];
    if r.kept_anyway > 0 {
        let kept = plural(r.kept_anyway, "old file is", "old files are");
        lines.push(format!("{kept} in the restore folder."));
    }
    if counts.moved > 0 {
        let moved = plural(counts.moved, "file", "files");
        lines.push(format!("Moved {moved} without copying."));
    }
    lines.extend(speed);
    if r.checked > 0 {
        let checked = plural(r.checked, "file", "files");
        lines.push(format!("Checked {checked} against the original."));
    }
    lines.extend(r.problems.iter().map(|p| {
        format!(
            "Skipped: {}: {}",
            p.path.as_str(),
            problem_text(p.kind, &p.detail)
        )
    }));
    if let Some(e) = &r.state_error {
        lines.push(format!(
            "Warning: couldn't save this sync's record: {e}. \
             The next compare may show changes that were already synced."
        ));
    }
    if let Some(log) = &r.log_path {
        lines.push(format!("Log: {}", log.display()));
    }
    lines.join("\n")
}
