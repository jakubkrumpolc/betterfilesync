//! The drive-letter watcher: polls the drive-letter mask every second and
//! says when it changes (ruling A1). `GetLogicalDrives` is local only, so
//! this never touches a network share.

use filesync_engine::platform;
use std::thread;
use std::time::Duration;

/// How often the mask is read.
pub const POLL_EVERY: Duration = Duration::from_secs(1);

/// Tells a changed mask from the last one seen.
#[derive(Debug, Default)]
pub struct DriveWatch {
    pub last: Option<u32>,
}

impl DriveWatch {
    /// True when `mask` differs from the last mask seen. The first mask is
    /// not a change: there is nothing to compare it with.
    pub fn changed(&mut self, mask: u32) -> bool {
        let changed = self.last.is_some_and(|last| last != mask);
        self.last = Some(mask);
        changed
    }
}

/// Starts a thread that reads the mask every [`POLL_EVERY`] for the rest
/// of the app's life and calls `on_change` when it changes.
pub fn spawn(on_change: impl Fn() + Send + 'static) -> std::io::Result<()> {
    thread::Builder::new()
        .name("drive-watch".into())
        .spawn(move || {
            let mut watch = DriveWatch::default();
            loop {
                if watch.changed(platform::drive_mask()) {
                    on_change();
                }
                thread::sleep(POLL_EVERY);
            }
        })
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_mask_is_not_a_change() {
        let mut w = DriveWatch::default();
        assert!(!w.changed(0b100));
    }

    #[test]
    fn changed_mask_is_a_change() {
        let mut w = DriveWatch::default();
        w.changed(0b100);
        assert!(w.changed(0b10100));
    }

    #[test]
    fn same_mask_is_not_a_change() {
        let mut w = DriveWatch::default();
        w.changed(0b100);
        w.changed(0b10100);
        assert!(!w.changed(0b10100));
    }
}
