//! The dock: a floating application launcher at the bottom of the screen,
//! modelled on the macOS dock (icons, magnification, running dots).
//!
//! It is a separate always-on-top window rather than part of a widget, because a
//! dock must be visible above other applications while widgets live at the bottom
//! of the z-order.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::{anyhow, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::app::AppState;
use crate::config::schema::DockConfig;

mod categories;
use categories::{categorize, is_noise};
use crate::platform::win::{apps, icons, monitor, shell};

/// Icon box in logical pixels at rest. The window reserves enough height for the
/// magnification peak so growing icons are never clipped.
const ICON_BOX: i32 = 52;
const BAR_PAD: i32 = 10;
const ITEM_GAP: i32 = 12;
/// Gap between the dock and the bottom of the work area (above the taskbar).
/// The shelf sits flush with the screen edge.
const BOTTOM_GAP: i32 = 0;
/// Room above the shelf that the context menu occupies. It is reserved
/// permanently: resizing the window on demand makes the WebView paint its old
/// frame at the top of the taller client area, which reads as a flicker.
const MENU_SPACE: i32 = 120;
/// Height of the visible shelf (icons + their padding), not the hover area.
const BAR_HEIGHT: i32 = ICON_BOX + 24;

/// Gap between the shelf's top edge and a panel anchored above it.
const PANEL_GAP: i32 = 8;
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
    /// The shelf slides away until the pointer reaches the bottom edge.
    pub auto_hide: bool,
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
/// Extra slots reserved after the app icons: the "all programmes" folder and the
/// "+" (add) button.
const EXTRA_SLOTS: usize = 2;

/// The shelf spans the whole work area: a floating capsule leaves the window
/// behind visible at its left and right, which reads as another application
/// intruding into the dock row.
pub const FULL_WIDTH: i32 = 0;

/// Height reserved for the dock at the bottom of the work area, in logical pixels
/// (the shelf plus the gap above the taskbar). Registered as an app bar so that
/// maximised windows stop above the dock instead of sliding underneath it.
pub const APPBAR_RESERVE: i32 = 72;

static RESERVED_LOGICAL: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

/// Work-area bottom observed right after the last placement. When the user hides
/// or shows the Windows taskbar the work area changes underneath us, and the dock
/// has to move with it.
static LAST_WORK_BOTTOM: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(i32::MIN);

/// Work-area bottom measured before our own app bar reserved its strip; the dock
/// is positioned from this so a stale reservation can never push it off-screen.
static PLACEMENT_BOTTOM: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(i32::MIN);

pub fn window_size(_item_count: usize, _magnification: f32) -> (i32, i32) {
    (FULL_WIDTH, BASE_HEIGHT + MENU_SPACE)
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
            // Keep the shortcut's own casing ("7-Zip File Manager"); only plain
            // lowercase stems get their first letter capitalised.
            if stem.chars().any(|character| character.is_uppercase()) {
                return stem;
            }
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
/// The executable a dock entry really stands for. Shortcuts are resolved so a
/// pinned `.lnk` and the running process are recognised as the same app.
fn target_of(path: &str) -> String {
    icons::resolve_shortcut(path).unwrap_or_else(|| path.to_string())
}

/// Cached "does this app have a hidden tray window" answer.
///
/// The lookup walks every process and thread, so it only runs for pinned apps
/// that currently have no visible window, and only once a minute.
static HIDDEN_WINDOWS: Mutex<Option<HashMap<String, (std::time::Instant, bool)>>> = Mutex::new(None);
const HIDDEN_TTL: std::time::Duration = std::time::Duration::from_secs(60);

fn has_hidden_window(target: &str) -> bool {
    let Ok(mut guard) = HIDDEN_WINDOWS.lock() else {
        return false;
    };
    let cache = guard.get_or_insert_with(HashMap::new);
    if let Some((at, value)) = cache.get(target) {
        if at.elapsed() < HIDDEN_TTL {
            return *value;
        }
    }
    let value = apps::hidden_window(target).is_some();
    cache.insert(target.to_string(), (std::time::Instant::now(), value));
    value
}

pub fn snapshot(dock: &DockConfig, dark: bool) -> DockState {
    let windows = apps::list();
    let icon_px = (ICON_BOX as u32) * 3;

    let mut items: Vec<DockItem> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for path in &dock.pinned {
        // Match on the resolved target, but keep the shortcut itself as the id:
        // its name is the localized one and it launches with its own arguments.
        let target = target_of(path);
        let key = target.to_lowercase();
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);

        let owned: Vec<&apps::AppWindow> = windows
            .iter()
            .filter(|window| window.path.eq_ignore_ascii_case(&target))
            .collect();

        // A tray-minimised app still counts as running: it has no top-level
        // window, but its window is alive and can be restored.
        let tray_hidden = owned.is_empty() && has_hidden_window(&target);

        items.push(DockItem {
            id: path.clone(),
            name: pretty_name(path),
            path: path.clone(),
            icon: icons::data_url(path, icon_px),
            running: !owned.is_empty() || tray_hidden,
            pinned: true,
            minimized: if tray_hidden {
                true
            } else {
                !owned.is_empty() && owned.iter().all(|window| window.minimized)
            },
            window_count: if tray_hidden { 1 } else { owned.len() },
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
        auto_hide: dock.auto_hide,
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
            // Give the reserved strip back before the window goes away.
            if let Ok(hwnd) = shell::hwnd_of(&window) {
                if RESERVED_LOGICAL.swap(0, std::sync::atomic::Ordering::Relaxed) > 0 {
                    shell::remove_appbar(hwnd);
                }
            }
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

    // Reserve the strip so maximised windows stop above the dock instead of
    // sliding underneath it, and keep watching for taskbar show/hide.
    sync_placement(app);
    watch_work_area(app.clone());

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
    let (work_w, _) = primary.work_size_logical();
    let scale = primary.scale;
    // `FULL_WIDTH` means "as wide as the work area": the shelf runs edge to edge.
    let width = if width == FULL_WIDTH { work_w } else { width };
    let phys_x = primary.work_left + (((work_w - width) as f64 / 2.0).max(0.0) * scale).round() as i32;
    let phys_w = (width as f64 * scale).round() as i32;
    let phys_h = (height as f64 * scale).round() as i32;

    // Anchor to the bottom measured *before* our own app bar reserved its strip.
    // Reading the live work area here would double-count that reservation and
    // push the dock below the screen edge.
    let measured = PLACEMENT_BOTTOM.load(std::sync::atomic::Ordering::Relaxed);
    let bottom = if measured == i32::MIN {
        primary.work_bottom
    } else {
        measured
    };
    let phys_y = bottom - phys_h - (BOTTOM_GAP as f64 * scale).round() as i32;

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
    let target = target_of(id);

    // Toggle first, and decide it by process: the focused window is often a child
    // (a WebView, a dialog) or a window the app list does not surface, and matching
    // handles made "click again to put it away" miss for those apps.
    let pids = apps::pids_for_path(&target);
    if apps::is_foreground_pid(&pids) {
        let handles = apps::windows_of_pids(&pids);
        tracing::info!(?pids, windows = handles.len(), "dock activate: minimising");
        for hwnd in handles {
            apps::minimize(hwnd);
        }
        return Ok(());
    }

    let windows = apps::list();
    let owned: Vec<&apps::AppWindow> = windows
        .iter()
        .filter(|window| window.path.eq_ignore_ascii_case(&target))
        .collect();

    if !owned.is_empty() {
        if let Some(window) = owned
            .iter()
            .find(|window| !window.minimized)
            .or_else(|| owned.first())
        {
            tracing::info!(hwnd = window.hwnd, "dock activate: bringing forward");
            apps::activate(window.hwnd);
            return Ok(());
        }
    }

    // Tray-minimised apps (WeChat, QQ, ...) have no top-level window, so the only
    // way to show them without spawning a second instance is to wake the hidden
    // window directly.
    if let Some(hwnd) = apps::hidden_window(&target) {
        tracing::info!(hwnd, "dock activate: waking hidden window");
        if apps::restore_hidden_window(hwnd) {
            return Ok(());
        }
    }

    if dock.pinned.iter().any(|path| path.eq_ignore_ascii_case(id)) && apps::launch(id) {
        tracing::info!("dock activate: launched");
        return Ok(());
    }

    Err(anyhow!("no window and launch failed: {id}"))
}

/// Asks every window of an app to close.
pub fn close_app(id: &str) -> Result<()> {
    let windows = apps::list();
    let target = target_of(id);
    let mut closed = 0;
    for window in windows
        .iter()
        .filter(|window| window.path.eq_ignore_ascii_case(&target))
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

// ---------------------------------------------------------------- app picker

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub name: String,
    pub path: String,
    /// Coarse bucket shown as a section header in the picker.
    pub category: String,
}

/// Icons for a batch of paths. The picker asks for them in chunks so the list
/// appears immediately instead of waiting on ~250 shell icon extractions.
pub fn app_icons(paths: &[String]) -> Vec<Option<String>> {
    paths
        .iter()
        .map(|path| icons::data_url(path, 64))
        .collect()
}

pub const PICKER_LABEL: &str = "dock-picker";

/// `add` while the panel pins the chosen app, `launch` while it starts it. The
/// panel reads this on mount and follows `picker-mode` events afterwards.
static PICKER_MODE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

pub fn picker_mode() -> String {
    PICKER_MODE
        .lock()
        .map(|mode| mode.clone())
        .unwrap_or_else(|_| "add".to_string())
}

/// When the picker was last shown. Blur events that arrive right after opening
/// are ignored: the window manager can refuse the initial focus, and hiding on
/// that would make the picker flash and vanish.
static PICKER_SHOWN_AT: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);
const PICKER_BLUR_GRACE: std::time::Duration = std::time::Duration::from_millis(400);

/// Start-menu shortcuts plus desktop shortcuts: the set of things a person
/// actually thinks of as "installed apps".
fn shortcut_roots() -> Vec<std::path::PathBuf> {
    let mut roots = Vec::new();
    if let Ok(program_data) = std::env::var("ProgramData") {
        roots.push(
            std::path::Path::new(&program_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Ok(app_data) = std::env::var("APPDATA") {
        roots.push(
            std::path::Path::new(&app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Ok(user_profile) = std::env::var("USERPROFILE") {
        roots.push(std::path::Path::new(&user_profile).join("Desktop"));
    }
    if let Ok(public) = std::env::var("PUBLIC") {
        roots.push(std::path::Path::new(&public).join("Desktop"));
    }
    roots.into_iter().filter(|path| path.is_dir()).collect()
}

fn walk_shortcuts(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>, depth: usize) {
    if depth > 6 || out.len() > 600 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            walk_shortcuts(&path, out, depth + 1);
            continue;
        }
        let Some(ext) = path.extension().and_then(|value| value.to_str()) else {
            continue;
        };
        if matches!(ext.to_ascii_lowercase().as_str(), "lnk" | "url" | "exe") {
            out.push(path);
        }
    }
}

/// Every installed app a shortcut is registered for, sorted by name.
pub fn installed_apps() -> Vec<InstalledApp> {
    let mut files = Vec::new();
    for root in shortcut_roots() {
        walk_shortcuts(&root, &mut files, 0);
    }

    let mut apps: Vec<InstalledApp> = files
        .into_iter()
        .filter_map(|path| {
            let stem = path.file_stem()?.to_string_lossy().to_string();
            let lower = stem.to_lowercase();
            // Maintenance noise nobody wants in a launcher.
            if lower.contains("uninstall")
                || lower.contains("readme")
                || lower.contains("卸载")
                || lower.contains("帮助")
                || lower.contains("www.")
            {
                return None;
            }
            let display = path.to_string_lossy().to_string();
            if is_noise(&stem, &display) {
                return None;
            }
            let category = categorize(&stem, &display).to_string();
            Some(InstalledApp {
                name: stem,
                path: display,
                category,
            })
        })
        .collect();

    apps.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    // The same product is often registered both in the start menu and on the
    // desktop; show it once. Sorted by name, so duplicates are adjacent.
    apps.dedup_by(|a, b| a.name.eq_ignore_ascii_case(&b.name));
    apps.truncate(400);
    apps
}

/// Shows the app picker above the dock, creating it on first use.
/// `mode` is `add` (pin the chosen app) or `launch` (start it right away, which
/// is what the "all programmes" folder in the dock does).
pub fn ensure_picker(app: &AppHandle, mode: &str) -> Result<()> {
    let title = if mode == "launch" {
        "所有程序"
    } else {
        "添加应用"
    };
    if let Ok(mut current) = PICKER_MODE.lock() {
        *current = mode.to_string();
    }

    if let Some(window) = app.get_webview_window(PICKER_LABEL) {
        if let Ok(mut shown) = PICKER_SHOWN_AT.lock() {
            *shown = Some(std::time::Instant::now());
        }
        // Tell the live panel which mode to be in; recreating the window would
        // lose the scanned app list for no benefit.
        let _ = window.emit("picker-mode", mode);
        let _ = window.set_title(title);
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }

    let width = 860.0;
    let height = 640.0;
    let window = WebviewWindowBuilder::new(
        app,
        PICKER_LABEL,
        WebviewUrl::App("index.html?kind=picker".into()),
    )
    .title(title)
    .inner_size(width, height)
    .decorations(false)
    .transparent(true)
    .shadow(true)
    .resizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .focused(true)
    .visible(false)
    .build()?;

    if let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) {
        let (work_w, work_h) = primary.work_size_logical();
        let scale = primary.scale;
        let dock_top =
            primary.work_top + (((work_h - BASE_HEIGHT - BOTTOM_GAP) as f64).max(0.0) * scale) as i32;
        let x = primary.work_left + (((work_w as f64 - width) / 2.0).max(0.0) * scale) as i32;
        let y = (dock_top as f64 - (height + 12.0) * scale).max(0.0) as i32;
        let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    }

    if let Ok(mut shown) = PICKER_SHOWN_AT.lock() {
        *shown = Some(std::time::Instant::now());
    }
    window.show()?;
    window.set_focus()?;

    // Behaves like a popover, but not so eagerly that it dismisses itself while
    // the window manager is still handing it the focus.
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Focused(false) = event {
            let recent = PICKER_SHOWN_AT
                .lock()
                .ok()
                .and_then(|shown| *shown)
                .map(|shown| shown.elapsed() < PICKER_BLUR_GRACE)
                .unwrap_or(false);
            if recent {
                return;
            }
            if let Some(picker) = handle.get_webview_window(PICKER_LABEL) {
                let _ = picker.hide();
            }
        }
    });
    Ok(())
}

pub fn close_picker(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(PICKER_LABEL) {
        let _ = window.hide();
    }
}
/// Applies the measured shelf rectangle to the hit test (logical client pixels).
pub fn set_hit_area(app: &AppHandle, left: i32, top: i32, right: i32, bottom: i32) {
    let scale = app
        .get_webview_window("dock")
        .and_then(|window| window.scale_factor().ok())
        .unwrap_or(1.0);
    let scale_of = |value: i32| (value as f64 * scale).round() as i32;
    shell::set_hit_area(
        scale_of(left),
        scale_of(top),
        scale_of(right),
        scale_of(bottom),
    );
}
/// Applies the magnification halo (logical client pixels) to the window region.
pub fn set_halo(app: &AppHandle, halo: Option<Vec<i32>>) {
    let scale = app
        .get_webview_window("dock")
        .and_then(|window| window.scale_factor().ok())
        .unwrap_or(1.0);
    let scaled = halo.and_then(|values| {
        if values.len() != 4 {
            return None;
        }
        let scale_of = |value: i32| (value as f64 * scale).round() as i32;
        Some((
            scale_of(values[0]),
            scale_of(values[1]),
            scale_of(values[2]),
            scale_of(values[3]),
        ))
    });
    shell::set_halo(scaled);
}
/// Re-registers the app bar against the current work area and re-places the dock.
///
/// Called on start-up and whenever the work area changes (taskbar shown, hidden or
/// resized). The old reservation is released first so the measurement is the real
/// work area rather than the one we already shrank.
pub fn sync_placement(app: &AppHandle) {
    use std::sync::atomic::Ordering;

    let Some(window) = app.get_webview_window("dock") else {
        return;
    };
    let Ok(hwnd) = shell::hwnd_of(&window) else {
        return;
    };
    let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
        return;
    };

    let previous = RESERVED_LOGICAL.swap(0, Ordering::Relaxed);
    if previous > 0 {
        shell::remove_appbar(hwnd);
    }

    // Remember the layout this placement belongs to, so the watcher only reacts to
    // real changes.
    if let Ok(mut slot) = LAST_LAYOUT.lock() {
        *slot = Some(layout_signature());
    }

    let reserve = (APPBAR_RESERVE as f64 * primary.scale).round() as i32;
    // Add the strip back only when the work area still shows it as reserved. If
    // the shell dropped our app bar (a crashed webview takes the window, and the
    // reservation with it) the measured area is already the real one; adding the
    // reserve again would push the dock below the screen edge.
    let last = LAST_WORK_BOTTOM.load(Ordering::Relaxed);
    let still_reserved = previous > 0 && last != i32::MIN && primary.work_bottom == last;
    let base_bottom = (if still_reserved {
        primary.work_bottom + (previous as f64 * primary.scale).round() as i32
    } else {
        primary.work_bottom
    })
    .min(primary.bottom);
    let (width, height) = window_size(0, 1.0);
    PLACEMENT_BOTTOM.store(base_bottom, Ordering::Relaxed);

    if shell::register_appbar(hwnd, primary.work_left, primary.work_right, base_bottom, reserve) {
        RESERVED_LOGICAL.store(APPBAR_RESERVE, Ordering::Relaxed);
        LAST_WORK_BOTTOM.store(base_bottom - reserve, Ordering::Relaxed);

        // Claiming the strip shrinks the work area, and the shell then pulls our own
        // window up into it — landing the shelf on the work-area bottom instead of
        // the screen bottom. Re-assert once the move has settled.
        let handle = app.clone();
        std::thread::spawn(move || {
            for delay in [60u64, 240] {
                std::thread::sleep(std::time::Duration::from_millis(delay));
                if let Some(window) = handle.get_webview_window("dock") {
                    let (width, height) = window_size(0, 1.0);
                    apply_geometry(&handle, &window, width, height);
                }
            }
        });
    } else {
        LAST_WORK_BOTTOM.store(base_bottom, Ordering::Relaxed);
    }

    apply_geometry(app, &window, width, height);
}

/// Signature of the whole display layout. Turning a display off and back on changes
/// it — the primary may move to another screen, or the same screen may come back at
/// different bounds — and the reserved strips have to be claimed again from scratch.
static LAST_LAYOUT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn layout_signature() -> String {
    let mut monitors = monitor::enumerate();
    monitors.sort_by(|a, b| a.device.cmp(&b.device));
    monitors
        .iter()
        .map(|m| {
            format!(
                "{}|{},{},{},{}|{}",
                m.device, m.left, m.top, m.right, m.bottom, m.primary
            )
        })
        .collect::<Vec<_>>()
        .join(";")
}

/// Watches the work area so a taskbar that appears or disappears moves the dock.
pub fn watch_work_area(app: AppHandle) {
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(2));

        // Self-healing: a dead handle counts as missing. A WebView2 failure leaves
        // the labels behind, so checking the label alone never notices.
        if !crate::app::window_alive(&app, "dock") {
            let state = app.state::<AppState>();
            if state.config.read(|cfg| cfg.dock.enabled) {
                tracing::warn!("dock window gone, recovering");
                crate::app::recover_windows(&app);
                continue;
            }
        }

        let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
            continue;
        };
        // Any display topology change invalidates the reservation and the cached
        // placement, whether it moved the primary or not.
        let signature = layout_signature();
        let changed = LAST_LAYOUT
            .lock()
            .map(|slot| slot.as_deref() != Some(signature.as_str()))
            .unwrap_or(true);
        if changed {
            tracing::info!(
                layout = %signature,
                primary = %primary.device,
                "display layout changed, re-placing dock and menu bar"
            );
            if let Ok(mut slot) = LAST_LAYOUT.lock() {
                *slot = Some(signature);
            }
            reset_placement(&app);
            continue;
        }

        let expected = LAST_WORK_BOTTOM.load(std::sync::atomic::Ordering::Relaxed);
        if expected != i32::MIN && primary.work_bottom != expected {
            tracing::info!(
                "work area changed ({} -> {}), repositioning dock",
                expected,
                primary.work_bottom
            );
            sync_placement(&app);
        }
    });
}
pub const NETWORK_LABEL: &str = "dock-network";

/// Same grace as the picker: a blur that arrives while the window manager is still
/// handing over focus must not dismiss the panel.
static NETWORK_SHOWN_AT: std::sync::Mutex<Option<std::time::Instant>> =
    std::sync::Mutex::new(None);
const NETWORK_BLUR_GRACE: std::time::Duration = std::time::Duration::from_millis(400);

/// Shows the network panel above the dock icon at `anchor_x` (logical client
/// coordinates of the dock window). The Windows flyout itself cannot be anchored,
/// so this is our own window.
/// Where the network panel hangs from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanelAnchor {
    /// Above the dock, used by the dock's own icon.
    Dock,
    /// Below the menu bar, used by its network item.
    MenuBar,
}

pub fn toggle_network_panel(app: &AppHandle, anchor_x: i32, anchor: PanelAnchor) -> Result<()> {
    // Clicking the icon again closes the panel.
    if let Some(window) = app.get_webview_window(NETWORK_LABEL) {
        if window.is_visible().unwrap_or(false) {
            let _ = window.hide();
            return Ok(());
        }
    }
    ensure_network_panel(app, anchor_x, anchor)
}

pub fn ensure_network_panel(app: &AppHandle, anchor_x: i32, anchor: PanelAnchor) -> Result<()> {
    let width = 300.0;
    let height = 360.0;

    if let Some(window) = app.get_webview_window(NETWORK_LABEL) {
        place_network_panel(app, &window, anchor_x, width, height, anchor);
        mark_network_shown();
        window.show()?;
        window.set_focus()?;
        return Ok(());
    }

    let window = WebviewWindowBuilder::new(
        app,
        NETWORK_LABEL,
        WebviewUrl::App("index.html?kind=network".into()),
    )
    .title("网络")
    .inner_size(width, height)
    .decorations(false)
    .transparent(true)
    .shadow(true)
    .resizable(false)
    .skip_taskbar(true)
    .always_on_top(true)
    .focused(true)
    .visible(false)
    .build()?;

    place_network_panel(app, &window, anchor_x, width, height, anchor);

    // Dismiss when the click lands anywhere outside, exactly like the picker.
    let handle = app.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::Focused(false) = event {
            let recent = NETWORK_SHOWN_AT
                .lock()
                .ok()
                .and_then(|shown| *shown)
                .map(|shown| shown.elapsed() < NETWORK_BLUR_GRACE)
                .unwrap_or(false);
            if recent {
                return;
            }
            if let Some(panel) = handle.get_webview_window(NETWORK_LABEL) {
                let _ = panel.hide();
            }
        }
    });

    mark_network_shown();
    window.show()?;
    window.set_focus()?;
    Ok(())
}

fn mark_network_shown() {
    if let Ok(mut shown) = NETWORK_SHOWN_AT.lock() {
        *shown = Some(std::time::Instant::now());
    }
}

fn place_network_panel(
    _app: &AppHandle,
    window: &tauri::WebviewWindow,
    anchor_x: i32,
    width: f64,
    height: f64,
    anchor: PanelAnchor,
) {
    let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
        return;
    };
    let (work_w, _) = primary.work_size_logical();
    let scale = primary.scale;

    // Sit right on top of the shelf: the live work area already excludes our own
    // app bar strip, so measure from the stored anchor instead.
    let measured = PLACEMENT_BOTTOM.load(std::sync::atomic::Ordering::Relaxed);
    let screen_bottom = if measured == i32::MIN {
        primary.work_bottom
    } else {
        measured
    };
    let bar_bottom = screen_bottom - (BOTTOM_GAP as f64 * scale).round() as i32;
    let bar_top = bar_bottom - (BAR_HEIGHT as f64 * scale).round() as i32;
    let y = match anchor {
        PanelAnchor::Dock => {
            let panel_bottom = bar_top - (PANEL_GAP as f64 * scale).round() as i32;
            panel_bottom - (height * scale).round() as i32
        }
        // The menu bar owns the top edge: the panel opens right below it.
        PanelAnchor::MenuBar => {
            primary.top + ((super::menubar::BAR_HEIGHT + PANEL_GAP) as f64 * scale).round() as i32
        }
    };

    let centered = anchor_x as f64 - width / 2.0;
    let clamped = centered.max(8.0).min((work_w as f64 - width - 8.0).max(8.0));
    let x = primary.work_left + (clamped * scale) as i32;

    let _ = window.set_position(tauri::PhysicalPosition::new(x, y));
    let _ = window.set_size(tauri::PhysicalSize::new(
        (width * scale) as u32,
        (height * scale) as u32,
    ));
}

/// Called when the dock window is destroyed: the reserved strip and the measured
/// anchor are gone with it, so the next window must start from a clean slate.
pub(crate) fn note_window_destroyed() {
    RESERVED_LOGICAL.store(0, std::sync::atomic::Ordering::Relaxed);
    PLACEMENT_BOTTOM.store(i32::MIN, std::sync::atomic::Ordering::Relaxed);
    LAST_WORK_BOTTOM.store(i32::MIN, std::sync::atomic::Ordering::Relaxed);
}

pub fn close_network_panel(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(NETWORK_LABEL) {
        let _ = window.hide();
    }
}
/// How many pixels of the shelf stay on screen while it is auto-hidden.
const AUTO_HIDE_PEEK: i32 = 6;

/// Slides the dock off the bottom edge (or back) without touching its reservation.
pub fn set_hidden(app: &AppHandle, hidden: bool) -> Result<()> {
    use std::sync::atomic::Ordering;

    let window = app
        .get_webview_window("dock")
        .ok_or_else(|| anyhow!("dock window missing"))?;
    let hwnd = shell::hwnd_of(&window)?;
    let Some(primary) = monitor::enumerate().into_iter().find(|m| m.primary) else {
        return Ok(());
    };
    let scale = primary.scale;
    let measured = PLACEMENT_BOTTOM.load(Ordering::Relaxed);
    let bottom = if measured == i32::MIN {
        primary.work_bottom
    } else {
        measured
    };
    let (_, height) = window_size(0, 1.0);
    let shown_y = bottom - (height as f64 * scale).round() as i32
        - (BOTTOM_GAP as f64 * scale).round() as i32;
    let offset = if hidden {
        ((BAR_HEIGHT + BOTTOM_GAP - AUTO_HIDE_PEEK) as f64 * scale).round() as i32
    } else {
        0
    };
    shell::set_bounds(
        hwnd,
        primary.work_left,
        shown_y + offset,
        (primary.right - primary.left).max(1),
        (height as f64 * scale).round() as i32,
    )?;
    Ok(())
}

/// Opens Explorer with the given path selected.
pub fn reveal_path(path: &str) -> bool {
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = "open\0".encode_utf16().collect();
    let exe: Vec<u16> = "explorer.exe\0".encode_utf16().collect();
    let args: Vec<u16> = format!("/select,\"{path}\"\0").encode_utf16().collect();
    unsafe {
        let result = ShellExecuteW(
            None,
            windows::core::PCWSTR(verb.as_ptr()),
            windows::core::PCWSTR(exe.as_ptr()),
            windows::core::PCWSTR(args.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
        result.0 as isize > 32
    }
}
/// Forgets the reservation and re-places every surface from the live monitor.
fn reset_placement(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("dock") {
        if let Ok(hwnd) = shell::hwnd_of(&window) {
            shell::remove_appbar(hwnd);
        }
    }
    note_window_destroyed();
    sync_placement(app);
    crate::menubar::reset_placement(app);
    // Widget cards are absolute: pull any that the old layout left off-screen back in.
    crate::app::recover_windows(app);
}