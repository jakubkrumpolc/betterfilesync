#![cfg(windows)]

use filesync_engine::platform::{self, DeviceKind, Location, Reachability, WAKE_TIMEOUT, probe};
use std::path::Path;

#[test]
fn resolves_and_locates_a_local_folder() {
    let d = tempfile::tempdir_in(std::env::temp_dir()).unwrap();
    let p = platform::current();
    let fr = p.resolve(d.path()).unwrap();
    assert!(
        matches!(&fr.location, Location::Volume { serial, rel } if *serial != 0 && rel.ends_with(d.path().file_name().unwrap().to_str().unwrap()))
    );
    assert_eq!(
        (fr.device.kind, fr.device.name.as_str()),
        (DeviceKind::Internal, "This PC")
    );
    let back = p.locate(&fr.location).unwrap();
    assert!(
        back.to_string_lossy()
            .eq_ignore_ascii_case(&std::path::absolute(d.path()).unwrap().to_string_lossy())
    );
}

#[test]
fn resolve_missing_folder_is_not_found() {
    let e = platform::current()
        .resolve(Path::new(r"C:\definitely\missing\folder"))
        .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::NotFound);
}

#[test]
fn space_and_devices() {
    let p = platform::current();
    let s = p.space(&std::env::temp_dir()).unwrap();
    assert!(s.free > 0 && s.total >= s.free);
    assert!(p.devices().iter().any(|d| d.info.name == "This PC"));
}

#[test]
fn keep_awake_can_be_taken_and_released() {
    for screen in [false, true] {
        drop(platform::current().keep_awake(screen).unwrap());
    }
}

#[test]
fn probe_reports_reachable_and_unreachable() {
    assert_eq!(
        probe(&std::env::temp_dir(), WAKE_TIMEOUT),
        Reachability::Reachable
    );
    assert!(matches!(
        probe(Path::new(r"C:\definitely\missing\folder"), WAKE_TIMEOUT),
        Reachability::Unreachable { .. }
    ));
}

#[test]
#[ignore = "manual: set FILESYNC_TEST_MAPPED to a mapped drive folder, e.g. Z:\\"]
fn mapped_drive_resolves_to_unc() {
    // Review Focus 5
    let mapped = std::env::var("FILESYNC_TEST_MAPPED").unwrap();
    let fr = platform::current().resolve(Path::new(&mapped)).unwrap();
    assert!(matches!(fr.location, Location::Network { .. }));
    assert!(fr.path.to_string_lossy().starts_with(r"\\"));
    assert_eq!(fr.device.kind, DeviceKind::Network);
}

#[test]
fn drive_mask_has_the_system_drive() {
    let drive = std::env::var("SystemDrive").unwrap();
    let letter = drive.chars().next().unwrap().to_ascii_uppercase();
    let bit = letter as u32 - 'A' as u32;
    assert!(platform::drive_mask() & (1 << bit) != 0);
}
