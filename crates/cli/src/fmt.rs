//! Number formatting for the command-line output.

const UNITS: [&str; 6] = ["B", "KB", "MB", "GB", "TB", "PB"];

/// A size in 1000-based units: `3 B`, `1.5 MB`, `18.3 GB`. KB and up get one
/// decimal. The unit is picked after rounding, so nothing shows as `1000.0 KB`.
pub fn fmt_bytes(bytes: u64) -> String {
    if bytes < 1000 {
        return format!("{bytes} B");
    }
    let mut unit = 1;
    let mut divisor = 1000u128;
    while unit < UNITS.len() - 1 && u128::from(bytes) >= divisor * 1000 {
        unit += 1;
        divisor *= 1000;
    }
    let mut tenths = (u128::from(bytes) * 10 + divisor / 2) / divisor;
    if tenths >= 10_000 && unit < UNITS.len() - 1 {
        unit += 1;
        divisor *= 1000;
        tenths = (u128::from(bytes) * 10 + divisor / 2) / divisor;
    }
    format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[unit])
}

/// `1 file`, `3 files`.
pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}
