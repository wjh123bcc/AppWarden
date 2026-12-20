use base64::{engine::general_purpose::STANDARD, Engine as _};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use tauri::Manager;

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;
#[cfg(windows)]
use windows::{
    core::PCWSTR,
    Win32::Graphics::Gdi::{
        CreateCompatibleDC, DeleteObject, GetDIBits, GetObjectW, SelectObject,
        BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, HDC,
    },
    Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
    Win32::UI::Shell::{
        SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON,
    },
    Win32::UI::WindowsAndMessaging::{
        DestroyIcon, GetIconInfo, ICONINFO,
    },
};

fn icon_source(path: &str) -> PathBuf {
    let trimmed = path.trim().trim_matches('"');
    let before_comma = trimmed
        .split_once(',')
        .map(|(base, _)| base.trim())
        .unwrap_or(trimmed);
    PathBuf::from(before_comma)
}

fn cache_path(app: &tauri::AppHandle, source: &str) -> Result<PathBuf, String> {
    let mut hasher = DefaultHasher::new();
    source.to_lowercase().hash(&mut hasher);
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?.join("icons");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(format!("{:016x}.png", hasher.finish())))
}

#[cfg(windows)]
fn png_from_hicon(hicon: windows::Win32::UI::WindowsAndMessaging::HICON) -> Option<Vec<u8>> {
    unsafe {
        let mut icon_info = ICONINFO::default();
        if GetIconInfo(hicon, &mut icon_info).is_err() {
            return None;
        }

        let mut bitmap = BITMAP::default();
        let object_size = GetObjectW(
            icon_info.hbmColor,
            std::mem::size_of::<BITMAP>() as i32,
            Some((&mut bitmap as *mut BITMAP).cast()),
        );
        if object_size == 0 || bitmap.bmWidth <= 0 || bitmap.bmHeight <= 0 {
            let _ = DeleteObject(icon_info.hbmColor.into());
            let _ = DeleteObject(icon_info.hbmMask.into());
            let _ = DestroyIcon(hicon);
            return None;
        }

        let width = bitmap.bmWidth as u32;
        let height = bitmap.bmHeight as u32;
        let row_bytes = ((width * 4) as usize).max(1);
        let mut pixels = vec![0u8; row_bytes * height as usize];

        let mut bitmap_info = BITMAPINFO::default();
        bitmap_info.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width as i32,
            biHeight: -(height as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: 0,
            biSizeImage: (row_bytes * height as usize) as u32,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };

        let hdc = CreateCompatibleDC(HDC::default());
        let old = SelectObject(hdc, icon_info.hbmColor.into());
        let copied = GetDIBits(
            hdc,
            icon_info.hbmColor,
            0,
            height,
            Some(pixels.as_mut_ptr().cast()),
            &mut bitmap_info,
            DIB_RGB_COLORS,
        );

        if copied > 0 {
            for pixel in pixels.chunks_exact_mut(4) {
                let blue = pixel[0];
                let red = pixel[2];
                pixel[0] = red;
                pixel[2] = blue;
                if pixel[3] == 0 {
                    pixel[3] = 255;
                }
            }

            let mut png = Vec::new();
            let mut encoder = image::codecs::png::PngEncoder::new(&mut png);
            use image::ImageEncoder;
            let _ = encoder.write_image(&pixels, width, height, image::ExtendedColorType::Rgba8);

            let _ = SelectObject(hdc, old);
            let _ = DeleteObject(icon_info.hbmColor.into());
            let _ = DeleteObject(icon_info.hbmMask.into());
            let _ = windows::Win32::Graphics::Gdi::DeleteDC(hdc);
            let _ = DestroyIcon(hicon);
            if !png.is_empty() {
                return Some(png);
            }
        }

        let _ = SelectObject(hdc, old);
        let _ = DeleteObject(icon_info.hbmColor.into());
        let _ = DeleteObject(icon_info.hbmMask.into());
        let _ = windows::Win32::Graphics::Gdi::DeleteDC(hdc);
        let _ = DestroyIcon(hicon);
        None
    }
}

#[cfg(windows)]
pub fn extract(app: &tauri::AppHandle, source: &str) -> Option<String> {
    let path = icon_source(source);
    if let Some(ext) = path.extension().and_then(|value| value.to_str()) {
        if matches!(ext.to_lowercase().as_str(), "png" | "jpg" | "jpeg" | "ico" | "bmp") {
            if let Ok(bytes) = std::fs::read(&path) {
                let mime = match ext.to_lowercase().as_str() {
                    "png" => "image/png",
                    "jpg" | "jpeg" => "image/jpeg",
                    "bmp" => "image/bmp",
                    _ => "image/x-icon",
                };
                return Some(format!("data:{mime};base64,{}", STANDARD.encode(bytes)));
            }
        }
    }

    let cache = cache_path(app, &path.to_string_lossy()).ok()?;
    if let Ok(bytes) = std::fs::read(&cache) {
        if !bytes.is_empty() {
            return Some(format!("data:image/png;base64,{}", STANDARD.encode(bytes)));
        }
    }

    unsafe {
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut info = SHFILEINFOW::default();
        let result = SHGetFileInfoW(
            PCWSTR(wide.as_ptr()),
            FILE_FLAGS_AND_ATTRIBUTES(0),
            Some(&mut info),
            std::mem::size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON,
        );
        if result == 0 || info.hIcon.is_invalid() {
            return None;
        }

        let png = png_from_hicon(info.hIcon);
        if let Some(png) = png {
            let _ = std::fs::write(&cache, &png);
            return Some(format!("data:image/png;base64,{}", STANDARD.encode(png)));
        }
    }
    None
}

#[cfg(not(windows))]
pub fn extract(_app: &tauri::AppHandle, _source: &str) -> Option<String> {
    None
}
