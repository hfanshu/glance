//! Platform paths and OS-specific modules.

use std::path::PathBuf;

/// `%APPDATA%\Glance` — roaming config lives here (docs/03 §6).
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|base| PathBuf::from(base).join("Glance"))
}

/// `%LOCALAPPDATA%\Glance` — logs and caches.
pub fn local_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("Glance"))
}

pub fn log_dir() -> Option<PathBuf> {
    local_dir().map(|dir| dir.join("logs"))
}

pub fn config_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("config.json"))
}

#[cfg(windows)]
pub mod win;
