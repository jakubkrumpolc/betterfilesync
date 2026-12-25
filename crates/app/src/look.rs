//! The Windows look (spec 8.4's small Windows-styling module): the Mica
//! backdrop on Windows 11 and the accent colours from Windows. Elsewhere,
//! and on Windows 10, there is no Mica and the interface paints a plain
//! background. This is the only app module that calls Windows APIs.

use crate::views::{ThemeChoice, WindowLook};
use tauri::window::{Effect, EffectsBuilder};
use tauri::{Runtime, Theme, WebviewWindow};

/// The accent for light mode when Windows can't tell: Windows 11's default
/// `AccentDark1`.
pub const DEFAULT_ACCENT_LIGHT: &str = "#005fb8";
/// The accent for dark mode when Windows can't tell: Windows 11's default
/// `AccentLight2`.
pub const DEFAULT_ACCENT_DARK: &str = "#60cdff";

/// `#rrggbb`, lowercase.
pub fn hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Puts the Mica backdrop behind `window` on Windows 11. Returns the look,
/// with `mica` true when Mica was applied.
pub fn apply<R: Runtime>(window: &WebviewWindow<R>) -> WindowLook {
    let mica = os::windows_11()
        && window
            .set_effects(EffectsBuilder::new().effect(Effect::Mica).build())
            .is_ok();
    current(mica)
}

/// Makes `window` light or dark: its title bar and Mica, and what the page
/// gets from `prefers-color-scheme`, which the interface goes by.
pub fn set_theme<R: Runtime>(window: &WebviewWindow<R>, theme: ThemeChoice) {
    let theme = match theme {
        ThemeChoice::Auto => None,
        ThemeChoice::Light => Some(Theme::Light),
        ThemeChoice::Dark => Some(Theme::Dark),
    };
    if let Err(e) = window.set_theme(theme) {
        eprintln!("FastFileSync: can't set the window's theme: {e}");
    }
}

/// The look with the accent colours read now.
pub fn current(mica: bool) -> WindowLook {
    let (light, dark) = os::accents();
    WindowLook {
        mica,
        accent_light: light.unwrap_or_else(|| DEFAULT_ACCENT_LIGHT.to_string()),
        accent_dark: dark.unwrap_or_else(|| DEFAULT_ACCENT_DARK.to_string()),
    }
}

#[cfg(windows)]
mod os {
    use super::hex;
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    use windows::Wdk::System::SystemServices::RtlGetVersion;
    use windows::Win32::System::SystemInformation::OSVERSIONINFOW;

    /// The first Windows 11 build.
    const WINDOWS_11_BUILD: u32 = 22000;

    /// True on Windows 11. `RtlGetVersion` reports the real build, with no
    /// compatibility shims.
    pub fn windows_11() -> bool {
        let mut info = OSVERSIONINFOW {
            dwOSVersionInfoSize: std::mem::size_of::<OSVERSIONINFOW>() as u32,
            ..Default::default()
        };
        // SAFETY: `info` is a valid OSVERSIONINFOW with its size field set.
        let status = unsafe { RtlGetVersion(&mut info) };
        status.is_ok() && info.dwBuildNumber >= WINDOWS_11_BUILD
    }

    /// The accent for light mode (`AccentDark1`) and for dark mode
    /// (`AccentLight2`); `None` for one Windows can't give.
    pub fn accents() -> (Option<String>, Option<String>) {
        let Ok(settings) = UISettings::new() else {
            return (None, None);
        };
        let read = |ty| settings.GetColorValue(ty).ok().map(|c| hex(c.R, c.G, c.B));
        (
            read(UIColorType::AccentDark1),
            read(UIColorType::AccentLight2),
        )
    }
}

#[cfg(not(windows))]
mod os {
    pub fn windows_11() -> bool {
        false
    }

    pub fn accents() -> (Option<String>, Option<String>) {
        (None, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_is_lowercase_rrggbb() {
        assert_eq!(hex(0, 95, 184), "#005fb8");
    }
}
