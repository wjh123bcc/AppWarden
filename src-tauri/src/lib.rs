mod models;
mod win;
mod commands;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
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
            commands::cleanup::cleanup_residuals,
        ])
        .run(tauri::generate_context!())
        .expect("error while building tauri application");
}
