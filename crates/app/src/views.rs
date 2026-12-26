//! The IPC contract: every type that crosses between Rust and the interface,
//! and the conversions from engine types. Times are Unix milliseconds.
//! `Compared`, `Plan`, `Selection` and `Meta` never cross as they are.

use filesync_engine::model::Meta;
use filesync_engine::tree::{TreePage, TreeRow};
use filesync_engine::{
    Action, BlockReason, Blocked, Category, ConflictKind, Count, DeviceInfo, DeviceKind,
    DoneCounts, DriveHealth, FolderRef, FolderRow, Guard, HealthLevel, Kind, Location, Mode, Note,
    PerSide, ProblemKind, RelPath, Resolution, RunEnd, RunReport, Selection, Side, Summary, Totals,
    Warning, Way,
};
use serde::{Deserialize, Serialize};
use std::path::Path;
use ts_rs::TS;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Sides<T> {
    pub left: T,
    pub right: T,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceView {
    pub kind: DeviceKind,
    /// Never empty.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpaceView {
    pub free: u64,
    pub total: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DeviceTile {
    pub device: DeviceView,
    pub root: String,
    pub space: Option<SpaceView>,
    pub used_before: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum UnreachableReason {
    NotFound,
    NotAFolder,
    NoAccess,
    CantReach,
    NotConnected,
    TimedOut,
    Other { detail: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum FolderStatus {
    Ready {
        path: String,
        // Which folder on which drive this is, whatever its letter. Only to
        // be compared with another one.
        place: String,
        device: DeviceView,
        space: Option<SpaceView>,
    },
    Unreachable {
        path: String,
        reason: UnreachableReason,
        server: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct WindowLook {
    pub mica: bool,
    /// `#rrggbb`
    pub accent_light: String,
    /// `#rrggbb`
    pub accent_dark: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScanProgressView {
    pub side: Side,
    pub entries: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SideView {
    pub path: String,
    // As in FolderStatus.
    pub place: String,
    pub device: DeviceView,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CountView {
    pub files: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TotalsView {
    pub new: CountView,
    /// Files that only get another path.
    pub moved: CountView,
    pub changed: CountView,
    pub remove: CountView,
    pub same: CountView,
    pub conflicts: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum WarningView {
    Removes {
        side: Side,
        count: u64,
        folders: u64,
        first: Vec<String>,
    },
    ReplacesNewer {
        count: u64,
        first: Vec<String>,
    },
    Conflicts {
        count: u64,
        first: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum GuardView {
    EmptySourceMirror,
    NotEnoughSpace { side: Side, need: u64, free: u64 },
    LargeRemoval { side: Side, count: u64, of: u64 },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum SkipReasonView {
    Link,
    NameClash,
    Unreadable { detail: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SkippedView {
    pub path: String,
    pub reason: SkipReasonView,
}

/// How the user wants a pair of folders to be synced, besides the mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct TransferOptions {
    /// Keep replaced and removed files for 30 days. Otherwise they are gone
    /// for good.
    pub keep_old: bool,
    /// Read every copy back and compare it with its original.
    pub check_copies: bool,
}

impl Default for TransferOptions {
    fn default() -> TransferOptions {
        TransferOptions {
            keep_old: true,
            check_copies: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReviewView {
    pub totals: TotalsView,
    pub write_bytes: Sides<u64>,
    // Files that are replaced on or removed from each side.
    pub old: Sides<CountView>,
    // The most room the sync needs on each side at any moment.
    pub need_bytes: Sides<u64>,
    // Files to write into each side. Empty ones write no bytes.
    pub write_files: Sides<u64>,
    pub remove_files: Sides<u64>,
    pub new_folders: Sides<u64>,
    pub remove_folders: Sides<u64>,
    // Names that only change their case.
    pub rename_files: u64,
    pub rename_folders: u64,
    // Whether the folders differ, whatever is left out.
    pub differs: bool,
    pub free_bytes: Sides<Option<u64>>,
    pub warnings: Vec<WarningView>,
    pub deleted_on_right: u64,
    pub skipped: Vec<SkippedView>,
    pub guards: Vec<GuardView>,
    // None when there is nothing to go by.
    pub estimate: Option<EstimateView>,
}

/// How long a sync will take.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EstimateView {
    pub seconds: f64,
    /// From a speed test just now, not from the last transfer.
    pub tested: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FolderRowView {
    pub path: String,
    pub key: String,
    pub loose_files: bool,
    pub new: u64,
    pub moved: u64,
    pub changed: u64,
    pub remove: u64,
    pub conflicts: u64,
    pub new_folders: u64,
    pub remove_folders: u64,
    pub transfer_bytes: u64,
    pub has_subfolders: bool,
    pub left_out: bool,
    pub partly_left_out: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CompareView {
    pub mode: Mode,
    pub options: TransferOptions,
    pub sides: Sides<SideView>,
    pub review: ReviewView,
    pub rows: Vec<FolderRowView>,
    // Set when the "Always leave out" names didn't apply to this compare.
    pub settings_problem: Option<SettingsProblem>,
    // Why this pair couldn't be put in Recent.
    pub recent_problem: Option<String>,
    // The time can be estimated with a speed test, which Settings allows.
    pub measure: bool,
    // Keys of the deleted folders that are copied back.
    pub opted_in_folders: Vec<String>,
}

/// A reviewed compare that waits for its turn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct QueueView {
    pub id: String,
    pub left: SideView,
    pub right: SideView,
    pub mode: Mode,
    pub options: TransferOptions,
    /// What it copies, whichever way.
    pub copy: CountView,
    pub remove_files: u64,
    /// Files and folders that only get another place or name.
    pub moved: u64,
    /// Another sync has changed one of its folders since it was reviewed. It
    /// doesn't run any more.
    pub outdated: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum QueueOutcome {
    Added {
        queue: Vec<QueueView>,
    },
    Blocked {
        guards: Vec<GuardView>,
    },
    NeedsConfirmation {
        guards: Vec<GuardView>,
    },
    /// `side`'s folder is changed by one in the queue, or the other way round.
    Clash {
        side: Side,
    },
    /// With what the queue copies there already, `side` has too little room.
    NoRoom {
        side: Side,
        need: u64,
        free: u64,
    },
}

/// What a drive says about itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HealthView {
    pub level: HealthLevel,
    pub model: Option<String>,
    pub celsius: Option<i32>,
    pub used_percent: Option<u32>,
    pub spare_percent: Option<u32>,
    pub bytes_written: Option<u64>,
    pub hours_on: Option<u64>,
    pub media_errors: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum SpeedTestOutcome {
    /// Bytes, and small files, per second.
    Done {
        write: f64,
        read: f64,
        small_files: f64,
    },
    Stopped,
    /// Too little is free to test with.
    NoRoom,
    NotWritable,
    Gone,
    Failed {
        detail: String,
    },
}

/// When a scheduled transfer runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct When {
    /// Days of the week; 0 is Monday.
    pub days: Vec<u8>,
    pub hour: u8,
    pub minute: u8,
}

/// Why a scheduled transfer didn't start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum NotRun {
    FolderGone {
        side: Side,
    },
    OtherDrive {
        side: Side,
    },
    /// More would be removed than without asking.
    ManyRemovals {
        side: Side,
        count: u64,
        of: u64,
    },
    EmptySource,
    NoRoom {
        side: Side,
        need: u64,
        free: u64,
    },
    /// The names to leave out can't be read.
    SettingsUnreadable,
    /// The app was closed, or updated, before it was done.
    Closed,
    Failed {
        detail: String,
    },
}

/// How a scheduled transfer ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ScheduledEnd {
    Done {
        copied: u64,
        moved: u64,
        removed: u64,
        problems: u64,
        conflicts: u64,
        /// What couldn't be compared, so was left alone.
        unread: u64,
    },
    NothingToDo {
        conflicts: u64,
        unread: u64,
    },
    Stopped,
    /// The connection was lost for too long.
    LostConnection {
        side: Side,
    },
    DiskFull {
        side: Side,
    },
    NotRun {
        why: NotRun,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScheduledRun {
    pub at_ms: i64,
    pub end: ScheduledEnd,
    /// The user has read about it.
    pub seen: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ScheduleView {
    pub id: String,
    pub left: RecentSideView,
    pub right: RecentSideView,
    pub mode: Mode,
    pub check_copies: bool,
    /// How many files and folders it leaves out.
    pub left_out: u64,
    pub when: When,
    pub on: bool,
    /// None while it is off.
    pub next_ms: Option<i64>,
    /// Its time has come, and it hasn't run yet.
    pub due: bool,
    pub last: Option<ScheduledRun>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ScheduleError {
    NoDays,
    Overlap,
    Unreachable {
        side: Side,
    },
    /// Windows didn't take it.
    System {
        detail: String,
    },
    CouldNotSave {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ScheduleResult {
    Saved { list: Vec<ScheduleView> },
    Rejected { error: ScheduleError },
}

/// A scheduled transfer whose time has come, after its compare.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ScheduleStart {
    Ready {
        view: Box<CompareView>,
    },
    /// There is nothing to sync, or it must not run.
    Ended {
        end: ScheduledEnd,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
#[allow(clippy::large_enum_variant)] // built once per compare; boxing would change the contract shape
pub enum CompareOutcome {
    Compared {
        view: CompareView,
    },
    Overlap,
    Unreachable {
        side: Side,
        detail: String,
    },
    /// Overwriting was chosen for the folder of another drive.
    OtherDrive {
        side: Side,
    },
    Cancelled,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RowsUnder {
    pub parent: String,
    pub rows: Vec<FolderRowView>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SelectionResult {
    pub review: ReviewView,
    pub rows: Vec<RowsUnder>,
    // Why what is left out won't be remembered.
    pub recent_problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ItemQueryView {
    pub categories: Vec<Category>,
    pub search: String,
    /// Whether folders are open, except those whose key is in `toggled`.
    pub open: bool,
    pub toggled: Vec<String>,
    pub offset: u32,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct MetaView {
    pub size: u64,
    pub modified_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ActionView {
    Nothing,
    Copy {
        to: Side,
    },
    Replace {
        on: Side,
    },
    Remove {
        from: Side,
    },
    Move {
        on: Side,
    },
    /// The path a moved file has now, when it is listed.
    MoveAway {
        on: Side,
    },
    RenameCase {
        on: Side,
    },
    KeepBoth,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum ConflictView {
    BothNew,
    BothChanged,
    ChangedAndDeleted { deleted_on: Side },
    KindMismatch,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum NoteView {
    ReplacesNewer,
    NewerOnRight,
    DeletedOnRight,
    KindMismatch,
    Conflict { conflict: ConflictView },
    Blocked { reason: SkipReasonView },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ItemRowView {
    pub path: String,
    pub key: String,
    pub kind: Kind,
    pub category: Category,
    pub action: ActionView,
    pub note: Option<NoteView>,
    pub resolution: Option<Resolution>,
    pub included: bool,
    /// A folder above it is left out, which including the row can't undo.
    pub folder_left_out: bool,
    pub left: Option<MetaView>,
    pub right: Option<MetaView>,
    /// For a moved file, the path it has now.
    pub moved_from: Option<String>,
    /// Folders above it.
    pub depth: u32,
    /// Where in the list the row of its folder is.
    pub parent: Option<u32>,
    /// For a folder with matching items in it.
    pub folder: Option<FolderPartView>,
}

/// The matching items in a folder. Counts what is included, or everything
/// when nothing is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FolderPartView {
    pub open: bool,
    /// The folder itself matches; otherwise it is only there for what is in it.
    pub matches: bool,
    pub files: u64,
    pub folders: u64,
    pub bytes: u64,
    pub partly_left_out: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ItemPage {
    pub rows: Vec<ItemRowView>,
    /// Rows in the whole list, with what is in closed folders taken away.
    pub total: u32,
    /// Matching items, in closed folders too.
    pub found: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum RunStateView {
    Connecting,
    Running,
    Paused,
    Waiting { side: Side },
    Finished,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProgressView {
    pub state: RunStateView,
    pub bytes_done: u64,
    pub bytes_total: u64,
    /// Bytes still to copy. What a skipped file did not write is left out.
    pub bytes_left: u64,
    /// With "Check copies" on, the bytes to compare in full, or 0; how many
    /// are compared, and how many still have to be.
    pub check_total: u64,
    pub check_done: u64,
    pub check_left: u64,
    pub ops_done: u32,
    pub ops_total: u32,
    /// Copied, moved and removed files; folders and renames are only in the ops.
    pub files_done: u32,
    pub files_total: u32,
    pub problems: u32,
    /// How long it has run, without pauses and lost connections.
    pub seconds: f64,
    /// What is being worked on now, by slot: at most four files.
    pub active: Vec<ActiveFileView>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LogAction {
    Copy,
    Replace,
    Move,
    Remove,
    RemoveFolder,
    CreateFolder,
    Rename,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ActiveFileView {
    /// The place it keeps until it ends.
    pub slot: u32,
    pub path: String,
    pub action: LogAction,
    /// Of the copying, or of the checking while it is checked. Both are 0
    /// when nothing is known about it.
    pub done: u64,
    pub size: u64,
    /// It is compared in full: a copy with its original, a file to move with
    /// the one it should be.
    pub checking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LiveFolderState {
    Waiting,
    Running,
    Done,
    /// The run ended before everything in it was dealt with.
    NotDone,
}

/// One folder of a sync, or the files directly in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LiveFolderView {
    /// For loose files, the folder they are in; `""` is the top.
    pub path: String,
    /// Empty for loose files.
    pub name: String,
    /// 1 at the top.
    pub level: u32,
    pub loose_files: bool,
    pub has_subfolders: bool,
    pub open: bool,
    pub files: u32,
    pub files_done: u32,
    pub bytes: u64,
    pub bytes_done: u64,
    pub problems: u32,
    pub state: LiveFolderState,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LiveFolderPage {
    pub rows: Vec<LiveFolderView>,
    pub total: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LogFilter {
    All,
    Problems,
    NotDone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogQuery {
    pub search: String,
    pub filter: LogFilter,
    /// None for the newest rows: the last `limit` ones.
    pub offset: Option<u32>,
    pub limit: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum LogResult {
    Done,
    /// A folder that stays because it still holds something.
    Kept,
    Skipped {
        kind: ProblemKind,
        detail: String,
    },
    /// Stopped, never started, or held back by an earlier problem.
    NotDone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogRowView {
    pub path: String,
    /// For a moved file, the path it had.
    pub moved_from: Option<String>,
    pub action: LogAction,
    /// The side it was done on.
    pub to: Side,
    /// Copies and moves only.
    pub size: Option<u64>,
    pub result: LogResult,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct LogPage {
    /// Where the first of `rows` is in the list.
    pub offset: u32,
    pub rows: Vec<LogRowView>,
    pub total: u32,
    /// In the whole log, whatever was asked for.
    pub problems: u32,
    pub not_done: u32,
}

/// The bytes copied in each stretch of `bucket_seconds`, pauses left out.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SpeedView {
    pub bucket_seconds: u32,
    pub bytes: Vec<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum RunEndView {
    Completed,
    Cancelled,
    DiskFull { side: Side },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct DoneCountsView {
    pub copied: u64,
    pub replaced: u64,
    pub removed: u64,
    pub removed_folders: u64,
    pub renamed: u64,
    pub moved: u64,
    pub created_folders: u64,
    pub skipped: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ProblemView {
    pub path: String,
    pub kind: ProblemKind,
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ReportView {
    pub end: RunEndView,
    pub counts: DoneCountsView,
    pub problems: Vec<ProblemView>,
    pub bytes_copied: u64,
    /// Files compared with their original after copying.
    pub checked: u64,
    /// Files that went into the restore folder although old versions aren't
    /// kept.
    pub kept_anyway: u64,
    /// From start to end.
    pub seconds: f64,
    /// The same without pauses and lost connections.
    pub active_seconds: f64,
    pub has_log: bool,
    pub restore_sides: Vec<Side>,
    /// Sides on an external drive, one for each drive.
    pub external_sides: Vec<Side>,
    pub state_error: Option<String>,
}

/// What became of a request to unplug a drive safely.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum EjectOutcome {
    Removed,
    InUse,
    NotRemovable,
    /// It is not there, or another drive is in its place.
    Gone,
    Failed {
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HistorySideView {
    pub device: DeviceView,
    pub short_path: String,
}

/// A past transfer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct HistoryView {
    pub id: String,
    pub left: HistorySideView,
    pub right: HistorySideView,
    pub mode: Mode,
    pub started_ms: i64,
    /// Without pauses and lost connections. None for one from before 0.3.0.
    pub seconds: Option<f64>,
    pub end: RunEndView,
    pub counts: DoneCountsView,
    /// None for one from before 0.3.0.
    pub bytes_copied: Option<u64>,
    pub checked: u64,
    /// It ran by a schedule.
    pub scheduled: bool,
    pub has_log: bool,
    /// Sides whose old files are still kept.
    pub restore_sides: Vec<Side>,
}

/// The Recent list after a change, and why the change wasn't saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecentResult {
    pub list: Vec<RecentView>,
    pub problem: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum SyncOutcome {
    Done { report: ReportView },
    Blocked { guards: Vec<GuardView> },
    NeedsConfirmation { guards: Vec<GuardView> },
    FolderGone { side: Side },
    FolderChanged { side: Side },
    CancelledBeforeStart,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecentSideView {
    pub device: DeviceView,
    // As in FolderStatus.
    pub place: String,
    pub path: Option<String>,
    pub short_path: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RecentView {
    pub id: String,
    pub left: RecentSideView,
    pub right: RecentSideView,
    pub mode: Mode,
    // None from a version that didn't have them.
    pub options: Option<TransferOptions>,
    pub used_at_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SettingsView {
    pub always_leave_out: Vec<String>,
    pub built_in: Vec<String>,
    pub problem: Option<SettingsProblem>,
    pub theme: ThemeChoice,
    // Read every copy back and compare it with its original.
    pub check_copies: bool,
    // Recognise moved and renamed files.
    pub find_moves: bool,
    // Look for a new version when the app opens.
    pub check_updates: bool,
    // Keep the screen on while a sync runs.
    pub keep_screen_on: bool,
    // Test the speed of both drives when comparing, for the time it takes.
    pub measure_speed: bool,
}

// A version newer than this one, and what's new in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateView {
    pub version: String,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum UpdateCheck {
    Available { update: UpdateView },
    UpToDate,
    // Switched off in Settings, or checked not long ago.
    NotNow,
    Failed { detail: String },
}

// `total` is null when the server doesn't say.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateProgress {
    #[ts(type = "number")]
    pub done: u64,
    #[ts(type = "number | null")]
    pub total: Option<u64>,
}

// Why an update wasn't installed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum UpdateFailure {
    // A sync is running.
    Busy,
    Download { detail: String },
    // Not signed with this app's key, or signed for another version.
    NotTrusted { detail: String },
    Install { detail: String },
}

// Whether FastFileSync is light or dark. Auto follows the system.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ThemeChoice {
    #[default]
    Auto,
    Light,
    Dark,
}

// Why the "Always leave out" names are missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SettingsProblem {
    // The file is there, but can't be read right now.
    Unreadable,
    // The file made no sense, so the list started empty.
    Damaged,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum SettingsError {
    Empty,
    IsPath,
    EverythingWildcard,
    BadCharacter,
    TooLong,
    Duplicate,
    CouldNotSave { detail: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum SettingsResult {
    Saved { settings: SettingsView },
    Rejected { error: SettingsError },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[ts(export)]
pub enum AppError {
    NoSession,
    Busy,
    BadPath { path: String },
    NotApplicable,
    Io { detail: String },
}

// ---------------------------------------------------------------------------
// Conversions from engine types.

/// A path as the user should see it: no `\\?\` prefix, `\` separators.
pub fn display_path(path: &Path) -> String {
    let s = path.to_string_lossy();
    let s = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        s.into_owned()
    };
    s.replace('/', "\\")
}

pub fn rel_display(path: &RelPath) -> String {
    path.as_str().replace('/', "\\")
}

pub fn device_view(info: &DeviceInfo) -> DeviceView {
    let name = if info.name.trim().is_empty() {
        "Unknown device".to_string()
    } else {
        info.name.clone()
    };
    DeviceView {
        kind: info.kind,
        name,
    }
}

pub fn side_view(folder: &FolderRef) -> SideView {
    SideView {
        path: display_path(&folder.path),
        place: folder.location.id(),
        device: device_view(&folder.device),
    }
}

fn count_view(c: &Count) -> CountView {
    CountView {
        files: c.files,
        bytes: c.bytes,
    }
}

fn totals_view(t: &Totals) -> TotalsView {
    TotalsView {
        new: count_view(&t.new),
        moved: count_view(&t.moved),
        changed: count_view(&t.changed),
        remove: count_view(&t.remove),
        same: count_view(&t.same),
        conflicts: t.conflicts,
    }
}

fn rel_list(paths: &[RelPath]) -> Vec<String> {
    paths.iter().map(rel_display).collect()
}

fn warning_view(w: &Warning) -> WarningView {
    match w {
        Warning::Removes {
            side,
            count,
            folders,
            first,
        } => WarningView::Removes {
            side: *side,
            count: *count,
            folders: *folders,
            first: rel_list(first),
        },
        Warning::ReplacesNewer { count, first } => WarningView::ReplacesNewer {
            count: *count,
            first: rel_list(first),
        },
        Warning::Conflicts { count, first } => WarningView::Conflicts {
            count: *count,
            first: rel_list(first),
        },
    }
}

pub fn guard_view(g: &Guard) -> GuardView {
    match g {
        Guard::EmptySourceMirror => GuardView::EmptySourceMirror,
        Guard::NotEnoughSpace { side, need, free } => GuardView::NotEnoughSpace {
            side: *side,
            need: *need,
            free: *free,
        },
        Guard::LargeRemoval { side, count, of } => GuardView::LargeRemoval {
            side: *side,
            count: *count,
            of: *of,
        },
    }
}

fn skip_reason_view(r: &BlockReason) -> SkipReasonView {
    match r {
        BlockReason::Link => SkipReasonView::Link,
        BlockReason::NameClash => SkipReasonView::NameClash,
        BlockReason::Unreadable { detail } => SkipReasonView::Unreadable {
            detail: detail.clone(),
        },
    }
}

fn skipped_view(b: &Blocked) -> SkippedView {
    SkippedView {
        path: rel_display(&b.path),
        reason: skip_reason_view(&b.reason),
    }
}

/// `u64::MAX` means the free space is unknown.
fn known(free: u64) -> Option<u64> {
    (free != u64::MAX).then_some(free)
}

fn sides(v: &PerSide<u64>) -> Sides<u64> {
    Sides {
        left: v.left,
        right: v.right,
    }
}

pub fn review_view(
    sum: &Summary,
    guards: &[Guard],
    free: &PerSide<u64>,
    keep_old: bool,
    estimate: Option<EstimateView>,
) -> ReviewView {
    ReviewView {
        totals: totals_view(&sum.totals),
        write_bytes: sides(&sum.write_bytes),
        old: Sides {
            left: count_view(&sum.old.left),
            right: count_view(&sum.old.right),
        },
        need_bytes: sides(&sum.need_bytes(keep_old)),
        write_files: sides(&sum.write_files),
        remove_files: sides(&sum.remove_files),
        new_folders: sides(&sum.new_folders),
        remove_folders: sides(&sum.remove_folders),
        rename_files: sum.rename_files,
        rename_folders: sum.rename_folders,
        differs: sum.differs,
        free_bytes: Sides {
            left: known(free.left),
            right: known(free.right),
        },
        warnings: sum.warnings.iter().map(warning_view).collect(),
        deleted_on_right: sum.deleted_on_right,
        skipped: sum.skipped.iter().map(skipped_view).collect(),
        guards: guards.iter().map(guard_view).collect(),
        estimate,
    }
}

pub fn health_view(h: &DriveHealth) -> HealthView {
    HealthView {
        level: h.level,
        model: h.model.clone(),
        celsius: h.celsius,
        used_percent: h.used_percent,
        spare_percent: h.spare_percent,
        bytes_written: h.bytes_written,
        hours_on: h.hours_on,
        media_errors: h.media_errors,
    }
}

pub fn folder_row_view(r: &FolderRow) -> FolderRowView {
    FolderRowView {
        path: rel_display(&r.path),
        key: r.key.as_str().to_string(),
        loose_files: r.loose_files,
        new: r.new,
        moved: r.moved,
        changed: r.changed,
        remove: r.remove,
        conflicts: r.conflicts,
        new_folders: r.new_folders,
        remove_folders: r.remove_folders,
        transfer_bytes: r.transfer_bytes,
        has_subfolders: r.has_subfolders,
        left_out: r.left_out,
        partly_left_out: r.partly_left_out,
    }
}

pub fn meta_view(m: &Meta) -> MetaView {
    MetaView {
        size: m.size,
        modified_ms: m.mtime_ns.div_euclid(1_000_000),
    }
}

fn to_side(way: Way) -> Side {
    match way {
        Way::ToRight => Side::Right,
        Way::ToLeft => Side::Left,
    }
}

pub fn action_view(a: Action) -> ActionView {
    match a {
        Action::Nothing => ActionView::Nothing,
        Action::Copy(w) => ActionView::Copy { to: to_side(w) },
        Action::Replace(w) => ActionView::Replace { on: to_side(w) },
        Action::Remove(side) => ActionView::Remove { from: side },
        Action::RenameCase(side) => ActionView::RenameCase { on: side },
        Action::KeepBoth => ActionView::KeepBoth,
        Action::Move(w) => ActionView::Move { on: to_side(w) },
        Action::MoveAway(side) => ActionView::MoveAway { on: side },
    }
}

fn conflict_view(c: &ConflictKind) -> ConflictView {
    match c {
        ConflictKind::BothNew => ConflictView::BothNew,
        ConflictKind::BothChanged => ConflictView::BothChanged,
        ConflictKind::ChangedAndDeleted { deleted_on } => ConflictView::ChangedAndDeleted {
            deleted_on: *deleted_on,
        },
        ConflictKind::KindMismatch => ConflictView::KindMismatch,
    }
}

pub fn note_view(n: &Note) -> NoteView {
    match n {
        Note::ReplacesNewer => NoteView::ReplacesNewer,
        Note::NewerOnRight => NoteView::NewerOnRight,
        Note::DeletedOnRight => NoteView::DeletedOnRight,
        Note::KindMismatch => NoteView::KindMismatch,
        Note::Conflict(c) => NoteView::Conflict {
            conflict: conflict_view(c),
        },
        Note::Blocked(r) => NoteView::Blocked {
            reason: skip_reason_view(r),
        },
    }
}

pub fn item_page(page: &TreePage, sel: &Selection) -> ItemPage {
    ItemPage {
        rows: page.rows.iter().map(|r| item_row_view(r, sel)).collect(),
        total: count(page.total),
        found: count(page.found),
    }
}

pub(crate) fn count(n: usize) -> u32 {
    u32::try_from(n).unwrap_or(u32::MAX)
}

fn item_row_view(row: &TreeRow, sel: &Selection) -> ItemRowView {
    ItemRowView {
        path: rel_display(&row.path),
        key: row.key.as_str().to_string(),
        kind: row.kind,
        category: row.category,
        action: action_view(row.action),
        note: row.note.as_ref().map(note_view),
        resolution: sel.resolutions.get(&row.key).copied(),
        included: row.included,
        folder_left_out: row.folder_left_out,
        left: row.left.as_ref().map(meta_view),
        right: row.right.as_ref().map(meta_view),
        moved_from: row.moved_from.as_ref().map(rel_display),
        depth: count(row.depth),
        parent: row.parent.map(count),
        folder: row.folder.map(|f| FolderPartView {
            open: f.open,
            matches: f.matches,
            files: f.files,
            folders: f.folders,
            bytes: f.bytes,
            partly_left_out: f.partly_left_out,
        }),
    }
}

pub fn end_view(end: RunEnd) -> RunEndView {
    match end {
        RunEnd::Completed => RunEndView::Completed,
        RunEnd::Cancelled => RunEndView::Cancelled,
        RunEnd::DiskFull { side } => RunEndView::DiskFull { side },
    }
}

pub fn counts_view(c: &DoneCounts) -> DoneCountsView {
    DoneCountsView {
        copied: c.copied,
        replaced: c.replaced,
        removed: c.removed,
        removed_folders: c.removed_folders,
        renamed: c.renamed,
        moved: c.moved,
        created_folders: c.created_folders,
        skipped: c.skipped,
    }
}

/// The sides on an external drive; only the first of two on the same one.
fn external_sides(folders: &PerSide<FolderRef>) -> Vec<Side> {
    let drive = |side: Side| match &folders.get(side).location {
        Location::Volume { serial, .. }
            if folders.get(side).device.kind == DeviceKind::External =>
        {
            Some(*serial)
        }
        _ => None,
    };
    let (left, right) = (drive(Side::Left), drive(Side::Right));
    let mut sides = Vec::new();
    if left.is_some() {
        sides.push(Side::Left);
    }
    if right.is_some() && right != left {
        sides.push(Side::Right);
    }
    sides
}

pub fn report_view(r: &RunReport, active_seconds: f64, folders: &PerSide<FolderRef>) -> ReportView {
    let restore_sides = [Side::Left, Side::Right]
        .into_iter()
        .filter(|s| r.restore_dirs.get(*s).is_some())
        .collect();
    let millis = (r.finished - r.started).num_milliseconds().max(0);
    ReportView {
        end: end_view(r.end),
        counts: counts_view(&r.counts),
        problems: r
            .problems
            .iter()
            .map(|p| ProblemView {
                path: rel_display(&p.path),
                kind: p.kind,
                detail: p.detail.clone(),
            })
            .collect(),
        bytes_copied: r.bytes_copied,
        checked: r.checked,
        kept_anyway: r.kept_anyway,
        seconds: millis as f64 / 1000.0,
        active_seconds,
        has_log: r.log_path.is_some(),
        restore_sides,
        external_sides: external_sides(folders),
        state_error: r.state_error.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    #[test]
    fn display_paths_drop_long_prefixes() {
        assert_eq!(display_path(Path::new(r"\\?\UNC\srv\sh\x")), r"\\srv\sh\x");
        assert_eq!(display_path(Path::new(r"\\?\C:\x")), r"C:\x");
        assert_eq!(display_path(Path::new("C:/a/b")), r"C:\a\b");
        assert_eq!(rel_display(&RelPath::new("a/b/c")), r"a\b\c");
    }

    #[test]
    fn meta_times_become_milliseconds() {
        let meta = |mtime_ns| Meta {
            size: 3,
            mtime_ns,
            readonly: false,
            hidden: false,
        };
        assert_eq!(
            meta_view(&meta(1_797_000_000_123_456_789)).modified_ms,
            1_797_000_000_123
        );
        assert_eq!(meta_view(&meta(-1_500_000)).modified_ms, -2);
        assert_eq!(meta_view(&meta(-1_500_000)).size, 3);
    }

    #[test]
    fn guards_serialize_tagged() {
        let g = GuardView::NotEnoughSpace {
            side: Side::Right,
            need: 5,
            free: 3,
        };
        assert_eq!(
            serde_json::to_value(g).unwrap(),
            json!({"type":"notEnoughSpace","side":"right","need":5,"free":3})
        );
        assert_eq!(
            serde_json::to_value(GuardView::EmptySourceMirror).unwrap(),
            json!({"type":"emptySourceMirror"})
        );
    }

    #[test]
    fn conflict_fields_are_camel_case() {
        let c = ConflictView::ChangedAndDeleted {
            deleted_on: Side::Left,
        };
        assert_eq!(
            serde_json::to_value(c).unwrap(),
            json!({"type":"changedAndDeleted","deletedOn":"left"})
        );
    }

    #[test]
    fn mode_and_category_names() {
        assert_eq!(serde_json::to_value(Mode::TwoWay).unwrap(), json!("twoWay"));
        assert_eq!(
            serde_json::to_value(Category::DeletedOnRight).unwrap(),
            json!("deletedOnRight")
        );
    }

    #[test]
    fn actions_name_the_side() {
        assert_eq!(
            action_view(Action::Copy(Way::ToRight)),
            ActionView::Copy { to: Side::Right }
        );
        assert_eq!(
            action_view(Action::Replace(Way::ToLeft)),
            ActionView::Replace { on: Side::Left }
        );
        assert_eq!(
            action_view(Action::Remove(Side::Left)),
            ActionView::Remove { from: Side::Left }
        );
    }

    fn empty_summary() -> Summary {
        Summary {
            totals: Totals::default(),
            write_bytes: PerSide::default(),
            old: PerSide::default(),
            peak_bytes: PerSide::default(),
            write_files: PerSide::default(),
            remove_files: PerSide::default(),
            new_folders: PerSide::default(),
            remove_folders: PerSide::default(),
            rename_files: 0,
            rename_folders: 0,
            differs: false,
            side_files: PerSide::default(),
            warnings: vec![],
            deleted_on_right: 0,
            skipped: vec![],
        }
    }

    #[test]
    fn unknown_free_space_is_none() {
        let v = review_view(
            &empty_summary(),
            &[],
            &PerSide::new(u64::MAX, 7),
            true,
            None,
        );
        assert_eq!(
            v.free_bytes,
            Sides {
                left: None,
                right: Some(7)
            }
        );
    }

    fn report(restore: (bool, bool), log: bool) -> RunReport {
        let dir = |on: bool| on.then(|| PathBuf::from("r"));
        serde_json::from_value(json!({
            "outcomes": [],
            "end": "completed",
            "counts": {"copied":1,"replaced":0,"removed":0,"removedFolders":0,"renamed":0,"moved":2,"skipped":0},
            "problems": [],
            "bytesCopied": 9,
            "restoreDirs": {"left": dir(restore.0), "right": dir(restore.1)},
            "movedAside": [],
            "copiedInstead": [],
            "oldStays": [],
            "checked": 1,
            "keptAnyway": 0,
            "started": "2026-12-16T10:00:00+00:00",
            "finished": "2026-12-16T10:00:02.500+00:00",
            "logPath": log.then_some("log.txt"),
            "stateError": null
        }))
        .unwrap()
    }

    /// Folders on external drives with these serials, or on this PC.
    fn folders(left: Option<u32>, right: Option<u32>) -> PerSide<FolderRef> {
        let folder = |serial: Option<u32>| FolderRef {
            path: PathBuf::from("X:\\"),
            location: Location::Volume {
                serial: serial.unwrap_or(1),
                rel: String::new(),
            },
            device: DeviceInfo {
                kind: serial.map_or(DeviceKind::Internal, |_| DeviceKind::External),
                name: "T7".into(),
            },
        };
        PerSide::new(folder(left), folder(right))
    }

    #[test]
    fn each_external_drive_can_be_removed_once() {
        use Side::{Left, Right};
        for (left, right, want) in [
            (None, None, vec![]),
            (Some(5), None, vec![Left]),
            (None, Some(5), vec![Right]),
            (Some(5), Some(6), vec![Left, Right]),
            (Some(5), Some(5), vec![Left]),
        ] {
            assert_eq!(external_sides(&folders(left, right)), want);
        }
        let mut nas = folders(Some(5), None);
        nas.left.location = Location::Network {
            server: "nas".into(),
            share: "s".into(),
            rel: String::new(),
        };
        assert_eq!(external_sides(&nas), []);
    }

    #[test]
    fn report_lists_restore_sides_left_first() {
        let v = report_view(&report((true, true), true), 1.5, &folders(None, None));
        assert_eq!(v.restore_sides, vec![Side::Left, Side::Right]);
        assert!(v.has_log);
        assert_eq!((v.seconds, v.active_seconds), (2.5, 1.5));
        let v = report_view(&report((false, true), false), 1.5, &folders(None, None));
        assert_eq!(v.restore_sides, vec![Side::Right]);
        assert!(!v.has_log);
        assert_eq!(v.bytes_copied, 9);
    }

    #[test]
    fn negative_duration_is_zero() {
        let mut r = report((false, false), false);
        std::mem::swap(&mut r.started, &mut r.finished);
        assert_eq!(report_view(&r, 0.0, &folders(None, None)).seconds, 0.0);
    }

    #[test]
    fn empty_device_name_is_unknown_device() {
        let info = DeviceInfo {
            kind: DeviceKind::External,
            name: String::new(),
        };
        let v = device_view(&info);
        assert_eq!(v.name, "Unknown device");
        assert_eq!(v.kind, DeviceKind::External);
    }
}
