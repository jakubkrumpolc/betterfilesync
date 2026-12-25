//! How a drive is doing, as far as it tells without administrator rights.
//! Every question is asked through a handle without access rights, so this
//! can't change anything on a drive.

use super::{OwnedHandle, disk_number, open_device};
use crate::platform::{DriveHealth, HealthLevel};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    IOCTL_STORAGE_QUERY_PROPERTY, NVMeDataTypeLogPage, PropertyStandardQuery, ProtocolTypeNvme,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_MANAGEMENT_STATUS, STORAGE_PROPERTY_ID,
    STORAGE_PROTOCOL_DATA_DESCRIPTOR, STORAGE_PROTOCOL_SPECIFIC_DATA,
    STORAGE_TEMPERATURE_DATA_DESCRIPTOR, StorageDeviceManagementStatus, StorageDeviceProperty,
    StorageDeviceProtocolSpecificProperty, StorageDeviceTemperatureProperty,
};

/// The log page an NVMe drive keeps about its health.
const NVME_HEALTH_LOG: u32 = 2;
const NVME_HEALTH_LEN: usize = 512;

/// Asks a storage device about `property`. `extra` follows the question.
fn query(device: &OwnedHandle, property: STORAGE_PROPERTY_ID, extra: &[u32]) -> Option<Vec<u8>> {
    // PropertyId and QueryType, then what the property needs.
    let mut ask = vec![property.0 as u32, PropertyStandardQuery.0 as u32];
    ask.extend_from_slice(extra);
    if extra.is_empty() {
        ask.push(0);
    }
    // u64 elements keep the answer aligned.
    let mut out = [0u64; 256];
    let mut returned = 0u32;
    unsafe {
        DeviceIoControl(
            device.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(ask.as_ptr() as *const _),
            std::mem::size_of_val(&ask[..]) as u32,
            Some(out.as_mut_ptr() as *mut _),
            std::mem::size_of_val(&out) as u32,
            Some(&mut returned),
            None,
        )
    }
    .ok()?;
    let bytes: Vec<u8> = out.iter().flat_map(|x| x.to_ne_bytes()).collect();
    Some(bytes[..(returned as usize).min(bytes.len())].to_vec())
}

/// `T` from the start of `bytes`, if they are all there.
fn read<T: Copy>(bytes: &[u8]) -> Option<T> {
    (bytes.len() >= std::mem::size_of::<T>())
        .then(|| unsafe { std::ptr::read_unaligned(bytes.as_ptr() as *const T) })
}

/// The ASCII text at `offset`, trimmed; 0 means that there is none.
fn text_at(bytes: &[u8], offset: u32) -> Option<String> {
    let rest = bytes.get(offset as usize..).filter(|_| offset > 0)?;
    let end = rest.iter().position(|&b| b == 0)?;
    let text = String::from_utf8_lossy(&rest[..end]);
    let words: Vec<&str> = text.split_whitespace().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn model(device: &OwnedHandle) -> Option<String> {
    let bytes = query(device, StorageDeviceProperty, &[])?;
    let desc: STORAGE_DEVICE_DESCRIPTOR = read(&bytes)?;
    let product = text_at(&bytes, desc.ProductIdOffset)?;
    Some(match text_at(&bytes, desc.VendorIdOffset) {
        Some(vendor) if !product.starts_with(&vendor) => format!("{vendor} {product}"),
        _ => product,
    })
}

/// What Windows itself says about the drive.
fn verdict(device: &OwnedHandle) -> HealthLevel {
    let bytes = query(device, StorageDeviceManagementStatus, &[]).unwrap_or_default();
    // Its last field is a list that may be empty, so only the start counts.
    let at = std::mem::offset_of!(STORAGE_DEVICE_MANAGEMENT_STATUS, Health);
    match bytes.get(at..).and_then(read::<u32>) {
        Some(1) => HealthLevel::Failing,
        Some(2) => HealthLevel::Wearing,
        Some(3) => HealthLevel::Healthy,
        _ => HealthLevel::Unknown,
    }
}

fn temperature(device: &OwnedHandle) -> Option<i32> {
    let bytes = query(device, StorageDeviceTemperatureProperty, &[])?;
    let desc: STORAGE_TEMPERATURE_DATA_DESCRIPTOR = read(&bytes)?;
    let celsius = i32::from(desc.TemperatureInfo[0].Temperature);
    // Bridges that don't know answer 0 or nonsense.
    (desc.InfoCount > 0 && (1..=120).contains(&celsius)).then_some(celsius)
}

fn nvme_log(device: &OwnedHandle) -> Option<Vec<u8>> {
    let own = std::mem::size_of::<STORAGE_PROTOCOL_SPECIFIC_DATA>() as u32;
    let ask = [
        ProtocolTypeNvme.0 as u32,
        NVMeDataTypeLogPage.0 as u32,
        NVME_HEALTH_LOG,
        0,
        own,
        NVME_HEALTH_LEN as u32,
        0,
        0,
        0,
        0,
    ];
    let bytes = query(device, StorageDeviceProtocolSpecificProperty, &ask)?;
    let desc: STORAGE_PROTOCOL_DATA_DESCRIPTOR = read(&bytes)?;
    let start = std::mem::offset_of!(STORAGE_PROTOCOL_DATA_DESCRIPTOR, ProtocolSpecificData)
        + desc.ProtocolSpecificData.ProtocolDataOffset as usize;
    let log = bytes.get(start..start + NVME_HEALTH_LEN)?;
    Some(log.to_vec())
}

/// Fills in what the drive's own log says. The layout is in the NVMe
/// specification, "SMART / Health Information".
fn read_nvme(log: &[u8], health: &mut DriveHealth) {
    let small = |at: usize| u128::from_le_bytes(log[at..at + 16].try_into().unwrap());
    let kelvin = i32::from(u16::from_le_bytes([log[1], log[2]]));
    // All zero, or no temperature: the drive didn't really answer.
    if kelvin == 0 {
        return;
    }
    let (warning, spare, spare_least, used) = (log[0], log[3], log[4], log[5]);
    health.celsius = Some(kelvin - 273);
    health.used_percent = Some(u32::from(used));
    health.spare_percent = Some(u32::from(spare));
    // Counted in thousands of 512 bytes.
    health.bytes_written = u64::try_from(small(48).saturating_mul(512_000)).ok();
    health.hours_on = u64::try_from(small(128)).ok();
    health.media_errors = u64::try_from(small(160)).ok();
    // Bit 1 is about the temperature of the moment, which passes.
    const UNRELIABLE: u8 = 1 << 2;
    const READ_ONLY: u8 = 1 << 3;
    const SPARE_LOW: u8 = 1;
    let told = if warning & (UNRELIABLE | READ_ONLY) != 0 {
        HealthLevel::Failing
    } else if warning & SPARE_LOW != 0 || spare < spare_least || used >= 100 {
        HealthLevel::Wearing
    } else {
        HealthLevel::Healthy
    };
    health.level = health.level.max(told);
}

pub fn of_volume(letter: char) -> Option<DriveHealth> {
    let volume = open_device(&format!(r"\\.\{letter}:"))?;
    let (_, number) = disk_number(&volume)?;
    let disk = open_device(&format!(r"\\.\PhysicalDrive{number}"))?;
    let mut health = DriveHealth {
        model: model(&disk),
        level: verdict(&disk),
        celsius: temperature(&disk),
        ..DriveHealth::default()
    };
    if let Some(log) = nvme_log(&disk) {
        read_nvme(&log, &mut health);
    }
    Some(health)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn log(change: impl FnOnce(&mut Vec<u8>)) -> DriveHealth {
        let mut log = vec![0u8; NVME_HEALTH_LEN];
        log[1..3].copy_from_slice(&313u16.to_le_bytes());
        (log[3], log[4], log[5]) = (100, 10, 7);
        log[48..64].copy_from_slice(&2_000_000u128.to_le_bytes());
        log[128..144].copy_from_slice(&1_234u128.to_le_bytes());
        change(&mut log);
        let mut health = DriveHealth::default();
        read_nvme(&log, &mut health);
        health
    }

    #[test]
    fn an_nvme_log_is_read() {
        let h = log(|_| {});
        assert_eq!(h.level, HealthLevel::Healthy);
        assert_eq!((h.celsius, h.used_percent), (Some(40), Some(7)));
        assert_eq!(h.bytes_written, Some(1_024_000_000_000));
        assert_eq!((h.hours_on, h.media_errors), (Some(1_234), Some(0)));
    }

    #[test]
    fn warnings_of_the_drive_count() {
        assert_eq!(log(|l| l[0] = 1 << 2).level, HealthLevel::Failing);
        assert_eq!(log(|l| l[0] = 1 << 3).level, HealthLevel::Failing);
        assert_eq!(log(|l| l[0] = 1).level, HealthLevel::Wearing);
        assert_eq!(log(|l| l[3] = 9).level, HealthLevel::Wearing);
        assert_eq!(log(|l| l[5] = 100).level, HealthLevel::Wearing);
        // Too warm right now is no damage.
        assert_eq!(log(|l| l[0] = 1 << 1).level, HealthLevel::Healthy);
    }

    #[test]
    fn an_empty_log_says_nothing() {
        let h = log(|l| l.fill(0));
        assert_eq!(h, DriveHealth::default());
        assert_eq!(h.level, HealthLevel::Unknown);
    }

    #[test]
    fn a_better_log_does_not_overrule_windows() {
        let mut h = DriveHealth {
            level: HealthLevel::Failing,
            ..DriveHealth::default()
        };
        let mut log = vec![0u8; NVME_HEALTH_LEN];
        log[1..3].copy_from_slice(&313u16.to_le_bytes());
        (log[3], log[4]) = (100, 10);
        read_nvme(&log, &mut h);
        assert_eq!(h.level, HealthLevel::Failing);
    }

    #[test]
    fn this_pcs_drive_answers() {
        let root = std::env::var("SystemDrive").unwrap();
        let health = of_volume(root.chars().next().unwrap()).unwrap();
        assert!(health.model.is_some(), "{health:?}");
    }

    /// `cargo test -p filesync-engine -- --ignored --nocapture every_drive`
    #[test]
    #[ignore = "prints what the drives of this PC say"]
    fn every_drive_of_this_pc() {
        for letter in 'A'..='Z' {
            if let Some(health) = of_volume(letter) {
                println!("{letter}: {health:?}");
            }
        }
    }
}
