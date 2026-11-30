//! Windows platform layer. Everything that touches an `HWND` lives behind these
//! modules so the rest of the app never has to care that Win32 is not `Send`.

pub mod apps;
pub mod backdrop;
pub mod fullscreen;
pub mod geo;
pub mod icons;
pub mod monitor;
pub mod system;
pub mod tsf;
pub mod minimize;
pub mod recycle;
pub mod wifi;
pub mod registry;
pub mod shell;
pub mod theme;
pub mod wallpaper;

pub use backdrop::AppliedMaterial;
pub use monitor::MonitorInfo;
pub use theme::ThemeInfo;
