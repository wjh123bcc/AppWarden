use crate::commands::global_shortcut::{load_config, save_config};
use serde::{Deserialize, Serialize};
use tauri::AppHandle;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub release_notes: String,
    pub release_url: String,
    pub download_url: Option<String>,
    pub published_at: Option<String>,
    pub checked_at: String,
    pub ignored: bool,
    pub check_error: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    body: Option<String>,
    html_url: String,
    published_at: Option<String>,
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

fn parse_version(value: &str) -> Option<(u64, u64, u64)> {
    let clean = value.trim().trim_start_matches('v').trim_start_matches('V');
    let core = clean.split('-').next().unwrap_or(clean);
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() != 3 {
        return None;
    }
    Some((
        parts[0].parse().ok()?,
        parts[1].parse().ok()?,
        parts[2].parse().ok()?,
    ))
}

fn checked_timestamp() -> String {
    chrono::Utc::now().to_rfc3339()
}

#[tauri::command]
pub async fn check_for_update(app: AppHandle, force: bool) -> Result<UpdateInfo, String> {
    let current = env!("CARGO_PKG_VERSION").to_string();
    let config = load_config(&app);

    let client = reqwest::Client::builder()
        .user_agent("AppWarden-Update-Client")
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|error| format!("无法初始化更新检查：{error}"))?;

    let response = client
        .get(format!(
            "https://api.github.com/repos/wjh123bcc/AppWarden/releases/latest?ts={}",
            chrono::Utc::now().timestamp_millis()
        ))
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|error| format!("GitHub 连接失败：{error}"))?;

    if !response.status().is_success() {
        let status = response.status();
        return Err(format!("GitHub API 请求失败（HTTP {}）", status.as_u16()));
    }

    let release: GitHubRelease = response
        .json()
        .await
        .map_err(|error| format!("无法解析 GitHub Release：{error}"))?;

    let latest = release
        .tag_name
        .trim()
        .trim_start_matches('v')
        .trim_start_matches('V')
        .to_string();

    let has_update = match (parse_version(&current), parse_version(&latest)) {
        (Some(current), Some(latest)) => latest > current,
        _ => latest != current,
    };

    let ignored = !force
        && config
            .ignored_version
            .as_deref()
            .map(|ignored| ignored == latest)
            .unwrap_or(false);

    let download_url = release.assets.iter().find_map(|asset| {
        let name = asset.name.to_lowercase();
        if name.ends_with(".exe") && (name.contains("nsis") || name.contains("setup")) {
            Some(asset.browser_download_url.clone())
        } else {
            None
        }
    });

    Ok(UpdateInfo {
        current_version: current,
        latest_version: latest,
        has_update: has_update && !ignored,
        release_notes: release.body.unwrap_or_default(),
        release_url: release.html_url,
        download_url,
        published_at: release.published_at,
        checked_at: checked_timestamp(),
        ignored,
        check_error: None,
    })
}

#[tauri::command]
pub fn ignore_update(app: AppHandle, version: String) -> Result<crate::commands::global_shortcut::AppConfig, String> {
    let mut config = load_config(&app);
    config.ignored_version = Some(version);
    save_config(&app, &config)?;
    Ok(config)
}

#[tauri::command]
pub fn open_release_page(url: String) -> Result<(), String> {
    if !url.starts_with("https://github.com/wjh123bcc/AppWarden/") {
        return Err("仅允许打开 AppWarden 的 GitHub Release 地址".to_string());
    }
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(not(windows))]
    {
        Err("打开浏览器仅支持 Windows".to_string())
    }
}
