#[cfg(windows)]
use std::collections::HashSet;

#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM, BOOL};
#[cfg(windows)]
use windows::core::Interface;
#[cfg(windows)]
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
#[cfg(windows)]
use windows::Win32::UI::Accessibility::{
    CUIAutomation, IUIAutomation, IUIAutomationInvokePattern,
    TreeScope_Subtree, UIA_ButtonControlTypeId, UIA_InvokePatternId,
};
#[cfg(windows)]
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
    TH32CS_SNAPPROCESS,
};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetWindowTextW, GetWindowThreadProcessId,
    IsWindowVisible, SendMessageW, BM_CLICK,
};

#[cfg(windows)]
fn process_tree(root_pid: u32) -> HashSet<u32> {
    let mut set = HashSet::new();
    set.insert(root_pid);
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return set;
        };
        let mut changed = true;
        while changed {
            changed = false;
            let mut entry = PROCESSENTRY32W::default();
            entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snapshot, &mut entry).is_ok() {
                loop {
                    if set.contains(&entry.th32ParentProcessID)
                        && set.insert(entry.th32ProcessID)
                    {
                        changed = true;
                    }
                    if Process32NextW(snapshot, &mut entry).is_err() {
                        break;
                    }
                }
            }
        }
        let _ = windows::Win32::Foundation::CloseHandle(snapshot);
    }
    set
}

#[cfg(windows)]
fn window_text(window: HWND) -> String {
    let mut title = [0u16; 512];
    let len = unsafe { GetWindowTextW(window, &mut title) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&title[..len as usize])
    }
}

#[cfg(windows)]
fn button_priority(text: &str) -> Option<&'static str> {
    let text = text.to_lowercase();
    let positive = [
        ("继续卸载", "继续卸载"),
        ("仍要卸载", "仍要卸载"),
        ("狠心卸载", "狠心卸载"),
        ("确定卸载", "确定卸载"),
        ("卸载", "卸载"),
        ("确定", "确定"),
        ("下一步", "下一步"),
        ("完成", "完成"),
    ];
    for (needle, action) in positive {
        if text.contains(needle) {
            return Some(action);
        }
    }
    None
}

#[cfg(windows)]
fn uia_click_positive_buttons(window: HWND) -> Vec<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let automation: IUIAutomation =
            match CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER) {
                Ok(value) => value,
                Err(_) => {
                    let _ = CoUninitialize();
                    return Vec::new();
                }
            };
        let root = match automation.ElementFromHandle(window) {
            Ok(value) => value,
            Err(_) => {
                let _ = CoUninitialize();
                return Vec::new();
            }
        };
        let condition = match automation.RawViewCondition() {
            Ok(value) => value,
            Err(_) => {
                let _ = CoUninitialize();
                return Vec::new();
            }
        };
        let elements = match root.FindAll(TreeScope_Subtree, &condition) {
            Ok(value) => value,
            Err(_) => {
                let _ = CoUninitialize();
                return Vec::new();
            }
        };
        let length = elements.Length().unwrap_or(0);
        let mut actions = Vec::new();

        for index in 0..length {
            let Ok(element) = elements.GetElement(index) else { continue };
            if element.CurrentControlType().unwrap_or_default() != UIA_ButtonControlTypeId {
                continue;
            }
            let name = element.CurrentName().map(|value| value.to_string()).unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            if let Some(action) = button_priority(&name) {
                let pattern: Result<IUIAutomationInvokePattern, _> =
                    element.GetCurrentPattern(UIA_InvokePatternId)
                        .and_then(|unknown| unknown.cast());
                if let Ok(pattern) = pattern {
                    if pattern.Invoke().is_ok() {
                        actions.push(format!("{action}（{name}）"));
                        break;
                    }
                }
            }
        }
        let _ = CoUninitialize();
        actions
    }
}

#[cfg(windows)]
unsafe extern "system" fn click_child(window: HWND, payload: LPARAM) -> BOOL {
    let text = window_text(window);
    if let Some(action) = button_priority(&text) {
        let already = unsafe { &mut *(payload.0 as *mut Option<String>) };
        if already.is_none() {
            *already = Some(action.to_string());
            unsafe {
                let _ = SendMessageW(window, BM_CLICK, WPARAM(0), LPARAM(0));
            }
        }
    }
    true.into()
}

#[cfg(windows)]
unsafe extern "system" fn enum_callback(window: HWND, payload: LPARAM) -> BOOL {
    if !unsafe { IsWindowVisible(window).as_bool() } {
        return true.into();
    }

    let context = unsafe { &mut *(payload.0 as *mut SuppressionContext) };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(window, Some(&mut pid)); }
    if !context.process_ids.contains(&pid) {
        return true.into();
    }

    let title = window_text(window);
    let uia_actions = uia_click_positive_buttons(window);
    if !uia_actions.is_empty() {
        for action in uia_actions {
            context.logs.push(format!(
                "UI Automation 弹窗「{}」：点击按钮「{}」",
                if title.is_empty() { "(无标题)" } else { &title },
                action
            ));
        }
        return true.into();
    }

    let mut action = None;
    let action_ptr = &mut action as *mut Option<String>;
    unsafe {
        let _ = EnumChildWindows(window, Some(click_child), LPARAM(action_ptr as isize));
    }

    if let Some(action) = action {
        context.logs.push(format!(
            "弹窗「{}」：点击按钮「{}」",
            if title.is_empty() { "(无标题)" } else { &title },
            action
        ));
    }
    true.into()
}

#[cfg(windows)]
struct SuppressionContext {
    process_ids: HashSet<u32>,
    logs: Vec<String>,
}

pub fn suppress_uninstall_windows(
    root_pid: u32,
    install_location: Option<&str>,
) -> Vec<String> {
    #[cfg(windows)]
    {
        let _ = install_location;
        let mut context = SuppressionContext {
            process_ids: process_tree(root_pid),
            logs: Vec::new(),
        };
        unsafe {
            let _ = EnumWindows(
                Some(enum_callback),
                LPARAM((&mut context as *mut SuppressionContext).cast::<isize>() as isize),
            );
        }
        context.logs
    }
    #[cfg(not(windows))]
    {
        let _ = root_pid;
        let _ = install_location;
        Vec::new()
    }
}
