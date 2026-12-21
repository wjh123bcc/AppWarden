use crate::models::{AppItem, UninstallResult};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};
use std::path::PathBuf;
use winreg::enums::*;
use winreg::RegKey;

fn parse_executable(command: &str) -> (String, String) {
    let command = command.trim();
    if let Some(stripped) = command.strip_prefix('"') {
        if let Some(index) = stripped.find('"') {
            let exe = stripped[..index].trim().replace('/', "\\");
            let args = stripped[index + 1..].trim().to_string();
            return (exe, args);
        }
    }

    let lower = command.to_lowercase();
    for extension in [".exe", ".com", ".bat", ".cmd"] {
        if let Some(index) = lower.find(extension) {
            let end = index + extension.len();
            let exe = command[..end].trim_matches('"').trim().replace('/', "\\");
            let args = command[end..].trim().to_string();
            return (exe, args);
        }
    }

    let mut parts = command.split_whitespace();
    let exe = parts.next().unwrap_or(command).trim_matches('"').replace('/', "\\");
    let args = command[exe.len()..].trim().to_string();
    (exe, args)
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
    let command = resolve_uninstall_command(app)
        .ok_or("未找到卸载命令。请确认该应用确由注册表记录，或将安装目录中的卸载程序拖入后重试。")?;
    let lower = command.to_lowercase();
    let (mut exe, mut args) = parse_executable(&command);

    if exe.is_empty() {
        return Err("卸载程序路径为空".to_string());
    }

    if let Some(guid) = guid_from_command(&command) {
        if lower.contains("msiexec") {
            exe = "msiexec.exe".to_string();
            args = format!("/x {} /qn /norestart", guid);
            return Ok((exe, args));
        }
    }

    let lower_args = args.to_lowercase();
    let has_explicit_silent_flag = lower_args.contains("/s")
        || lower_args.contains("/verysilent")
        || lower_args.contains("/silent")
        || lower_args.contains("/qn");

    if app.quiet_uninstall_string
        .as_deref()
        .filter(|value| !value.trim().is_empty())
        .is_some()
        && has_explicit_silent_flag
    {
        return Ok((exe, args));
    }

    if lower.contains("inno") || lower.contains("innosetup") || lower.ends_with("\\unins000.exe") {
        if !lower_args.contains("/verysilent") {
            args.push_str(if args.is_empty() {
                "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
            } else {
                " /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"
            });
        }
    } else if lower.contains("nsis") || lower.ends_with("\\uninst.exe") || lower.ends_with("\\uninstall.exe") {
        if !lower_args.contains("/s") {
            args.push_str(if args.is_empty() { "/S" } else { " /S" });
        }
    } else if lower.contains("msiexec") {
        if !lower_args.contains("/qn") {
            args.push_str(if args.is_empty() {
                "/qn /norestart"
            } else {
                " /qn /norestart"
            });
        }
    } else if !has_explicit_silent_flag {
        // 大多数国产安装器会接受 /S、/silent 或静默卸载参数；空参数交给程序可能弹窗。
        if lower_args.is_empty() {
            args.push_str("/S");
        }
    }

    Ok((exe, args))
}

#[tauri::command]
pub fn build_uninstall_plan(
    app: AppItem,
    custom_command: Option<String>,
    try_candidates: Option<bool>,
) -> Result<crate::models::UninstallPlan, String> {
    let try_candidates = try_candidates.unwrap_or(true);
    let (command, source) = if let Some(custom) = custom_command
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        (custom.to_string(), "自定义命令")
    } else if let Some(command) = resolve_uninstall_command(&app) {
        let source = if app
            .quiet_uninstall_string
            .as_deref()
            .filter(|value| command_is_available(value))
            .is_some()
        {
            "静默卸载项"
        } else if app
            .uninstall_string
            .as_deref()
            .filter(|value| command_is_available(value))
            .is_some()
        {
            "注册表卸载项"
        } else {
            "安装目录卸载程序"
        };
        (command, source)
    } else {
        return Err("未找到可用卸载器：注册表命令已失效，安装目录中也没有可识别的卸载程序。可在高级选项中填写自定义卸载命令。".to_string());
    };

    let (mut program, args) = parse_executable(&command);
    let lower = command.to_lowercase();
    let kind = if lower.contains("msiexec") {
        "MSI"
    } else if lower.contains("nsis") || lower.ends_with("\\uninst.exe") {
        "NSIS"
    } else if lower.contains("inno") || lower.ends_with("\\unins000.exe") {
        "Inno Setup"
    } else {
        "自研卸载器"
    };

    let candidates = if try_candidates {
        match kind {
            "MSI" => {
                let guid = guid_from_command(&command);
                if let Some(guid) = guid {
                    vec![format!("{} /x {} /qn /norestart", program, guid)]
                } else {
                    vec![format!("{} /qn /norestart", program)]
                }
            }
            "NSIS" => vec![
                format!("{program} /S"),
                format!("{program} /silent"),
                format!("{program} --silent"),
                format!("{program}"),
            ],
            "Inno Setup" => vec![
                format!("{program} /VERYSILENT /SUPPRESSMSGBOXES /NORESTART"),
                format!("{program} /S"),
                format!("{program}"),
            ],
            _ => vec![
                format!("{program} /S"),
                format!("{program} /s"),
                format!("{program} /silent"),
                format!("{program} /quiet"),
                format!("{program} --silent"),
                format!("{program} --quiet"),
                format!("{program} /uninstall /S"),
                format!("{program} /uninstall /silent"),
                format!("{program}"),
            ],
        }
    } else {
        vec![format!(
            "{}{}",
            program,
            if args.is_empty() { String::new() } else { format!(" {args}") }
        )]
    };

    if kind == "MSI" {
        program = "msiexec.exe".to_string();
    }

    Ok(crate::models::UninstallPlan {
        program,
        args,
        kind: kind.to_string(),
        source: source.to_string(),
        requires_admin: true,
        candidates,
    })
}

fn resolve_uninstall_command(app: &AppItem) -> Option<String> {
    if let Some(command) = app.quiet_uninstall_string
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        && command_is_available(command)
    {
        return Some(command.to_string());
    }
    if let Some(command) = app.uninstall_string
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        && command_is_available(command)
    {
        return Some(command.to_string());
    }

    let registry_command = find_registry_uninstall_command(app);
    if registry_command.is_some() {
        return registry_command;
    }

    find_uninstaller_in_install_location(app.install_location.as_deref())
}

fn command_is_available(command: &str) -> bool {
    let lower = command.trim().to_lowercase();
    if lower.starts_with("msiexec") {
        return true;
    }
    let (program, _) = parse_executable(command);
    if program.is_empty() {
        return false;
    }
    if std::path::Path::new(&program).is_file() {
        return true;
    }
    std::process::Command::new("where.exe")
        .arg(&program)
        .output()
        .map(|output| output.status.success())
        .unwrap_or(false)
}

fn find_registry_uninstall_command(app: &AppItem) -> Option<String> {
    let roots = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];

    let name_hint = app.name.trim().to_lowercase();
    let location_hint = app.install_location.as_deref().unwrap_or("").replace('/', "\\").to_lowercase();
    let exe_hint = app.exe_path.as_deref().unwrap_or("").replace('/', "\\").to_lowercase();

    for (hive, path) in roots {
        let root = RegKey::predef(hive);
        let Ok(uninstall) = root.open_subkey(path) else { continue };
        for subkey in uninstall.enum_keys().filter_map(Result::ok) {
            let Ok(key) = uninstall.open_subkey(&subkey) else { continue };
            let display_name: String = key.get_value("DisplayName").unwrap_or_default();
            let install_location: String = key.get_value("InstallLocation").unwrap_or_default();
            let display_icon: String = key.get_value("DisplayIcon").unwrap_or_default();

            let name_match = !name_hint.is_empty()
                && (display_name.to_lowercase().contains(&name_hint)
                    || name_hint.contains(&display_name.to_lowercase()));
            let location_match = !location_hint.is_empty()
                && !install_location.is_empty()
                && (install_location.replace('/', "\\").to_lowercase().contains(&location_hint)
                    || location_hint.contains(&install_location.replace('/', "\\").to_lowercase()));
            let icon_match = !exe_hint.is_empty()
                && display_icon.to_lowercase().contains(
                    &exe_hint.rsplit(['\\', '/']).next().unwrap_or("")
                        .to_lowercase()
                );

            if name_match || location_match || icon_match {
                let quiet: String = key.get_value("QuietUninstallString").unwrap_or_default();
                if !quiet.trim().is_empty() && command_is_available(&quiet) {
                    return Some(quiet);
                }
                let command: String = key.get_value("UninstallString").unwrap_or_default();
                if !command.trim().is_empty() && command_is_available(&command) {
                    return Some(command);
                }
            }
        }
    }
    None
}

fn find_uninstaller_in_install_location(location: Option<&str>) -> Option<String> {
    let location = location?;
    let dir = PathBuf::from(location);
    if !dir.is_dir() {
        return None;
    }

    let preferred_names = [
        "unins000.exe",
        "uninstall.exe",
        "uninst.exe",
        "unwise.exe",
        "unwise32.exe",
        "uninstaller.exe",
    ];

    for name in preferred_names {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().replace('/', "\\"));
        }
    }
    for entry in std::fs::read_dir(&dir).ok()?.filter_map(Result::ok) {
        let path = entry.path();
        let file_name = path.file_name()?.to_string_lossy().to_lowercase();
        if path.is_file()
            && file_name.ends_with(".exe")
            && (file_name.contains("uninstall")
                || file_name.contains("uninst")
                || file_name.contains("unwise"))
        {
            return Some(path.to_string_lossy().replace('/', "\\"));
        }
    }
    None
}

fn split_command_args(args: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut chars = args.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '"' => quoted = !quoted,
            ' ' | '\t' if !quoted => {
                if !current.is_empty() {
                    result.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(ch),
        }
    }
    if !current.is_empty() {
        result.push(current);
    }
    result
}

#[tauri::command]
pub fn uninstall_app(
    handle: tauri::AppHandle,
    app: AppItem,
    custom_command: Option<String>,
) -> Result<UninstallResult, String> {
    let mut logs = vec![format!("开始普通卸载：{}", app.name)];
    let plan = match build_uninstall_plan(app.clone(), custom_command, Some(false)) {
        Ok(plan) => plan,
        Err(error) => {
            logs.push(format!("失败：{error}"));
            let _ = crate::commands::log::append_uninstall_log(&handle, &app.name, false, &logs);
            return Err(error);
        }
    };
    let (exe, args) = (plan.program.clone(), plan.args.clone());
    logs.push(format!("卸载命令：{} {}", exe, args));

    let mut process = Command::new(&exe);
    for arg in split_command_args(&args) { process.arg(arg); }
    process.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let child = process.spawn().map_err(|e| {
        logs.push(format!("无法启动卸载器：{e}"));
        let _ = crate::commands::log::append_uninstall_log(&handle, &app.name, false, &logs);
        format!("无法启动卸载器：{e}")
    })?;
    let pid = child.id();
    logs.push(format!("卸载器进程 PID：{pid}"));

    let result = UninstallResult {
        success: true,
        pid: Some(pid),
        message: "普通卸载器已启动，请在卸载器中确认".to_string(),
        logs,
        residuals: Vec::new(),
        plan: Some(plan),
    };
    let _ = crate::commands::log::append_uninstall_log(
        &handle,
        &app.name,
        true,
        &result.logs,
    );
    Ok(result)
}

#[tauri::command]
pub fn force_uninstall(
    handle: tauri::AppHandle,
    app: AppItem,
    custom_command: Option<String>,
    try_candidates: Option<bool>,
) -> Result<UninstallResult, String> {
    let mut logs = Vec::new();
    logs.push(format!("开始处理：{}", app.name));

    let process_logs = crate::win::process::terminate_related(
        &app.name,
        app.install_location.as_deref(),
    );
    logs.extend(process_logs);
    logs.extend(crate::win::service::stop_related_services(
        &app.name,
        app.install_location.as_deref(),
    ));
    logs.extend(crate::win::task::disable_related_tasks(
        &app.name,
        app.install_location.as_deref(),
    ));

    let plan = match build_uninstall_plan(app.clone(), custom_command, try_candidates) {
        Ok(plan) => plan,
        Err(error) => {
            logs.push(format!("失败：{error}"));
            let _ = crate::commands::log::append_uninstall_log(&handle, &app.name, false, &logs);
            return Err(error);
        }
    };
    let candidates = plan.candidates.clone();
    let mut pid = None;
    let mut timed_out = false;
    let mut residuals = Vec::new();
    let mut started_any = false;

    for (index, candidate) in candidates.iter().enumerate() {
        let (exe, args) = parse_executable(candidate);
        logs.push(format!(
            "尝试卸载参数 {}/{}：{} {}",
            index + 1,
            candidates.len(),
            exe,
            args
        ));
        if exe.is_empty() || (!PathBuf::from(&exe).is_file() && exe.to_lowercase() != "msiexec.exe") {
            logs.push(format!("卸载程序不存在或不可执行：{exe}"));
            continue;
        }

        let mut command = Command::new(&exe);
        for arg in split_command_args(&args) { command.arg(arg); }
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(error) => {
                logs.push(format!("启动卸载器失败：{error}"));
                continue;
            }
        };
        started_any = true;
        pid = Some(child.id());
        logs.push(format!("卸载器进程 PID：{}", child.id()));

        let started = Instant::now();
        loop {
            logs.extend(crate::win::window::suppress_uninstall_windows(
                child.id(),
                app.install_location.as_deref(),
            ));
            if let Ok(Some(status)) = child.try_wait() {
                logs.push(format!("卸载器已退出，状态：{}", status));
                break;
            }
            if started.elapsed() > Duration::from_secs(300) {
                logs.push("卸载已超时，已停止自动点击弹窗；请手动完成或重试".to_string());
                timed_out = true;
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }

        thread::sleep(Duration::from_secs(3));
        residuals = crate::commands::cleanup::scan_residuals(&app);
        if residuals.is_empty() && !timed_out {
            logs.push("卸载完成且未发现目录、卸载项残留".to_string());
            break;
        }
        if timed_out {
            break;
        }
    }

    if residuals.is_empty() {
        residuals = crate::commands::cleanup::scan_residuals(&app);
    }
    let success = started_any
        && !timed_out
        && residuals.is_empty();
    let message = if success {
        "卸载完成，未发现残留".to_string()
    } else if timed_out {
        "卸载超时，请查看日志并手动完成或重试".to_string()
    } else if residuals.is_empty() {
        "未能启动卸载器，请查看日志并选择手动卸载".to_string()
    } else {
        format!("卸载后仍有 {} 项残留，请确认清理", residuals.len())
    };
    if !success {
        logs.push(format!("卸载失败判定：{}", message));
    } else {
        logs.push("卸载成功判定：未发现目录、卸载项或服务计划任务残留".to_string());
    }
    let result = UninstallResult {
        success,
        pid,
        message,
        logs,
        residuals,
        plan: Some(plan),
    };
    let _ = crate::commands::log::append_uninstall_log(
        &handle,
        &app.name,
        success,
        &result.logs,
    );
    Ok(result)
}
