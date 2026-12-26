pub mod commands;
pub mod core;
pub mod drives;
pub mod estimate;
pub mod folders;
pub mod history;
pub mod launch;
pub mod live;
pub mod look;
pub mod progress;
pub mod queue;
pub mod recent;
pub mod schedules;
pub mod session;
pub mod settings;
pub mod takeover;
pub mod tasks;
pub mod update;
pub mod views;

use crate::core::AppCore;
use crate::launch::{Args, Launch};
#[cfg(windows)]
use crate::tasks::SystemTasks;
use crate::tasks::Tasks;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::{App, Emitter, Manager};

/// How long the main window may stay hidden before it is shown anyway. The
/// interface shows it after its first paint; this covers an interface that
/// fails to start.
const SHOW_ANYWAY_AFTER: Duration = Duration::from_secs(3);

/// The data folder: `FILESYNC_DATA_DIR`, else `%LOCALAPPDATA%\FastFileSync`,
/// the same as the CLI. `None` when neither is set.
pub fn data_dir(
    filesync_data_dir: Option<OsString>,
    local_app_data: Option<OsString>,
) -> Option<PathBuf> {
    filesync_data_dir
        .map(PathBuf::from)
        .or_else(|| local_app_data.map(|p| PathBuf::from(p).join("FastFileSync")))
}

fn setup(app: &mut App, args: &Args) -> Result<(), Box<dyn std::error::Error>> {
    // A data folder someone chose is theirs alone.
    let chosen = args
        .data_dir
        .clone()
        .or_else(|| std::env::var_os("FILESYNC_DATA_DIR"));
    let dir = match data_dir(chosen.clone(), std::env::var_os("LOCALAPPDATA")) {
        Some(dir) => dir,
        None => app.path().app_local_data_dir()?,
    };
    let mut left_behind = None;
    if chosen.is_none() {
        let old = dir.with_file_name(takeover::OLD_NAME);
        if takeover::is_due(&old, &dir) && !takeover::old_app_is_closed() {
            std::process::exit(0);
        }
        for (path, e) in takeover::bring_over(&old, &dir) {
            eprintln!("FastFileSync: can't bring over {}: {e}", path.display());
            if path.ends_with(takeover::SETTINGS) {
                left_behind = Some((path, e));
            }
        }
    }
    // Without the folder, Recent, settings and logs aren't saved, but
    // compare and sync still work.
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!(
            "FastFileSync: can't create the data folder {}: {e}",
            dir.display()
        );
    }
    let updates = update::Updates::new(&dir);
    if updates.has_restarted(args.scheduled.as_deref()) {
        app.state::<Launch>().forget_start(args);
    }
    app.manage(updates);
    let mut core = AppCore::for_os(dir);
    if let Some(tasks) = system_tasks(&app.config().identifier, chosen.map(PathBuf::from)) {
        core = core.with_tasks(tasks);
    }
    let core = Arc::new(core);
    if let Some((old, e)) = left_behind {
        core::lock(&core.settings).left_behind(old, &e);
    }
    core.say_what_was_missed();
    let theme = core::lock(&core.settings).choices().theme;
    // Reading many logs takes a moment, so it doesn't wait for History.
    let first = Arc::clone(&core);
    std::thread::spawn(move || first.take_over_logs());
    app.manage(Arc::clone(&core));

    let window = app.get_webview_window("main");
    let mica = window.as_ref().is_some_and(|w| look::apply(w).mica);
    if let Some(window) = &window {
        look::set_theme(window, theme);
    }
    app.manage(commands::Mica(mica));

    let handle = app.handle().clone();
    drives::spawn(move || {
        let _ = handle.emit(commands::DRIVES_CHANGED, ());
    })?;

    let handle = app.handle().clone();
    std::thread::Builder::new()
        .name("show-anyway".into())
        .spawn(move || {
            std::thread::sleep(SHOW_ANYWAY_AFTER);
            if let Some(window) = handle.get_webview_window("main")
                && window.is_visible().is_ok_and(|shown| !shown)
            {
                launch::show(&window);
            }
        })?;
    // Asks the system about each one, which takes a moment.
    std::thread::spawn(move || core.refresh_tasks());
    Ok(())
}

/// Brings the open window to the front, for a second start of FastFileSync.
#[cfg(desktop)]
fn focus_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// The system's own, to start this app with. `None` where there is none yet.
fn system_tasks(identifier: &str, data_dir: Option<PathBuf>) -> Option<Arc<dyn Tasks>> {
    #[cfg(windows)]
    {
        Some(Arc::new(SystemTasks {
            folder: tasks::folder_name(identifier).to_string(),
            exe: std::env::current_exe().ok()?,
            data_dir,
        }))
    }
    #[cfg(not(windows))]
    {
        let _ = (identifier, data_dir);
        None
    }
}

/// For the uninstaller: without the app, its tasks would only fail.
fn remove_schedules(identifier: &str) {
    #[cfg(windows)]
    {
        let tasks = SystemTasks {
            folder: tasks::folder_name(identifier).to_string(),
            exe: PathBuf::new(),
            data_dir: None,
        };
        if let Err(e) = tasks.remove_all() {
            eprintln!("FastFileSync: can't remove the schedules: {e}");
        }
    }
    #[cfg(not(windows))]
    let _ = identifier;
}

pub fn run() {
    let context = tauri::generate_context!();
    let args = Args::parse(std::env::args_os().skip(1));
    if args.remove_schedules {
        remove_schedules(&context.config().identifier);
        return;
    }
    // From the first moment: a second start can come before `setup` is done.
    let builder = tauri::Builder::default().manage(Launch::new(args.scheduled.clone()));
    // Must be the first plugin: a second start ends here, before it does
    // anything else. Two copies would sync and save settings over each other.
    #[cfg(desktop)]
    let builder =
        builder.plugin(tauri_plugin_single_instance::init(
            |app, args, _cwd| match Args::parse(args.into_iter().skip(1).map(OsString::from))
                .scheduled
            {
                Some(id) => launch::due(app, id),
                None => focus_main_window(app),
            },
        ));
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| setup(app, &args))
        .on_window_event(launch::on_window_event)
        .invoke_handler(tauri::generate_handler![
            commands::app_version,
            commands::window_look,
            commands::list_devices,
            commands::inspect_folder,
            commands::start_compare,
            commands::cancel_compare,
            commands::folder_rows,
            commands::set_left_out,
            commands::set_loose_files,
            commands::set_opted_in,
            commands::set_resolution,
            commands::query_items,
            commands::start_sync,
            commands::pause_sync,
            commands::resume_sync,
            commands::cancel_sync,
            commands::retry_sync_now,
            commands::sync_folders,
            commands::sync_log,
            commands::sync_speed,
            commands::open_log,
            commands::open_restore_folder,
            commands::eject_drive,
            commands::history_list,
            commands::history_folders,
            commands::history_log,
            commands::open_history_log,
            commands::open_history_restore_folder,
            commands::recent_list,
            commands::recent_remove,
            commands::settings_get,
            commands::settings_add,
            commands::settings_remove,
            commands::settings_accept_problem,
            commands::settings_set_theme,
            commands::settings_set_check_copies,
            commands::settings_set_keep_screen_on,
            commands::settings_set_find_moves,
            commands::settings_set_check_updates,
            commands::settings_set_measure_speed,
            commands::drive_health,
            commands::test_speed,
            commands::stop_speed_test,
            commands::measure_speed,
            commands::queue_list,
            commands::queue_add,
            commands::queue_remove,
            commands::queue_take,
            commands::queue_put_back,
            commands::schedule_list,
            commands::schedules_problem,
            commands::schedule_add,
            commands::schedule_set_when,
            commands::schedule_set_on,
            commands::schedule_remove,
            commands::schedules_seen,
            commands::schedule_start,
            launch::show_window,
            launch::take_due,
            launch::close_if_unseen,
            update::update_check,
            update::update_install,
        ])
        .run(context)
        .expect("error while running FastFileSync");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Without `connect-src`, WebView2 blocks the calls to the core and Tauri
    /// falls back to a slower way, with an error for each start.
    #[test]
    fn the_csp_lets_the_interface_reach_the_core() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let csp = conf["app"]["security"]["csp"].as_str().unwrap();
        assert!(
            csp.split(';')
                .any(|d| d.trim() == "connect-src ipc: http://ipc.localhost"),
            "{csp}"
        );
    }

    #[test]
    fn data_dir_is_the_clis() {
        let os = |s: &str| Some(OsString::from(s));
        assert_eq!(
            data_dir(os(r"D:\fs"), os(r"C:\Users\a\AppData\Local")),
            Some(PathBuf::from(r"D:\fs"))
        );
        assert_eq!(
            data_dir(None, os(r"C:\Users\a\AppData\Local")),
            Some(PathBuf::from(r"C:\Users\a\AppData\Local").join("FastFileSync"))
        );
        assert_eq!(data_dir(None, None), None);
    }
}
