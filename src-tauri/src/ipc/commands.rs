//! IPC surface: JS → Rust commands (docs/03 §5.1).

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};

use crate::app::{self, AppState, Mode};
use crate::config::{AppConfig, WidgetConfig, SHADOW_PAD};
use crate::ipc::events;
use crate::platform::win::{self, backdrop::Material, shell};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    pub config: AppConfig,
    pub monitors: Vec<win::MonitorInfo>,
    pub material: win::AppliedMaterial,
    pub theme: win::ThemeInfo,
    pub mode: String,
    pub version: String,
    pub debug_on_top: bool,
    pub config_path: String,
}

/// Everything a widget window needs for its first frame, in one round trip.
#[tauri::command]
pub fn get_bootstrap(state: State<AppState>) -> Bootstrap {
    let config = state.config.snapshot();
    let monitors = state
        .monitors
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let material = state
        .material
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let theme = state.theme.read().unwrap_or_else(|e| e.into_inner()).clone();
    let mode = *state.mode.read().unwrap_or_else(|e| e.into_inner());

    Bootstrap {
        config,
        monitors,
        material,
        theme,
        mode: mode.as_str().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        debug_on_top: app::debug_on_top(&state.config),
        config_path: state.config.path().display().to_string(),
    }
}

/// Patches one widget's mutable fields, applies geometry changes and broadcasts
/// the result.
#[tauri::command]
pub fn update_widget(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    patch: Value,
) -> Result<WidgetConfig, String> {
    let mut resized = false;

    let updated = state.config.mutate(|cfg| {
        let widget = cfg.widgets.iter_mut().find(|w| w.id == id)?;

        if let Some(value) = patch.get("visible").and_then(Value::as_bool) {
            widget.visible = value;
        }
        if let Some(value) = patch.get("opacity").and_then(Value::as_f64) {
            widget.opacity = value.clamp(0.2, 1.0) as f32;
        }
        if let Some(value) = patch.get("locked").and_then(Value::as_bool) {
            widget.locked = value;
        }
        if let Some(value) = patch.get("options") {
            widget.options = value.clone();
        }
        if let Some(size) = patch
            .get("size")
            .and_then(Value::as_str)
            .and_then(crate::config::schema::WidgetSize::parse)
        {
            if widget.size != size {
                let (w, h) = size.card_dims();
                widget.size = size;
                widget.rect.w = w;
                widget.rect.h = h;
                resized = true;
            }
        }

        Some(widget.clone())
    });

    let widget = updated.ok_or_else(|| format!("unknown widget id: {id}"))?;

    if resized {
        if let Some(window) = app.get_webview_window(&crate::widgets::label_for(&widget.id)) {
            if let Err(err) = crate::widgets::window::place_window(&window, &widget) {
                tracing::warn!(id = %widget.id, "resize failed: {err:#}");
            }
            // The sampled wallpaper crop depends on the card rectangle.
            let _ = window.emit(events::WALLPAPER_REFRESH, ());
        }
    }

    let _ = state.config.flush();
    let _ = app.emit(
        events::CONFIG_CHANGED,
        json!({ "id": widget.id, "config": widget }),
    );
    Ok(widget)
}

#[tauri::command]
pub fn set_mode(app: AppHandle, mode: String) -> Result<String, String> {
    let parsed = Mode::parse(&mode).ok_or_else(|| format!("invalid mode: {mode}"))?;
    app::apply_mode(&app, parsed);
    Ok(parsed.as_str().to_string())
}

#[tauri::command]
pub fn set_material(
    app: AppHandle,
    state: State<AppState>,
    material: String,
) -> Result<Value, String> {
    let parsed = Material::parse(&material).ok_or_else(|| format!("invalid material: {material}"))?;
    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;

    let mut applied = None;
    for (label, window) in app.webview_windows() {
        if !label.starts_with("widget-") {
            continue;
        }
        let result = win::backdrop::apply(&window, parsed, dark);
        applied = Some(result);
    }

    let Some(applied) = applied else {
        return Err("no widget window to apply material to".to_string());
    };
    {
        let mut current = state.material.write().unwrap_or_else(|e| e.into_inner());
        *current = applied.clone();
    }
    let _ = app.emit(events::THEME, json!({ "material": applied }));
    Ok(serde_json::to_value(applied).unwrap_or(Value::Null))
}

/// Diagnostic snapshot: everything the M0 acceptance checklist needs to confirm.
#[tauri::command]
pub fn diagnose(app: AppHandle, state: State<AppState>) -> Value {
    let windows: Vec<Value> = app
        .webview_windows()
        .into_iter()
        .filter(|(label, _)| label.starts_with("widget-"))
        .map(|(label, window)| match shell::hwnd_of(&window) {
            Ok(hwnd) => json!({ "label": label, "facts": shell::facts(hwnd) }),
            Err(err) => json!({ "label": label, "error": err.to_string() }),
        })
        .collect();

    let monitors = state
        .monitors
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let material = state
        .material
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let theme = state.theme.read().unwrap_or_else(|e| e.into_inner()).clone();
    let mode = *state.mode.read().unwrap_or_else(|e| e.into_inner());

    json!({
        "version": env!("CARGO_PKG_VERSION"),
        "uptimeMs": state.started.elapsed().as_millis() as u64,
        "configPath": state.config.path().display().to_string(),
        "mode": mode.as_str(),
        "material": material,
        "theme": theme,
        "monitors": monitors,
        "windows": windows,
        "foreground": {
            "title": shell::foreground_title(),
        },
        "notificationState": win::fullscreen::notification_state(),
        "shouldHideForFullscreen": win::fullscreen::should_hide(),
        "debugOnTop": app::debug_on_top(&state.config),
    })
}

#[tauri::command]
pub fn quit(app: AppHandle, state: State<AppState>) {
    tracing::info!("quit requested from UI");
    let _ = state.config.flush();
    app.exit(0);
}

/// Samples the wallpaper behind the calling widget window and returns a PNG data
/// URL for the card's frost layer (docs/04 §3 方案 4).
///
/// Returns `Err` when there is no wallpaper or the image cannot be decoded; the
/// frontend then keeps the plain translucent tint.
#[tauri::command]
pub fn get_wallpaper(
    window: tauri::WebviewWindow,
    state: State<AppState>,
) -> Result<Value, String> {
    let hwnd = shell::hwnd_of(&window).map_err(|err| err.to_string())?;
    let rect = shell::window_rect(hwnd).ok_or_else(|| "window has no rect".to_string())?;

    let monitors = state
        .monitors
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let monitor = monitors
        .iter()
        .find(|m| {
            rect.left >= m.left && rect.left < m.right && rect.top >= m.top && rect.top < m.bottom
        })
        .or_else(|| monitors.iter().find(|m| m.primary))
        .or_else(|| monitors.first())
        .cloned()
        .ok_or_else(|| "no monitor".to_string())?;

    // The window includes the transparent shadow margin; sample only the card.
    let pad = (SHADOW_PAD as f64 * monitor.scale).round() as i32;
    let card = (
        rect.left + pad,
        rect.top + pad,
        rect.right - pad,
        rect.bottom - pad,
    );

    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    let sample = win::wallpaper::sample(card, &monitor, dark).map_err(|err| {
        tracing::debug!("wallpaper sampling unavailable: {err:#}");
        err.to_string()
    })?;

    serde_json::to_value(sample).map_err(|err| err.to_string())
}

// ---------------------------------------------------------------- dock

/// Current dock contents (pinned apps + anything running).
#[tauri::command]
pub fn get_dock(state: State<AppState>) -> crate::dock::DockState {
    let dock = state.config.read(|cfg| cfg.dock.clone());
    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    crate::dock::snapshot(&dock, dark)
}

/// Focus the app's window, or start it when it is not running.
#[tauri::command]
pub fn dock_activate(state: State<AppState>, id: String) -> Result<(), String> {
    let dock = state.config.read(|cfg| cfg.dock.clone());
    crate::dock::activate(&dock, &id).map_err(|err| format!("{err:#}"))
}

/// Ask every window of an app to close.
#[tauri::command]
pub fn dock_close(id: String) -> Result<(), String> {
    crate::dock::close_app(&id).map_err(|err| format!("{err:#}"))
}

/// Pin or unpin an app, persisting the new list immediately.
#[tauri::command]
pub fn dock_pin(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    pinned: bool,
) -> Result<crate::dock::DockState, String> {
    state.config.mutate(|cfg| {
        if pinned {
            if !cfg.dock.pinned.iter().any(|path| path.eq_ignore_ascii_case(&id)) {
                cfg.dock.pinned.push(id.clone());
            }
        } else {
            cfg.dock.pinned.retain(|path| !path.eq_ignore_ascii_case(&id));
        }
    });
    let _ = state.config.flush();

    let dock = state.config.read(|cfg| cfg.dock.clone());
    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    let snapshot = crate::dock::snapshot(&dock, dark);
    let _ = app.emit(events::DOCK_CHANGED, &snapshot);
    Ok(snapshot)
}
/// Grows the dock window while its context menu is open.
#[tauri::command]
pub fn dock_set_menu(app: AppHandle, open: bool) {
    crate::dock::fit_menu(&app, open);
}
/// Pins an application by path. Used by the dock's "+" button and by dragging
/// a file onto the dock.
#[tauri::command]
pub fn dock_add(app: AppHandle, state: State<AppState>, path: String) -> Result<crate::dock::DockState, String> {
    let target = path.trim().to_string();
    if target.is_empty() {
        return Err("empty path".to_string());
    }
    if !std::path::Path::new(&target).exists() {
        return Err(format!("not found: {target}"));
    }

    state.config.mutate(|cfg| {
        if !cfg
            .dock
            .pinned
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&target))
        {
            cfg.dock.pinned.push(target.clone());
        }
    });
    let _ = state.config.flush();

    // The dock grows, so the window has to be resized to match.
    crate::dock::ensure_window(&app).map_err(|err| format!("{err:#}"))?;

    let dock = state.config.read(|cfg| cfg.dock.clone());
    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    Ok(crate::dock::snapshot(&dock, dark))
}
/// Moves an application to `index` in the dock order.
///
/// Dragging something that is not pinned yet pins it at that position: the dock
/// order is the pinned list, so "put it here" and "keep it here" are the same
/// gesture.
#[tauri::command]
pub fn dock_move(
    app: AppHandle,
    state: State<AppState>,
    id: String,
    index: usize,
) -> Result<crate::dock::DockState, String> {
    state.config.mutate(|cfg| {
        let pinned = &mut cfg.dock.pinned;
        match pinned.iter().position(|path| path.eq_ignore_ascii_case(&id)) {
            Some(from) => {
                let moved = pinned.remove(from);
                let to = index.min(pinned.len());
                pinned.insert(to, moved);
            }
            None => {
                let to = index.min(pinned.len());
                pinned.insert(to, id.clone());
            }
        }
    });
    let _ = state.config.flush();

    crate::dock::ensure_window(&app).map_err(|err| format!("{err:#}"))?;

    let dock = state.config.read(|cfg| cfg.dock.clone());
    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    Ok(crate::dock::snapshot(&dock, dark))
}
/// Installed applications (start-menu and desktop shortcuts) for the picker.
///
/// Async so the scan and icon extraction stay off the main thread.
#[tauri::command]
pub async fn list_installed_apps() -> Vec<crate::dock::InstalledApp> {
    crate::dock::installed_apps()
}

/// Icons for one batch of paths; the picker calls this repeatedly.
#[tauri::command]
pub async fn app_icons(paths: Vec<String>) -> Vec<Option<String>> {
    crate::dock::app_icons(&paths)
}

/// Async on purpose: creating a window from the main thread deadlocks, because
/// the builder dispatches the work back to the main thread and then waits.
#[tauri::command]
pub async fn dock_open_picker(app: AppHandle, mode: Option<String>) -> Result<(), String> {
    let mode = mode.unwrap_or_else(|| "add".to_string());
    crate::dock::ensure_picker(&app, &mode).map_err(|err| format!("{err:#}"))
}

/// Which mode the picker window is in (`add` or `launch`).
#[tauri::command]
pub fn get_picker_mode() -> String {
    crate::dock::picker_mode()
}

/// Starts a shortcut or executable without touching the dock configuration.
#[tauri::command]
pub async fn launch_path(path: String) -> Result<(), String> {
    if !std::path::Path::new(&path).exists() {
        return Err(format!("not found: {path}"));
    }
    if crate::platform::win::apps::launch(&path) {
        Ok(())
    } else {
        Err(format!("cannot launch: {path}"))
    }
}

#[tauri::command]
pub fn dock_close_picker(app: AppHandle) {
    crate::dock::close_picker(&app);
}
/// Current coordinates from the Windows location service.
///
/// Async so the blocking WinRT call stays off the UI thread.
#[tauri::command]
pub async fn detect_location() -> Result<(f64, f64), String> {
    crate::platform::win::geo::current_coordinates().map_err(|err| format!("{err:#}"))
}
/// Whether the app is registered to run at login.
#[tauri::command]
pub fn get_autostart(app: AppHandle) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;
    app.autolaunch().is_enabled().map_err(|err| format!("{err}"))
}

/// Turns the login item on or off and stores the choice.
#[tauri::command]
pub fn set_autostart(
    app: AppHandle,
    state: State<AppState>,
    enabled: bool,
) -> Result<bool, String> {
    use tauri_plugin_autostart::ManagerExt;

    let manager = app.autolaunch();
    if enabled {
        manager.enable().map_err(|err| format!("{err}"))?;
    } else {
        manager.disable().map_err(|err| format!("{err}"))?;
    }

    state.config.mutate(|cfg| cfg.general.autostart = enabled);
    let _ = state.config.flush();
    Ok(enabled)
}
/// Narrows the dock's interactive band to the shelf the front end measured, so the
/// empty margins on either side stop swallowing clicks.
#[tauri::command]
pub fn dock_set_hit_area(app: AppHandle, left: i32, top: i32, right: i32, bottom: i32) {
    crate::dock::set_hit_area(&app, left, top, right, bottom);
}
/// Volume, network, battery and IME state for the dock's system corner.
#[tauri::command]
pub fn system_status() -> crate::platform::win::system::SystemStatus {
    crate::platform::win::system::status()
}

#[tauri::command]
pub fn set_volume(level: u8) -> crate::platform::win::system::SystemStatus {
    crate::platform::win::system::set_volume(level);
    crate::platform::win::system::status()
}

#[tauri::command]
pub fn toggle_mute() -> crate::platform::win::system::SystemStatus {
    crate::platform::win::system::toggle_mute();
    crate::platform::win::system::status()
}

#[tauri::command]
pub fn toggle_ime() -> crate::platform::win::system::SystemStatus {
    crate::platform::win::system::toggle_ime();
    crate::platform::win::system::status()
}
/// Opens the area above the icon row while an icon is magnified, so the grown icon
/// is not clipped by the window region.
#[tauri::command]
pub fn dock_set_halo(app: AppHandle, halo: Option<Vec<i32>>) {
    crate::dock::set_halo(&app, halo);
}
/// Opens the Windows notification centre from the dock's bell button.
#[tauri::command]
pub fn open_action_center() -> bool {
    crate::platform::win::system::open_action_center()
}
/// Win+Space: cycles between the installed input methods.
#[tauri::command]
pub fn switch_input_method() -> bool {
    crate::platform::win::system::switch_input_method()
}

/// Opens the network flyout from the dock's network icon.
#[tauri::command]
pub fn open_network_flyout() -> bool {
    crate::platform::win::system::open_network_flyout()
}
/// Opens the dock's own network panel above the icon at `x` (client coordinates).
#[tauri::command]
pub async fn dock_open_network(app: AppHandle, x: i32, from_bar: Option<bool>) -> Result<(), String> {
    let anchor = if from_bar.unwrap_or(false) {
        crate::dock::PanelAnchor::MenuBar
    } else {
        crate::dock::PanelAnchor::Dock
    };
    crate::dock::toggle_network_panel(&app, x, anchor).map_err(|err| format!("{err:#}"))
}

#[tauri::command]
pub fn dock_close_network(app: AppHandle) {
    crate::dock::close_network_panel(&app);
}

/// Wi-Fi networks visible to the adapter right now.
#[tauri::command]
pub fn network_scan() -> crate::platform::win::wifi::NetworkState {
    crate::platform::win::wifi::scan()
}

/// Connects to a saved Wi-Fi profile.
#[tauri::command]
pub fn network_connect(ssid: String) -> Result<(), String> {
    crate::platform::win::wifi::connect(&ssid)
}
/// Foreground window title and process name, for the menu bar.
#[tauri::command]
pub fn menubar_foreground() -> crate::platform::win::system::ForegroundApp {
    crate::platform::win::system::foreground_app()
}

/// Expands or collapses the menu bar's clickable region with its menu.
#[tauri::command]
pub fn menubar_set_open(app: AppHandle, open: bool) -> bool {
    crate::menubar::set_menu_open(&app, open)
}
/// Item count and emptiness for the dock's trash icon.
#[tauri::command]
pub fn trash_info() -> crate::platform::win::recycle::TrashInfo {
    crate::platform::win::recycle::info()
}

#[tauri::command]
pub fn trash_open() -> bool {
    crate::platform::win::recycle::open()
}

#[tauri::command]
pub fn trash_empty() -> bool {
    crate::platform::win::recycle::empty()
}

/// Moves dropped paths to the recycle bin (the shell asks for confirmation).
#[tauri::command]
pub fn trash_delete(paths: Vec<String>) -> Result<usize, String> {
    crate::platform::win::recycle::delete(&paths)
}
/// Shows a path in Explorer with the item selected.
#[tauri::command]
pub fn reveal_path(path: String) -> bool {
    crate::dock::reveal_path(&path)
}

/// Turns the dock's auto-hide behaviour on or off.
#[tauri::command]
pub fn set_dock_auto_hide(
    app: AppHandle,
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<(), String> {
    state.config.mutate(|cfg| cfg.dock.auto_hide = enabled);
    state.config.flush().map_err(|err| format!("{err:#}"))?;
    crate::dock::refresh(&app);
    Ok(())
}

/// Slides the dock out of / back into view.
#[tauri::command]
pub fn dock_set_hidden(app: AppHandle, hidden: bool) -> Result<(), String> {
    crate::dock::set_hidden(&app, hidden).map_err(|err| format!("{err:#}"))
}