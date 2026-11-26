//! The dock: a floating application launcher at the bottom of the screen,
//! modelled on the macOS dock (icons, magnification, running dots).
//!
//! It is a separate always-on-top window rather than part of a widget, because a
//! dock must be visible above other applications while widgets live at the bottom
//! of the z-order.

use anyhow::{anyhow, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::app::AppState;
use crate::config::schema::DockConfig;
use crate::platform::win::{apps, icons, monitor, shell};

/// Icon box in logical pixels at rest. The window reserves enough height for the
/// magnification peak so growing icons are never clipped.
const ICON_BOX: i32 = 44;
const BAR_PAD: i32 = 10;
const ITEM_GAP: i32 = 12;
/// Gap between the dock and the bottom of the work area (above the taskbar).
const BOTTOM_GAP: i32 = 10;
/// Room above the shelf that the context menu occupies. It is reserved
/// permanently: resizing the window on demand makes the WebView paint its old
/// frame at the top of the taller client area, which reads as a flicker.
const MENU_SPACE: i32 = 120;
/// Interactive strip at the bottom of the window (shelf plus magnified icons).
const BASE_HEIGHT: i32 = ICON_BOX * 2 + BAR_PAD;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockItem {
    pub id: String,
    pub name: String,
    pub path: String,
    pub icon: Option<String>,
    pub running: bool,
    pub pinned: bool,
    pub minimized: bool,
    pub window_count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DockState {
    pub items: Vec<DockItem>,
    pub icon_size: u32,
    pub magnification: f32,
    /// The dock window is its own document, so it needs the theme to style itself.
    pub dark: bool,
}

/// Sum of the neighbour falloffs used by the magnification curve in
/// `DockRoot.tsx` (`f(d) = max(0, 1 - |d| / 2.6)`), over every icon that can be
/// affected. Keep the two in sync: this decides how much horizontal room the
/// window must reserve.
const MAG_FALLOFF_SUM: f32 = 1.0 + 2.0 * (1.0 - 1.0 / 3.0) + 2.0 * (1.0 - 2.0 / 3.0);

/// Window size needed for `item_count` icons.
///
/// The row widens while an icon is magnified, so the window has to be wide
/// enough up front: otherwise the bar overflows and the outermost icons are
/// clipped (visible as a sliver at the edge).
/// One extra slot is reserved for the "add application" button at the end.
const EXTRA_SLOTS: usize = 1;

pub fn window_size(item_count: usize, magnification: f32) -> (i32, i32) {
    let count = (item_count + EXTRA_SLOTS).max(1) as i32;
    let content = BAR_PAD * 2 + count * ICON_BOX + (count - 1).max(0) * ITEM_GAP;
    let growth = (magnification - 1.0).max(0.0) * ICON_BOX as f32 * MAG_FALLOFF_SUM;
    // The shelf is centred, so it grows `growth / 2` to each side. Keep a margin
    // on top because the rounded shelf also has its own padding and the end
    // icons are what goes wrong first if this is too tight.
    let slack = (growth / 2.0).ceil() as i32 + 18;
    (content + slack * 2, BASE_HEIGHT + MENU_SPACE)
}

fn pretty_name(path: &str) -> String {
    let stem = icons::display_name(path);
    let lower = stem.to_lowercase();
    match lower.as_str() {
        "explorer" => "资源管理器".into(),
        "chrome" => "Google Chrome".into(),
        "msedge" => "Microsoft Edge".into(),
        "firefox" => "Firefox".into(),
        "wt" => "终端".into(),
        "windowsterminal" => "终端".into(),
        "cmd" => "命令提示符".into(),
        "powershell" => "PowerShell".into(),
        "pwsh" => "PowerShell".into(),
        "code" => "VS Code".into(),
        "notepad" => "记事本".into(),
        "notepad++" => "Notepad++".into(),
        "calc" => "计算器".into(),
        "mspaint" => "画图".into(),
        "snippingtool" => "截图工具".into(),
        "taskmgr" => "任务管理器".into(),
        "devenv" => "Visual Studio".into(),
        other => {
            // Fall back to the file name with its first letter capitalised.
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => stem,
            }
        }
    }
}

/// Builds the dock contents: pinned apps first (in configured order), then any
/// other app that currently owns a visible window.
pub fn snapshot(dock: &DockConfig, dark: bool) -> DockState {
    let windows = apps::list();
    let icon_px = (ICON_BOX as u32) * 3;

    let mut items: Vec<DockItem> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for path in &dock.pinned {
        let key = path.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);

        let owned: Vec<&apps::AppWindow> = windows
            .iter()
            .filter(|window| window.path.eq_ignore_ascii_case(path))
            .collect();

        items.push(DockItem {
            id: path.clone(),
            name: pretty_name(path),
            path: path.clone(),
            icon: icons::data_url(path, icon_px),
            running: !owned.is_empty(),
            pinned: true,
            minimized: !owned.is_empty() && owned.iter().all(|window| window.minimized),
            window_count: owned.len(),
        });
    }

    for window in &windows {
        let key = window.path.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        items.push(DockItem {
            id: window.path.clone(),
            name: pretty_name(&window.path),
            path: window.path.clone(),
            icon: icons::data_url(&window.path, icon_px),
            running: true,
            pinned: false,
            minimized: window.minimized,
            window_count: windows
                .iter()
                .filter(|other| other.path.eq_ignore_ascii_case(&window.path))
                .count(),
        });
    }

    DockState {
        items,
        icon_size: ICON_BOX as u32,
        magnification: dock.magnification,
        dark,
    }
}

/// Cheap fingerprint used to skip redundant repaints of the dock window.
fn signature(state: &DockState) -> String {
    let mut out = String::new();
    for item in &state.items {
        out.push_str(&item.id);
        out.push(if item.running { '1' } else { '0' });
        out.push(if item.minimized { 'M' } else { 'm' });
        out.push_str(&item.window_count.to_string());
        out.push('|');
    }
    out
}

/// Creates the dock window if it is enabled, or resizes the existing one.
pub fn ensure_window(app: &AppHandle) -> Result<()> {
    let state = app.state::<AppState>();
    let dock = state.config.read(|cfg| cfg.dock.clone());
    if !dock.enabled {
        if let Some(window) = app.get_webview_window("dock") {
            let _ = window.close();
        }
        return Ok(());
    }

    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    let content = snapshot(&dock, dark);
    let count = content.items.len();
    let (width, height) = window_size(count, dock.magnification);

    if let Some(window) = app.get_webview_window("dock") {
        apply_geometry(app, &window, width, height);
        let _ = app.emit(crate::ipc::events::DOCK_CHANGED, &content);
        return Ok(());
    }

    let window = WebviewWindowBuilder::new(
        app,
        "dock",
        WebviewUrl::App("index.html?kind=dock".into()),
    )
    .title("Glance Dock")
    .inner_size(width as f64, height as f64)
    .decorations(false)
    .transparent(true)
    .shadow(false)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .skip_taskbar(true)
    .focused(false)
    .visible(false)
    .build()?;

    apply_geometry(app, &window, width, height);

    let hwnd = shell::hwnd_of(&window)?;
    window.show()?;
    // A dock must never take focus away from the app the user is typing in.
    shell::set_no_activate(hwnd, true)?;
    shell::set_topmost(hwnd, true)?;
    // The reserved menu area is dead space unless a menu is open.
    if let Err(err) = shell::install_passthrough_region(&window, BASE_HEIGHT) {
        tracing::warn!("dock hit-test hook failed: {err:#}");
    }
    shell::set_passthrough(true);

    tracing::info!(items = count, width, height, "dock window created");
    Ok(())
}

fn apply_geometry(app: &AppHandle, window: &tauri::WebviewWindow, width: i32, height: i32) {
    let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
        tracing::warn!("no primary monitor, cannot place dock");
        return;
    };
    let (work_w, work_h) = primary.work_size_logical();
    let scale = primary.scale;
    let phys_x = primary.work_left + (((work_w - width) as f64 / 2.0).max(0.0) * scale).round() as i32;
    let phys_y =
        primary.work_top + (((work_h - height - BOTTOM_GAP) as f64).max(0.0) * scale).round() as i32;
    let phys_w = (width as f64 * scale).round() as i32;
    let phys_h = (height as f64 * scale).round() as i32;

    // One atomic call: the dock is bottom-anchored, so resizing and moving are
    // only correct together (see shell::set_bounds).
    match shell::hwnd_of(window) {
        Ok(hwnd) => {
            if let Err(err) = shell::set_bounds(hwnd, phys_x, phys_y, phys_w, phys_h) {
                tracing::warn!("dock bounds failed: {err}");
            }
        }
        Err(err) => tracing::warn!("dock hwnd unavailable: {err}"),
    }
    let _ = app;
}

/// The menu lives in the permanently reserved area above the shelf, so opening
/// it only flips hit-testing: the window never resizes, and therefore never
/// paints a stale frame (which was the visible "jump" on right-click).
pub fn fit_menu(_app: &AppHandle, open: bool) {
    shell::set_passthrough(!open);
}

/// Re-evaluates running state and pushes a new snapshot when it changed.
pub fn refresh(app: &AppHandle) {
    let state = app.state::<AppState>();
    let dock = state.config.read(|cfg| cfg.dock.clone());
    if !dock.enabled {
        return;
    }
    if app.get_webview_window("dock").is_none() {
        return;
    }

    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    let content = snapshot(&dock, dark);
    let next = signature(&content);
    let changed = {
        let mut last = state.dock_signature.lock().unwrap_or_else(|e| e.into_inner());
        if *last == next {
            false
        } else {
            *last = next;
            true
        }
    };
    if !changed {
        return;
    }

    if let Some(window) = app.get_webview_window("dock") {
        let (width, height) = window_size(content.items.len(), dock.magnification);
        apply_geometry(app, &window, width, height);
    }
    let _ = app.emit(crate::ipc::events::DOCK_CHANGED, &content);
}

/// Brings an app to the front, or starts it when it is not running.
pub fn activate(dock: &DockConfig, id: &str) -> Result<()> {
    let windows = apps::list();
    let owned: Vec<&apps::AppWindow> = windows
        .iter()
        .filter(|window| window.path.eq_ignore_ascii_case(id))
        .collect();

    if let Some(window) = owned
        .iter()
        .find(|window| !window.minimized)
        .or_else(|| owned.first())
    {
        apps::activate(window.hwnd);
        return Ok(());
    }

    if dock.pinned.iter().any(|path| path.eq_ignore_ascii_case(id)) && apps::launch(id) {
        return Ok(());
    }

    Err(anyhow!("no window and launch failed: {id}"))
}

/// Asks every window of an app to close.
pub fn close_app(id: &str) -> Result<()> {
    let windows = apps::list();
    let mut closed = 0;
    for window in windows
        .iter()
        .filter(|window| window.path.eq_ignore_ascii_case(id))
    {
        if apps::request_close(window.hwnd) {
            closed += 1;
        }
    }
    if closed == 0 {
        return Err(anyhow!("no closable window for {id}"));
    }
    Ok(())
}
