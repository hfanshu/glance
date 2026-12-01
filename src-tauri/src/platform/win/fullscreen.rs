//! Full-screen / presentation detection (docs/04 §7).
//!
//! `SHQueryUserNotificationState` covers exclusive D3D full-screen, presentation
//! mode and "busy" states. Borderless full-screen games report
//! `QUNS_ACCEPTS_NOTIFICATIONS`, so the caller also compares the foreground
//! window against the monitor bounds (see `app::watchdog`).

use windows::Win32::UI::Shell::SHQueryUserNotificationState;

const QUNS_BUSY: i32 = 2;
const QUNS_RUNNING_D3D_FULL_SCREEN: i32 = 3;
const QUNS_PRESENTATION_MODE: i32 = 4;

/// Raw notification-state value, for diagnostics (`None` when the call fails).
pub fn notification_state() -> Option<i32> {
    unsafe { SHQueryUserNotificationState().ok().map(|state| state.0) }
}

pub fn should_hide() -> bool {
    matches!(
        notification_state(),
        Some(QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
    ) || borderless_fullscreen()
}

/// A normal window stretched over the whole monitor (F11 in a browser, a maximised
/// video player) reports `QUNS_ACCEPTS_NOTIFICATIONS`, so the geometry has to be
/// compared as well.
fn borderless_fullscreen() -> bool {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    };

    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return false;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        // Our own surfaces (and the shell's desktop windows) are not "an app in
        // full screen".
        if pid == std::process::id() {
            return false;
        }
        let mut class = [0u16; 128];
        let length = GetClassNameW(hwnd, &mut class);
        let name = String::from_utf16_lossy(&class[..length.max(0) as usize]);
        if matches!(
            name.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return false;
        }

        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let area = info.rcMonitor;
        rect.left <= area.left
            && rect.top <= area.top
            && rect.right >= area.right
            && rect.bottom >= area.bottom
    }
}
