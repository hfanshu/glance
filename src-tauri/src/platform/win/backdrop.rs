//! Material (frosted-glass) strategy with a documented degradation chain.
//!
//! ## What M0 measured on this machine (Windows 11 build 26300)
//!
//! A Tauri `transparent: true` window keeps per-pixel alpha through tao's
//! "sheet of glass": `DwmEnableBlurBehindWindow` with an **empty** blur region.
//! Every native blur path overwrites that composition and the 24px margin turns
//! opaque black, which kills the floating-card look:
//!
//! | path | real-time blur | keeps per-pixel alpha |
//! | --- | --- | --- |
//! | `SetWindowCompositionAttribute` blur / acrylic | no (flat tint on this build) | no |
//! | `DwmEnableBlurBehindWindow` with null region | no | no |
//! | sheet of glass (empty region) | no | **yes** |
//!
//! So `auto` resolves to sheet-of-glass + wallpaper sampling, and the accent
//! paths stay available as opt-in experiments. See `spikes/m0/REPORT.md`.

use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use tauri::WebviewWindow;

use super::shell;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    Auto,
    /// Sheet-of-glass + wallpaper sampling in the WebView (the product default).
    Wallpaper,
    /// Accent acrylic (`ACCENT_ENABLE_ACRYLICBLURBEHIND`). Opaque surface.
    Acrylic,
    /// Accent blur (`ACCENT_ENABLE_BLURBEHIND`). Opaque surface.
    Blur,
    /// Sheet of glass only: per-pixel alpha, no frost.
    Dwm,
    /// Win11 system backdrop (Mica). Refuses to render on layered windows.
    Mica,
    /// No native call at all.
    Solid,
}

impl Material {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "wallpaper" => Some(Self::Wallpaper),
            "acrylic" => Some(Self::Acrylic),
            "blur" => Some(Self::Blur),
            "dwm" | "glass" => Some(Self::Dwm),
            "mica" => Some(Self::Mica),
            "solid" => Some(Self::Solid),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Wallpaper => "wallpaper",
            Self::Acrylic => "acrylic",
            Self::Blur => "blur",
            Self::Dwm => "dwm",
            Self::Mica => "mica",
            Self::Solid => "solid",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppliedMaterial {
    pub requested: String,
    pub actual: String,
    pub tint: [u8; 4],
    /// Why the requested mode was not used verbatim, if it was not.
    pub note: String,
}

/// The native tint is kept almost fully transparent: the CSS layer owns the
/// visual tint, the native layer only supplies (or refuses) the blur.
fn native_tint(material: Material, dark: bool) -> Option<(u8, u8, u8, u8)> {
    match material {
        Material::Blur => Some((0, 0, 0, 0)),
        Material::Acrylic => {
            if dark {
                Some((12, 12, 14, 1))
            } else {
                Some((255, 255, 255, 1))
            }
        }
        _ => None,
    }
}

pub fn apply(window: &WebviewWindow, requested: Material, dark: bool) -> AppliedMaterial {
    let chain: Vec<Material> = match requested {
        // Native blur and per-pixel alpha are mutually exclusive here, so the
        // default keeps the alpha and synthesises the frost from the wallpaper.
        Material::Auto => vec![Material::Wallpaper, Material::Dwm, Material::Solid],
        other => vec![other, Material::Solid],
    };

    let mut notes: Vec<String> = Vec::new();
    for candidate in chain {
        match try_apply(window, candidate, dark) {
            Ok(()) => {
                if requested != Material::Auto && candidate != requested {
                    notes.push(format!(
                        "requested '{}' failed, fell back to '{}'",
                        requested.as_str(),
                        candidate.as_str()
                    ));
                }
                let tint = native_tint(candidate, dark).unwrap_or((0, 0, 0, 0));
                tracing::info!(
                    requested = requested.as_str(),
                    actual = candidate.as_str(),
                    "material applied"
                );
                return AppliedMaterial {
                    requested: requested.as_str().to_string(),
                    actual: candidate.as_str().to_string(),
                    tint: [tint.0, tint.1, tint.2, tint.3],
                    note: notes.join("; "),
                };
            }
            Err(err) => {
                tracing::warn!(material = candidate.as_str(), "material failed: {err:?}");
                notes.push(format!("{}: {err}", candidate.as_str()));
            }
        }
    }

    AppliedMaterial {
        requested: requested.as_str().to_string(),
        actual: Material::Solid.as_str().to_string(),
        tint: [0, 0, 0, 0],
        note: notes.join("; "),
    }
}

fn try_apply(window: &WebviewWindow, material: Material, dark: bool) -> Result<()> {
    match material {
        // Same native work as sheet-of-glass: the frosting is done in CSS from a
        // wallpaper sample, so there is nothing extra to enable here.
        Material::Wallpaper | Material::Dwm => {
            let hwnd = shell::hwnd_of(window)?;
            shell::enable_per_pixel_alpha(hwnd)
        }
        Material::Blur => {
            window_vibrancy::apply_blur(window, native_tint(material, dark))
                .map_err(|err| anyhow!("apply_blur: {err:?}"))
        }
        Material::Acrylic => {
            window_vibrancy::apply_acrylic(window, native_tint(material, dark))
                .map_err(|err| anyhow!("apply_acrylic: {err:?}"))
        }
        Material::Mica => window_vibrancy::apply_mica(window, Some(dark))
            .map_err(|err| anyhow!("apply_mica: {err:?}")),
        Material::Solid | Material::Auto => Ok(()),
    }
}