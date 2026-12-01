//! Startup orchestration, global shell state, and the background watchdogs.
//!
//! Main-thread rule (docs/03 §2): everything touching window creation happens
//! inside `setup`; afterwards only Tauri's thread-safe window API is used.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};

use crate::config::{ConfigStore, SHADOW_PAD};
use crate::platform::win::backdrop::{AppliedMaterial, Material};
use crate::platform::win::monitor::MonitorInfo;
use crate::platform::win::theme::ThemeInfo;
use crate::platform::win::{self, shell};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Lock,
    Edit,
}

impl Mode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "lock" | "locked" => Some(Self::Lock),
            "edit" | "editing" => Some(Self::Edit),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Lock => "lock",
            Self::Edit => "edit",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            Self::Lock => Self::Edit,
            Self::Edit => Self::Lock,
        }
    }
}

/// A drag that has stopped moving for `MOVE_SETTLE` is snapped to the grid.
#[derive(Debug, Clone, Copy)]
pub struct PendingMove {
    pub x: i32,
    pub y: i32,
    pub at: Instant,
}

const MOVE_SETTLE: Duration = Duration::from_millis(280);
const GRID: i32 = 8;
const EDGE_SNAP: i32 = 16;

pub struct AppState {
    pub config: ConfigStore,
    pub monitors: RwLock<Vec<MonitorInfo>>,
    pub material: RwLock<AppliedMaterial>,
    pub mode: RwLock<Mode>,
    pub theme: RwLock<ThemeInfo>,
    pub hidden_for_fullscreen: AtomicBool,
    pub moves: Mutex<HashMap<String, PendingMove>>,
    /// Fingerprint of the last dock snapshot pushed to the WebView.
    pub dock_signature: Mutex<String>,
    pub started: Instant,
}

pub fn setup(app: &AppHandle) -> Result<()> {
    // A host process (an Electron-based tool, an IDE) can leave this set in the
    // environment we inherited. Every app launched from the dock would then start in
    // plain-Node mode and exit immediately, so drop it before launching anything.
    if std::env::var_os("ELECTRON_RUN_AS_NODE").is_some() {
        tracing::info!("clearing ELECTRON_RUN_AS_NODE inherited from the parent process");
        std::env::remove_var("ELECTRON_RUN_AS_NODE");
    }

    let config_path = crate::platform::config_path().context("%APPDATA% is not set")?;
    let config = ConfigStore::load(config_path);

    let monitors = win::monitor::enumerate();
    if monitors.is_empty() {
        anyhow::bail!("no monitors detected");
    }
    for monitor in &monitors {
        tracing::info!(
            device = %monitor.device,
            size = format!("{}x{}", monitor.width(), monitor.height()),
            scale = monitor.scale,
            primary = monitor.primary,
            work = format!(
                "{},{} {}x{}",
                monitor.work_left,
                monitor.work_top,
                monitor.work_right - monitor.work_left,
                monitor.work_bottom - monitor.work_top
            ),
            "monitor"
        );
    }

    // First run: seed a 4-widget layout sized to the primary work area.
    if !config.had_file() {
        let primary = monitors
            .iter()
            .find(|m| m.primary)
            .cloned()
            .unwrap_or_else(|| monitors[0].clone());
        let (work_w, work_h) = primary.work_size_logical();
        let layout = crate::config::default_layout(work_w, work_h);
        tracing::info!(count = layout.len(), "seeding default layout");
        config.mutate(|cfg| cfg.widgets = layout);
        let _ = config.flush();
    }

    let theme = win::theme::detect();
    tracing::info!(mode = %theme.mode, accent = %theme.accent, "system theme");

    // `GLANCE_MODE=edit` starts straight in edit mode; used by the automated
    // drag/lock checks because a synthetic hotkey press is racy.
    let mode = std::env::var("GLANCE_MODE")
        .ok()
        .and_then(|value| Mode::parse(&value))
        .unwrap_or(Mode::Lock);
    let material = AppliedMaterial {
        requested: requested_material(&config).as_str().to_string(),
        actual: "pending".to_string(),
        tint: [0, 0, 0, 0],
        note: String::new(),
    };

    app.manage(AppState {
        config,
        monitors: RwLock::new(monitors.clone()),
        material: RwLock::new(material),
        mode: RwLock::new(mode),
        theme: RwLock::new(theme),
        hidden_for_fullscreen: AtomicBool::new(false),
        moves: Mutex::new(HashMap::new()),
        dock_signature: Mutex::new(String::new()),
        started: Instant::now(),
    });

    // Create one window per configured widget.
    let widgets = app
        .state::<AppState>()
        .config
        .read(|cfg| cfg.widgets.clone());
    for widget in widgets.iter().filter(|w| w.visible) {
        match crate::widgets::window::spawn(app, widget) {
            Ok(_) => {}
            Err(err) => tracing::error!(id = %widget.id, "widget window failed: {err:#}"),
        }
    }

    register_hotkey(app);

    // Only sample when a widget actually shows the numbers.
    let needs_telemetry = app.state::<AppState>().config.read(|cfg| {
        cfg.widgets
            .iter()
            .any(|w| w.kind == crate::config::schema::WidgetKind::Sysmon && w.visible)
    });
    crate::services::telemetry::start(app.clone(), needs_telemetry);

    // Window creation order is not activation order; re-assert once every window
    // exists so none of them can drift below a normal window.
    finalize_windows(app);

    if let Err(err) = crate::dock::ensure_window(app) {
        tracing::warn!("dock init failed: {err:#}");
    }

    if let Err(err) = crate::menubar::ensure_window(app) {
        tracing::warn!("menu bar init failed: {err:#}");
    }

    crate::platform::win::minimize::start();

    spawn_ticker(app.clone());
    sync_autostart(app);

    tracing::info!("startup complete in {:?}", app.state::<AppState>().started.elapsed());
    Ok(())
}

fn register_hotkey(app: &AppHandle) {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    match app.global_shortcut().register("Ctrl+Alt+E") {
        Ok(()) => tracing::info!("registered Ctrl+Alt+E (toggle edit mode)"),
        Err(err) => tracing::warn!("global shortcut registration failed: {err}"),
    }
}

/// Effective material request: env override > config > auto.
pub fn requested_material(config: &ConfigStore) -> Material {
    if let Ok(override_value) = std::env::var("GLANCE_MATERIAL") {
        if let Some(material) = Material::parse(&override_value) {
            return material;
        }
    }
    config
        .read(|cfg| Material::parse(&cfg.theme.material))
        .unwrap_or(Material::Auto)
}

/// Keeps the Windows login item in sync with `general.autostart`.
///
/// The plugin is only a bridge: registering the app to run at login happens when
/// `enable()` is called, so the stored preference has to be applied explicitly on
/// every start (it also repairs the entry if the user removes it by hand).
pub fn sync_autostart(app: &AppHandle) {
    use tauri_plugin_autostart::ManagerExt;

    let wanted = app.state::<AppState>().config.read(|cfg| cfg.general.autostart);
    let manager = app.autolaunch();

    match (wanted, manager.is_enabled()) {
        (true, Ok(false)) => match manager.enable() {
            Ok(()) => tracing::info!("autostart enabled"),
            Err(err) => tracing::warn!("autostart enable failed: {err}"),
        },
        (false, Ok(true)) => match manager.disable() {
            Ok(()) => tracing::info!("autostart disabled"),
            Err(err) => tracing::warn!("autostart disable failed: {err}"),
        },
        (_, Err(err)) => tracing::warn!("autostart state unreadable: {err}"),
        _ => {}
    }
}

pub fn debug_on_top(config: &ConfigStore) -> bool {
    std::env::var("GLANCE_ON_TOP").map(|v| v == "1").unwrap_or(false)
        || config.read(|cfg| cfg.general.debug_on_top)
}

fn spawn_ticker(app: AppHandle) {
    std::thread::Builder::new()
        .name("glance-ticker".into())
        .spawn(move || {
            let mut tick: u64 = 0;
            loop {
                // 400ms is the slowest cadence that still feels instant for
                // drag-settle snapping; every wakeup costs a scheduling quantum.
                std::thread::sleep(Duration::from_millis(400));
                tick = tick.wrapping_add(1);

                settle_moves(&app);

                if tick % 5 == 0 {
                    sync_fullscreen(&app);
                    crate::dock::refresh(&app);
                    // Cheap: only writes when the dirty flag is set.
                    save_if_dirty(&app);
                }
                if tick % 10 == 0 {
                    dump_diagnostics(&app);
                }
                if tick % 75 == 0 {
                    repin(&app);
                }
            }
        })
        .expect("spawn ticker thread");
}

/// Writes a machine-readable snapshot of the shell state so the M0 checklist
/// (z-order, activation style, foreground window) can be verified from outside
/// the process. Enabled with `GLANCE_DIAG=1`; this is the seed of the settings
/// window's "diagnostics" page (docs/05 T-111).
fn dump_diagnostics(app: &AppHandle) {
    if std::env::var("GLANCE_DIAG").is_err() {
        return;
    }

    let state = app.state::<AppState>();
    let mode = *state.mode.read().unwrap_or_else(|e| e.into_inner());

    let mut windows = Vec::new();

    for (label, window) in app.webview_windows() {
        if !label.starts_with("widget-") {
            continue;
        }
        if let Ok(hwnd) = shell::hwnd_of(&window) {
            windows.push(serde_json::json!({ "label": label, "facts": shell::facts(hwnd) }));
        }
    }

    let snapshot = serde_json::json!({
        "ts": chrono::Local::now().to_rfc3339(),
        "mode": mode.as_str(),
        "material": state.material.read().unwrap_or_else(|e| e.into_inner()).clone(),
        "theme": state.theme.read().unwrap_or_else(|e| e.into_inner()).clone(),
        "foregroundTitle": shell::foreground_title(),
        "notificationState": win::fullscreen::notification_state(),
        "shouldHideForFullscreen": win::fullscreen::should_hide(),
        "monitors": state.monitors.read().unwrap_or_else(|e| e.into_inner()).clone(),
        "windows": windows,
    });

    let Some(dir) = crate::platform::local_dir() else {
        return;
    };
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    match serde_json::to_vec_pretty(&snapshot) {
        Ok(bytes) => {
            let _ = std::fs::write(dir.join("diag.json"), bytes);
        }
        Err(err) => tracing::warn!("diagnostics serialization failed: {err}"),
    }
}

/// Re-applies activation style and z-order to every widget window.
/// Widgets sit at the bottom of the z-order while locked, but must float above
/// other apps while editing: a maximized window would otherwise hide the cards
/// completely and there would be nothing to grab.
fn wants_topmost(mode: Mode, on_top: bool) -> bool {
    on_top || mode == Mode::Edit
}

fn finalize_windows(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mode = *state.mode.read().unwrap_or_else(|e| e.into_inner());
    let on_top = debug_on_top(&state.config);


    for (label, window) in app.webview_windows() {
        if !label.starts_with("widget-") {
            continue;
        }
        if let Ok(hwnd) = shell::hwnd_of(&window) {
            if let Err(err) = shell::set_no_activate(hwnd, mode == Mode::Lock) {
                tracing::warn!(%label, "set_no_activate failed: {err}");
            }
            let result = if wants_topmost(mode, on_top) {
                shell::set_topmost(hwnd, true)
            } else {
                shell::set_topmost(hwnd, false).and_then(|_| shell::pin_to_bottom(hwnd))
            };
            if let Err(err) = result {
                tracing::warn!(%label, "z-order assert failed: {err}");
            }
        }
    }
    tracing::info!(on_top, mode = mode.as_str(), "window finalize pass done");
}

fn save_if_dirty(app: &AppHandle) {    let state = app.state::<AppState>();
    match state.config.flush() {
        Ok(true) => tracing::debug!("config flushed"),
        Ok(false) => {}
        Err(err) => tracing::error!("config flush failed: {err:#}"),
    }
}

/// Re-applies the bottom-of-z-order pin. Some full-screen tools push our windows
/// up; this is the cheap 15s safety net (docs/05 R3).
fn repin(app: &AppHandle) {
    let state = app.state::<AppState>();
    if state.hidden_for_fullscreen.load(Ordering::Relaxed) {
        return;
    }
    let on_top = debug_on_top(&state.config);
    let mode = *state.mode.read().unwrap_or_else(|e| e.into_inner());

    for (label, window) in app.webview_windows() {
        if !label.starts_with("widget-") {
            continue;
        }
        if let Ok(hwnd) = shell::hwnd_of(&window) {
            let result = if wants_topmost(mode, on_top) {
                shell::set_topmost(hwnd, true)
            } else {
                shell::pin_to_bottom(hwnd)
            };
            if let Err(err) = result {
                tracing::warn!(%label, "re-pin failed: {err}");
            }
        }
    }
}

fn sync_fullscreen(app: &AppHandle) {
    let state = app.state::<AppState>();
    let enabled = state.config.read(|cfg| cfg.general.hide_in_fullscreen);
    let should_hide = enabled && win::fullscreen::should_hide();
    let already = state.hidden_for_fullscreen.load(Ordering::Relaxed);
    if should_hide == already {
        return;
    }
    state
        .hidden_for_fullscreen
        .store(should_hide, Ordering::Relaxed);
    tracing::info!(hide = should_hide, "fullscreen state changed");

    // The dock and the menu bar are always-on-top surfaces: a full-screen app would
    // have them drawn over its content, so they step aside with the widgets.
    if let Some(window) = app.get_webview_window("dock") {
        if should_hide {
            let _ = window.hide();
        } else {
            let _ = window.show();
            crate::dock::sync_placement(app);
        }
    }
    if let Some(window) = app.get_webview_window(crate::menubar::MENUBAR_LABEL) {
        if should_hide {
            let _ = window.hide();
        } else {
            crate::menubar::reveal(app);
        }
    }

    for (label, window) in app.webview_windows() {
        if !label.starts_with("widget-") {
            continue;
        }
        if should_hide {
            let _ = window.hide();
        } else {
            let _ = window.show();
            if let Ok(hwnd) = shell::hwnd_of(&window) {
                let _ = shell::pin_to_bottom(hwnd);
            }
        }
    }
}

/// Snaps a card position to the grid and to nearby work-area edges (docs/01 §5.2).
pub fn snap(value: i32, size: i32, extent: i32) -> i32 {
    let mut snapped = ((value as f64) / (GRID as f64)).round() as i32 * GRID;
    if snapped <= EDGE_SNAP {
        snapped = 0;
    }
    if snapped + size >= extent - EDGE_SNAP {
        snapped = extent - size;
    }
    snapped.max(0)
}

/// Applies the snap once a drag has settled, then persists the result.
fn settle_moves(app: &AppHandle) {
    let due: Vec<(String, PendingMove)> = {
        let state = app.state::<AppState>();
        let mut moves = state.moves.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let ready: Vec<String> = moves
            .iter()
            .filter(|(_, pending)| now.duration_since(pending.at) >= MOVE_SETTLE)
            .map(|(label, _)| label.clone())
            .collect();
        ready
            .into_iter()
            .filter_map(|label| moves.remove(&label).map(|pending| (label, pending)))
            .collect()
    };

    let moved = !due.is_empty();
    for (label, pending) in due {
        let Some(window) = app.get_webview_window(&label) else {
            continue;
        };
        let state = app.state::<AppState>();
        let (monitor, grid_size) = {
            let monitors = state.monitors.read().unwrap_or_else(|e| e.into_inner());
            let monitor = monitors
                .iter()
                .find(|m| {
                    pending.x >= m.left
                        && pending.x < m.right
                        && pending.y >= m.top
                        && pending.y < m.bottom
                })
                .cloned()
                .or_else(|| monitors.iter().find(|m| m.primary).cloned());
            (monitor, state.config.read(|cfg| cfg.general.grid_size.max(1)))
        };
        let Some(monitor) = monitor else { continue };

        let scale = monitor.scale;
        let (work_w, work_h) = monitor.work_size_logical();
        let id = label.trim_start_matches("widget-").to_string();
        let (card_w, card_h) = state
            .config
            .read(|cfg| {
                cfg.widgets
                    .iter()
                    .find(|w| w.id == id)
                    .map(|w| w.card_dims())
                    .unwrap_or((180, 180))
            });

        // Physical window position -> logical card position.
        let raw_x = ((pending.x - monitor.work_left) as f64 / scale).round() as i32 + SHADOW_PAD;
        let raw_y = ((pending.y - monitor.work_top) as f64 / scale).round() as i32 + SHADOW_PAD;

        let mut snapped_x = snap(raw_x, card_w, work_w);
        let mut snapped_y = snap(raw_y, card_h, work_h);
        if grid_size != GRID {
            let grid = grid_size;
            snapped_x = ((snapped_x as f64) / (grid as f64)).round() as i32 * grid;
            snapped_y = ((snapped_y as f64) / (grid as f64)).round() as i32 * grid;
        }

        if snapped_x != raw_x || snapped_y != raw_y {
            let phys_x = monitor.work_left + ((snapped_x - SHADOW_PAD) as f64 * scale).round() as i32;
            let phys_y = monitor.work_top + ((snapped_y - SHADOW_PAD) as f64 * scale).round() as i32;
            let _ = window.set_position(tauri::PhysicalPosition::new(phys_x, phys_y));
        }

        state.config.mutate(|cfg| {
            if let Some(widget) = cfg.widgets.iter_mut().find(|w| w.id == id) {
                widget.rect.x = snapped_x;
                widget.rect.y = snapped_y;
                widget.monitor = Some(monitor.fingerprint.clone());
            }
        });

        // The sampled wallpaper crop is position-dependent.
        let _ = window.emit(crate::ipc::events::WALLPAPER_REFRESH, ());
    }

    // Write immediately: waiting for the periodic save leaves a couple of seconds
    // in which quitting or crashing loses the drag the user just finished.
    if !moved {
        return;
    }
    let state = app.state::<AppState>();
    if let Err(err) = state.config.flush() {
        tracing::warn!("failed to flush widget positions: {err:#}");
    }
}

pub fn on_window_moved(app: &AppHandle, label: &str, x: i32, y: i32) {
    let state = app.state::<AppState>();
    let mut moves = state.moves.lock().unwrap_or_else(|e| e.into_inner());
    moves.insert(
        label.to_string(),
        PendingMove {
            x,
            y,
            at: Instant::now(),
        },
    );
}

pub fn toggle_mode(app: &AppHandle) {
    let state = app.state::<AppState>();
    let next = {
        let current = *state.mode.read().unwrap_or_else(|e| e.into_inner());
        current.toggled()
    };
    apply_mode(app, next);
}

pub fn apply_mode(app: &AppHandle, mode: Mode) {
    let state = app.state::<AppState>();
    {
        let mut current = state.mode.write().unwrap_or_else(|e| e.into_inner());
        *current = mode;
    }
    let on_top = debug_on_top(&state.config);


    for (label, window) in app.webview_windows() {
        if !label.starts_with("widget-") {
            continue;
        }
        if let Ok(hwnd) = shell::hwnd_of(&window) {
            // Edit mode must be activatable, otherwise the system drag never starts.
            if let Err(err) = shell::set_no_activate(hwnd, mode == Mode::Lock) {
                tracing::warn!(%label, "set_no_activate failed: {err}");
            }
            // Edit mode floats above other apps so the cards are actually visible
            // and grabbable; lock mode sinks back to the desktop.
            let result = if wants_topmost(mode, on_top) {
                shell::set_topmost(hwnd, true)
            } else {
                shell::set_topmost(hwnd, false).and_then(|_| shell::pin_to_bottom(hwnd))
            };
            if let Err(err) = result {
                tracing::warn!(%label, "z-order apply failed: {err}");
            }
        }
        let _ = window.emit("shell-state", ShellState { mode: mode.as_str().to_string() });
    }

    let _ = app.emit(
        "shell-state",
        ShellState {
            mode: mode.as_str().to_string(),
        },
    );
    tracing::info!(mode = mode.as_str(), "shell mode changed");
}

#[derive(Debug, Clone, Serialize)]
pub struct ShellState {
    pub mode: String,
}

pub fn show_all(app: &AppHandle) {
    let state = app.state::<AppState>();
    let debug_top = debug_on_top(&state.config);

    for (label, window) in app.webview_windows() {
        if !label.starts_with("widget-") {
            continue;
        }
        let _ = window.show();
        if let Ok(hwnd) = shell::hwnd_of(&window) {
            if debug_top {
                let _ = shell::set_topmost(hwnd, true);
            } else {
                let _ = shell::pin_to_bottom(hwnd);
            }
        }
    }
}

/// True when a window's label exists *and* its handle is still a live window.
///
/// A WebView2 failure can take every window down while the Rust process keeps
/// running; the labels then dangle and `get_webview_window` still answers.
pub fn window_alive(app: &AppHandle, label: &str) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::IsWindow;

    let Some(window) = app.get_webview_window(label) else {
        return false;
    };
    let Ok(hwnd) = crate::platform::win::shell::hwnd_of(&window) else {
        return false;
    };
    unsafe { IsWindow(Some(hwnd)) }.as_bool()
}

/// Recreates whatever vanished. Windows does not tell us that the webview layer
/// died, so this is driven from the dock watchdog.
pub fn recover_windows(app: &AppHandle) {
    let widgets = app
        .state::<AppState>()
        .config
        .read(|cfg| cfg.widgets.clone());
    let mut rebuilt = 0;

    for widget in widgets.iter().filter(|widget| widget.visible) {
        let label = format!("widget-{}", widget.id);
        if window_alive(app, &label) {
            continue;
        }
        if let Some(stale) = app.get_webview_window(&label) {
            let _ = stale.destroy();
        }
        match crate::widgets::window::spawn(app, widget) {
            Ok(_) => rebuilt += 1,
            Err(err) => tracing::warn!(id = %widget.id, "widget rebuild failed: {err:#}"),
        }
    }

    if !window_alive(app, "dock") {
        if let Some(stale) = app.get_webview_window("dock") {
            let _ = stale.destroy();
        }
        match crate::dock::ensure_window(app) {
            Ok(_) => rebuilt += 1,
            Err(err) => tracing::warn!("dock rebuild failed: {err:#}"),
        }
    }

    if rebuilt > 0 {
        tracing::warn!("rebuilt {rebuilt} missing window(s)");
        finalize_windows(app);
    }
}