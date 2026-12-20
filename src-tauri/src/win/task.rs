use std::process::Command;

pub fn disable_related_tasks(app_name: &str, install_location: Option<&str>) -> Vec<String> {
    let mut logs = Vec::new();
    let keyword = app_name.trim().to_lowercase();
    let location = install_location.unwrap_or("").replace('/', "\\").to_lowercase();
    let Ok(output) = Command::new("schtasks.exe")
        .args(["/query", "/fo", "CSV", "/v", "/nh"])
        .output()
    else {
        logs.push("无法枚举计划任务：schtasks.exe 启动失败".to_string());
        return logs;
    };

    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines().skip(0) {
        let lower = line.to_lowercase();
        let matches = (!keyword.is_empty() && lower.contains(&keyword))
            || (!location.is_empty() && lower.contains(&location));
        if !matches {
            continue;
        }

        let fields: Vec<&str> = line.split("\",\"").collect();
        let task_name = fields
            .first()
            .unwrap_or(&"")
            .trim_matches('"')
            .trim();
        if task_name.is_empty() {
            continue;
        }
        logs.push(format!("发现相关计划任务：{task_name}"));
        match Command::new("schtasks.exe")
            .args(["/change", "/tn", task_name, "/disable"])
            .output()
        {
            Ok(output) if output.status.success() => {
                logs.push(format!("已禁用计划任务：{task_name}"));
            }
            Ok(output) => {
                logs.push(format!(
                    "禁用计划任务 {task_name} 失败：{}",
                    String::from_utf8_lossy(&output.stdout).trim()
                ));
            }
            Err(error) => logs.push(format!("禁用计划任务 {task_name} 失败：{error}")),
        }
    }
    logs
}

pub fn find_residual_tasks(app_name: &str, install_location: Option<&str>) -> Vec<crate::models::ResidualItem> {
    let mut residuals = Vec::new();
    let keyword = app_name.trim().to_lowercase();
    let location = install_location.unwrap_or("").replace('/', "\\").to_lowercase();
    let Ok(output) = Command::new("schtasks.exe")
        .args(["/query", "/fo", "CSV", "/v", "/nh"])
        .output()
    else { return residuals };
    let text = String::from_utf8_lossy(&output.stdout);

    for line in text.lines() {
        let lower = line.to_lowercase();
        if (!keyword.is_empty() && lower.contains(&keyword))
            || (!location.is_empty() && lower.contains(&location))
        {
            let fields: Vec<&str> = line.split("\",\"").collect();
            let task_name = fields.first().unwrap_or(&"").trim_matches('"').trim();
            if !task_name.is_empty() {
                residuals.push(crate::models::ResidualItem {
                    kind: "task".to_string(),
                    path: task_name.to_string(),
                    description: "卸载后仍存在的计划任务".to_string(),
                    selected: false,
                });
            }
        }
    }
    residuals
}
