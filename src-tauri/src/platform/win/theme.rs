//! System theme + accent colour from the registry (docs/01 §2 item 6).

use serde::Serialize;
use windows::core::PCWSTR;
use windows::Win32::Foundation::WIN32_ERROR;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ThemeInfo {
    /// `light` | `dark`
    pub mode: String,
    pub dark: bool,
    /// `#RRGGBB`
    pub accent: String,
}

pub fn detect() -> ThemeInfo {
    let dark = read_dword(
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        "AppsUseLightTheme",
    )
    .map(|light| light == 0)
    .unwrap_or(false);

    let accent = read_dword(r"Software\Microsoft\Windows\DWM", "ColorizationColor")
        .map(|argb| format!("#{:06X}", argb & 0x00FF_FFFF))
        .unwrap_or_else(|| "#0A84FF".to_string());

    ThemeInfo {
        mode: if dark { "dark" } else { "light" }.to_string(),
        dark,
        accent,
    }
}

fn read_dword(subkey: &str, value: &str) -> Option<u32> {
    let subkey: Vec<u16> = subkey.encode_utf16().chain(std::iter::once(0)).collect();
    let value: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();

    let mut data: u32 = 0;
    let mut size: u32 = std::mem::size_of::<u32>() as u32;

    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut data as *mut u32 as *mut core::ffi::c_void),
            Some(&mut size),
        )
    };

    (status == WIN32_ERROR(0)).then_some(data)
}
