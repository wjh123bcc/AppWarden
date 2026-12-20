use serde::{Deserialize, Serialize};
use std::fs;
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

pub const DEFAULT_SHORTCUT: &str = "Super+Y";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[serde(default)]
pub struct AppConfig {
    pub global_shortcut: String,
    pub hide_on_blur: bool,
    pub auto_check_updates: bool,
    pub ignored_version: Option<String>,
    pub theme: String,
    pub backdrop_blur: bool,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            global_shortcut: DEFAULT_SHORTCUT.to_string(),
            hide_on_blur: false,
            auto_check_updates: true,
            ignored_version: None,
            theme: "system".to_string(),
            backdrop_blur: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutStatus {
    pub ok: bool,
    pub message: String,
    pub shortcut: String,
    pub hide_on_blur: bool,
}

#[derive(Default)]
pub struct GlobalShortcutState {
    pub config: AppConfig,
    pub startup_error: Option<String>,
}

pub type SharedGlobalShortcutState = Arc<Mutex<GlobalShortcutState>>;

fn config_path(app: &AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|error| error.to_string())?;
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    Ok(dir.join("config.json"))
}

pub fn load_config(app: &AppHandle) -> AppConfig {
    let Ok(path) = config_path(app) else {
        return AppConfig::default();
    };
    let Ok(text) = fs::read_to_string(path) else {
        return AppConfig::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_config(app: &AppHandle, config: &AppConfig) -> Result<(), String> {
    let path = config_path(app)?;
    let text = serde_json::to_string_pretty(config).map_err(|error| error.to_string())?;
    fs::write(path, text).map_err(|error| error.to_string())
}

pub fn toggle_window(app: &AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "未找到主窗口".to_string())?;

    let should_hide = window.is_visible().unwrap_or(false)
        && !window.is_minimized().unwrap_or(false)
        && window.is_focused().unwrap_or(false);

    if should_hide {
        window.hide().map_err(|error| error.to_string())?;
    } else {
        window.show().map_err(|error| error.to_string())?;
        let _ = window.unminimize();
        let _ = window.center();
        window.set_focus().map_err(|error| error.to_string())?;
        let _ = app.emit("appwarden://focus-search", ());
    }
    Ok(())
}

fn shortcut_handler(app: &AppHandle, _shortcut: &tauri_plugin_global_shortcut::Shortcut, event: tauri_plugin_global_shortcut::ShortcutEvent) {
    if event.state == ShortcutState::Pressed {
        let _ = toggle_window(app);
    }
}

pub fn initialize_global_shortcut(app: &AppHandle) -> Result<(), String> {
    let config = load_config(app);
    app.manage(Arc::new(Mutex::new(GlobalShortcutState {
        config: config.clone(),
        startup_error: None,
    })) as SharedGlobalShortcutState);

    let unregister = app.global_shortcut().unregister_all();
    if let Err(error) = unregister {
        let message = format!("注销旧快捷键失败：{error}");
        if let Some(state) = app.try_state::<SharedGlobalShortcutState>() {
            if let Ok(mut state) = state.lock() {
                state.startup_error = Some(message);
            }
        }
        return Ok(());
    }

    match app.global_shortcut().on_shortcut(config.global_shortcut.as_str(), shortcut_handler) {
        Ok(_) => {
            match app.global_shortcut().is_registered(config.global_shortcut.as_str()) {
                Ok(true) => Ok(()),
                Ok(false) => {
                    let message = format!("快捷键 {} 注册后未通过验证", display_shortcut(&config.global_shortcut));
                    if let Some(state) = app.try_state::<SharedGlobalShortcutState>() {
                        if let Ok(mut state) = state.lock() {
                            state.startup_error = Some(message);
                        }
                    }
                    Ok(())
                }
                Err(error) => {
                    let message = format!("快捷键 {} 注册验证失败：{error}", display_shortcut(&config.global_shortcut));
                    if let Some(state) = app.try_state::<SharedGlobalShortcutState>() {
                        if let Ok(mut state) = state.lock() {
                            state.startup_error = Some(message);
                        }
                    }
                    Ok(())
                }
            }
        }
        Err(error) => {
            let message = format!("快捷键 {} 注册失败：{error}", display_shortcut(&config.global_shortcut));
            if let Some(state) = app.try_state::<SharedGlobalShortcutState>() {
                if let Ok(mut state) = state.lock() {
                    state.startup_error = Some(message);
                }
            }
            Ok(())
        }
    }
}

#[tauri::command]
pub fn get_global_shortcut(app: AppHandle) -> Result<ShortcutStatus, String> {
    let state = app
        .try_state::<SharedGlobalShortcutState>()
        .ok_or_else(|| "快捷键状态未初始化".to_string())?;
    let state = state.lock().map_err(|_| "快捷键状态锁定失败".to_string())?;
    let startup_error = state.startup_error.clone();
    Ok(ShortcutStatus {
        ok: startup_error.is_none(),
        message: startup_error
            .unwrap_or_else(|| "快捷键已注册".to_string()),
        shortcut: state.config.global_shortcut.clone(),
        hide_on_blur: state.config.hide_on_blur,
    })
}

#[tauri::command]
pub fn set_global_shortcut(app: AppHandle, shortcut: String) -> Result<ShortcutStatus, String> {
    let shortcut = shortcut.trim().to_string();
    if shortcut.is_empty() {
        return Ok(ShortcutStatus {
            ok: false,
            message: "快捷键不能为空".to_string(),
            shortcut: DEFAULT_SHORTCUT.to_string(),
            hide_on_blur: false,
        });
    }

    let old_config = {
        let state = app
            .try_state::<SharedGlobalShortcutState>()
            .ok_or_else(|| "快捷键状态未初始化".to_string())?;
        state
            .lock()
            .map_err(|_| "快捷键状态锁定失败".to_string())?
            .config
            .clone()
    };

    if old_config.global_shortcut.eq_ignore_ascii_case(&shortcut) {
        let config = AppConfig {
            global_shortcut: shortcut.clone(),
            hide_on_blur: old_config.hide_on_blur,
            auto_check_updates: old_config.auto_check_updates,
            ignored_version: old_config.ignored_version.clone(),
            theme: old_config.theme.clone(),
            backdrop_blur: old_config.backdrop_blur,
        };
        save_config(&app, &config)?;
        let state = app
            .try_state::<SharedGlobalShortcutState>()
            .ok_or_else(|| "快捷键状态未初始化".to_string())?;
        let mut state = state.lock().map_err(|_| "快捷键状态锁定失败".to_string())?;
        state.config = config.clone();
        state.startup_error = None;
        return Ok(ShortcutStatus {
            ok: true,
            message: format!("快捷键已设置为 {}", display_shortcut(&shortcut)),
            shortcut,
            hide_on_blur: config.hide_on_blur,
        });
    }

    if !old_config.global_shortcut.eq_ignore_ascii_case(&shortcut) {
        let _ = app.global_shortcut().unregister(old_config.global_shortcut.as_str());
    }

    match app.global_shortcut().on_shortcut(shortcut.as_str(), shortcut_handler) {
        Ok(_) => {
            let registered = match app.global_shortcut().is_registered(shortcut.as_str()) {
                Ok(true) => true,
                Ok(false) => false,
                Err(_) => false,
            };
            if !registered {
                let _ = app.global_shortcut().unregister(shortcut.as_str());
                let rollback = app
                    .global_shortcut()
                    .on_shortcut(old_config.global_shortcut.as_str(), shortcut_handler);
                let message = if rollback.is_ok() {
                    format!("快捷键 {} 注册后未通过验证；已恢复旧快捷键 {}", display_shortcut(&shortcut), display_shortcut(&old_config.global_shortcut))
                } else {
                    format!("快捷键 {} 注册后未通过验证；旧快捷键恢复失败", display_shortcut(&shortcut))
                };
                let state = app
                    .try_state::<SharedGlobalShortcutState>()
                    .ok_or_else(|| "快捷键状态未初始化".to_string())?;
                let mut state = state.lock().map_err(|_| "快捷键状态锁定失败".to_string())?;
                state.config = old_config.clone();
                state.startup_error = Some(message.clone());
                return Ok(ShortcutStatus {
                    ok: false,
                    message,
                    shortcut: old_config.global_shortcut,
                    hide_on_blur: old_config.hide_on_blur,
                });
            }
            let config = AppConfig {
                global_shortcut: shortcut.clone(),
                hide_on_blur: old_config.hide_on_blur,
                auto_check_updates: old_config.auto_check_updates,
                ignored_version: old_config.ignored_version.clone(),
                theme: old_config.theme.clone(),
                backdrop_blur: old_config.backdrop_blur,
            };
            save_config(&app, &config)?;
            let state = app
                .try_state::<SharedGlobalShortcutState>()
                .ok_or_else(|| "快捷键状态未初始化".to_string())?;
            let mut state = state.lock().map_err(|_| "快捷键状态锁定失败".to_string())?;
            state.config = config.clone();
            state.startup_error = None;
            Ok(ShortcutStatus {
                ok: true,
                message: format!("快捷键已设置为 {}", display_shortcut(&shortcut)),
                shortcut,
                hide_on_blur: config.hide_on_blur,
            })
        }
        Err(error) => {
            let rollback = app
                .global_shortcut()
                .on_shortcut(old_config.global_shortcut.as_str(), shortcut_handler);
            let message = if rollback.is_ok() {
                format!("快捷键 {} 注册失败：{error}；已恢复旧快捷键 {}", display_shortcut(&shortcut), display_shortcut(&old_config.global_shortcut))
            } else {
                format!("快捷键 {} 注册失败：{error}；旧快捷键恢复失败", display_shortcut(&shortcut))
            };
            let state = app
                .try_state::<SharedGlobalShortcutState>()
                .ok_or_else(|| "快捷键状态未初始化".to_string())?;
            let mut state = state.lock().map_err(|_| "快捷键状态锁定失败".to_string())?;
            state.config = old_config.clone();
            state.startup_error = Some(message.clone());
            Ok(ShortcutStatus {
                ok: false,
                message,
                shortcut: old_config.global_shortcut,
                hide_on_blur: old_config.hide_on_blur,
            })
        }
    }
}

#[tauri::command]
pub fn set_hide_on_blur(app: AppHandle, hide_on_blur: bool) -> Result<ShortcutStatus, String> {
    let state = app
        .try_state::<SharedGlobalShortcutState>()
        .ok_or_else(|| "快捷键状态未初始化".to_string())?;
    let mut state = state.lock().map_err(|_| "快捷键状态锁定失败".to_string())?;
    state.config.hide_on_blur = hide_on_blur;
    save_config(&app, &state.config)?;
    Ok(ShortcutStatus {
        ok: true,
        message: if hide_on_blur { "失焦自动隐藏已启用".to_string() } else { "失焦自动隐藏已关闭".to_string() },
        shortcut: state.config.global_shortcut.clone(),
        hide_on_blur,
    })
}

#[tauri::command]
pub fn toggle_window_visibility(app: AppHandle) -> Result<(), String> {
    toggle_window(&app)
}

#[tauri::command]
pub fn hide_window(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window.hide().map_err(|error| error.to_string())?;
    }
    Ok(())
}

#[tauri::command]
pub fn set_update_preferences(
    app: AppHandle,
    auto_check_updates: bool,
    ignored_version: Option<String>,
    theme: Option<String>,
    backdrop_blur: Option<bool>,
) -> Result<AppConfig, String> {
    let mut config = load_config(&app);
    config.auto_check_updates = auto_check_updates;
    config.ignored_version = ignored_version;
    if let Some(theme) = theme {
        config.theme = theme;
    }
    if let Some(backdrop_blur) = backdrop_blur {
        config.backdrop_blur = backdrop_blur;
    }
    save_config(&app, &config)?;
    if let Some(state) = app.try_state::<SharedGlobalShortcutState>() {
        if let Ok(mut state) = state.lock() {
            state.config = config.clone();
        }
    }
    Ok(config)
}

#[tauri::command]
pub fn get_app_preferences(app: AppHandle) -> Result<AppConfig, String> {
    Ok(load_config(&app))
}

pub fn display_shortcut(shortcut: &str) -> String {
    shortcut
        .replace("Super+", "Win+")
        .replace("Control+", "Ctrl+")
        .replace("CommandOrControl+", "Ctrl+")
}
