//! Glance — Windows desktop widgets.
//!
//! Assembly only: plugins, managed state, command handler, setup hook.
//! All real work lives in `app`, `config`, `platform`, `services`, `widgets` and `ipc`.

mod app;
mod config;
mod dock;
mod menubar;
mod ipc;
mod logging;
mod platform;
mod services;
mod widgets;

pub use app::Mode;

pub fn run() {
    logging::init();
    tracing::info!("Glance starting (version {})", env!("CARGO_PKG_VERSION"));

    let mut builder = tauri::Builder::default();

    #[cfg(desktop)]
    {
        builder = builder
            // A second launch should surface the widgets instead of starting a duplicate shell.
            .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
                tracing::info!("second instance detected; re-showing widgets");
                app::show_all(app);
            }))
            .plugin(
                tauri_plugin_global_shortcut::Builder::new()
                    .with_handler(|app, _shortcut, event| {
                        if event.state() == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                            app::toggle_mode(app);
                        }
                    })
                    .build(),
            )
            .plugin(tauri_plugin_dialog::init())
            .plugin(tauri_plugin_autostart::init(
                tauri_plugin_autostart::MacosLauncher::LaunchAgent,
                None,
            ));
    }

    builder
        .setup(|app| {
            if let Err(err) = app::setup(app.handle()) {
                tracing::error!("startup failed: {err:#}");
                return Err(Box::<dyn std::error::Error>::from(err.to_string()));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ipc::commands::get_bootstrap,
            ipc::commands::update_widget,
            ipc::commands::set_mode,
            ipc::commands::set_material,
            ipc::commands::diagnose,
            ipc::commands::get_wallpaper,
            ipc::commands::get_dock,
            ipc::commands::dock_activate,
            ipc::commands::dock_close,
            ipc::commands::dock_pin,
            ipc::commands::dock_set_menu,
            ipc::commands::dock_add,
            ipc::commands::dock_move,
            ipc::commands::list_installed_apps,
            ipc::commands::app_icons,
            ipc::commands::dock_open_picker,
            ipc::commands::dock_close_picker,
            ipc::commands::get_picker_mode,
            ipc::commands::launch_path,
            ipc::commands::dock_set_hit_area,
            ipc::commands::dock_set_halo,
            ipc::commands::system_status,
            ipc::commands::set_volume,
            ipc::commands::toggle_mute,
            ipc::commands::toggle_ime,
            ipc::commands::open_action_center,
            ipc::commands::switch_input_method,
            ipc::commands::open_network_flyout,
            ipc::commands::dock_open_network,
            ipc::commands::dock_close_network,
            ipc::commands::network_scan,
            ipc::commands::network_connect,
            ipc::commands::menubar_foreground,
            ipc::commands::menubar_set_open,
            ipc::commands::trash_info,
            ipc::commands::trash_open,
            ipc::commands::trash_empty,
            ipc::commands::trash_delete,
            ipc::commands::reveal_path,
            ipc::commands::set_dock_auto_hide,
            ipc::commands::dock_set_hidden,
            ipc::commands::detect_location,
            ipc::commands::get_autostart,
            ipc::commands::set_autostart,
            ipc::commands::quit,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|_app, event| {
            // Closing the last widget window must not terminate the shell: the tray keeps it alive.
            if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
                if code.is_none() {
                    api.prevent_exit();
                }
            }
        });
}
