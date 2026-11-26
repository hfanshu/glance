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
    )
}
