use crate::models::{AppItem, ResidualItem};
use std::path::Path;
use walkdir::WalkDir;

fn add_existing(items: &mut Vec<ResidualItem>, kind: &str, path: &Path, description: &str) {
    if path.exists() {
        items.push(ResidualItem {
            kind: kind.to_string(),
            path: path.to_string_lossy().replace('/', "\\"),
            description: description.to_string(),
            selected: false,
        });
    }
}

pub fn scan_residuals(app: &AppItem) -> Vec<ResidualItem> {
    let mut items = Vec::new();

    if let Some(location) = app.install_location.as_deref() {
        add_existing(&mut items, "directory", Path::new(location), "应用安装目录");
    }

    let hint = app.name.to_lowercase();
    let mut roots = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        roots.push(std::path::PathBuf::from(local));
    }
    if let Some(appdata) = std::env::var_os("APPDATA") {
        roots.push(std::path::PathBuf::from(appdata));
    }
    if let Some(programdata) = std::env::var_os("PROGRAMDATA") {
        roots.push(std::path::PathBuf::from(programdata));
    }
    if let Some(userprofile) = std::env::var_os("USERPROFILE") {
        let base = std::path::PathBuf::from(userprofile);
        roots.push(base.join("Desktop"));
        roots.push(base.join("AppData\\Roaming\\Microsoft\\Windows\\Start Menu"));
        roots.push(base.join("AppData\\Roaming\\Microsoft\\Windows\\Start Menu\\Programs"));
    }

    for root in roots {
        if !root.exists() { continue; }
        for entry in WalkDir::new(root).max_depth(3).into_iter().filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.contains(&hint) && hint.len() >= 3 {
                let kind = if entry.file_type().is_dir() { "directory" } else { "file" };
                add_existing(&mut items, kind, entry.path(), "应用残留");
            }
        }
    }

    for (path, name) in crate::win::registry::find_uninstall_residuals(&app.name) {
        items.push(ResidualItem {
            kind: "registry".to_string(),
            path,
            description: format!("卸载项残留：{name}"),
            selected: false,
        });
    }
    items.extend(crate::win::service::find_residual_services(
        &app.name,
        app.install_location.as_deref(),
    ));
    items.extend(crate::win::task::find_residual_tasks(
        &app.name,
        app.install_location.as_deref(),
    ));
    items
}

fn is_protected_path(path: &Path) -> bool {
    let value = path.to_string_lossy().replace('/', "\\").to_lowercase();
    [
        r"C:\windows", r"C:\program files", r"C:\program files (x86)",
        r"C:\users\default", r"C:\users\public",
    ].iter().any(|root| value == *root || value.starts_with(&format!("{root}\\")))
}

#[tauri::command]
pub fn cleanup_residuals(items: Vec<ResidualItem>) -> Result<Vec<String>, String> {
    let mut logs = Vec::new();
    for item in items.into_iter().filter(|item| item.selected) {
        match item.kind.as_str() {
            "directory" => {
                let path = std::path::PathBuf::from(item.path);
                if is_protected_path(&path) {
                    logs.push(format!("已拒绝受保护路径：{}", path.display()));
                    continue;
                }
                match std::fs::remove_dir_all(&path) {
                    Ok(_) => logs.push(format!("已删除目录：{}", path.display())),
                    Err(e) => logs.push(format!("删除失败：{} ({e})", path.display())),
                }
            }
            "file" => {
                let path = std::path::PathBuf::from(item.path);
                if is_protected_path(&path) {
                    logs.push(format!("已拒绝受保护路径：{}", path.display()));
                    continue;
                }
                match std::fs::remove_file(&path) {
                    Ok(_) => logs.push(format!("已删除文件：{}", path.display())),
                    Err(e) => logs.push(format!("删除失败：{} ({e})", path.display())),
                }
            }
            "registry" => logs.push(format!("注册表项需由 Windows 注册表清理流程确认：{}", item.path)),
            "service" => {
                match std::process::Command::new("sc.exe")
                    .args(["delete", &item.path])
                    .output()
                {
                    Ok(output) if output.status.success() => {
                        logs.push(format!("已删除残留服务：{}", item.path));
                    }
                    Ok(output) => logs.push(format!(
                        "删除残留服务 {} 失败：{}",
                        item.path,
                        String::from_utf8_lossy(&output.stdout).trim()
                    )),
                    Err(error) => logs.push(format!("删除残留服务 {} 失败：{error}", item.path)),
                }
            }
            "task" => {
                match std::process::Command::new("schtasks.exe")
                    .args(["/delete", "/tn", &item.path, "/f"])
                    .output()
                {
                    Ok(output) if output.status.success() => {
                        logs.push(format!("已删除残留计划任务：{}", item.path));
                    }
                    Ok(output) => logs.push(format!(
                        "删除残留计划任务 {} 失败：{}",
                        item.path,
                        String::from_utf8_lossy(&output.stdout).trim()
                    )),
                    Err(error) => logs.push(format!("删除残留计划任务 {} 失败：{error}", item.path)),
                }
            }
            _ => {}
        }
    }
    Ok(logs)
}
