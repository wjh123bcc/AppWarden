use crate::models::AppItem;
use tauri::Manager;
use winreg::enums::*;
use winreg::RegKey;

fn data_file(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("locked_apps.json"))
}

fn load_locked(app: &tauri::AppHandle) -> Vec<AppItem> {
    let Ok(path) = data_file(app) else { return Vec::new(); };
    let Ok(text) = std::fs::read_to_string(path) else { return Vec::new(); };
    serde_json::from_str::<Vec<AppItem>>(&text).unwrap_or_default()
}

fn read_string(key: &RegKey, name: &str) -> Option<String> {
    key.get_value(name).ok().filter(|v: &String| !v.trim().is_empty())
}

fn read_u32(key: &RegKey, name: &str) -> Option<u32> {
    key.get_value::<u32, _>(name).ok()
}

fn parse_exe_path(command: &str) -> Option<String> {
    let trimmed = command.trim().trim_matches('"');
    if let Some(index) = trimmed.to_lowercase().find(".exe") {
        let candidate = trimmed[..index + 4].trim_matches('"').trim();
        if candidate.to_lowercase().ends_with(".exe") {
            return Some(candidate.replace('/', "\\"));
        }
    }
    None
}

fn scan_hive(app: &tauri::AppHandle, root: &RegKey, path: &str) -> Vec<AppItem> {
    let Ok(uninstall) = root.open_subkey(path) else { return Vec::new(); };
    uninstall.enum_keys().filter_map(Result::ok).filter_map(|subkey| {
        let key = uninstall.open_subkey(&subkey).ok()?;
        let name = read_string(&key, "DisplayName")?;
        let id = format!("reg:{}:{}", subkey, name);
        let display_icon = read_string(&key, "DisplayIcon");
        let uninstall_string = read_string(&key, "UninstallString");
        let exe_path = display_icon
            .as_deref()
            .map(|icon| icon.split_once(',').map(|(base, _)| base.trim()).unwrap_or(icon.trim()))
            .filter(|path| path.to_lowercase().ends_with(".exe"))
            .map(|path| path.replace('/', "\\"))
            .or_else(|| uninstall_string.as_deref().and_then(parse_exe_path));
        let icon_source = display_icon.as_deref().or(exe_path.as_deref());
        let icon = icon_source.and_then(|source| crate::win::icon::extract(app, source));
        Some(AppItem {
            id,
            name,
            exe_path,
            icon,
            install_location: read_string(&key, "InstallLocation"),
            uninstall_string,
            quiet_uninstall_string: read_string(&key, "QuietUninstallString"),
            publisher: read_string(&key, "Publisher"),
            size_kb: read_u32(&key, "EstimatedSize"),
            is_locked: false,
            source: "registry".to_string(),
        })
    }).collect()
}

#[tauri::command]
pub fn scan_installed_apps(app: tauri::AppHandle) -> Result<Vec<AppItem>, String> {
    let mut apps = Vec::new();

    for (root, path) in [
        (RegKey::predef(HKEY_LOCAL_MACHINE), r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (RegKey::predef(HKEY_LOCAL_MACHINE), r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (RegKey::predef(HKEY_CURRENT_USER), r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ] {
        apps.extend(scan_hive(&app, &root, path));
    }

    let mut seen = std::collections::HashMap::<String, usize>::new();
    apps.retain(|app| {
        let key = app.name.trim().to_lowercase();
        if seen.contains_key(&key) { false } else { seen.insert(key, 1); true }
    });

    for mut locked in load_locked(&app) {
        locked.is_locked = true;
        locked.source = "manual".to_string();
        let key = locked.name.trim().to_lowercase();
        if let Some(index) = apps.iter().position(|app| app.name.trim().to_lowercase() == key) {
            apps[index].is_locked = true;
        } else {
            seen.insert(key, apps.len());
            apps.insert(0, locked);
        }
    }

    Ok(apps)
}
