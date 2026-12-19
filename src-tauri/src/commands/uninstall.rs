use crate::models::{AppItem, UninstallResult};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn parse_executable(command: &str) -> (String, String) {
    let command = command.trim().trim_start_matches('"');
    if let Some(stripped) = command.strip_prefix("\"") {
        if let Some(index) = stripped.find('"') {
            let exe = stripped[..index].to_string();
            let args = stripped[index + 1..].trim().to_string();
            return (exe, args);
        }
    }
    if let Some(index) = command.find(".exe ") {
        let exe = command[..index + 4].trim_matches('"').to_string();
        let args = command[index + 5..].trim().to_string();
        (exe, args)
    } else {
        (command.trim_matches('"').to_string(), String::new())
    }
}

fn guid_from_command(command: &str) -> Option<String> {
    let upper = command.to_uppercase();
    let bytes = upper.as_bytes();
    for i in 0..bytes.len().saturating_sub(36) {
        let segment = &upper[i..i + 37];
        let chars: Vec<char> = segment.chars().collect();
        let shape = chars.len() == 37
            && chars[0] == '{'
            && chars[9] == '-'
            && chars[14] == '-'
            && chars[19] == '-'
            && chars[24] == '-'
            && chars[36] == '}';
        if shape {
            return Some(segment.to_string());
        }
    }
    if let Some(start) = upper.find('{') {
        let tail = &upper[start..];
        if let Some(end) = tail.find('}') {
            let guid = format!("{}}}", &tail[..end]);
            if guid.len() == 38 { return Some(guid); }
        }
    }
    None
}

pub fn build_uninstall_command(app: &AppItem) -> Result<(String, String), String> {
    let command = app.quiet_uninstall_string
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .or(app.uninstall_string.as_deref())
        .filter(|s| !s.trim().is_empty())
        .ok_or("未找到卸载命令")?;

    let lower = command.to_lowercase();
    let (mut exe, mut args) = parse_executable(command);

    if app.quiet_uninstall_string.as_deref().filter(|s| !s.trim().is_empty()).is_some() {
        return Ok((exe, args));
    }

    if lower.contains("msiexec") {
        if let Some(guid) = guid_from_command(command) {
            exe = "msiexec.exe".to_string();
            args = format!("/x {} /qn /norestart", guid);
            return Ok((exe, args));
        }
    }

    let lower_args = args.to_lowercase();
    if lower.contains("nsis") || lower_args.is_empty() {
        if !lower_args.contains("/s") && lower.contains(".exe") {
            args.push_str(if args.is_empty() { "/S" } else { " /S" });
        }
    } else if lower_args.is_empty() || lower.contains("inno") {
        if !lower_args.contains("/verysilent") {
            args.push_str(if args.is_empty() { "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART" } else { " /VERYSILENT /SUPPRESSMSGBOXES /NORESTART" });
        }
    }

    Ok((exe, args))
}

#[tauri::command]
pub fn force_uninstall(app: AppItem) -> Result<UninstallResult, String> {
    let mut logs = Vec::new();
    logs.push(format!("开始处理：{}", app.name));

    let process_logs = crate::win::process::terminate_related(
        &app.name,
        app.install_location.as_deref(),
    );
    logs.extend(process_logs);

    let (exe, args) = build_uninstall_command(&app)?;
    logs.push(format!("卸载命令：{} {}", exe, args));

    let mut command = Command::new(&exe);
    if !args.is_empty() {
        for arg in args.split_whitespace() { command.arg(arg); }
    }

    #[tauri::command]
    pub fn uninstall_app(app: AppItem) -> Result<UninstallResult, String> {
        let mut logs = vec![format!("开始普通卸载：{}", app.name)];
        let command = app.uninstall_string
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or("未找到普通卸载命令")?;
        let (exe, args) = parse_executable(command);
        logs.push(format!("卸载命令：{} {}", exe, args));

        let mut process = Command::new(&exe);
        if !args.is_empty() {
            for arg in args.split_whitespace() { process.arg(arg); }
        }
        process.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        let child = process.spawn().map_err(|e| format!("无法启动卸载器：{e}"))?;
        let pid = child.id();
        logs.push(format!("卸载器进程 PID：{pid}"));

        Ok(UninstallResult {
            success: true,
            pid: Some(pid),
            message: "普通卸载器已启动，请在卸载器中确认".to_string(),
            logs,
            residuals: Vec::new(),
        })
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());

    let mut child = command.spawn().map_err(|e| format!("无法启动卸载器：{e}"))?;
    let pid = child.id();
    logs.push(format!("卸载器进程 PID：{pid}"));

    let started = Instant::now();
    loop {
        let _ = crate::win::window::suppress_uninstall_windows();
        if let Ok(Some(status)) = child.try_wait() {
            logs.push(format!("卸载器已退出，状态：{}", status));
            break;
        }
        if started.elapsed() > Duration::from_secs(300) {
            logs.push("卸载已超时，未再强制结束卸载器".to_string());
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }

    let residuals = crate::commands::cleanup::scan_residuals(&app);
    Ok(UninstallResult {
        success: true,
        pid: Some(pid),
        message: "卸载流程已结束，请确认残留并手动清理".to_string(),
        logs,
        residuals,
    })
}
