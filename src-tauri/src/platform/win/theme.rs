//! System theme + accent colour from the registry (docs/01 §2 item 6).

use serde::Serialize;

use super::registry::read_dword;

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
