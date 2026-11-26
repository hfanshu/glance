//! Desktop-shell behaviour: pinning to the bottom of the z-order, suppressing
//! activation, click-through toggling, and the probes used to verify all three.

use anyhow::{anyhow, Result};
use tauri::WebviewWindow;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowTextW, GetTopWindow, IsWindowVisible,
    SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GW_HWNDNEXT, HWND_BOTTOM, HWND_NOTOPMOST,
    HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE,
    SWP_NOZORDER,
};

const WS_EX_TOPMOST_F: isize = 0x0000_0008;
const WS_EX_TRANSPARENT_F: isize = 0x0000_0020;
const WS_EX_TOOLWINDOW_F: isize = 0x0000_0080;
const WS_EX_APPWINDOW_F: isize = 0x0004_0000;
const WS_EX_NOACTIVATE_F: isize = 0x0800_0000;

/// The window handle behind a Tauri window.
///
/// Tauri 2.12 and this crate both resolve to `windows` 0.62, so the `HWND` types
/// are the same type — no conversion shim needed.
pub fn hwnd_of(window: &WebviewWindow) -> Result<HWND> {
    window.hwnd().map_err(|err| anyhow!("hwnd(): {err}"))
}

pub fn ex_style(hwnd: HWND) -> isize {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) }
}

fn set_ex_style(hwnd: HWND, style: isize) -> Result<()> {
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
    }
    Ok(())
}

/// Restores per-pixel alpha ("sheet of glass"): DWM composites the window with
/// its own alpha channel when blur-behind is enabled with an *empty* region.
///
/// This is what tao does for `transparent(true)`, and it is the only way a
/// Tauri window keeps a see-through margin on Windows. Passing a null region
/// instead makes DWM blur the whole window rect and the margin turns opaque.
pub fn enable_per_pixel_alpha(hwnd: HWND) -> Result<()> {
    use windows::Win32::Graphics::Dwm::{
        DwmEnableBlurBehindWindow, DWM_BLURBEHIND, DWM_BB_BLURREGION, DWM_BB_ENABLE,
    };
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject};

    unsafe {
        let region = CreateRectRgn(0, 0, -1, -1);
        let behind = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: windows::core::BOOL(1),
            hRgnBlur: region,
            fTransitionOnMaximized: windows::core::BOOL(0),
        };
        let result = DwmEnableBlurBehindWindow(hwnd, &behind);
        let _ = DeleteObject(region.into());
        result.map_err(|err| anyhow!("DwmEnableBlurBehindWindow: {err:?}"))
    }
}

/// Pushes the window to the very bottom of the z-order without moving, resizing
/// or activating it. This is the whole "sits on the desktop" trick (docs/04 §2).
pub fn pin_to_bottom(hwnd: HWND) -> Result<()> {
    unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_BOTTOM),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )?;
    }
    Ok(())
}

/// Pins on top of everything. Only used by the diagnostic "on top" switch so the
/// UI can be screenshotted while a full-screen window covers the desktop.
pub fn set_topmost(hwnd: HWND, on: bool) -> Result<()> {
    let insert = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    unsafe {
        SetWindowPos(
            hwnd,
            Some(insert),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )?;
    }
    Ok(())
}

pub fn is_topmost(hwnd: HWND) -> bool {
    ex_style(hwnd) & WS_EX_TOPMOST_F != 0
}

/// Toggles `WS_EX_NOACTIVATE` (+ `WS_EX_TOOLWINDOW` so it stays out of Alt+Tab).
///
/// Edit mode has to clear it: an unactivatable window cannot start a system drag
/// (docs/04 §5, risk R5).
pub fn set_no_activate(hwnd: HWND, enabled: bool) -> Result<()> {
    let mut style = ex_style(hwnd);
    if enabled {
        style |= WS_EX_NOACTIVATE_F | WS_EX_TOOLWINDOW_F;
        style &= !WS_EX_APPWINDOW_F;
    } else {
        style &= !WS_EX_NOACTIVATE_F;
    }
    set_ex_style(hwnd, style)?;

    // Extended styles only take effect after the frame is recalculated.
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        )?;
    }
    Ok(())
}

/// Makes the window ignore the mouse entirely (`WS_EX_TRANSPARENT` layered hit-testing).
pub fn set_click_through(hwnd: HWND, enabled: bool) -> Result<()> {
    let mut style = ex_style(hwnd);
    if enabled {
        style |= WS_EX_TRANSPARENT_F;
    } else {
        style &= !WS_EX_TRANSPARENT_F;
    }
    set_ex_style(hwnd, style)?;
    Ok(())
}

pub fn set_visible_no_activate(hwnd: HWND) -> Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWNOACTIVATE};
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    Ok(())
}

pub fn is_visible(hwnd: HWND) -> bool {
    unsafe { IsWindowVisible(hwnd).as_bool() }
}

/// Title of the current foreground window. Used to prove clicking a widget does
/// not steal focus from whatever the user was doing.
pub fn foreground_title() -> String {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return String::new();
        }
        let mut buf = [0u16; 512];
        let len = GetWindowTextW(hwnd, &mut buf);
        if len <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

/// Position of `hwnd` in the top-level z-order: `0` is the topmost window and
/// `total - 1` is the bottom. Returns `None` when the window is not in the list.
pub fn z_order_index(hwnd: HWND) -> Option<(usize, usize)> {
    unsafe {
        let mut current = GetTopWindow(None).ok()?;
        let mut index = 0usize;
        let mut total = 0usize;
        let mut found = None;
        while !current.0.is_null() {
            if current == hwnd {
                found = Some(index);
            }
            index += 1;
            total += 1;
            match GetWindow(current, GW_HWNDNEXT) {
                Ok(next) => current = next,
                Err(_) => break,
            }
        }
        found.map(|i| (i, total))
    }
}

pub fn window_rect(hwnd: HWND) -> Option<RECT> {
    use windows::Win32::Foundation::RECT as R;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    let mut rect = R::default();
    unsafe { GetWindowRect(hwnd, &mut rect).ok().map(|_| rect) }
}

/// Facts reported by the diagnostic command so the M0 checklist can be verified
/// without a debugger.
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowFacts {
    pub hwnd: isize,
    pub ex_style: String,
    pub no_activate: bool,
    pub tool_window: bool,
    pub click_through: bool,
    pub topmost: bool,
    pub visible: bool,
    pub z_index: Option<usize>,
    pub z_total: usize,
    pub rect: Option<(i32, i32, i32, i32)>,
}

pub fn facts(hwnd: HWND) -> WindowFacts {
    let style = ex_style(hwnd);
    let (z_index, z_total) = match z_order_index(hwnd) {
        Some((index, total)) => (Some(index), total),
        None => (None, 0),
    };
    WindowFacts {
        hwnd: hwnd.0 as isize,
        ex_style: format!("0x{style:08X}"),
        no_activate: style & WS_EX_NOACTIVATE_F != 0,
        tool_window: style & WS_EX_TOOLWINDOW_F != 0,
        click_through: style & WS_EX_TRANSPARENT_F != 0,
        topmost: style & WS_EX_TOPMOST_F != 0,
        visible: is_visible(hwnd),
        z_index,
        z_total,
        rect: window_rect(hwnd).map(|r| (r.left, r.top, r.right, r.bottom)),
    }
}
