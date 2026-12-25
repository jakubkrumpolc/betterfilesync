//! What the drives say about themselves, and how fast they are.

use super::{AppCore, lock};
use crate::estimate::Pace;
use crate::folders::device_tiles;
use crate::views::{AppError, HealthView, ReviewView, SpeedTestOutcome, health_view};
use filesync_engine::speed::{THOROUGH, test_drive};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// The folder to test the drive at `root` with. Nobody but an administrator
/// may write files at the top of the drive Windows is on, but its folder for
/// temporary files is there for this.
fn test_folder(root: &Path, temp: PathBuf) -> PathBuf {
    match temp.starts_with(root) {
        true => temp,
        false => root.to_path_buf(),
    }
}

impl AppCore {
    /// `None` when the drive at `root` tells nothing.
    pub fn drive_health(&self, root: &str) -> Option<HealthView> {
        let health = self.engine.platform().health(Path::new(root))?;
        Some(health_view(&health))
    }

    /// Tests the drive at `root`, one of those the Drives screen lists. A
    /// sync, a compare or another test stops it.
    pub fn test_speed(&self, root: &str) -> Result<SpeedTestOutcome, AppError> {
        let shares = lock(&self.recent).network_shares();
        let platform = self.engine.platform();
        if !device_tiles(platform, &shares)
            .iter()
            .any(|t| t.root == root)
        {
            return Ok(SpeedTestOutcome::Gone);
        }
        let stop = self.new_speed_test()?;
        let dir = test_folder(Path::new(root), std::env::temp_dir());
        let result = platform
            .space(&dir)
            .and_then(|space| test_drive(&dir, space.free, THOROUGH, &stop));
        Ok(match result {
            Ok(s) => SpeedTestOutcome::Done {
                write: s.write,
                read: s.read,
                small_files: s.small_files,
            },
            Err(_) if stop.load(Ordering::Relaxed) => SpeedTestOutcome::Stopped,
            Err(e) => match e.kind() {
                io::ErrorKind::StorageFull => SpeedTestOutcome::NoRoom,
                io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                    SpeedTestOutcome::NotWritable
                }
                _ => SpeedTestOutcome::Failed {
                    detail: e.to_string(),
                },
            },
        })
    }

    /// Stops the test that is running, if any.
    pub fn stop_speed_test(&self) {
        lock(&self.speed_stop).store(true, Ordering::Relaxed);
    }

    fn new_speed_test(&self) -> Result<Arc<AtomicBool>, AppError> {
        // Held while the flag is changed, so a sync starts either before
        // this, or sees the new flag.
        let slot = lock(&self.session);
        if slot.as_ref().is_some_and(|s| s.syncing) {
            return Err(AppError::Busy);
        }
        let stop = Arc::new(AtomicBool::new(false));
        let last = std::mem::replace(&mut *lock(&self.speed_stop), Arc::clone(&stop));
        last.store(true, Ordering::Relaxed);
        Ok(stop)
    }

    /// Measures both drives of the session for an estimate of the time.
    /// `None` when it couldn't, or when the session is another one by then.
    pub fn measure_speed(&self) -> Result<Option<ReviewView>, AppError> {
        let stop = self.new_speed_test()?;
        let (compared, selection) = {
            let slot = lock(&self.session);
            let session = slot.as_ref().ok_or(AppError::NoSession)?;
            if !session.measure {
                return Err(AppError::NotApplicable);
            }
            (Arc::clone(&session.compared), session.selection.clone())
        };
        let measured = match self.engine.measure(&compared, &selection, &stop) {
            Ok(measured) => measured,
            Err(e) => {
                if !stop.load(Ordering::Relaxed) {
                    eprintln!("FastFileSync: couldn't measure the speed: {e}");
                }
                return Ok(None);
            }
        };
        let mut slot = lock(&self.session);
        let session = slot
            .as_mut()
            .filter(|s| Arc::ptr_eq(&s.compared, &compared) && !s.syncing);
        Ok(session.map(|s| {
            s.pace = Some(Pace::Measured(measured));
            s.measure = false;
            s.review()
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_own_drive_is_tested_in_the_temporary_folder() {
        let temp = PathBuf::from(r"C:\Users\a\AppData\Local\Temp");
        assert_eq!(test_folder(Path::new(r"C:\"), temp.clone()), temp);
        assert_eq!(test_folder(Path::new(r"E:\"), temp), Path::new(r"E:\"));
    }
}
