use crate::models::ParsedShortcut;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
use windows::{
    core::{GUID, Interface, PCWSTR},
    Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER,
        COINIT_APARTMENTTHREADED, STGM,
    },
    Win32::UI::Shell::IShellLinkW,
};

fn clean_wide(buffer: &[u16]) -> String {
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

fn app_name(path: &Path) -> String {
    path.file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("未知应用")
        .to_string()
}

#[cfg(windows)]
pub fn parse(app: &tauri::AppHandle, path: &str) -> Result<ParsedShortcut, String> {
    let source = Path::new(path);
    if !source.exists() {
        return Err("拖入的文件不存在".to_string());
    }

    let extension = source.extension().and_then(|v| v.to_str()).unwrap_or("").to_lowercase();
    if extension == "lnk" {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok();
        }

        let clsid = GUID::from_u128(0x00021401_0000_0000_c000_000000000046);
        let shell_link: IShellLinkW = unsafe {
            CoCreateInstance(&clsid, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("无法创建 ShellLink COM 对象: {e}"))?
        };
        let persist: IPersistFile = shell_link.cast()
            .map_err(|e| format!("无法加载 .lnk 持久化接口: {e}"))?;
        let wide_path: Vec<u16> = source.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        unsafe {
            persist.Load(PCWSTR(wide_path.as_ptr()), STGM(0))
                .map_err(|e| format!("无法读取快捷方式: {e}"))?;
        }

        let mut target = [0u16; 260];
        let mut args = [0u16; 1024];
        let mut working = [0u16; 260];
        let mut icon = [0u16; 260];
        let mut icon_index = 0i32;

        unsafe {
            shell_link.GetPath(&mut target, std::ptr::null_mut(), 0).ok();
            shell_link.GetArguments(&mut args).ok();
            shell_link.GetWorkingDirectory(&mut working).ok();
            shell_link.GetIconLocation(&mut icon, &mut icon_index).ok();
        }

        let target_text = clean_wide(&target);
        let arguments = clean_wide(&args);
        let working_text = clean_wide(&working);
        let icon_text = clean_wide(&icon);
        let target_path = if target_text.is_empty() {
            source.to_path_buf()
        } else {
            PathBuf::from(target_text)
        };

        unsafe { CoUninitialize(); }

        let name = app_name(&target_path);
        let icon_source = if icon_text.is_empty() {
            target_path.to_string_lossy().into_owned()
        } else {
            icon_text.clone()
        };
        return Ok(ParsedShortcut {
            name,
            exe_path: target_path.to_string_lossy().replace('/', "\\"),
            arguments: (!arguments.is_empty()).then_some(arguments),
            working_directory: (!working_text.is_empty()).then_some(working_text),
            icon_location: (!icon_text.is_empty()).then(|| format!("{}:{}", icon_text, icon_index)),
            icon_base64: crate::win::icon::extract(app, &icon_source),
        });
    }

    if extension == "exe" {
        let name = app_name(source);
        return Ok(ParsedShortcut {
            name,
            exe_path: source.to_string_lossy().replace('/', "\\"),
            arguments: None,
            working_directory: source.parent().map(|p| p.to_string_lossy().to_string()),
            icon_location: Some(source.to_string_lossy().to_string()),
            icon_base64: crate::win::icon::extract(app, &source.to_string_lossy()),
        });
    }

    Err("仅支持拖入 .lnk 或 .exe 文件".to_string())
}

#[cfg(not(windows))]
pub fn parse(_app: &tauri::AppHandle, _path: &str) -> Result<ParsedShortcut, String> {
    Err("快捷方式解析仅支持 Windows".to_string())
}
