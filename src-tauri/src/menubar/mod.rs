//! The top menu bar, modelled on the macOS menu bar.
//!
//! A thin always-on-top strip across the top of the primary monitor. It reserves
//! its height as an app bar so maximised windows start below it, exactly like the
//! dock reserves the bottom strip.
//!
//! The window is taller than the bar so the apple menu can open downwards; the
//! window region clips it back to the strip when the menu is closed, which also
//! makes the rest of the window transparent to clicks.

use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::app::AppState;
use crate::platform::win::{monitor, shell};

pub const MENUBAR_LABEL: &str = "menubar";

/// Height of the visible bar.
pub const BAR_HEIGHT: i32 = 26;
/// Room below the bar for the apple menu.
const MENU_SPACE: i32 = 260;
/// Width of the opened menu; the window region has to cover it.
pub const MENU_WIDTH: i32 = 240;

static MENU_OPEN: AtomicBool = AtomicBool::new(false);
static RESERVED: AtomicBool = AtomicBool::new(false);

/// Drops the reservation so the next place re-registers it: the monitor layout
/// changed and the bar has to claim a fresh strip.
pub fn reset_placement(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MENUBAR_LABEL) {
        if let Ok(hwnd) = shell::hwnd_of(&window) {
            shell::remove_appbar(hwnd);
        }
    }
    RESERVED.store(false, Ordering::Relaxed);
    if let Err(err) = ensure_window(app) {
        tracing::warn!("menu bar reset failed: {err:#}");
    }
}

pub fn ensure_window(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let wanted = state.config.read(|cfg| cfg.dock.menu_bar);

    if !wanted {
        if let Some(window) = app.get_webview_window(MENUBAR_LABEL) {
            if let Ok(hwnd) = shell::hwnd_of(&window) {
                shell::remove_appbar(hwnd);
                RESERVED.store(false, Ordering::Relaxed);
            }
            let _ = window.close();
        }
        return Ok(());
    }

    if let Some(window) = app.get_webview_window(MENUBAR_LABEL) {
        place(app, &window);
        apply_region(&window);
        return Ok(());
    }

    let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
        return Ok(());
    };
    let scale = primary.scale;
    let width = ((primary.right - primary.left) as f64 / scale).round() as f64;
    let height = (BAR_HEIGHT + MENU_SPACE) as f64;

    let window = WebviewWindowBuilder::new(
        app,
        MENUBAR_LABEL,
        WebviewUrl::App("index.html?kind=menubar".into()),
    )
    .title("Glance Menu Bar")
    .inner_size(width, height)
    .position(
        (primary.left as f64) / scale,
        (primary.top as f64) / scale,
    )
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .resizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .focused(false)
    .visible(false)
    .build()?;

    // Never steal the keyboard: the menu bar is a status strip, not a window.
    if let Ok(hwnd) = shell::hwnd_of(&window) {
        let _ = shell::set_no_activate(hwnd, true);
    }

    place(app, &window);
    apply_region(&window);
    window.show()?;

    // Showing clamps a hidden window into the (now smaller) work area, and the
    // clamp lands *after* this function returns. Re-assert the position a few
    // times so the bar settles at the very top.
    let handle = app.clone();
    std::thread::spawn(move || {
        for delay in [40u64, 160, 420, 900] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            if let Some(window) = handle.get_webview_window(MENUBAR_LABEL) {
                place(&handle, &window);
            }
        }
    });
    Ok(())
}

fn place(app: &AppHandle, window: &tauri::WebviewWindow) {
    let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
        return;
    };
    let scale = primary.scale;
    let width = (primary.right - primary.left) as f64;
    let height = ((BAR_HEIGHT + MENU_SPACE) as f64 * scale).round() as i32;

    // Reserve the strip *before* positioning: the shell moves an app bar window into
    // the reduced work area, so anything set earlier is undone.
    if !RESERVED.load(Ordering::Relaxed) {
        if let Ok(hwnd) = shell::hwnd_of(window) {
            let reserve = (BAR_HEIGHT as f64 * scale).round() as i32;
            if shell::register_appbar_top(hwnd, primary.left, primary.right, primary.top, reserve) {
                RESERVED.store(true, Ordering::Relaxed);
            }
        }
    }

    let _ = window.set_position(tauri::PhysicalPosition::new(primary.left, primary.top));
    let _ = window.set_size(tauri::PhysicalSize::new(width.max(1.0) as u32, height as u32));
    let _ = app;
}

/// Brings the bar back after it was hidden for a full-screen app.
pub fn reveal(app: &AppHandle) {
    let Some(window) = app.get_webview_window(MENUBAR_LABEL) else {
        return;
    };
    let _ = window.show();
    place(app, &window);
    apply_region(&window);

    // Showing clamps the window into the work area again, and the clamp lands after
    // this returns; re-assert the position the same way creation does.
    let handle = app.clone();
    std::thread::spawn(move || {
        for delay in [40u64, 160, 420, 900] {
            std::thread::sleep(std::time::Duration::from_millis(delay));
            if let Some(window) = handle.get_webview_window(MENUBAR_LABEL) {
                place(&handle, &window);
            }
        }
    });
}

/// Clips the window to the bar, plus the menu panel while it is open.
pub fn apply_region(window: &tauri::WebviewWindow) {
    let Ok(hwnd) = shell::hwnd_of(window) else {
        return;
    };
    let Ok(size) = window.inner_size() else {
        return;
    };
    let scale = window.scale_factor().unwrap_or(1.0);
    let width = size.width as i32;
    let bar = (BAR_HEIGHT as f64 * scale).round() as i32;

    let mut rects = vec![(0, 0, width, bar)];
    if MENU_OPEN.load(Ordering::Relaxed) {
        let menu_w = (MENU_WIDTH as f64 * scale).round() as i32;
        let menu_h = (MENU_SPACE as f64 * scale).round() as i32;
        rects.push((0, bar, menu_w, bar + menu_h));
    }
    shell::set_client_region(hwnd, &rects);
}

/// Opens or closes the apple menu, resizing the clickable region with it.
pub fn set_menu_open(app: &AppHandle, open: bool) -> bool {
    MENU_OPEN.store(open, Ordering::Relaxed);
    if let Some(window) = app.get_webview_window(MENUBAR_LABEL) {
        apply_region(&window);
    }
    open
}

pub fn is_reserved() -> bool {
    RESERVED.load(Ordering::Relaxed)
}
