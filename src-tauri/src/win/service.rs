use std::process::Command;

const PROTECTED_SERVICES: [&str; 18] = [
    "dcomlaunch", "rpcss", "plugplay", "eventlog", "winmgmt",
    "samss", "lanmanserver", "lanmanworkstation", "bfe", "mpssvc",
    "dnscache", "wuauserv", "cryptsvc", "bits", "schedule",
    "sppsvc", "trustedinstaller", "termservice",
];

pub fn stop_related_services(app_name: &str, install_location: Option<&str>) -> Vec<String> {
    let mut logs = Vec::new();
    let keyword = app_name.trim().to_lowercase();
    let location = install_location
        .unwrap_or("")
        .replace('/', "\\")
        .to_lowercase();

    let query = Command::new("sc.exe")
        .args(["query", "type=", "service", "state=", "all"])
        .output();
    let Ok(output) = query else {
        logs.push("无法枚举 Windows 服务：sc.exe 启动失败".to_string());
        return logs;
    };
    let text = String::from_utf8_lossy(&output.stdout);

    for line in text.lines() {
        let Some(name) = line.strip_prefix("SERVICE_NAME:") else {
            continue;
        };
        let name = name.trim();
        let protected = PROTECTED_SERVICES
            .iter()
            .any(|protected| protected.eq_ignore_ascii_case(name));
        if protected {
            continue;
        }

        let qc = match Command::new("sc.exe").args(["qc", name]).output() {
            Ok(output) => String::from_utf8_lossy(&output.stdout).to_string(),
            Err(_) => continue,
        };

        let binary_path = qc
            .lines()
            .find_map(|line| line.trim().strip_prefix("BINARY_PATH_NAME"))
            .unwrap_or("");

        let name_match = !keyword.is_empty()
            && (name.to_lowercase().contains(&keyword)
                || keyword.contains(&name.to_lowercase()));
        let display_match = Command::new("sc.exe")
            .args(["query", name])
            .output()
            .ok()
            .map(|output| String::from_utf8_lossy(&output.stdout).to_lowercase())
            .unwrap_or_default()
            .contains(&keyword);
        let path_match = !location.is_empty()
            && binary_path.to_lowercase().contains(&location);

        if name_match || display_match || path_match {
            logs.push(format!("发现相关服务：{name}"));
            let stop = Command::new("sc.exe").args(["stop", name]).output();
            match stop {
                Ok(output) if output.status.success() => {
                    logs.push(format!("已发送停止命令：{name}"));
                }
                Ok(output) => {
                    let details = String::from_utf8_lossy(&output.stdout);
                    let details = details.trim();
                    logs.push(format!(
                        "停止服务 {name} 失败{}",
                        if details.is_empty() { String::new() } else { format!("：{details}") }
                    ));
                }
                Err(error) => logs.push(format!("停止服务 {name} 失败：{error}")),
            }
        }
    }

    std::thread::sleep(std::time::Duration::from_secs(3));
    logs
}

pub fn find_residual_services(app_name: &str, install_location: Option<&str>) -> Vec<crate::models::ResidualItem> {
    let mut residuals = Vec::new();
    let keyword = app_name.trim().to_lowercase();
    let location = install_location.unwrap_or("").replace('/', "\\").to_lowercase();
    let Ok(output) = Command::new("sc.exe")
        .args(["query", "type=", "service", "state=", "all"])
        .output()
    else {
        return residuals;
    };
    let text = String::from_utf8_lossy(&output.stdout);

    for line in text.lines() {
        let Some(name) = line.strip_prefix("SERVICE_NAME:") else { continue };
        let name = name.trim();
        let qc = Command::new("sc.exe").args(["qc", name]).output();
        let qc = match qc {
            Ok(output) => String::from_utf8_lossy(&output.stdout).to_string(),
            Err(_) => continue,
        };
        let matches_location = !location.is_empty() && qc.to_lowercase().contains(&location);
        let matches_name = !keyword.is_empty() && name.to_lowercase().contains(&keyword);
        if matches_location || matches_name {
            residuals.push(crate::models::ResidualItem {
                kind: "service".to_string(),
                path: name.to_string(),
                description: "卸载后仍存在的 Windows 服务".to_string(),
                selected: false,
            });
        }
    }
    residuals
}
