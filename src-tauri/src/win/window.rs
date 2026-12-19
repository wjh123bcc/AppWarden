#[cfg(windows)]
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM, BOOL};
#[cfg(windows)]
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowTextW, IsWindowVisible, PostMessageW, WM_CLOSE,
};

#[cfg(windows)]
unsafe extern "system" fn enum_callback(window: HWND, payload: LPARAM) -> BOOL {
    let visible = unsafe { IsWindowVisible(window).as_bool() };
    if visible {
        let mut title = [0u16; 512];
        let len = unsafe { GetWindowTextW(window, &mut title) };
        if len > 0 {
            let text = String::from_utf16_lossy(&title[..len as usize]).to_lowercase();
            let blocked = ["狠心卸载", "继续卸载", "挽留", "确定要卸载", "取消"]
                .iter().any(|word| text.contains(&word.to_lowercase()));
            if blocked {
                let _ = payload.0;
                unsafe { let _ = PostMessageW(window, WM_CLOSE, WPARAM(0), LPARAM(0)); }
            }
        }
    }
    true.into()
}

pub fn suppress_uninstall_windows() -> Vec<String> {
    #[cfg(windows)]
    {
        unsafe {
            let _ = EnumWindows(Some(enum_callback), LPARAM(0));
        }
        Vec::new()
    }
    #[cfg(not(windows))]
    { Vec::new() }
}
