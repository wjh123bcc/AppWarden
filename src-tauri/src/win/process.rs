use std::collections::HashSet;

#[cfg(windows)]
use windows::Win32::Foundation::{CloseHandle, BOOL};
#[cfg(windows)]
use windows::core::PWSTR;
#[cfg(windows)]
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
    TH32CS_SNAPPROCESS,
};
#[cfg(windows)]
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, TerminateProcess,
    PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE,
};

const PROTECTED: [&str; 18] = [
    "system", "system idle process", "smss.exe", "csrss.exe", "wininit.exe",
    "services.exe", "lsass.exe", "svchost.exe", "winlogon.exe", "explorer.exe",
    "dwm.exe", "fontdrvhost.exe", "lsaiso.exe", "registry", "memory compression",
    "runtimebroker.exe", "searchhost.exe", "startmenuexperiencehost.exe",
];

fn protected(name: &str) -> bool {
    PROTECTED.iter().any(|p| p.eq_ignore_ascii_case(name.trim()))
}

pub fn terminate_related(app_name: &str, install_location: Option<&str>) -> Vec<String> {
    let mut logs = Vec::new();
    let name_hint = app_name.to_lowercase();
    let mut killed = HashSet::new();
    #[cfg(windows)]
    unsafe {
        let snapshot = match CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            Ok(handle) => handle,
            Err(error) => {
                logs.push(format!("无法枚举进程：{error}"));
                return logs;
            }
        };
        let mut entry = PROCESSENTRY32W::default();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snapshot, &mut entry).is_ok() {
            loop {
                let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                let process_name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
                let pid = entry.th32ProcessID;
                if protected(&process_name) {
                    if Process32NextW(snapshot, &mut entry).is_err() { break; }
                    continue;
                }

                let name_match = !name_hint.is_empty() && (
                    process_name.contains(&name_hint) ||
                    process_name.rsplit(['\\', '/']).next().unwrap_or("").contains(&name_hint)
                );
                let mut exe_path = String::new();
                if let Ok(handle) = OpenProcess(
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
                    BOOL::from(false),
                    pid,
                ) {
                    let mut buffer = [0u16; 260];
                    let mut size = buffer.len() as u32;
                    if QueryFullProcessImageNameW(
                        handle,
                        PROCESS_NAME_FORMAT(0),
                        PWSTR(buffer.as_mut_ptr()),
                        &mut size,
                    ).is_ok() {
                        exe_path = String::from_utf16_lossy(&buffer[..size as usize]);
                    }
                    let _ = CloseHandle(handle);
                }
                let location_match = install_location
                    .map(|location| {
                        let location = location.replace('/', "\\").to_lowercase();
                        !location.is_empty()
                            && exe_path.to_lowercase().starts_with(&location)
                    })
                    .unwrap_or(false);
                let is_360 = ["360", "qhsafe", "qhtray", "bdagent", "qhsrv"]
                    .iter().any(|hint| process_name.contains(hint));

                if (location_match || name_match || is_360) && killed.insert(pid) {
                    if let Ok(handle) = OpenProcess(PROCESS_TERMINATE, BOOL::from(false), pid) {
                        if TerminateProcess(handle, 1).is_ok() {
                            logs.push(format!("已结束进程 {} ({pid})", process_name));
                        } else {
                            logs.push(format!("无法结束进程 {} ({pid})，可能受保护", process_name));
                        }
                        let _ = CloseHandle(handle);
                    } else {
                        logs.push(format!("无法打开进程 {} ({pid})，可能受保护", process_name));
                    }
                }
                if Process32NextW(snapshot, &mut entry).is_err() { break; }
            }
        }
        let _ = CloseHandle(snapshot);
    }

    #[cfg(not(windows))]
    let _ = install_location;
    #[cfg(not(windows))]
    {
        let _ = app_name;
    }
    if killed.is_empty() && logs.is_empty() {
        logs.push("未发现需要结束的相关进程".to_string());
    }
    logs
}
