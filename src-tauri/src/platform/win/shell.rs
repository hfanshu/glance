//! Desktop-shell behaviour: pinning to the bottom of the z-order, suppressing
//! activation, click-through toggling, and the probes used to verify all three.

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};

use anyhow::{anyhow, Result};
use tauri::WebviewWindow;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateRectRgn, DeleteObject, HGDIOBJ, SetWindowRgn, RGN_OR,
};
use windows::Win32::UI::Shell::{
    DefSubclassProc, SetWindowSubclass, ABE_BOTTOM, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE,
    ABM_SETPOS,
    APPBARDATA, SHAppBarMessage,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTTRANSPARENT, WM_NCHITTEST,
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

/// Moves and resizes in one `SetWindowPos`.
///
/// Calling `set_size` and then `set_position` leaves the window in an
/// intermediate state for a frame: with a bottom-anchored layout the content
/// visibly jumps down and back, which reads as a flicker.
pub fn set_bounds(hwnd: HWND, x: i32, y: i32, width: i32, height: i32) -> Result<()> {
    unsafe {
        SetWindowPos(
            hwnd,
            None,
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        )?;
    }
    Ok(())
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
    use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTTRANSPARENT, WM_NCHITTEST,ShowWindow, SW_SHOWNOACTIVATE};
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

/// Height (from the window bottom) that stays interactive. Everything above it
/// is transparent dead space and must let clicks through to whatever is behind.
/// The shelf's rectangle in client pixels. Everything outside it is click-through:
/// the window is deliberately bigger than the bar (room for magnification and for
/// the context menu), so the empty parts must not swallow clicks aimed at the
/// window behind.
static HIT_LEFT: AtomicI32 = AtomicI32::new(0);
static HIT_TOP: AtomicI32 = AtomicI32::new(0);
static HIT_RIGHT: AtomicI32 = AtomicI32::new(i32::MAX);
static HIT_BOTTOM: AtomicI32 = AtomicI32::new(i32::MAX);
/// The dock window, kept for region updates.
static DOCK_HWND: AtomicIsize = AtomicIsize::new(0);
/// Extra rectangle above the shelf while an icon is magnified. The magnified icon
/// grows past the bar, so the clipped window must open up over it — but only
/// there, so the rest of the strip keeps passing clicks through.
static HALO_LEFT: AtomicI32 = AtomicI32::new(i32::MIN);
static HALO_TOP: AtomicI32 = AtomicI32::new(i32::MIN);
static HALO_RIGHT: AtomicI32 = AtomicI32::new(i32::MIN);
static HALO_BOTTOM: AtomicI32 = AtomicI32::new(i32::MIN);
/// False while the dock's context menu is open, so its buttons receive clicks.
static PASSTHROUGH: AtomicBool = AtomicBool::new(true);

unsafe extern "system" fn dock_hit_test(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    // The window is going away: hand the reserved strip back, otherwise the next
    // dock window would reserve a second one on top of it.
    if msg == 0x0002 {
        remove_appbar(hwnd);
        crate::dock::note_window_destroyed();
        return DefSubclassProc(hwnd, msg, wparam, lparam);
    }

    if msg == WM_NCHITTEST && PASSTHROUGH.load(Ordering::Relaxed) {
        let x = (lparam.0 & 0xFFFF) as i16 as i32;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
        let mut rect = RECT::default();
        if GetWindowRect(hwnd, &mut rect).is_ok() {
            let local_x = x - rect.left;
            let local_y = y - rect.top;
            let outside = local_x < HIT_LEFT.load(Ordering::Relaxed)
                || local_x >= HIT_RIGHT.load(Ordering::Relaxed)
                || local_y < HIT_TOP.load(Ordering::Relaxed)
                || local_y >= HIT_BOTTOM.load(Ordering::Relaxed);
            // The magnified icon pokes out above the shelf; that strip is ours too
            // while the halo is open.
            let halo_left = HALO_LEFT.load(Ordering::Relaxed);
            let inside_halo = ::core::primitive::i32::MIN != halo_left
                && local_x >= halo_left
                && local_x < HALO_RIGHT.load(Ordering::Relaxed)
                && local_y >= HALO_TOP.load(Ordering::Relaxed)
                && local_y < HALO_BOTTOM.load(Ordering::Relaxed);
            if outside && !inside_halo {
                return LRESULT(HTTRANSPARENT as isize);
            }
        }
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// Makes the empty part of a window click-through while keeping its bottom
/// `hit_height` pixels interactive.
///
/// The dock reserves room above the shelf for its context menu. Resizing the
/// window to reveal that room makes the WebView draw the old frame at the top of
/// the taller client area for one frame ("the dock jumps up and back"), so the
/// window keeps a fixed size and only hit-testing changes.
pub fn install_passthrough_region(window: &WebviewWindow, hit_height: i32) -> Result<()> {
    let hwnd = hwnd_of(window)?;
    DOCK_HWND.store(hwnd.0 as isize, Ordering::Relaxed);
    // Until the front end reports the measured bar, the whole bottom band is hot.
    let _ = hit_height;
    HIT_TOP.store(0, Ordering::Relaxed);
    HIT_BOTTOM.store(i32::MAX, Ordering::Relaxed);
    unsafe {
        SetWindowSubclass(hwnd, Some(dock_hit_test), 0x6C64, 0).ok()?;
    }
    Ok(())
}

/// Narrows the interactive band to the shelf itself. Called by the front end with
/// the measured bar rectangle, because only it knows how big the bar is after
/// magnification.
pub fn set_hit_area(left: i32, top: i32, right: i32, bottom: i32) {
    HIT_LEFT.store(left.max(0), Ordering::Relaxed);
    HIT_TOP.store(top.max(0), Ordering::Relaxed);
    HIT_RIGHT.store(right.max(left + 1), Ordering::Relaxed);
    HIT_BOTTOM.store(bottom.max(top + 1), Ordering::Relaxed);
    apply_region();
}

/// Opens (or closes, with `None`) the area above the icon row while magnifying.
pub fn set_halo(halo: Option<(i32, i32, i32, i32)>) {
    match halo {
        Some((left, top, right, bottom)) => {
            HALO_LEFT.store(left, Ordering::Relaxed);
            HALO_TOP.store(top, Ordering::Relaxed);
            HALO_RIGHT.store(right, Ordering::Relaxed);
            HALO_BOTTOM.store(bottom, Ordering::Relaxed);
        }
        None => {
            HALO_LEFT.store(i32::MIN, Ordering::Relaxed);
            HALO_TOP.store(i32::MIN, Ordering::Relaxed);
            HALO_RIGHT.store(i32::MIN, Ordering::Relaxed);
            HALO_BOTTOM.store(i32::MIN, Ordering::Relaxed);
        }
    }
    apply_region();
}

/// Clips the window to the shelf.
///
/// `HTTRANSPARENT` from WM_NCHITTEST only falls through to windows owned by the
/// same thread, so it never let clicks reach other applications. A window region
/// removes the empty pixels from the window altogether, which the compositor
/// honours for every process.
fn apply_region() {
    let hwnd = HWND(DOCK_HWND.load(Ordering::Relaxed) as *mut core::ffi::c_void);
    if hwnd.0.is_null() {
        return;
    }

    // A popup is open: the whole reserved area must receive clicks.
    if !PASSTHROUGH.load(Ordering::Relaxed) {
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
        return;
    }

    let left = HIT_LEFT.load(Ordering::Relaxed);
    let top = HIT_TOP.load(Ordering::Relaxed);
    let right = HIT_RIGHT.load(Ordering::Relaxed);
    let bottom = HIT_BOTTOM.load(Ordering::Relaxed);
    if right == i32::MAX || bottom == i32::MAX {
        unsafe {
            let _ = SetWindowRgn(hwnd, None, true);
        }
        return;
    }

    unsafe {
        let region = CreateRectRgn(left, top, right, bottom);
        if region.is_invalid() {
            return;
        }

        // Union in the magnified-icon halo when one is active.
        let halo_left = HALO_LEFT.load(Ordering::Relaxed);
        if halo_left != i32::MIN {
            let halo = CreateRectRgn(
                halo_left,
                HALO_TOP.load(Ordering::Relaxed),
                HALO_RIGHT.load(Ordering::Relaxed),
                HALO_BOTTOM.load(Ordering::Relaxed),
            );
            if !halo.is_invalid() {
                let _ = CombineRgn(Some(region), Some(region), Some(halo), RGN_OR);
                let _ = DeleteObject(halo.into());
            }
        }

        // The system owns the region once it is installed.
        if SetWindowRgn(hwnd, Some(region), true) == 0 {
            let _ = DeleteObject(region.into());
        }
    }
}

/// Disables the transparent region while a popup lives inside it.
pub fn set_passthrough(enabled: bool) {
    PASSTHROUGH.store(enabled, Ordering::Relaxed);
    apply_region();
}
/// Callback message the shell uses to talk to an appbar window.
pub const APPBAR_CALLBACK: u32 = 0x8000 + 1;

/// Reserves a strip at the bottom of the given screen rectangle as an app bar.
///
/// A topmost window is invisible to the window manager: maximised windows still
/// span the full monitor and slide underneath the dock. Registering the strip as
/// an app bar removes it from the work area, exactly like the taskbar does, so
/// maximised windows stop above it.
pub fn register_appbar(hwnd: HWND, left: i32, right: i32, bottom: i32, reserve: i32) -> bool {
    if reserve <= 0 {
        return false;
    }
    unsafe {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: APPBAR_CALLBACK,
            uEdge: ABE_BOTTOM,
            rc: RECT {
                left,
                top: bottom - reserve,
                right,
                bottom,
            },
            lParam: LPARAM(0),
        };
        SHAppBarMessage(ABM_NEW, &mut data);

        // The shell may clamp the requested rectangle; set what it agreed to.
        let mut query = APPBARDATA { ..data };
        SHAppBarMessage(ABM_QUERYPOS, &mut query);
        if query.rc.top < bottom - reserve {
            query.rc.top = bottom - reserve;
        }
        let mut set = APPBARDATA { rc: query.rc, ..data };
        SHAppBarMessage(ABM_SETPOS, &mut set);
        true
    }
}

/// Releases the reserved strip.
pub fn remove_appbar(hwnd: HWND) {
    unsafe {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        SHAppBarMessage(ABM_REMOVE, &mut data);
    }
}
/// Reserves a strip along the top of the monitor, the way a menu bar does.
pub fn register_appbar_top(hwnd: HWND, left: i32, right: i32, top: i32, reserve: i32) -> bool {
    if reserve <= 0 {
        return false;
    }
    unsafe {
        let mut data = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            uCallbackMessage: APPBAR_CALLBACK,
            uEdge: ABE_TOP,
            rc: RECT {
                left,
                top,
                right,
                bottom: top + reserve,
            },
            lParam: LPARAM(0),
        };
        SHAppBarMessage(ABM_NEW, &mut data);

        let mut query = APPBARDATA { ..data };
        SHAppBarMessage(ABM_QUERYPOS, &mut query);
        query.rc.top = top;
        query.rc.bottom = top + reserve;

        let mut set = APPBARDATA { rc: query.rc, ..data };
        SHAppBarMessage(ABM_SETPOS, &mut set);
        true
    }
}

/// Clips a window to the union of `rects` (client coordinates).
///
/// Used by surfaces that are larger than what they draw, so the leftover area is
/// transparent to clicks instead of swallowing them.
pub fn set_client_region(hwnd: HWND, rects: &[(i32, i32, i32, i32)]) -> bool {
    let Some(first) = rects.first() else {
        return false;
    };
    unsafe {
        let combined = CreateRectRgn(first.0, first.1, first.2, first.3);
        for rect in &rects[1..] {
            let part = CreateRectRgn(rect.0, rect.1, rect.2, rect.3);
            let _ = CombineRgn(Some(combined), Some(combined), Some(part), RGN_OR);
            let _ = DeleteObject(HGDIOBJ(part.0));
        }
        let _ = SetWindowRgn(hwnd, Some(combined), true);
        true
    }
}