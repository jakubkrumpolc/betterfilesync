//! `filesync compare` and `filesync sync`: a thin tool for trying the engine
//! on real folders.

use clap::{Args, Parser, Subcommand, ValueEnum};
use filesync_cli::output::{
    blocked_lines, closing_text, copy_speed_line, folder_changed_text, folder_gone_text,
    kind_mismatch_text, not_a_conflict_text, not_deleted_text, removal_prompt, summary_text,
};
use filesync_cli::progress::ProgressSink;
use filesync_engine::{
    CompareError, CompareRequest, Compared, ConflictKind, Control, Engine, ExecOptions, Guard,
    Mode, Note, RelPath, Resolution, RunEnd, ScanProgress, Selection, Side, SyncError,
};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const EXIT_ERROR: u8 = 1;
const EXIT_BLOCKED: u8 = 2;
const EXIT_CANCELLED: u8 = 3;

#[derive(Parser)]
#[command(name = "filesync", about = "Compare and sync two folders")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Show what a sync would do, without changing anything.
    Compare(CompareArgs),
    /// Compare, then copy. Removed or replaced files go to the restore folder.
    Sync(SyncArgs),
}

#[derive(Clone, Copy, ValueEnum)]
enum ModeArg {
    Mirror,
    Update,
    TwoWay,
}

impl From<ModeArg> for Mode {
    fn from(m: ModeArg) -> Mode {
        match m {
            ModeArg::Mirror => Mode::Mirror,
            ModeArg::Update => Mode::Update,
            ModeArg::TwoWay => Mode::TwoWay,
        }
    }
}

#[derive(Args)]
struct CompareArgs {
    /// The folder to copy from.
    from: PathBuf,
    /// The folder to copy to.
    to: PathBuf,
    #[arg(long, value_enum, default_value = "mirror")]
    mode: ModeArg,
    /// A path, relative to the folders, to leave out of the sync.
    #[arg(long = "leave-out", value_name = "REL")]
    leave_out: Vec<String>,
    /// A name to always leave out, at any depth. `*` is a wildcard.
    #[arg(long = "always-leave-out", value_name = "NAME")]
    always_leave_out: Vec<String>,
    /// Copy moved and renamed files again instead of moving them.
    #[arg(long)]
    no_moves: bool,
}

#[derive(Args)]
struct SyncArgs {
    #[command(flatten)]
    compare: CompareArgs,
    /// In Update mode, copy back a file that was deleted on the To side.
    #[arg(long = "copy-deleted", value_name = "REL")]
    copy_deleted: Vec<String>,
    /// Settle a Two-way conflict: REL=keep-left, keep-right or keep-both.
    #[arg(long, value_name = "REL=CHOICE", value_parser = parse_resolve)]
    resolve: Vec<(String, Resolution)>,
    /// Don't ask before removing many files.
    #[arg(long)]
    yes: bool,
    /// Read every copy back and compare it with the original.
    #[arg(long)]
    check_copies: bool,
}

fn parse_resolve(s: &str) -> Result<(String, Resolution), String> {
    let (rel, choice) = s
        .rsplit_once('=')
        .ok_or("expected REL=keep-left, REL=keep-right or REL=keep-both")?;
    let resolution = match choice {
        "keep-left" => Resolution::KeepLeft,
        "keep-right" => Resolution::KeepRight,
        "keep-both" => Resolution::KeepBoth,
        _ => return Err("the choice must be keep-left, keep-right or keep-both".to_string()),
    };
    Ok((rel.to_string(), resolution))
}

/// Why the tool stops: the exit code and what to tell the user on stderr.
struct Failure {
    code: u8,
    message: String,
}

impl Failure {
    fn error(message: impl Into<String>) -> Failure {
        Failure {
            code: EXIT_ERROR,
            message: message.into(),
        }
    }
}

fn main() -> ExitCode {
    let cli = match Cli::try_parse() {
        Ok(cli) => cli,
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(if e.use_stderr() { EXIT_ERROR } else { 0 });
        }
    };
    match run(cli) {
        Ok(code) => ExitCode::from(code),
        Err(f) => {
            if !f.message.is_empty() {
                eprintln!("{}", f.message);
            }
            ExitCode::from(f.code)
        }
    }
}

fn data_dir() -> Result<PathBuf, Failure> {
    std::env::var_os("FILESYNC_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("FileSync")))
        .ok_or_else(|| Failure::error("Can't find a data folder. Set FILESYNC_DATA_DIR."))
}

fn run(cli: Cli) -> Result<u8, Failure> {
    let engine = Engine::new(data_dir()?);
    let cancel = Arc::new(AtomicBool::new(false));
    let control = Arc::new(Control::default());
    {
        let (cancel, control) = (cancel.clone(), control.clone());
        // Without a handler Ctrl+C still ends the tool, just less gracefully.
        let _ = ctrlc::set_handler(move || {
            cancel.store(true, Ordering::SeqCst);
            control.cancel();
        });
    }
    match cli.command {
        Command::Compare(args) => {
            let (compared, sel) = compare(&engine, &args, &[], &[], &cancel)?;
            Ok(print_summary(&engine, &compared, &sel).unwrap_or(0))
        }
        Command::Sync(args) => {
            let (compared, sel) = compare(
                &engine,
                &args.compare,
                &args.copy_deleted,
                &args.resolve,
                &cancel,
            )?;
            if let Some(code) = print_summary(&engine, &compared, &sel) {
                return Ok(code);
            }
            let opts = ExecOptions {
                check_copies: args.check_copies,
                ..ExecOptions::default()
            };
            sync(&engine, &compared, &sel, args.yes, &opts, &control)
        }
    }
}

/// Compares the folders and turns the selection flags into a [`Selection`].
/// A path that isn't in the compare is an error, so a typo never syncs what
/// the user meant to leave out.
fn compare(
    engine: &Engine,
    args: &CompareArgs,
    copy_deleted: &[String],
    resolve: &[(String, Resolution)],
    cancel: &AtomicBool,
) -> Result<(Compared, Selection), Failure> {
    let req = CompareRequest {
        left: args.from.clone(),
        right: args.to.clone(),
        mode: args.mode.into(),
        always_leave_out: args.always_leave_out.clone(),
        find_moves: !args.no_moves,
    };
    let entries = [AtomicU64::new(0), AtomicU64::new(0)];
    let progress = |p: ScanProgress| {
        let side = usize::from(p.side == Side::Right);
        entries[side].store(p.entries, Ordering::Relaxed);
        let total = entries[0].load(Ordering::Relaxed) + entries[1].load(Ordering::Relaxed);
        eprint!("\rScanning… {total} items");
        let _ = std::io::stderr().flush();
    };
    let result = engine.compare(&req, &progress, cancel);
    if entries.iter().any(|e| e.load(Ordering::Relaxed) > 0) {
        eprint!("\r{}\r", " ".repeat(40));
    }
    let compared = result.map_err(|e| match e {
        CompareError::Overlap => Failure::error("The folders overlap: one is inside the other."),
        CompareError::Unreachable { side, detail } => Failure::error(format!(
            "Can't reach the {} folder: {detail}",
            if side == Side::Left { "From" } else { "To" }
        )),
        CompareError::Cancelled => Failure {
            code: EXIT_CANCELLED,
            message: "Cancelled.".to_string(),
        },
    })?;

    let item_of = |rel: &str| {
        let key = RelPath::new(rel).key();
        match compared.comparison.items.get(&key) {
            Some(item) => Ok((key, item)),
            None => Err(Failure::error(format!("Not in the compare: {rel}"))),
        }
    };
    let mut sel = Selection::default();
    for rel in &args.leave_out {
        sel.left_out.insert(item_of(rel)?.0);
    }
    // A flag the sync would ignore is an error too: only a file deleted on
    // the To side can be copied back, and only a conflict can be resolved.
    for rel in copy_deleted {
        let (key, item) = item_of(rel)?;
        if item.note != Some(Note::DeletedOnRight) {
            return Err(Failure::error(not_deleted_text(&compared, rel)));
        }
        sel.opted_in.insert(key);
    }
    for (rel, resolution) in resolve {
        let (key, item) = item_of(rel)?;
        match item.note {
            Some(Note::Conflict(ConflictKind::KindMismatch)) => {
                return Err(Failure::error(kind_mismatch_text(rel)));
            }
            Some(Note::Conflict(_)) => {}
            _ => return Err(Failure::error(not_a_conflict_text(rel))),
        }
        sel.resolutions.insert(key, *resolution);
    }
    Ok((compared, sel))
}

/// Prints the summary and any `Blocked:` lines. Returns the exit code when a
/// guard blocks the sync.
fn print_summary(engine: &Engine, c: &Compared, sel: &Selection) -> Option<u8> {
    let (summary, guards) = engine.check(c, sel);
    println!("{}", summary_text(c, &summary));
    let blocked = blocked_lines(c, &guards);
    blocked.iter().for_each(|line| println!("{line}"));
    (!blocked.is_empty()).then_some(EXIT_BLOCKED)
}

fn sync(
    engine: &Engine,
    c: &Compared,
    sel: &Selection,
    yes: bool,
    opts: &ExecOptions,
    control: &Control,
) -> Result<u8, Failure> {
    let sink = ProgressSink::new(c);
    let mut confirmed = yes;
    let report = loop {
        match engine.sync(c, sel, confirmed, opts, control, &sink) {
            Ok(report) => break report,
            Err(SyncError::Blocked(guards)) => {
                blocked_lines(c, &guards)
                    .iter()
                    .for_each(|line| println!("{line}"));
                return Ok(EXIT_BLOCKED);
            }
            Err(SyncError::NeedsConfirmation(guards)) => {
                for guard in &guards {
                    if let Guard::LargeRemoval { side, count, .. } = guard
                        && !confirm(&removal_prompt(c, *side, *count))
                    {
                        println!("Cancelled. Nothing was changed.");
                        return Ok(EXIT_CANCELLED);
                    }
                }
                confirmed = true;
            }
            Err(SyncError::FolderGone { side }) => {
                return Err(Failure::error(folder_gone_text(side)));
            }
            Err(SyncError::FolderChanged { side }) => {
                return Err(Failure::error(folder_changed_text(side)));
            }
        }
    };
    sink.finish();
    let seconds = (report.finished - report.started)
        .to_std()
        .map_or(0.0, |d| d.as_secs_f64());
    println!(
        "{}",
        closing_text(
            c,
            &report.end,
            &report.counts,
            copy_speed_line(report.bytes_copied, seconds),
            report.checked,
            &report.problems,
            report.state_error.as_deref(),
            report.log_path.as_deref()
        )
    );
    Ok(match report.end {
        RunEnd::Completed if report.problems.is_empty() => 0,
        RunEnd::Completed => EXIT_ERROR,
        RunEnd::Cancelled | RunEnd::DiskFull { .. } => EXIT_CANCELLED,
    })
}

/// Asks `prompt` on stdout and reads one line. Only `yes` says yes; an
/// unreadable or closed stdin says no.
fn confirm(prompt: &str) -> bool {
    print!("{prompt}");
    let _ = std::io::stdout().flush();
    let mut answer = String::new();
    match std::io::stdin().lock().read_line(&mut answer) {
        Ok(n) if n > 0 => answer.trim().eq_ignore_ascii_case("yes"),
        _ => false,
    }
}
