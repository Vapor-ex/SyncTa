//! Light/dark mode and small drawing helpers for SyncTa's native windows (Windows only).
//!
//! - `is_dark()` follows Settings → Personalization → Colors → "Choose your app mode".
//! - Popup menus (the tray menu) follow it too, through uxtheme's app-mode switch. It has no
//!   documented API; File Explorer, Notepad++ and many tray apps use the same ordinals.
//! - `Canvas` draws anti-aliased shapes straight into a premultiplied 32-bit buffer, so they keep
//!   their transparency on top of the Windows 11 acrylic backdrop (plain GDI drops alpha).

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// True when Windows apps are set to dark mode.
pub fn is_dark() -> bool {
    use winreg::enums::HKEY_CURRENT_USER;
    winreg::RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        .and_then(|k| k.get_value::<u32, _>("AppsUseLightTheme"))
        .map(|light| light == 0)
        .unwrap_or(false)
}

/// The `lParam` of WM_SETTINGCHANGE that signals a light/dark switch.
///
/// # Safety
/// `lparam` must be the lParam of a WM_SETTINGCHANGE message (null or a NUL-terminated string).
pub unsafe fn is_theme_change(lparam: isize) -> bool {
    let p = lparam as *const u16;
    if p.is_null() {
        return false;
    }
    let len = (0..64).take_while(|&i| *p.add(i) != 0).count();
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len)) == "ImmersiveColorSet"
}

unsafe fn uxtheme_ordinal(n: u16) -> Option<unsafe extern "system" fn() -> isize> {
    let lib = LoadLibraryW(wide("uxtheme.dll").as_ptr());
    if lib.is_null() {
        return None;
    }
    GetProcAddress(lib, n as usize as *const u8)
}

/// Let popup menus follow the system light/dark mode (call once, before creating windows).
pub fn follow_system_theme_in_menus(owner: HWND) {
    unsafe {
        // 135: SetPreferredAppMode(AllowDark = 1), Windows 10 1903+.
        if let Some(f) = uxtheme_ordinal(135) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            f(1);
        }
        // 133: AllowDarkModeForWindow(hwnd, true).
        if let Some(f) = uxtheme_ordinal(133) {
            let f: unsafe extern "system" fn(HWND, bool) -> bool = std::mem::transmute(f);
            f(owner, true);
        }
    }
    refresh_menus();
}

/// Re-read the menu theme after a light/dark switch.
pub fn refresh_menus() {
    unsafe {
        // 136: FlushMenuThemes().
        if let Some(f) = uxtheme_ordinal(136) {
            let f: unsafe extern "system" fn() = std::mem::transmute(f);
            f();
        }
    }
}

/// A 32-bit premultiplied BGRA pixel buffer (from a buffered paint).
pub struct Canvas {
    pub px: *mut u32,
    pub stride: usize,
    pub width: i32,
    pub height: i32,
}

impl Canvas {
    /// Blend `rgb` (0xRRGGBB) at `alpha` (0..1) over pixel (x, y).
    unsafe fn blend(&self, x: i32, y: i32, rgb: u32, alpha: f32) {
        if alpha <= 0.0 || x < 0 || y < 0 || x >= self.width || y >= self.height {
            return;
        }
        let a = alpha.min(1.0);
        let p = self.px.add(y as usize * self.stride + x as usize);
        let d = *p;
        let mix = |src: u32, dst: u32| -> u32 {
            (src as f32 * a + dst as f32 * (1.0 - a)).round().min(255.0) as u32
        };
        let out_a = mix(255, d >> 24);
        let out_r = mix((rgb >> 16) & 0xFF, (d >> 16) & 0xFF);
        let out_g = mix((rgb >> 8) & 0xFF, (d >> 8) & 0xFF);
        let out_b = mix(rgb & 0xFF, d & 0xFF);
        *p = (out_a << 24) | (out_r << 16) | (out_g << 8) | out_b;
    }

    /// Fill a rounded rectangle with anti-aliased edges.
    #[allow(clippy::too_many_arguments)]
    pub fn round_rect(&self, x: i32, y: i32, w: i32, h: i32, radius: f32, rgb: u32, alpha: f32) {
        let (hw, hh) = (w as f32 / 2.0, h as f32 / 2.0);
        let (cx, cy) = (x as f32 + hw, y as f32 + hh);
        let r = radius.min(hw).min(hh);
        for py in y..y + h {
            for px in x..x + w {
                let qx = ((px as f32 + 0.5) - cx).abs() - (hw - r);
                let qy = ((py as f32 + 0.5) - cy).abs() - (hh - r);
                let outside = qx.max(0.0).hypot(qy.max(0.0));
                let d = outside + qx.max(qy).min(0.0) - r;
                let coverage = (0.5 - d).clamp(0.0, 1.0);
                unsafe { self.blend(px, py, rgb, alpha * coverage) };
            }
        }
    }

    /// Fill a plain (pixel-aligned) rectangle.
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32, rgb: u32, alpha: f32) {
        for py in y..y + h {
            for px in x..x + w {
                unsafe { self.blend(px, py, rgb, alpha) };
            }
        }
    }
}
