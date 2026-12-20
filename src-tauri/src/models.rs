use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppItem {
    pub id: String,
    pub name: String,
    pub exe_path: Option<String>,
    pub icon: Option<String>,
    pub install_location: Option<String>,
    pub uninstall_string: Option<String>,
    pub quiet_uninstall_string: Option<String>,
    pub publisher: Option<String>,
    pub size_kb: Option<u32>,
    pub is_locked: bool,
    pub source: String,
}

impl Default for AppItem {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            exe_path: None,
            icon: None,
            install_location: None,
            uninstall_string: None,
            quiet_uninstall_string: None,
            publisher: None,
            size_kb: None,
            is_locked: false,
            source: "registry".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParsedShortcut {
    pub name: String,
    pub exe_path: String,
    pub arguments: Option<String>,
    pub working_directory: Option<String>,
    pub icon_location: Option<String>,
    pub icon_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResidualItem {
    pub kind: String,
    pub path: String,
    pub description: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    pub success: bool,
    pub pid: Option<u32>,
    pub message: String,
    pub logs: Vec<String>,
    pub residuals: Vec<ResidualItem>,
    pub plan: Option<UninstallPlan>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallPlan {
    pub program: String,
    pub args: String,
    pub kind: String,
    pub source: String,
    pub requires_admin: bool,
    pub candidates: Vec<String>,
}
