//! How the app was started, and by whom. One started for a scheduled transfer
//! stays out of the way, and closes again unless someone looks at it.

use crate::core::{AppCore, lock};
use crate::tasks::{DATA_DIR_ARG, REMOVE_ARG, SCHEDULED_ARG};
use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow, Window, WindowEvent};

/// A scheduled transfer is due. The payload is `null`; ask [`take_due`].
pub const SCHEDULE_DUE: &str = "schedule-due";

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    /// The id of the schedule the system started the app for.
    pub scheduled: Option<String>,
    pub data_dir: Option<OsString>,
    pub remove_schedules: bool,
}

impl Args {
    /// Ignores what it doesn't know.
    pub fn parse(args: impl IntoIterator<Item = OsString>) -> Args {
        let mut out = Args::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            if arg == SCHEDULED_ARG {
                out.scheduled = args.next().and_then(|id| id.into_string().ok());
            } else if arg == DATA_DIR_ARG {
                out.data_dir = args.next();
            } else if arg == REMOVE_ARG {
                out.remove_schedules = true;
            }
        }
        out
    }
}

pub struct Launch {
    /// The schedules the interface hasn't asked for yet.
    due: Mutex<Vec<String>>,
    /// Nobody started the app or has looked at it.
    unseen: AtomicBool,
}

impl Launch {
    pub fn new(scheduled: Option<String>) -> Launch {
        Launch {
            unseen: AtomicBool::new(scheduled.is_some()),
            due: Mutex::new(scheduled.into_iter().collect()),
        }
    }
}

impl Launch {
    /// The app was started again by an update, which passes on what the first
    /// start was for. That has run, or was missed; the user is here now.
    pub fn forget_start(&self, args: &Args) {
        let Some(id) = &args.scheduled else { return };
        let mut due = lock(&self.due);
        if let Some(at) = due.iter().position(|d| d == id) {
            due.remove(at);
        }
        self.unseen.store(false, Ordering::Relaxed);
    }
}

/// The system started a second copy for the schedule `id`, which this one
/// runs instead.
pub fn due(app: &AppHandle, id: String) {
    if let Some(launch) = app.try_state::<Launch>() {
        lock(&launch.due).push(id);
        let _ = app.emit(SCHEDULE_DUE, ());
    }
}

/// Shows the main window; only on the taskbar, if a schedule started the app.
pub fn show(window: &WebviewWindow) {
    #[cfg(windows)]
    if window.state::<Launch>().unseen.load(Ordering::Relaxed)
        && let Ok(hwnd) = window.hwnd()
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMINNOACTIVE, ShowWindow};
        // Tauri's own way would take the focus from what the user is doing.
        let _ = unsafe { ShowWindow(HWND(hwnd.0), SW_SHOWMINNOACTIVE) };
        return;
    }
    let _ = window.show();
}

pub fn on_window_event(window: &Window, event: &WindowEvent) {
    // A window gets the focus while it is made, and when it is only on the
    // taskbar; neither means that someone sees it.
    let on_screen =
        || window.is_visible().unwrap_or(true) && !window.is_minimized().unwrap_or(false);
    if matches!(event, WindowEvent::Focused(true)) && on_screen() {
        window
            .state::<Launch>()
            .unseen
            .store(false, Ordering::Relaxed);
    }
}

#[tauri::command]
pub fn show_window(window: WebviewWindow) {
    show(&window);
}

/// The schedules that are due and not asked for before, each once.
#[tauri::command]
pub async fn take_due(app: AppHandle) -> Vec<String> {
    let mut ids = std::mem::take(&mut *lock(&app.state::<Launch>().due));
    let mut seen = std::collections::HashSet::new();
    ids.retain(|id| seen.insert(id.clone()));
    let core = Arc::clone(&app.state::<Arc<AppCore>>());
    // Asks the system to forget those that are gone.
    tauri::async_runtime::spawn_blocking(move || {
        ids.retain(|id| core.is_due(id));
        ids
    })
    .await
    .unwrap_or_default()
}

/// Closes an app that a schedule started and nobody has looked at. Returns
/// whether it does.
#[tauri::command]
pub fn close_if_unseen(app: AppHandle, launch: State<'_, Launch>) -> bool {
    let unseen = launch.unseen.load(Ordering::Relaxed) && lock(&launch.due).is_empty();
    if unseen {
        app.exit(0);
    }
    unseen
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        Args::parse(args.iter().map(OsString::from))
    }

    #[test]
    fn a_schedule_and_its_data_folder_are_taken() {
        let args = parse(&["--scheduled", "0a1b", "--data-dir", r"D:\my data"]);
        assert_eq!(args.scheduled.as_deref(), Some("0a1b"));
        assert_eq!(args.data_dir, Some(OsString::from(r"D:\my data")));
        assert!(!args.remove_schedules);
    }

    #[test]
    fn anything_else_starts_the_app_as_always() {
        assert_eq!(parse(&["C:\\some\\file", "--what"]), Args::default());
        assert_eq!(parse(&["--scheduled"]), Args::default());
        assert!(parse(&["--remove-schedules"]).remove_schedules);
    }
}
