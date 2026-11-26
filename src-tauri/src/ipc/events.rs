//! Event names and payload contracts shared with `src/lib/ipc.ts`.

pub const TELEMETRY: &str = "telemetry";
pub const WEATHER: &str = "weather";
pub const THEME: &str = "theme";
pub const SHELL_STATE: &str = "shell-state";
pub const CONFIG_CHANGED: &str = "config-changed";
/// The card moved (or the theme changed): re-request the wallpaper sample.
pub const WALLPAPER_REFRESH: &str = "wallpaper-refresh";
/// The dock's item list, icon or running state changed.
pub const DOCK_CHANGED: &str = "dock-changed";
