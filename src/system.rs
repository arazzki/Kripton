//! Win32 probe for the battery state that feeds the closed-mode ring.
//!
//! Sprint 2 moved audio analysis to `wave.rs`: the loopback FFT reports both
//! the five bands and the scalar peak, so no meter endpoint is needed here.

use std::ffi::c_void;

use windows::{
    core::{w, PCWSTR},
    Win32::{
        Foundation::ERROR_SUCCESS,
        System::{
            Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS},
            Registry::{
                RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER,
                KEY_QUERY_VALUE, REG_VALUE_TYPE,
            },
        },
        UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
        },
    },
};

use crate::state::AppearanceMode;

const PERSONALIZE_KEY: PCWSTR =
    w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
const APPS_USE_LIGHT_THEME: PCWSTR = w!("AppsUseLightTheme");
const SYSTEM_USES_LIGHT_THEME: PCWSTR = w!("SystemUsesLightTheme");

/// Resolves whether dark mode should be active for a given persisted preference
/// and current Windows theme flag.
pub fn resolve_dark_mode(mode: AppearanceMode, system_is_dark: bool) -> bool {
    match mode {
        AppearanceMode::Auto => system_is_dark,
        AppearanceMode::Dark => true,
        AppearanceMode::Light => false,
    }
}

/// Parses a little-endian `REG_DWORD` value from Windows Personalize settings:
/// `0` means Dark theme (`true`), non-zero means Light theme (`false`).
pub fn parse_theme_dword(bytes: &[u8]) -> Option<bool> {
    let raw: [u8; 4] = bytes.try_into().ok()?;
    Some(u32::from_le_bytes(raw) == 0)
}

fn read_personalize_dword(value_name: PCWSTR) -> Option<bool> {
    unsafe {
        let mut key = HKEY::default();
        let status = RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PERSONALIZE_KEY,
            None,
            KEY_QUERY_VALUE,
            &mut key,
        );
        if status != ERROR_SUCCESS {
            return None;
        }

        let mut buf = [0u8; 4];
        let mut size = buf.len() as u32;
        let mut reg_type = REG_VALUE_TYPE::default();
        let status = RegQueryValueExW(
            key,
            value_name,
            None,
            Some(&mut reg_type),
            Some(buf.as_mut_ptr()),
            Some(&mut size),
        );
        let _ = RegCloseKey(key);

        if status == ERROR_SUCCESS && size == 4 {
            parse_theme_dword(&buf)
        } else {
            None
        }
    }
}

/// Reads the user's Windows Dark/Light mode preference from the registry.
/// Falls back to Dark (`true`) when unavailable.
pub fn read_system_dark_mode() -> bool {
    read_personalize_dword(APPS_USE_LIGHT_THEME)
        .or_else(|| read_personalize_dword(SYSTEM_USES_LIGHT_THEME))
        .unwrap_or(true)
}

/// Returns `true` when Windows client-area animations are disabled
/// ("Animation effects" off in Accessibility / Visual Effects).
pub fn read_reduced_motion() -> bool {
    let mut enabled: i32 = 1;
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut i32 as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && enabled == 0
}

const BATTERY_FLAG_CHARGING: u8 = 8;
const BATTERY_FLAG_NO_BATTERY: u8 = 128;
const BATTERY_FLAG_UNKNOWN: u8 = 255;
const BATTERY_PERCENT_UNKNOWN: u8 = 255;

/// Radius of the stroked path that forms the closed-mode battery ring. The
/// ring is 18 px wide; a 2.5 px stroke leaves a 7.75 px centre radius.
pub const RING_CENTER: f32 = 9.0;
pub const RING_RADIUS: f32 = 7.75;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatteryStatus {
    pub present: bool,
    /// 0.0 - 100.0. Unknown or absent batteries report 100.0 so the desktop
    /// fallback can draw a full track plus an AC glyph.
    pub percent: f32,
    pub charging: bool,
    pub on_ac: bool,
}

impl BatteryStatus {
    pub const fn desktop() -> Self {
        Self {
            present: false,
            percent: 100.0,
            charging: false,
            on_ac: false,
        }
    }
}

impl Default for BatteryStatus {
    fn default() -> Self {
        Self::desktop()
    }
}

pub fn read_battery() -> BatteryStatus {
    let mut raw = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut raw) }.is_err() {
        return BatteryStatus::desktop();
    }

    let no_battery = raw.BatteryFlag & BATTERY_FLAG_NO_BATTERY != 0;
    let unknown = raw.BatteryFlag == BATTERY_FLAG_UNKNOWN
        || raw.BatteryLifePercent == BATTERY_PERCENT_UNKNOWN;
    let present = !no_battery && !unknown;
    let percent = if raw.BatteryLifePercent <= 100 {
        raw.BatteryLifePercent as f32
    } else {
        0.0
    };

    BatteryStatus {
        present,
        percent: if present { percent } else { 100.0 },
        charging: raw.BatteryFlag & BATTERY_FLAG_CHARGING != 0,
        on_ac: raw.ACLineStatus == 1,
    }
}

/// End point and flags for the progress arc. Coordinates are in the 18 x 18
/// viewbox used by the Slint `Path`, starting at 12 o'clock and moving
/// clockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BatteryArc {
    pub end_x: f32,
    pub end_y: f32,
    pub large: bool,
    pub visible: bool,
    pub full: bool,
}

pub fn battery_arc(percent: f32) -> BatteryArc {
    let progress = (percent / 100.0).clamp(0.0, 1.0);
    let angle = progress * std::f32::consts::TAU;

    BatteryArc {
        end_x: RING_CENTER + RING_RADIUS * angle.sin(),
        end_y: RING_CENTER - RING_RADIUS * angle.cos(),
        large: progress > 0.5,
        visible: progress > 0.004,
        full: progress > 0.996,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_starts_at_twelve_oclock() {
        let arc = battery_arc(0.0);
        assert!(!arc.visible);
        assert!((arc.end_x - 9.0).abs() < 0.001);
        assert!((arc.end_y - 1.25).abs() < 0.001);
    }

    #[test]
    fn arc_tracks_quarter_turns() {
        let quarter = battery_arc(25.0);
        assert!((quarter.end_x - 16.75).abs() < 0.01);
        assert!((quarter.end_y - 9.0).abs() < 0.01);
        assert!(!quarter.large);

        let half = battery_arc(50.0);
        assert!((half.end_x - 9.0).abs() < 0.01);
        assert!((half.end_y - 16.75).abs() < 0.01);
        assert!(!half.large);

        let three_quarters = battery_arc(75.0);
        assert!((three_quarters.end_x - 1.25).abs() < 0.01);
        assert!((three_quarters.end_y - 9.0).abs() < 0.01);
        assert!(three_quarters.large);
    }

    #[test]
    fn full_battery_uses_full_circle() {
        let full = battery_arc(100.0);
        assert!(full.visible);
        assert!(full.full);
        assert!((full.end_x - 9.0).abs() < 0.01);
        assert!((full.end_y - 1.25).abs() < 0.01);
    }

    #[test]
    fn desktop_fallback_is_not_a_battery() {
        let status = BatteryStatus::desktop();
        assert!(!status.present);
        assert_eq!(status.percent, 100.0);
    }

    #[test]
    fn resolve_dark_mode_respects_override_and_auto() {
        use crate::state::AppearanceMode;

        assert!(resolve_dark_mode(AppearanceMode::Auto, true));
        assert!(!resolve_dark_mode(AppearanceMode::Auto, false));
        assert!(resolve_dark_mode(AppearanceMode::Dark, false));
        assert!(!resolve_dark_mode(AppearanceMode::Light, true));
    }

    #[test]
    fn parse_theme_dword_interprets_zero_as_dark() {
        assert_eq!(parse_theme_dword(&0u32.to_le_bytes()), Some(true));
        assert_eq!(parse_theme_dword(&1u32.to_le_bytes()), Some(false));
        assert_eq!(parse_theme_dword(&[0, 1]), None);
    }
}
