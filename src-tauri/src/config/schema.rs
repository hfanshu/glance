//! Config schema. Every field is `serde(default)` so an older or hand-edited file
//! degrades gracefully instead of aborting startup.

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 3;

/// Transparent margin the window keeps around the card so the CSS shadow is not
/// clipped by the window bounds (see docs/04 §4). Logical pixels, per side.
pub const SHADOW_PAD: i32 = 24;

/// Standard card gap used by the default layout.
const LAYOUT_MARGIN: i32 = 24;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DockConfig {
    pub enabled: bool,
    /// Show the macOS-style menu bar across the top of the screen.
    #[serde(default = "default_true")]
    pub menu_bar: bool,
    /// Slide the dock off-screen until the pointer reaches the bottom edge.
    #[serde(default)]
    pub auto_hide: bool,
    /// Hover magnification factor; 1.0 disables the effect.
    pub magnification: f32,
    /// Launch targets in display order. Stored as paths (not indices) so they
    /// survive restarts even when the app is not currently running.
    pub pinned: Vec<String>,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            menu_bar: true,
            auto_hide: false,
            magnification: 1.55,
            pinned: default_pinned_apps(),
        }
    }
}

/// First-launch pinned set: the always-present Windows tools plus whichever
/// common apps actually exist on this machine.
fn default_pinned_apps() -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();

    let mut push_if_exists = |candidate: String, paths: &mut Vec<String>| {
        if std::path::Path::new(&candidate).exists() && !paths.contains(&candidate) {
            paths.push(candidate);
        }
    };

    push_if_exists(r"C:\Windows\explorer.exe".to_string(), &mut paths);

    // Browsers: prefer Chrome, fall back to Edge.
    for candidate in [
        r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
        r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        r"C:\Program Files\Microsoft\Edge\Application\msedge.exe",
    ] {
        if std::path::Path::new(candidate).exists() {
            paths.push(candidate.to_string());
            break;
        }
    }

    // Terminal: Windows Terminal when installed, otherwise cmd.
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        push_if_exists(
            format!(r"{local}\Microsoft\WindowsApps\wt.exe"),
            &mut paths,
        );
    }
    if paths.len() < 3 {
        push_if_exists(r"C:\Windows\System32\cmd.exe".to_string(), &mut paths);
    }

    push_if_exists(r"C:\Windows\System32\notepad.exe".to_string(), &mut paths);

    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        push_if_exists(
            format!(r"{local}\Programs\Microsoft VS Code\Code.exe"),
            &mut paths,
        );
    }

    push_if_exists(r"C:\Windows\System32\calc.exe".to_string(), &mut paths);

    paths
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppConfig {
    pub schema_version: u32,
    pub general: GeneralConfig,
    pub theme: ThemeConfig,
    pub widgets: Vec<WidgetConfig>,
    /// The dock lives outside the widget grid: it is its own always-on-top
    /// window. Defaults are filled in for configs written before it existed.
    #[serde(default)]
    pub dock: DockConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            general: GeneralConfig::default(),
            theme: ThemeConfig::default(),
            widgets: Vec::new(),
            dock: DockConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GeneralConfig {
    pub autostart: bool,
    pub hide_in_fullscreen: bool,
    pub grid_size: i32,
    pub language: String,
    /// `system` | `on` | `off`
    pub reduced_motion: String,
    /// Dev/diagnostic override: pin widgets on top instead of at the bottom.
    pub debug_on_top: bool,
}

impl Default for GeneralConfig {
    fn default() -> Self {
        Self {
            autostart: true,
            hide_in_fullscreen: true,
            grid_size: 8,
            language: "zh-CN".into(),
            reduced_motion: "system".into(),
            debug_on_top: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ThemeConfig {
    /// `auto` | `light` | `dark`
    pub mode: String,
    /// `auto` | `acrylic` | `blur` | `dwm` | `mica` | `solid`
    pub material: String,
    /// `system` or `#RRGGBB`
    pub accent: String,
    pub corner_radius: i32,
}

impl Default for ThemeConfig {
    fn default() -> Self {
        Self {
            mode: "auto".into(),
            material: "auto".into(),
            accent: "system".into(),
            corner_radius: 24,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetKind {
    Clock,
    Calendar,
    Sysmon,
    Weather,
    Notes,
}

impl WidgetKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Clock => "clock",
            Self::Calendar => "calendar",
            Self::Sysmon => "sysmon",
            Self::Weather => "weather",
            Self::Notes => "notes",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "clock" => Some(Self::Clock),
            "calendar" => Some(Self::Calendar),
            "sysmon" => Some(Self::Sysmon),
            "weather" => Some(Self::Weather),
            "notes" => Some(Self::Notes),
            _ => None,
        }
    }

    /// Size used when a widget is created without an explicit one.
    pub fn default_size(self) -> WidgetSize {
        match self {
            Self::Clock | Self::Weather => WidgetSize::Sm,
            Self::Calendar => WidgetSize::Lg,
            Self::Sysmon | Self::Notes => WidgetSize::Md,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetSize {
    Sm,
    Md,
    Lg,
}

impl WidgetSize {
    /// Card dimensions in logical pixels (docs/01 §5.3).
    pub fn card_dims(self) -> (i32, i32) {
        match self {
            Self::Sm => (180, 180),
            Self::Md => (360, 180),
            Self::Lg => (360, 360),
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "sm" | "s" | "small" => Some(Self::Sm),
            "md" | "m" | "medium" => Some(Self::Md),
            "lg" | "l" | "large" => Some(Self::Lg),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sm => "sm",
            Self::Md => "md",
            Self::Lg => "lg",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Anchor {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
}

impl Default for Anchor {
    fn default() -> Self {
        Self::TopLeft
    }
}

/// Logical pixels, relative to the top-left corner of the monitor work area.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Default for Rect {
    fn default() -> Self {
        Self {
            x: LAYOUT_MARGIN,
            y: LAYOUT_MARGIN,
            w: 180,
            h: 180,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WidgetConfig {
    pub id: String,
    pub kind: WidgetKind,
    /// Monitor fingerprint (`\\.\DISPLAY1|1920x1080`); `None` means "primary".
    pub monitor: Option<String>,
    pub anchor: Anchor,
    pub rect: Rect,
    pub size: WidgetSize,
    pub opacity: f32,
    pub visible: bool,
    pub locked: bool,
    /// Kind-specific options, intentionally opaque to the shell.
    pub options: serde_json::Value,
}

impl Default for WidgetConfig {
    fn default() -> Self {
        Self {
            id: "clock-1".into(),
            kind: WidgetKind::Clock,
            monitor: None,
            anchor: Anchor::TopLeft,
            rect: Rect::default(),
            size: WidgetSize::Sm,
            opacity: 0.88,
            visible: true,
            // Position lock. Default off so a fresh widget can be dragged in
            // edit mode; the options panel flips it once the card is placed.
            locked: false,
            options: serde_json::Value::Null,
        }
    }
}

impl WidgetConfig {
    pub fn new(id: impl Into<String>, kind: WidgetKind, size: WidgetSize, x: i32, y: i32) -> Self {
        let (w, h) = size.card_dims();
        Self {
            id: id.into(),
            kind,
            size,
            rect: Rect { x, y, w, h },
            ..Default::default()
        }
    }

    pub fn card_dims(&self) -> (i32, i32) {
        let (w, h) = self.size.card_dims();
        // Trust the stored rect if it disagrees with the size preset (hand edits).
        if self.rect.w > 0 && self.rect.h > 0 {
            (self.rect.w, self.rect.h)
        } else {
            (w, h)
        }
    }
}

/// Default first-run layout for a work area of `work_w` × `work_h` logical pixels.
pub fn default_layout(work_w: i32, work_h: i32) -> Vec<WidgetConfig> {
    let margin = LAYOUT_MARGIN;
    let w = work_w.max(480);
    let h = work_h.max(360);

    let calendar = WidgetConfig::new("calendar-1", WidgetKind::Calendar, WidgetSize::Lg, margin, margin);
    let mut sysmon = WidgetConfig::new(
        "sysmon-1",
        WidgetKind::Sysmon,
        WidgetSize::Md,
        w - margin - 360,
        margin,
    );
    sysmon.anchor = Anchor::TopRight;

    let mut clock = WidgetConfig::new(
        "clock-1",
        WidgetKind::Clock,
        WidgetSize::Md,
        margin,
        h - margin - 180,
    );
    clock.anchor = Anchor::BottomLeft;

    let mut weather = WidgetConfig::new(
        "weather-1",
        WidgetKind::Weather,
        WidgetSize::Sm,
        w - margin - 180,
        h - margin - 180,
    );
    weather.anchor = Anchor::BottomRight;

    vec![calendar, sysmon, clock, weather]
}

fn default_true() -> bool {
    true
}