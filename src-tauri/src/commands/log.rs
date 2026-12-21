use serde::Serialize;
use std::fs;
use tauri::Manager;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallLogRecord {
    pub file_name: String,
    pub app_name: String,
    pub success: bool,
    pub created_at: String,
    pub lines: Vec<String>,
}

fn log_dir(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?
        .join("logs");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn safe_name(value: &str) -> String {
    value
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' { ch } else { '_' })
        .take(48)
        .collect()
}

pub fn append_uninstall_log(
    app: &tauri::AppHandle,
    app_name: &str,
    success: bool,
    lines: &[String],
) -> Result<std::path::PathBuf, String> {
    let dir = log_dir(app)?;
    let timestamp = chrono::Utc::now().format("%Y%m%d-%H%M%S-%3f").to_string();
    let file_name = format!(
        "uninstall-{}-{}-{}.log",
        timestamp,
        if success { "success" } else { "failure" },
        safe_name(app_name)
    );
    let path = dir.join(&file_name);
    let mut content = format!(
        "AppWarden uninstall log\nApp: {}\nResult: {}\nTime: {}\n\n",
        app_name,
        if success { "SUCCESS" } else { "FAILURE" },
        chrono::Utc::now().to_rfc3339()
    );
    for line in lines {
        content.push_str("[");
        content.push_str(&chrono::Utc::now().format("%H:%M:%S").to_string());
        content.push_str("] ");
        content.push_str(line);
        content.push('\n');
    }
    fs::write(&path, content).map_err(|e| e.to_string())?;
    Ok(path)
}

#[tauri::command]
pub fn record_uninstall_log(
    app: tauri::AppHandle,
    app_name: String,
    success: bool,
    lines: Vec<String>,
) -> Result<String, String> {
    append_uninstall_log(&app, &app_name, success, &lines)?;
    Ok("日志已保存".to_string())
}

#[tauri::command]
pub fn get_uninstall_logs(app: tauri::AppHandle) -> Result<Vec<UninstallLogRecord>, String> {
    let dir = log_dir(&app)?;
    let mut files: Vec<_> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().and_then(|v| v.to_str()) == Some("log"))
        .collect();
    files.sort_by_key(|entry| std::cmp::Reverse(entry.file_name()));

    let mut records = Vec::new();
    for entry in files.into_iter().take(30) {
        let path = entry.path();
        let file_name = entry.file_name().to_string_lossy().to_string();
        let text = fs::read_to_string(&path).unwrap_or_default();
        let app_name = text.lines()
            .find_map(|line| line.strip_prefix("App: "))
            .unwrap_or("未知应用")
            .to_string();
        let success = text.lines()
            .find_map(|line| line.strip_prefix("Result: "))
            .map(|value| value == "SUCCESS")
            .unwrap_or(false);
        let created_at = text.lines()
            .find_map(|line| line.strip_prefix("Time: "))
            .unwrap_or("")
            .to_string();
        let lines = text.lines()
            .skip_while(|line| !line.starts_with('['))
            .map(str::to_string)
            .collect();
        records.push(UninstallLogRecord {
            file_name,
            app_name,
            success,
            created_at,
            lines,
        });
    }
    Ok(records)
}

#[tauri::command]
pub fn open_uninstall_logs(app: tauri::AppHandle) -> Result<(), String> {
    let dir = log_dir(&app)?;
    std::process::Command::new("explorer.exe")
        .arg(dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
