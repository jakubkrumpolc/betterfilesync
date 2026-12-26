//! Finds, downloads and installs a new version of the app. The updates are
//! this project's GitHub releases; `tauri.conf.json` has the address and the
//! key they must be signed with.

use crate::core::{AppCore, lock};
use crate::launch::Args;
use crate::progress::Throttle;
use crate::settings::write_atomic;
use crate::views::{UpdateCheck, UpdateFailure, UpdateProgress, UpdateView};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

/// A download's progress: an `UpdateProgress`.
pub const UPDATE_PROGRESS: &str = "update-progress";

/// While there is nothing new, an automatic check waits this long.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);
/// A download may take long, but not go quiet for this long.
const QUIET_TIMEOUT: Duration = Duration::from_secs(30);
/// An installer that takes longer has been given up.
const INSTALL_TAKES: Duration = Duration::from_secs(10 * 60);
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// What the last check found, and when one last found nothing.
pub struct Updates {
    found: Mutex<Option<Update>>,
    last_check: PathBuf,
    /// When an installer was started, which opens the app again.
    installing: PathBuf,
}

impl Updates {
    pub fn new(data_dir: &std::path::Path) -> Updates {
        Updates {
            found: Mutex::new(None),
            last_check: data_dir.join("last-update-check"),
            installing: data_dir.join("installing-update"),
        }
    }

    /// The installer starts the app with the arguments it had before, also
    /// the id of the schedule it was started for. This tells such a start from
    /// any other; if it can't be saved, a schedule may run twice.
    fn restarts(&self, now: u64, scheduled: Option<&str>) {
        let mark = format!("{now} {}", scheduled.unwrap_or_default());
        if let Err(e) = write_atomic(&self.installing, mark.as_bytes()) {
            eprintln!("FastFileSync: can't save that an update is installed: {e}");
        }
    }

    /// Whether this start, for the schedule `scheduled`, is the installer's
    /// and not the system's. True once.
    pub fn has_restarted(&self, scheduled: Option<&str>) -> bool {
        let mark = std::fs::read_to_string(&self.installing).unwrap_or_default();
        let _ = std::fs::remove_file(&self.installing);
        let Some((at, id)) = mark.split_once(' ') else {
            return false;
        };
        let past = at.parse().ok().and_then(|at| now_seconds().checked_sub(at));
        past.is_some_and(|past| past < INSTALL_TAKES.as_secs()) && id == scheduled.unwrap_or("")
    }

    fn checked_at(&self) -> Option<u64> {
        let text = std::fs::read_to_string(&self.last_check).ok()?;
        text.trim().parse().ok()
    }

    /// If it can't be saved, the next start checks again.
    fn nothing_new(&self, now: u64) {
        if let Err(e) = write_atomic(&self.last_check, now.to_string().as_bytes()) {
            eprintln!("FastFileSync: can't save the time of the update check: {e}");
        }
    }
}

fn now_seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// A time in the future is a clock that was wrong, so it doesn't count.
fn due(last: Option<u64>, now: u64) -> bool {
    last.and_then(|last| now.checked_sub(last))
        .is_none_or(|past| past >= CHECK_EVERY.as_secs())
}

/// The release's notes, one per line, as `scripts/release.mjs` writes them.
fn notes(body: Option<&str>) -> Vec<String> {
    body.unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn failure(e: Error) -> UpdateFailure {
    let detail = e.to_string();
    match e {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => UpdateFailure::NotTrusted { detail },
        Error::Reqwest(_) | Error::Network(_) => UpdateFailure::Download { detail },
        _ => UpdateFailure::Install { detail },
    }
}

/// Looks for a new version. Unless the user `asked`, only when Settings
/// allows it and the last check is long enough ago.
#[tauri::command]
pub async fn update_check(app: AppHandle, asked: bool) -> UpdateCheck {
    let updates = app.state::<Updates>();
    if !asked {
        let allowed = lock(&app.state::<Arc<AppCore>>().settings)
            .choices()
            .check_updates;
        if !allowed || !due(updates.checked_at(), now_seconds()) {
            return UpdateCheck::NotNow;
        }
    }
    let answer = async {
        app.updater_builder()
            .timeout(CHECK_TIMEOUT)
            .configure_client(|client| client.read_timeout(QUIET_TIMEOUT))
            .build()?
            .check()
            .await
    };
    match answer.await {
        Ok(Some(mut update)) => {
            // It was for the check; the download may take longer.
            update.timeout = None;
            let view = UpdateView {
                version: update.version.clone(),
                notes: notes(update.body.as_deref()),
            };
            *lock(&updates.found) = Some(update);
            UpdateCheck::Available { update: view }
        }
        Ok(None) => {
            *lock(&updates.found) = None;
            updates.nothing_new(now_seconds());
            UpdateCheck::UpToDate
        }
        Err(e) => {
            eprintln!("FastFileSync: can't check for updates: {e}");
            UpdateCheck::Failed {
                detail: e.to_string(),
            }
        }
    }
}

/// Downloads the version the last check found and starts its installer, which
/// opens the app again. Only comes back if that fails.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Option<UpdateFailure> {
    install(&app).await.err()
}

async fn install(app: &AppHandle) -> Result<(), UpdateFailure> {
    let update = lock(&app.state::<Updates>().found).clone();
    let update = update.ok_or_else(|| UpdateFailure::Download {
        detail: "no update was found".into(),
    })?;
    let core = Arc::clone(&app.state::<Arc<AppCore>>());
    let _no_sync = core.hold_syncs().ok_or(UpdateFailure::Busy)?;
    let throttle = Throttle::new(PROGRESS_EVERY);
    let mut done = 0;
    let bytes = update
        .download(
            |chunk, total| {
                done += chunk as u64;
                if throttle.ready(Instant::now()) || Some(done) == total {
                    let _ = app.emit(UPDATE_PROGRESS, UpdateProgress { done, total });
                }
            },
            || {},
        )
        .await
        .map_err(|e| {
            eprintln!("FastFileSync: can't download the update: {e}");
            failure(e)
        })?;
    let updates = app.state::<Updates>();
    let scheduled = Args::parse(std::env::args_os().skip(1)).scheduled;
    updates.restarts(now_seconds(), scheduled.as_deref());
    // On Windows the app ends in here.
    update.install(bytes).map_err(|e| {
        updates.has_restarted(None);
        eprintln!("FastFileSync: can't install the update: {e}");
        failure(e)
    })?;
    app.restart()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_is_due_after_a_day() {
        const DAY: u64 = 86_400;
        assert!(due(None, 5 * DAY));
        assert!(!due(Some(5 * DAY), 5 * DAY));
        assert!(!due(Some(4 * DAY + 1), 5 * DAY));
        assert!(due(Some(4 * DAY), 5 * DAY));
        assert!(due(Some(6 * DAY), 5 * DAY), "a clock that was wrong");
    }

    #[test]
    fn the_last_check_is_remembered_and_a_damaged_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let updates = Updates::new(dir.path());
        assert_eq!(updates.checked_at(), None);
        updates.nothing_new(1_234);
        assert_eq!(Updates::new(dir.path()).checked_at(), Some(1_234));
        std::fs::write(&updates.last_check, "soon").unwrap();
        assert_eq!(updates.checked_at(), None);
    }

    #[test]
    fn the_start_after_an_update_is_told_from_others() {
        let dir = tempfile::tempdir().unwrap();
        let updates = Updates::new(dir.path());
        assert!(!updates.has_restarted(None));
        updates.restarts(now_seconds(), None);
        assert!(updates.has_restarted(None));
        assert!(!updates.has_restarted(None), "only once");
        updates.restarts(now_seconds() - 3_600, None);
        assert!(!updates.has_restarted(None), "that one never came");
        updates.restarts(now_seconds(), Some("a1"));
        assert!(updates.has_restarted(Some("a1")));
        updates.restarts(now_seconds(), Some("a1"));
        assert!(
            !updates.has_restarted(Some("b2")),
            "the system's, for another"
        );
    }

    #[test]
    fn notes_are_lines() {
        assert_eq!(notes(Some("One.\r\n\n  Two. \n")), ["One.", "Two."]);
        assert!(notes(None).is_empty());
    }

    #[test]
    fn a_wrong_signature_is_told_from_a_bad_connection() {
        let mismatch = Error::SignedVersionMismatch {
            signed: "0.4.0".into(),
            announced: "0.9.0".into(),
        };
        assert!(matches!(
            failure(mismatch),
            UpdateFailure::NotTrusted { .. }
        ));
        assert!(matches!(
            failure(Error::Network("404".into())),
            UpdateFailure::Download { .. }
        ));
        assert!(matches!(
            failure(Error::TempDirNotFound),
            UpdateFailure::Install { .. }
        ));
    }

    /// Without these an update could come from anyone, or be an old one.
    #[test]
    fn updates_must_be_signed_for_their_version_and_come_over_https() {
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let updater = &conf["plugins"]["updater"];
        assert_eq!(updater["requireSignedVersion"], true);
        assert!(updater["pubkey"].as_str().is_some_and(|k| k.len() > 50));
        assert!(updater["dangerousInsecureTransportProtocol"].is_null());
        assert!(updater["allowDowngrades"].is_null());
        for endpoint in updater["endpoints"].as_array().unwrap() {
            assert!(endpoint.as_str().unwrap().starts_with("https://"));
        }
    }
}
