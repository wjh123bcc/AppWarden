mod models;
mod win;
mod commands;

use tauri::Manager;
use tauri_plugin_global_shortcut::GlobalShortcutExt;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            commands::global_shortcut::initialize_global_shortcut(app.handle())?;

            if let Some(window) = app.get_webview_window("main") {
                let app_handle = app.handle().clone();
                window.on_window_event(move |event| {
                    if matches!(event, tauri::WindowEvent::Focused(false)) {
                        if let Some(state) = app_handle.try_state::<commands::global_shortcut::SharedGlobalShortcutState>() {
                            let hide_on_blur = state
                                .lock()
                                .map(|state| state.config.hide_on_blur)
                                .unwrap_or(false);
                            if hide_on_blur {
                                let _ = app_handle
                                    .get_webview_window("main")
                                    .and_then(|window| window.hide().ok());
                            }
                        }
                    }
                });
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::scan::scan_installed_apps,
            commands::lock::parse_shortcut,
            commands::lock::lock_app,
            commands::lock::unlock_app,
            commands::lock::open_install_location,
            commands::uninstall::uninstall_app,
            commands::uninstall::force_uninstall,
            commands::uninstall::build_uninstall_plan,
            commands::cleanup::cleanup_residuals,
            commands::global_shortcut::get_global_shortcut,
            commands::global_shortcut::set_global_shortcut,
            commands::global_shortcut::set_hide_on_blur,
            commands::global_shortcut::toggle_window_visibility,
            commands::global_shortcut::hide_window,
            commands::global_shortcut::get_app_preferences,
            commands::global_shortcut::set_update_preferences,
            commands::update::check_for_update,
            commands::update::ignore_update,
            commands::update::open_release_page,
            commands::log::record_uninstall_log,
            commands::log::get_uninstall_logs,
            commands::log::open_uninstall_logs,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if matches!(event, tauri::RunEvent::Exit) {
                let _ = app_handle.global_shortcut().unregister_all();
            }
        });
}
