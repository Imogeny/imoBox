use std::path::Path;

use egui::{FontData, FontDefinitions, FontFamily};
use tracing::info;

/// Loads system CJK font + symbol fallback using OS read-only memory mapping on Windows.
/// This avoids copying ~21 MB (`msyh.ttc` + `seguisym.ttf`) into private heap RAM,
/// sharing OS page-cache pages directly and speeding up cold startup.
pub fn install_system_cjk_fonts(ctx: &egui::Context) {
    let cjk_candidates: &[&str] = &[
        // macOS system CJK fonts
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/System/Library/Fonts/Hiragino Sans GB.ttc",
        "/System/Library/Fonts/Supplemental/Arial Unicode.ttf",
        // Windows system CJK fonts
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\Deng.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
        // Linux system CJK fonts
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
    ];

    let symbol_candidates: &[&str] = &[
        "/System/Library/Fonts/Apple Symbols.ttf",
        r"C:\Windows\Fonts\seguisym.ttf",
        r"C:\Windows\Fonts\seguiemj.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    ];

    let mut fonts = FontDefinitions::default();
    let mut loaded_any = false;

    for path_str in cjk_candidates {
        let p = Path::new(path_str);
        if p.exists() {
            if let Some(font_data) = load_font_zero_copy(p) {
                fonts.font_data.insert("system_cjk".to_owned(), font_data.into());
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                    fam.insert(0, "system_cjk".to_owned());
                }
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                    fam.push("system_cjk".to_owned());
                }
                info!("mapped system CJK font from {path_str}");
                loaded_any = true;
                break;
            }
        }
    }

    for path_str in symbol_candidates {
        let p = Path::new(path_str);
        if p.exists() {
            if let Some(font_data) = load_font_zero_copy(p) {
                fonts
                    .font_data
                    .insert("system_symbols".to_owned(), font_data.into());
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
                    fam.push("system_symbols".to_owned());
                }
                if let Some(fam) = fonts.families.get_mut(&FontFamily::Monospace) {
                    fam.push("system_symbols".to_owned());
                }
                info!("mapped system symbol fallback font from {path_str}");
                loaded_any = true;
                break;
            }
        }
    }

    if loaded_any {
        ctx.set_fonts(fonts);
    }
}

#[cfg(windows)]
fn load_font_zero_copy(path: &Path) -> Option<FontData> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, GetFileSizeEx, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_SHARE_READ,
        OPEN_EXISTING,
    };
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MapViewOfFile, FILE_MAP_READ, PAGE_READONLY,
    };

    let wide: Vec<u16> = OsStr::new(path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    unsafe {
        let file = CreateFileW(
            wide.as_ptr(),
            FILE_GENERIC_READ,
            FILE_SHARE_READ,
            null(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        );
        if file == INVALID_HANDLE_VALUE || file.is_null() {
            return None;
        }

        let mut size: i64 = 0;
        if GetFileSizeEx(file, &mut size) == 0 || size <= 0 {
            CloseHandle(file);
            return None;
        }

        let mapping = CreateFileMappingW(file, null(), PAGE_READONLY, 0, 0, null());
        // File handle can be closed right after creating the section object
        CloseHandle(file);
        if mapping.is_null() {
            return None;
        }

        let view = MapViewOfFile(mapping, FILE_MAP_READ, 0, 0, 0);
        // Section handle can be closed while the mapped view remains valid for process lifetime
        CloseHandle(mapping);
        if view.Value.is_null() {
            return None;
        }

        // SAFETY: Read-only OS file mapping intentionally kept alive for process lifetime.
        let slice: &'static [u8] =
            std::slice::from_raw_parts(view.Value as *const u8, size as usize);
        Some(FontData::from_static(slice))
    }
}

#[cfg(not(windows))]
fn load_font_zero_copy(path: &Path) -> Option<FontData> {
    std::fs::read(path).ok().map(FontData::from_owned)
}
