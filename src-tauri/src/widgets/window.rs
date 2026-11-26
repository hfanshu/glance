//! Widget window factory: creates a transparent, frameless, non-activating
//! window, applies the material, pins it to the desktop and wires persistence.

use anyhow::{anyhow, Result};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};

use crate::app::{self, AppState, Mode};
use crate::config::{WidgetConfig, SHADOW_PAD};
use crate::platform::win::{backdrop, shell};

pub fn spawn(app: &AppHandle, widget: &WidgetConfig) -> Result<WebviewWindow> {
    let label = crate::widgets::label_for(&widget.id);
    if let Some(existing) = app.get_webview_window(&label) {
        return Ok(existing);
    }

    let state = app.state::<AppState>();
    let monitors = state
        .monitors
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    let monitor = crate::platform::win::monitor::find(widget.monitor.as_deref())
        .or_else(|| monitors.iter().find(|m| m.primary).cloned())
        .or_else(|| monitors.first().cloned())
        .ok_or_else(|| anyhow!("no monitor available"))?;

    let (card_w, card_h) = widget.card_dims();
    let scale = monitor.scale;
    let (work_w, work_h) = monitor.work_size_logical();

    // Stored coordinates are logical; keep the whole card inside the work area.
    let card_x = widget.rect.x.clamp(0, (work_w - card_w).max(0));
    let card_y = widget.rect.y.clamp(0, (work_h - card_h).max(0));

    let phys_x = monitor.work_left + ((card_x - SHADOW_PAD) as f64 * scale).round() as i32;
    let phys_y = monitor.work_top + ((card_y - SHADOW_PAD) as f64 * scale).round() as i32;
    let win_w = (card_w + SHADOW_PAD * 2) as f64;
    let win_h = (card_h + SHADOW_PAD * 2) as f64;

    let url = format!("index.html?kind={}&id={}", widget.kind.as_str(), widget.id);
    let window = WebviewWindowBuilder::new(app, &label, WebviewUrl::App(url.into()))
        .title("Glance")
        .inner_size(win_w, win_h)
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

    window.set_position(tauri::PhysicalPosition::new(phys_x, phys_y))?;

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
    if on_top {
        shell::set_topmost(hwnd, true)?;
    } else {
        shell::pin_to_bottom(hwnd)?;
    }

    tracing::info!(
        label = %label,
        card = format!("{card_w}x{card_h}"),
        window = format!("{win_w}x{win_h}"),
        pos = format!("{card_x},{card_y} (phys {phys_x},{phys_y})"),
        monitor = %monitor.fingerprint,
        scale = monitor.scale,
        "widget window created"
    );

    attach_persistence(app, &window, &label);
    Ok(window)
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
