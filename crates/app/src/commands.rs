//! The Tauri commands, thin wrappers over `AppCore`, `folders` and the
//! stores, and the names of the events they send.
//!
//! A command that touches the core or the file system is `async` and does
//! its work on the blocking pool, never on the main thread. Only commands
//! that flip a flag or read colours are synchronous. Tauri requires an
//! `async` command that borrows (`State<'_, _>`) to return a `Result`, so
//! the ones that return a plain value take the `AppHandle` and read the
//! core from it.

use crate::core::{AppCore, lock};
use crate::folders;
use crate::look;
use crate::progress::{self, PROGRESS_EVERY, TaskbarStatus, Throttle};
use crate::settings::SettingsStore;
use crate::views::{
    AppError, CompareOutcome, CompareView, DeviceTile, EjectOutcome, FolderRowView, FolderStatus,
    HealthView, HistoryView, ItemPage, ItemQueryView, LiveFolderPage, LogPage, LogQuery,
    ProgressView, QueueOutcome, QueueView, RecentResult, RecentView, ReviewView, ScanProgressView,
    ScheduleError, ScheduleResult, ScheduleStart, ScheduleView, SelectionResult, SettingsError,
    SettingsProblem, SettingsResult, SettingsView, Sides, SpeedTestOutcome, SpeedView, SyncOutcome,
    ThemeChoice, TransferOptions, UnreachableReason, When, WindowLook, display_path,
};
use filesync_engine::excludes::DEFAULT_EXCLUDES;
use filesync_engine::platform::WAKE_TIMEOUT;
use filesync_engine::{Mode, PerSide, Resolution, ScanProgress, Side};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;
use tauri::window::{ProgressBarState, ProgressBarStatus};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

/// A compare's scan progress: a `ScanProgressView`, at most every
/// [`PROGRESS_EVERY`] per side.
pub const COMPARE_PROGRESS: &str = "compare-progress";
/// A sync's progress: a `ProgressView`, as `ProgressSink` sends it.
pub const SYNC_PROGRESS: &str = "sync-progress";
/// The drive letters changed. The payload is `null`.
pub const DRIVES_CHANGED: &str = "drives-changed";

/// Whether the Mica backdrop was applied to the main window at startup.
pub struct Mica(pub bool);

type Core<'a> = State<'a, Arc<AppCore>>;

fn core_of(app: &AppHandle) -> Arc<AppCore> {
    Arc::clone(&app.state::<Arc<AppCore>>())
}

/// Runs `f` with the core on the blocking pool. The error is a panic in
/// `f`, as text.
async fn blocking<T: Send + 'static>(
    core: Arc<AppCore>,
    f: impl FnOnce(&AppCore) -> T + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(move || f(&core))
        .await
        .map_err(|e| e.to_string())
}

fn io(detail: String) -> AppError {
    AppError::Io { detail }
}

/// For a command whose return type can't carry an error.
fn log_failure(command: &str, detail: &str) {
    eprintln!("FastFileSync: {command} failed: {detail}");
}

#[tauri::command]
pub fn app_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// The accent colours are read again on every call.
#[tauri::command]
pub fn window_look(mica: State<'_, Mica>) -> WindowLook {
    look::current(mica.0)
}

/// Never touches a network share: shares used before are listed from
/// Recent, not contacted.
#[tauri::command]
pub async fn list_devices(app: AppHandle) -> Vec<DeviceTile> {
    blocking(core_of(&app), |core| {
        let shares = lock(&core.recent).network_shares();
        folders::device_tiles(core.engine.platform(), &shares)
    })
    .await
    .unwrap_or_else(|detail| {
        log_failure("list_devices", &detail);
        Vec::new()
    })
}

#[tauri::command]
pub async fn inspect_folder(app: AppHandle, path: String) -> FolderStatus {
    let asked = path.clone();
    blocking(core_of(&app), move |core| {
        folders::inspect_folder(core.engine.platform(), &path, WAKE_TIMEOUT)
    })
    .await
    .unwrap_or_else(|detail| {
        log_failure("inspect_folder", &detail);
        FolderStatus::Unreachable {
            server: folders::server_of(&asked),
            path: asked,
            reason: UnreachableReason::Other { detail },
        }
    })
}

fn compare_progress(app: &AppHandle) -> impl Fn(ScanProgress) + Sync {
    let throttle = PerSide::new(Throttle::new(PROGRESS_EVERY), Throttle::new(PROGRESS_EVERY));
    move |p| {
        if throttle.get(p.side).ready(Instant::now()) {
            let view = ScanProgressView {
                side: p.side,
                entries: p.entries,
            };
            let _ = app.emit(COMPARE_PROGRESS, view);
        }
    }
}

/// Sends `compare-progress` while it scans.
#[tauri::command]
pub async fn start_compare(
    app: AppHandle,
    core: Core<'_>,
    left: String,
    right: String,
    places: Sides<String>,
    mode: Mode,
    options: TransferOptions,
) -> Result<CompareOutcome, AppError> {
    blocking(Arc::clone(&core), move |core| {
        let progress = compare_progress(&app);
        core.compare_shown(&left, &right, Some(&places), mode, options, &progress)
    })
    .await
    .map_err(io)?
}

#[tauri::command]
pub fn cancel_compare(core: Core<'_>) {
    core.cancel_compare();
}

#[tauri::command]
pub async fn folder_rows(core: Core<'_>, parent: String) -> Result<Vec<FolderRowView>, AppError> {
    blocking(Arc::clone(&core), move |core| core.folder_rows(&parent))
        .await
        .map_err(io)?
}

#[tauri::command]
pub async fn set_left_out(
    core: Core<'_>,
    key: String,
    left_out: bool,
    expanded: Vec<String>,
) -> Result<SelectionResult, AppError> {
    blocking(Arc::clone(&core), move |core| {
        core.set_left_out(&key, left_out, &expanded)
    })
    .await
    .map_err(io)?
}

#[tauri::command]
pub async fn set_loose_files(
    core: Core<'_>,
    parent: String,
    included: bool,
    expanded: Vec<String>,
) -> Result<SelectionResult, AppError> {
    blocking(Arc::clone(&core), move |core| {
        core.set_loose_files(&parent, included, &expanded)
    })
    .await
    .map_err(io)?
}

#[tauri::command]
pub async fn set_opted_in(
    core: Core<'_>,
    key: String,
    opted_in: bool,
    expanded: Vec<String>,
) -> Result<SelectionResult, AppError> {
    blocking(Arc::clone(&core), move |core| {
        core.set_opted_in(&key, opted_in, &expanded)
    })
    .await
    .map_err(io)?
}

#[tauri::command]
pub async fn set_resolution(
    core: Core<'_>,
    key: String,
    resolution: Option<Resolution>,
    expanded: Vec<String>,
) -> Result<SelectionResult, AppError> {
    blocking(Arc::clone(&core), move |core| {
        core.set_resolution(&key, resolution, &expanded)
    })
    .await
    .map_err(io)?
}

#[tauri::command]
pub async fn query_items(core: Core<'_>, query: ItemQueryView) -> Result<ItemPage, AppError> {
    blocking(Arc::clone(&core), move |core| core.query_items(&query))
        .await
        .map_err(io)?
}

/// Sends `sync-progress` and shows the progress on the taskbar button.
#[tauri::command]
pub async fn start_sync(
    window: WebviewWindow,
    core: Core<'_>,
    confirmed: bool,
) -> Result<SyncOutcome, AppError> {
    let target = window.clone();
    // Called from the copy workers: only sends, never waits.
    let progress = Box::new(move |view: ProgressView| {
        let _ = target.set_progress_bar(taskbar_state(&view));
        let _ = target.emit(SYNC_PROGRESS, view);
    });
    let result = match blocking(Arc::clone(&core), move |core| {
        core.sync(confirmed, progress)
    })
    .await
    {
        Ok(result) => result,
        Err(detail) => Err(io(detail)),
    };
    // Only a run that starts sends `Finished`, which clears the button; a
    // sync that ends before it would leave it showing. `Busy` means another
    // sync runs, and the button is that one's.
    if !matches!(result, Err(AppError::Busy)) {
        let _ = window.set_progress_bar(ProgressBarState {
            status: Some(ProgressBarStatus::None),
            progress: None,
        });
    }
    result
}

/// The taskbar button for `view`. While connecting there is no percent
/// yet, so the bar moves without one instead of showing a stale percent.
fn taskbar_state(view: &ProgressView) -> ProgressBarState {
    let (status, progress) = progress::taskbar(view);
    let status = match (status, progress) {
        (TaskbarStatus::None, _) => ProgressBarStatus::None,
        (TaskbarStatus::Normal, None) => ProgressBarStatus::Indeterminate,
        (TaskbarStatus::Normal, Some(_)) => ProgressBarStatus::Normal,
        (TaskbarStatus::Paused, _) => ProgressBarStatus::Paused,
    };
    ProgressBarState {
        status: Some(status),
        progress,
    }
}

#[tauri::command]
pub fn pause_sync(core: Core<'_>) {
    core.pause_sync();
}

#[tauri::command]
pub fn resume_sync(core: Core<'_>) {
    core.resume_sync();
}

#[tauri::command]
pub fn cancel_sync(core: Core<'_>) {
    core.cancel_sync();
}

#[tauri::command]
pub fn retry_sync_now(core: Core<'_>) {
    core.retry_sync_now();
}

/// A page of the folders the sync works in, with how far each is. `expanded`
/// holds the paths of the open ones. For the running sync, or the last one.
#[tauri::command]
pub async fn sync_folders(
    core: Core<'_>,
    expanded: Vec<String>,
    offset: u32,
    limit: u32,
) -> Result<LiveFolderPage, AppError> {
    blocking(Arc::clone(&core), move |core| {
        core.sync_folders(&expanded, offset, limit)
    })
    .await
    .map_err(io)?
}

/// A page of the sync's log: what ended so far, oldest first.
#[tauri::command]
pub async fn sync_log(core: Core<'_>, query: LogQuery) -> Result<LogPage, AppError> {
    blocking(Arc::clone(&core), move |core| core.sync_log(&query))
        .await
        .map_err(io)
}

#[tauri::command]
pub async fn sync_speed(core: Core<'_>) -> Result<SpeedView, AppError> {
    blocking(Arc::clone(&core), AppCore::sync_speed)
        .await
        .map_err(io)
}

/// Opens the last run's log. `NotApplicable` when it has none.
#[tauri::command]
pub async fn open_log(app: AppHandle, core: Core<'_>) -> Result<(), AppError> {
    blocking(Arc::clone(&core), move |core| {
        let path = core.log_path().ok_or(AppError::NotApplicable)?;
        open_path(&app, &path)
    })
    .await
    .map_err(io)?
}

/// Opens `side`'s restore folder of the last run. `NotApplicable` when the
/// run moved nothing there.
#[tauri::command]
pub async fn open_restore_folder(
    app: AppHandle,
    core: Core<'_>,
    side: Side,
) -> Result<(), AppError> {
    blocking(Arc::clone(&core), move |core| {
        let path = core.restore_dir(side).ok_or(AppError::NotApplicable)?;
        open_path(&app, &path)
    })
    .await
    .map_err(io)?
}

/// Makes `side`'s external drive safe to unplug.
#[tauri::command]
pub async fn eject_drive(core: Core<'_>, side: Side) -> Result<EjectOutcome, AppError> {
    blocking(Arc::clone(&core), move |core| core.eject(side))
        .await
        .map_err(io)?
}

/// Past transfers, newest first.
#[tauri::command]
pub async fn history_list(core: Core<'_>) -> Result<Vec<HistoryView>, AppError> {
    blocking(Arc::clone(&core), AppCore::history)
        .await
        .map_err(io)
}

/// Where the folders of a past transfer are now.
#[tauri::command]
pub async fn history_folders(
    core: Core<'_>,
    id: String,
) -> Result<Sides<Option<String>>, AppError> {
    blocking(Arc::clone(&core), move |core| core.history_folders(&id))
        .await
        .map_err(io)?
}

#[tauri::command]
pub async fn history_log(core: Core<'_>, id: String, query: LogQuery) -> Result<LogPage, AppError> {
    blocking(Arc::clone(&core), move |core| core.history_log(&id, &query))
        .await
        .map_err(io)?
}

/// Opens the log of a past transfer. `NotApplicable` when it has none.
#[tauri::command]
pub async fn open_history_log(app: AppHandle, core: Core<'_>, id: String) -> Result<(), AppError> {
    blocking(Arc::clone(&core), move |core| {
        let path = core.history_log_path(&id).ok_or(AppError::NotApplicable)?;
        open_path(&app, &path)
    })
    .await
    .map_err(io)?
}

/// Opens the old files a past transfer kept on `side`. `NotApplicable` when
/// they are gone or their drive isn't connected.
#[tauri::command]
pub async fn open_history_restore_folder(
    app: AppHandle,
    core: Core<'_>,
    id: String,
    side: Side,
) -> Result<(), AppError> {
    blocking(Arc::clone(&core), move |core| {
        let path = core
            .history_restore_dir(&id, side)?
            .ok_or(AppError::NotApplicable)?;
        open_path(&app, &path)
    })
    .await
    .map_err(io)?
}

/// Opens `path` with its default app. Only paths the core made come here,
/// never one from the interface.
fn open_path(app: &AppHandle, path: &Path) -> Result<(), AppError> {
    app.opener()
        .open_path(display_path(path), None::<&str>)
        .map_err(|e| io(e.to_string()))
}

#[tauri::command]
pub async fn recent_list(app: AppHandle) -> Vec<RecentView> {
    blocking(core_of(&app), |core| {
        lock(&core.recent).views(core.engine.platform())
    })
    .await
    .unwrap_or_else(|detail| {
        log_failure("recent_list", &detail);
        Vec::new()
    })
}

/// The list after removing `id`. If that can't be saved, the entry stays.
#[tauri::command]
pub async fn recent_remove(app: AppHandle, id: String) -> RecentResult {
    blocking(core_of(&app), move |core| {
        let mut recent = lock(&core.recent);
        let problem = recent.remove(&id).err().map(|e| e.to_string());
        RecentResult {
            list: recent.views(core.engine.platform()),
            problem,
        }
    })
    .await
    .unwrap_or_else(|detail| RecentResult {
        list: Vec::new(),
        problem: Some(detail),
    })
}

#[tauri::command]
pub async fn settings_get(app: AppHandle) -> SettingsView {
    let window = app.get_webview_window("main");
    blocking(core_of(&app), move |core| {
        let mut settings = lock(&core.settings);
        settings.refresh();
        // The file may have been unreadable when FastFileSync started.
        if let Some(window) = window {
            look::set_theme(&window, settings.choices().theme);
        }
        settings.view()
    })
    .await
    .unwrap_or_else(|detail| {
        log_failure("settings_get", &detail);
        SettingsView {
            always_leave_out: Vec::new(),
            built_in: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
            problem: Some(SettingsProblem::Unreadable),
            theme: ThemeChoice::Auto,
            check_copies: false,
            find_moves: true,
            check_updates: true,
            keep_screen_on: false,
            measure_speed: false,
        }
    })
}

#[tauri::command]
pub async fn drive_health(core: Core<'_>, root: String) -> Result<Option<HealthView>, AppError> {
    blocking(Arc::clone(&core), move |core| core.drive_health(&root))
        .await
        .map_err(io)
}

/// Takes some seconds. See [`stop_speed_test`].
#[tauri::command]
pub async fn test_speed(core: Core<'_>, root: String) -> Result<SpeedTestOutcome, AppError> {
    blocking(Arc::clone(&core), move |core| core.test_speed(&root))
        .await
        .map_err(io)?
}

#[tauri::command]
pub fn stop_speed_test(core: Core<'_>) {
    core.stop_speed_test();
}

/// The review with an estimate from a speed test. `None` when there is none.
#[tauri::command]
pub async fn measure_speed(core: Core<'_>) -> Result<Option<ReviewView>, AppError> {
    blocking(Arc::clone(&core), AppCore::measure_speed)
        .await
        .map_err(io)?
}

#[tauri::command]
pub async fn queue_list(core: Core<'_>) -> Result<Vec<QueueView>, AppError> {
    blocking(Arc::clone(&core), AppCore::queue)
        .await
        .map_err(io)
}

#[tauri::command]
pub async fn queue_add(core: Core<'_>, confirmed: bool) -> Result<QueueOutcome, AppError> {
    blocking(Arc::clone(&core), move |core| core.queue_add(confirmed))
        .await
        .map_err(io)?
}

#[tauri::command]
pub async fn queue_remove(core: Core<'_>, id: String) -> Result<Vec<QueueView>, AppError> {
    blocking(Arc::clone(&core), move |core| core.queue_remove(&id))
        .await
        .map_err(io)
}

#[tauri::command]
pub async fn queue_take(core: Core<'_>, id: String, run: bool) -> Result<CompareView, AppError> {
    blocking(Arc::clone(&core), move |core| core.queue_take(&id, run))
        .await
        .map_err(io)?
}

#[tauri::command]
pub async fn queue_put_back(core: Core<'_>) -> Result<Vec<QueueView>, AppError> {
    blocking(Arc::clone(&core), AppCore::queue_put_back)
        .await
        .map_err(io)?
}

#[tauri::command]
pub async fn schedule_list(core: Core<'_>) -> Result<Vec<ScheduleView>, AppError> {
    blocking(Arc::clone(&core), AppCore::schedules)
        .await
        .map_err(io)
}

/// Why schedules are missing, if they are.
#[tauri::command]
pub async fn schedules_problem(core: Core<'_>) -> Result<Option<SettingsProblem>, AppError> {
    blocking(Arc::clone(&core), AppCore::schedules_problem)
        .await
        .map_err(io)
}

async fn edit_schedules(
    core: Arc<AppCore>,
    edit: impl FnOnce(&AppCore) -> ScheduleResult + Send + 'static,
) -> ScheduleResult {
    blocking(core, edit).await.unwrap_or_else(|detail| {
        log_failure("schedules", &detail);
        ScheduleResult::Rejected {
            error: ScheduleError::CouldNotSave { detail },
        }
    })
}

#[tauri::command]
pub async fn schedule_add(
    app: AppHandle,
    left: String,
    right: String,
    mode: Mode,
    check_copies: bool,
    when: When,
) -> ScheduleResult {
    edit_schedules(core_of(&app), move |core| {
        core.schedule_add(&left, &right, mode, check_copies, when)
    })
    .await
}

#[tauri::command]
pub async fn schedule_set_when(app: AppHandle, id: String, when: When) -> ScheduleResult {
    edit_schedules(core_of(&app), move |core| core.schedule_set_when(&id, when)).await
}

#[tauri::command]
pub async fn schedule_set_on(app: AppHandle, id: String, on: bool) -> ScheduleResult {
    edit_schedules(core_of(&app), move |core| core.schedule_set_on(&id, on)).await
}

#[tauri::command]
pub async fn schedule_remove(app: AppHandle, id: String) -> ScheduleResult {
    edit_schedules(core_of(&app), move |core| core.schedule_remove(&id)).await
}

#[tauri::command]
pub async fn schedules_seen(core: Core<'_>) -> Result<(), AppError> {
    blocking(Arc::clone(&core), AppCore::schedules_seen)
        .await
        .map_err(io)
}

/// The compare of a scheduled transfer. Sends `compare-progress`.
#[tauri::command]
pub async fn schedule_start(
    app: AppHandle,
    core: Core<'_>,
    id: String,
) -> Result<ScheduleStart, AppError> {
    blocking(Arc::clone(&core), move |core| {
        core.schedule_start(&id, &compare_progress(&app))
    })
    .await
    .map_err(io)?
}

#[tauri::command]
pub async fn settings_add(app: AppHandle, name: String) -> SettingsResult {
    edit_settings(app, "settings_add", move |s| s.add(&name)).await
}

#[tauri::command]
pub async fn settings_remove(app: AppHandle, name: String) -> SettingsResult {
    edit_settings(app, "settings_remove", move |s| s.remove(&name)).await
}

/// Goes on without names that were lost with a damaged file.
#[tauri::command]
pub async fn settings_accept_problem(app: AppHandle) -> SettingsResult {
    edit_settings(app, "settings_accept_problem", |s| s.accept_problem()).await
}

/// Saves the theme, then makes the window light or dark.
#[tauri::command]
pub async fn settings_set_theme(app: AppHandle, theme: ThemeChoice) -> SettingsResult {
    let window = app.get_webview_window("main");
    edit_settings(app, "settings_set_theme", move |s| {
        s.choose(|c| c.theme = theme)?;
        if let Some(window) = window {
            look::set_theme(&window, theme);
        }
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn settings_set_check_copies(app: AppHandle, on: bool) -> SettingsResult {
    edit_settings(app, "settings_set_check_copies", move |s| {
        s.choose(|c| c.check_copies = on)
    })
    .await
}

#[tauri::command]
pub async fn settings_set_find_moves(app: AppHandle, on: bool) -> SettingsResult {
    edit_settings(app, "settings_set_find_moves", move |s| {
        s.choose(|c| c.find_moves = on)
    })
    .await
}

#[tauri::command]
pub async fn settings_set_check_updates(app: AppHandle, on: bool) -> SettingsResult {
    edit_settings(app, "settings_set_check_updates", move |s| {
        s.choose(|c| c.check_updates = on)
    })
    .await
}

#[tauri::command]
pub async fn settings_set_keep_screen_on(app: AppHandle, on: bool) -> SettingsResult {
    edit_settings(app, "settings_set_keep_screen_on", move |s| {
        s.choose(|c| c.keep_screen_on = on)
    })
    .await
}

#[tauri::command]
pub async fn settings_set_measure_speed(app: AppHandle, on: bool) -> SettingsResult {
    edit_settings(app, "settings_set_measure_speed", move |s| {
        s.choose(|c| c.measure_speed = on)
    })
    .await
}

async fn edit_settings(
    app: AppHandle,
    command: &'static str,
    edit: impl FnOnce(&mut SettingsStore) -> Result<(), SettingsError> + Send + 'static,
) -> SettingsResult {
    blocking(core_of(&app), |core| {
        let mut settings = lock(&core.settings);
        match edit(&mut settings) {
            Ok(()) => SettingsResult::Saved {
                settings: settings.view(),
            },
            Err(error) => SettingsResult::Rejected { error },
        }
    })
    .await
    .unwrap_or_else(|detail| {
        log_failure(command, &detail);
        SettingsResult::Rejected {
            error: SettingsError::CouldNotSave { detail },
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::RunStateView;

    #[test]
    fn version_is_the_package_version() {
        let config = include_str!("../tauri.conf.json");
        assert!(config.contains(&format!("\"version\": \"{}\"", app_version())));
    }

    fn view(state: RunStateView) -> ProgressView {
        ProgressView {
            state,
            bytes_done: 250,
            bytes_total: 1_000,
            ops_done: 1,
            ops_total: 4,
            bytes_left: 750,
            check_total: 0,
            check_done: 0,
            check_left: 0,
            files_done: 1,
            files_total: 4,
            problems: 0,
            seconds: 1.0,
            active: Vec::new(),
        }
    }

    fn bar(state: RunStateView) -> (ProgressBarStatus, Option<u64>) {
        let s = taskbar_state(&view(state));
        (s.status.expect("a status is always set"), s.progress)
    }

    #[test]
    fn taskbar_is_indeterminate_while_connecting() {
        assert!(matches!(
            bar(RunStateView::Connecting),
            (ProgressBarStatus::Indeterminate, None)
        ));
    }

    #[test]
    fn taskbar_shows_percent_paused_and_clears_when_finished() {
        assert!(matches!(
            bar(RunStateView::Running),
            (ProgressBarStatus::Normal, Some(25))
        ));
        assert!(matches!(
            bar(RunStateView::Paused),
            (ProgressBarStatus::Paused, Some(25))
        ));
        assert!(matches!(
            bar(RunStateView::Waiting { side: Side::Left }),
            (ProgressBarStatus::Paused, Some(25))
        ));
        assert!(matches!(
            bar(RunStateView::Finished),
            (ProgressBarStatus::None, None)
        ));
    }
}
