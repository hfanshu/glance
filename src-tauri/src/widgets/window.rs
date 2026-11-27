//! Widget window factory: creates a transparent, frameless, non-activating
//! window, applies the material, pins it to the desktop and wires persistence.

use anyhow::{anyhow, Result};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::app::{self, AppState, Mode};
use crate::config::schema::{Anchor, Rect};
use crate::config::{WidgetConfig, SHADOW_PAD};
use crate::platform::win::monitor::{self, MonitorInfo};
use crate::platform::win::{backdrop, shell};

/// Distance kept from the work-area edges by the anchor layout.
const LAYOUT_MARGIN: i32 = 24;

/// Position a card would take if it were placed by its anchor today.
///
/// Used when the stored monitor fingerprint is gone: resolution changes and
/// unplugged displays must not leave widgets off-screen (docs/03 §7.3).
pub fn anchored_rect(widget: &WidgetConfig, monitor: &MonitorInfo) -> Rect {
    let (card_w, card_h) = widget.card_dims();
    let (work_w, work_h) = monitor.work_size_logical();
    let margin = LAYOUT_MARGIN;

    let (x, y) = match widget.anchor {
        Anchor::TopLeft => (margin, margin),
        Anchor::TopRight => (work_w - margin - card_w, margin),
        Anchor::BottomLeft => (margin, work_h - margin - card_h),
        Anchor::BottomRight => (work_w - margin - card_w, work_h - margin - card_h),
        Anchor::Center => ((work_w - card_w) / 2, (work_h - card_h) / 2),
    };

    Rect {
        x: x.max(0),
        y: y.max(0),
        w: card_w,
        h: card_h,
    }
}

/// Resolves which monitor a widget belongs to and where its card should sit.
///
/// Returns `persist = true` when the stored coordinates no longer describe a
/// usable position, so the caller can write the corrected rect back.
///
/// Monitor identity is matched in this order:
/// 1. the stored fingerprint (GDI device name + size),
/// 2. the monitor whose work area contains the stored rect - GDI renumbers
///    `\\.\DISPLAYn` whenever a display is plugged or unplugged, so an exact
///    match is not something we can rely on across restarts,
/// 3. the primary monitor.
///
/// Re-anchoring only happens when the rect does not fit the chosen work area.
/// Treating a renamed monitor as "the screen is gone" used to throw away the
/// position the user had dragged the card to.
fn resolve_geometry(widget: &WidgetConfig) -> Result<(MonitorInfo, Rect, bool)> {
    let monitors = monitor::enumerate();
    if monitors.is_empty() {
        return Err(anyhow!("no monitor available"));
    }

    let stored = widget.monitor.as_deref();
    let exact = stored.and_then(|fingerprint| {
        monitors
            .iter()
            .find(|m| m.fingerprint == fingerprint)
            .cloned()
    });

    let containing = monitors.iter().find(|m| {
        let (work_w, work_h) = m.work_size_logical();
        let center_x = widget.rect.x + widget.rect.w / 2;
        let center_y = widget.rect.y + widget.rect.h / 2;
        center_x >= 0 && center_y >= 0 && center_x < work_w && center_y < work_h
    });

    let monitor = exact
        .or_else(|| containing.cloned())
        .unwrap_or_else(|| {
            monitors
                .iter()
                .find(|m| m.primary)
                .cloned()
                .unwrap_or_else(|| monitors[0].clone())
        });

    let (work_w, work_h) = monitor.work_size_logical();
    let mut rect = widget.rect;
    let fits = rect.x >= 0
        && rect.y >= 0
        && rect.x + rect.w <= work_w
        && rect.y + rect.h <= work_h;

    // Rewrite the record when the position had to move, or when only the monitor
    // identity changed (so the config converges on the current name).
    let mut persist = monitor.fingerprint.as_str() != stored.unwrap_or_default();

    if !fits {
        rect = anchored_rect(widget, &monitor);
        persist = true;
        tracing::info!(
            id = %widget.id,
            stored = stored.unwrap_or("<none>"),
            now = %monitor.fingerprint,
            pos = format!("{},{}", rect.x, rect.y),
            "layout re-anchored"
        );
    }

    Ok((monitor, rect, persist))
}

/// Logical card rect -> physical window rect on the given monitor.
fn window_geometry(monitor: &MonitorInfo, rect: Rect) -> ((i32, i32), (i32, i32)) {
    let (card_w, card_h) = (rect.w, rect.h);
    let (work_w, work_h) = monitor.work_size_logical();
    let scale = monitor.scale;

    // Keep the whole card inside the work area.
    let card_x = rect.x.clamp(0, (work_w - card_w).max(0));
    let card_y = rect.y.clamp(0, (work_h - card_h).max(0));

    let phys_x = monitor.work_left + ((card_x - SHADOW_PAD) as f64 * scale).round() as i32;
    let phys_y = monitor.work_top + ((card_y - SHADOW_PAD) as f64 * scale).round() as i32;
    let win_w = ((card_w + SHADOW_PAD * 2) as f64 * scale).round() as i32;
    let win_h = ((card_h + SHADOW_PAD * 2) as f64 * scale).round() as i32;

    ((phys_x, phys_y), (win_w, win_h))
}

pub fn spawn(app: &AppHandle, widget: &WidgetConfig) -> Result<WebviewWindow> {
    let label = crate::widgets::label_for(&widget.id);
    if let Some(existing) = app.get_webview_window(&label) {
        return Ok(existing);
    }

    let state = app.state::<AppState>();
    let (monitor, rect, persist) = resolve_geometry(widget)?;
    let ((phys_x, phys_y), (win_w, win_h)) = window_geometry(&monitor, rect);

    // Persist a corrected layout (moved card or renamed monitor) so the next
    // start is already correct.
    if persist {
        state.config.mutate(|cfg| {
            if let Some(entry) = cfg.widgets.iter_mut().find(|w| w.id == widget.id) {
                entry.rect = rect;
                entry.monitor = Some(monitor.fingerprint.clone());
            }
        });
    }

    let url = format!("index.html?kind={}&id={}", widget.kind.as_str(), widget.id);
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title("Glance")
        .inner_size(win_w as f64 / monitor.scale, win_h as f64 / monitor.scale)
        .decorations(false)
        .transparent(true)
        // The CSS shadow is drawn inside the window, so DWM's own shadow is off.
        .shadow(false)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .skip_taskbar(true)
        .always_on_top(false)
        .focused(false)
        .visible(false)
        .build()?;

    place_window(&window, widget)?;

    let hwnd = shell::hwnd_of(&window)?;
    let on_top = app::debug_on_top(&state.config);

    // Order matters. `apply_blur` rewrites the window composition, `show()` makes
    // tao re-apply its own extended styles (dropping WS_EX_NOACTIVATE), and only
    // then is it safe to assert activation + z-order.
    let requested = app::requested_material(&state.config);
    let dark = state.theme.read().unwrap_or_else(|e| e.into_inner()).dark;
    let applied = backdrop::apply(&window, requested, dark);
    {
        let mut material = state.material.write().unwrap_or_else(|e| e.into_inner());
        *material = applied;
    }

    window.show()?;

    let mode = *state.mode.read().unwrap_or_else(|e| e.into_inner());
    shell::set_no_activate(hwnd, mode == Mode::Lock)?;
    // Starting straight into edit mode (GLANCE_MODE=edit) must also float.
    if on_top || mode == Mode::Edit {
        shell::set_topmost(hwnd, true)?;
    } else {
        shell::pin_to_bottom(hwnd)?;
    }

    tracing::info!(
        label = %label,
        card = format!("{}x{}", rect.w, rect.h),
        window = format!("{win_w}x{win_h}"),
        pos = format!("{},{} (phys {phys_x},{phys_y})", rect.x, rect.y),
        monitor = %monitor.fingerprint,
        scale = monitor.scale,
        "widget window created"
    );

    attach_persistence(app, &window, &label);
    Ok(window)
}

/// Applies a widget's stored geometry to an existing window (used on resize).
pub fn place_window(window: &WebviewWindow, widget: &WidgetConfig) -> Result<()> {
    let (monitor, rect, _) = resolve_geometry(widget)?;
    let ((phys_x, phys_y), (win_w, win_h)) = window_geometry(&monitor, rect);

    window.set_size(tauri::LogicalSize::new(
        win_w as f64 / monitor.scale,
        win_h as f64 / monitor.scale,
    ))?;
    window.set_position(tauri::PhysicalPosition::new(phys_x, phys_y))?;
    Ok(())
}

fn attach_persistence(app: &AppHandle, window: &WebviewWindow, label: &str) {
    let handle = app.clone();
    let label = label.to_string();
    window.on_window_event(move |event| {
        if let WindowEvent::Moved(position) = event {
            app::on_window_moved(&handle, &label, position.x, position.y);
        }
    });
}
