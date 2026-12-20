use crate::models::{AppItem, ParsedShortcut};
use std::path::Path;
use tauri::Manager;

fn data_file(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("locked_apps.json"))
}

fn load(app: &tauri::AppHandle) -> Vec<AppItem> {
    let Ok(path) = data_file(app) else { return Vec::new(); };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new(); };
    serde_json::from_str(&text).unwrap_or_default()
}

fn save(app: &tauri::AppHandle, items: &[AppItem]) -> Result<(), String> {
    let path = data_file(app)?;
    let text = serde_json::to_string_pretty(items).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn parse_shortcut(app: tauri::AppHandle, path: String) -> Result<ParsedShortcut, String> {
    crate::win::lnk::parse(&app, &path)
}

#[tauri::command]
pub fn lock_app(app: tauri::AppHandle, parsed: ParsedShortcut) -> Result<AppItem, String> {
    let mut items = load(&app);
    let id = format!("manual:{}", uuid::Uuid::new_v4());
    let item = AppItem {
        id,
        name: parsed.name,
        exe_path: Some(parsed.exe_path),
        icon: parsed.icon_base64.or_else(|| parsed.icon_location.as_deref()
            .and_then(|source| crate::win::icon::extract(&app, source))),
        install_location: parsed.working_directory,
        uninstall_string: None,
        quiet_uninstall_string: None,
        publisher: None,
        size_kb: None,
        is_locked: true,
        source: "manual".to_string(),
    };
    items.retain(|existing| {
        existing.name.to_lowercase() != item.name.to_lowercase()
    });
    items.push(item.clone());
    save(&app, &items)?;
    Ok(item)
}

#[tauri::command]
pub fn unlock_app(app: tauri::AppHandle, app_id: String) -> Result<(), String> {
    let mut items = load(&app);
    items.retain(|item| item.id != app_id);
    save(&app, &items)
}

#[tauri::command]
pub fn open_install_location(path: String) -> Result<(), String> {
    let target = Path::new(&path);
    if !target.exists() {
        return Err("安装目录不存在".to_string());
    }
    std::process::Command::new("explorer.exe")
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
