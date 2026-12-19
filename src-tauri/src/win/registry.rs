use winreg::enums::*;
use winreg::RegKey;

pub fn find_uninstall_residuals(app_name: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let roots = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];

    for (hive, path) in roots {
        let root = RegKey::predef(hive);
        let Ok(uninstall) = root.open_subkey(path) else { continue };
        for subkey in uninstall.enum_keys().filter_map(Result::ok) {
            let Ok(key) = uninstall.open_subkey(&subkey) else { continue };
            let name: String = key.get_value("DisplayName").unwrap_or_default();
            if name.to_lowercase().contains(&app_name.to_lowercase()) {
                let hive_name = if hive == HKEY_LOCAL_MACHINE { "HKLM" } else { "HKCU" };
                found.push((format!("{hive_name}\\{path}\\{subkey}"), name));
            }
        }
    }
    found
}
