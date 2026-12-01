//! The native pairing window: the QR code plus four short setup steps (Windows only).
//!
//! On Windows 11 it uses the system acrylic backdrop (frosted glass) and draws its content with
//! per-pixel alpha (`theme::Canvas` + composited theme text). On Windows 10 it falls back to a solid
//! background. Colours follow the system light/dark mode, live.

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Mutex;

use anyhow::Result;
use windows_sys::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMSBT_TRANSIENTWINDOW,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, DeleteObject, EndPaint, InvalidateRect, ScreenToClient, SelectObject,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT,
    DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, FF_SWISS, HDC, HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT,
    RGBQUAD, VARIABLE_PITCH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{
    BeginBufferedPaint, BufferedPaintInit, CloseThemeData, DrawThemeTextEx, EndBufferedPaint,
    GetBufferedPaintBits, OpenThemeData, BPBF_TOPDOWNDIB, BPPF_ERASE, BP_PAINTPARAMS, DTTOPTS,
    DTT_COMPOSITED, DTT_TEXTCOLOR, HTHEME, MARGINS,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows_sys::Win32::UI::Shell::SHDefExtractIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, DrawIconEx,
    GetClientRect, GetCursorPos, GetSystemMetrics, LoadCursorW, RegisterClassW, SetCursor,
    SetForegroundWindow, SetWindowPos, ShowWindow, DI_NORMAL, HICON, HTCLIENT, IDC_ARROW, IDC_HAND,
    MB_ICONERROR, SM_CXSCREEN, SM_CYSCREEN, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNORMAL, WM_CLOSE,
    WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_PAINT, WM_SETCURSOR,
    WM_SETTINGCHANGE, WNDCLASSW, WS_CAPTION, WS_OVERLAPPED, WS_SYSMENU,
};

use crate::config;
use crate::theme::{self, Canvas};
use crate::tray::{message_box, shell_open, wide};

const CLASS: &str = "SyncTa.Pair";
/// Opened by the "Get the shortcuts" QR code (scanned with the Camera app) or by clicking it. It is a
/// README section, so the install links (e.g. iCloud links) can change without a new SyncTa build.
const SHORTCUTS_URL: &str = "https://github.com/Vapor-ex/SyncTa#get-the-shortcuts";

/// Client size at 100 % scaling.
const W: i32 = 560;
const H: i32 = 516;

/// After pairing: install and trust the certificate (steps 3 and 4).
const TRUST_STEPS: [(&str, &str); 2] = [
    (
        "Install the profile",
        "Settings \u{2192} General \u{2192} VPN & Device Management \u{2192} SyncTa Local CA",
    ),
    (
        "Trust the certificate",
        "Settings \u{2192} General \u{2192} About \u{2192} Certificate Trust Settings",
    ),
];

static HWND_PAIR: AtomicIsize = AtomicIsize::new(0);
static GLASS: AtomicBool = AtomicBool::new(false);
static LINK: Mutex<RECT> = Mutex::new(RECT {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
});
static PAIR: Mutex<Option<PairInfo>> = Mutex::new(None);

struct Qr {
    modules: Vec<bool>,
    width: usize,
}

fn qr(data: &[u8]) -> Result<Qr> {
    let code = qrcode::QrCode::new(data).map_err(|e| anyhow::anyhow!("QR code: {e:?}"))?;
    Ok(Qr {
        modules: code
            .to_colors()
            .into_iter()
            .map(|c| c == qrcode::Color::Dark)
            .collect(),
        width: code.width(),
    })
}

struct PairInfo {
    pairing: Qr,
    shortcuts: Qr,
    address: String,
}

fn pair_info() -> Result<PairInfo> {
    let cfg = config::current();
    let ca = std::fs::read(config::config_dir().join("tls").join("ca.cer"))?;
    let fingerprint = crate::tls::fingerprint(&ca);
    let payload = crate::setup::pairing_payload(&cfg, &fingerprint).to_string();
    Ok(PairInfo {
        pairing: qr(payload.as_bytes())?,
        shortcuts: qr(SHORTCUTS_URL.as_bytes())?,
        address: format!("{}:{}", config::mdns_name(), cfg.https_port),
    })
}

/// Register the window class (once, at startup).
pub fn register(hinst: HINSTANCE, icon: HICON) {
    unsafe {
        BufferedPaintInit();
        let class = wide(CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.hInstance = hinst;
        wc.lpfnWndProc = Some(proc);
        wc.lpszClassName = class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hIcon = icon;
        RegisterClassW(&wc);
    }
}

/// Show the pairing window (or bring it to the front).
pub fn show() {
    unsafe {
        let existing = HWND_PAIR.load(Ordering::SeqCst) as HWND;
        if !existing.is_null() {
            ShowWindow(existing, SW_SHOWNORMAL);
            SetForegroundWindow(existing);
            return;
        }
        // The certificate is created when the server starts; wait briefly on first launch.
        let mut info = pair_info();
        for _ in 0..20 {
            if info.is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
            info = pair_info();
        }
        match info {
            Ok(i) => *PAIR.lock().unwrap() = Some(i),
            Err(e) => {
                message_box(
                    &format!("Could not create the pairing code:\n{e}"),
                    MB_ICONERROR,
                );
                return;
            }
        }
        let dpi = GetDpiForSystem() as i32;
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: W * dpi / 96,
            bottom: H * dpi / 96,
        };
        AdjustWindowRectEx(&mut rect, style, 0, 0);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let hwnd = CreateWindowExW(
            0,
            wide(CLASS).as_ptr(),
            wide("SyncTa").as_ptr(),
            style,
            (GetSystemMetrics(SM_CXSCREEN) - w) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        HWND_PAIR.store(hwnd as isize, Ordering::SeqCst);
        apply_theme(hwnd);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

/// Dark title bar in dark mode, and the acrylic backdrop where Windows supports it (11 22H2+).
unsafe fn apply_theme(hwnd: HWND) {
    let dark = theme::is_dark() as i32;
    DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
        &dark as *const i32 as _,
        4,
    );
    let backdrop = DWMSBT_TRANSIENTWINDOW;
    let glass = DwmSetWindowAttribute(
        hwnd,
        DWMWA_SYSTEMBACKDROP_TYPE as u32,
        &backdrop as *const i32 as _,
        4,
    ) >= 0;
    if glass {
        let margins = MARGINS {
            cxLeftWidth: -1,
            cxRightWidth: -1,
            cyTopHeight: -1,
            cyBottomHeight: -1,
        };
        DwmExtendFrameIntoClientArea(hwnd, &margins);
    }
    GLASS.store(glass, Ordering::SeqCst);
}

struct Palette {
    background: u32,
    text: u32,
    muted: u32,
    link: u32,
    card: u32,
    card_alpha: f32,
    badge: u32,
    badge_text: u32,
    qr_border_alpha: f32,
}

fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            background: 0x202020,
            text: 0xFFFFFF,
            muted: 0xC5C9D0,
            link: 0x99EBFF,
            card: 0xFFFFFF,
            card_alpha: 0.07,
            badge: 0xCBD5E1,
            badge_text: 0x1E293B,
            qr_border_alpha: 0.0,
        }
    } else {
        Palette {
            background: 0xF3F3F3,
            text: 0x1A1A1A,
            muted: 0x5D636E,
            link: 0x005FB8,
            card: 0xFFFFFF,
            card_alpha: 0.6,
            badge: 0x1E293B,
            badge_text: 0xFFFFFF,
            qr_border_alpha: 0.1,
        }
    }
}

/// COLORREF (0x00BBGGRR) from 0xRRGGBB.
const fn colorref(rgb: u32) -> u32 {
    ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF)
}

unsafe fn font(px: i32, weight: i32) -> HFONT {
    CreateFontW(
        -px,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET as _,
        OUT_DEFAULT_PRECIS as _,
        CLIP_DEFAULT_PRECIS as _,
        CLEARTYPE_QUALITY as _,
        (VARIABLE_PITCH | FF_SWISS) as _,
        wide("Segoe UI").as_ptr(),
    )
}

/// Draw text with correct alpha (plain GDI text would be transparent on the glass backdrop).
#[allow(clippy::too_many_arguments)]
unsafe fn text(hdc: HDC, theme: HTHEME, f: HFONT, s: &str, mut r: RECT, rgb: u32, flags: u32) {
    SelectObject(hdc, f as _);
    let mut opts: DTTOPTS = std::mem::zeroed();
    opts.dwSize = std::mem::size_of::<DTTOPTS>() as u32;
    opts.dwFlags = DTT_COMPOSITED | DTT_TEXTCOLOR;
    opts.crText = colorref(rgb);
    let w = wide(s);
    DrawThemeTextEx(
        theme,
        hdc,
        0,
        0,
        w.as_ptr(),
        -1,
        flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
        &mut r,
        &opts,
    );
}

unsafe fn draw_logo(hdc: HDC, x: i32, y: i32, size: i32) {
    let exe = wide(
        &std::env::current_exe()
            .unwrap_or_default()
            .to_string_lossy(),
    );
    let mut icon: HICON = null_mut();
    SHDefExtractIconW(exe.as_ptr(), 0, 0, &mut icon, null_mut(), size as u32);
    if !icon.is_null() {
        DrawIconEx(hdc, x, y, icon, size, size, 0, null_mut(), DI_NORMAL);
        DestroyIcon(icon);
    }
}

/// A QR code on a white rounded card (always white: scanners need dark-on-light), centred in the
/// `box_size` square at (x, y). Modules are whole pixels for a crisp scan, so the card hugs the code.
fn draw_qr(c: &Canvas, code: &Qr, x: i32, y: i32, box_size: i32, radius: f32, border_alpha: f32) {
    let margin = (box_size / 14).max(6);
    let cell = ((box_size - 2 * margin) / code.width as i32).max(1);
    let size = cell * code.width as i32;
    let card = size + 2 * margin;
    let (x, y) = (x + (box_size - card) / 2, y + (box_size - card) / 2);
    if border_alpha > 0.0 {
        c.round_rect(
            x - 1,
            y - 1,
            card + 2,
            card + 2,
            radius + 1.0,
            0x000000,
            border_alpha,
        );
    }
    c.round_rect(x, y, card, card, radius, 0xFFFFFF, 1.0);
    let (ox, oy) = (x + margin, y + margin);
    for (i, &dark) in code.modules.iter().enumerate() {
        if dark {
            let (mx, my) = ((i % code.width) as i32, (i / code.width) as i32);
            c.rect(ox + mx * cell, oy + my * cell, cell, cell, 0x0F172A, 1.0);
        }
    }
}

struct Ctx<'a> {
    hdc: HDC,
    theme: HTHEME,
    canvas: &'a Canvas,
    palette: Palette,
    dpi: i32,
    step: HFONT,
    hint: HFONT,
    number: HFONT,
}

impl Ctx<'_> {
    fn s(&self, v: i32) -> i32 {
        v * self.dpi / 96
    }

    /// A numbered heading: round badge, bold label, muted hint underneath.
    #[allow(clippy::too_many_arguments)]
    unsafe fn heading(
        &self,
        x: i32,
        y: i32,
        right: i32,
        n: usize,
        label: &str,
        detail: &str,
        colour: u32,
    ) {
        let p = &self.palette;
        let d = self.s(24);
        let by = y + self.s(9);
        self.canvas
            .round_rect(x, by, d, d, d as f32 / 2.0, p.badge, 1.0);
        let badge = RECT {
            left: x,
            top: by,
            right: x + d,
            bottom: by + d,
        };
        text(
            self.hdc,
            self.theme,
            self.number,
            &n.to_string(),
            badge,
            p.badge_text,
            DT_CENTER,
        );
        let lx = x + self.s(36);
        let label_rect = RECT {
            left: lx,
            top: y + self.s(3),
            right,
            bottom: y + self.s(22),
        };
        text(
            self.hdc, self.theme, self.step, label, label_rect, colour, DT_LEFT,
        );
        let detail_rect = RECT {
            left: lx,
            top: y + self.s(21),
            right,
            bottom: y + self.s(39),
        };
        text(
            self.hdc,
            self.theme,
            self.hint,
            detail,
            detail_rect,
            p.muted,
            DT_LEFT,
        );
    }
}

unsafe fn draw(hwnd: HWND, hdc: HDC, c: &Canvas) {
    let dpi = GetDpiForWindow(hwnd) as i32;
    let s = |v: i32| v * dpi / 96;
    let palette = palette(theme::is_dark());
    let w = c.width;
    if !GLASS.load(Ordering::SeqCst) {
        c.rect(0, 0, c.width, c.height, palette.background, 1.0);
    }
    let guard = PAIR.lock().unwrap();
    let Some(info) = guard.as_ref() else {
        return;
    };
    let theme = OpenThemeData(hwnd, wide("WINDOW").as_ptr());
    let title = font(s(20), 600);
    let body = font(s(13), 400);
    let cx = Ctx {
        hdc,
        theme,
        canvas: c,
        palette,
        dpi,
        step: font(s(14), 600),
        hint: font(s(12), 400),
        number: font(s(12), 700),
    };
    let p = &cx.palette;

    // Header: logo, title, one-line summary.
    draw_logo(hdc, s(24), s(20), s(40));
    let (tx, right) = (s(76), w - s(24));
    let r = RECT {
        left: tx,
        top: s(18),
        right,
        bottom: s(42),
    };
    text(hdc, theme, title, "Pair a device", r, p.text, DT_LEFT);
    let r = RECT {
        left: tx,
        top: s(42),
        right,
        bottom: s(62),
    };
    text(
        hdc,
        theme,
        body,
        "Two scans with your iPhone or iPad, then trust the certificate",
        r,
        p.muted,
        DT_LEFT,
    );

    // Two columns: 1. get the shortcuts (Camera app), 2. pair (SyncTa Pair).
    let top = s(80);
    let column_h = s(292);
    let radius = s(12) as f32;
    let (lx, lw) = (s(16), s(216));
    let (rx, rw) = (s(248), w - s(264));
    c.round_rect(lx, top, lw, column_h, s(8) as f32, p.card, p.card_alpha);
    c.round_rect(rx, top, rw, column_h, s(8) as f32, p.card, p.card_alpha);
    let (small, big, qr_top) = (s(160), s(220), top + s(58));

    cx.heading(
        lx + s(12),
        top + s(8),
        lx + lw - s(8),
        1,
        "Get the shortcuts  \u{2197}",
        "Scan with the Camera app",
        p.link,
    );
    draw_qr(
        c,
        &info.shortcuts,
        lx + (lw - small) / 2,
        qr_top + (big - small) / 2,
        small,
        radius,
        p.qr_border_alpha,
    );
    *LINK.lock().unwrap() = RECT {
        left: lx,
        top,
        right: lx + lw,
        bottom: top + column_h,
    };

    cx.heading(
        rx + s(12),
        top + s(8),
        rx + rw - s(8),
        2,
        "Pair",
        "Scan with SyncTa Pair, tap Allow",
        p.text,
    );
    draw_qr(
        c,
        &info.pairing,
        rx + (rw - big) / 2,
        qr_top,
        big,
        radius,
        p.qr_border_alpha,
    );

    // Steps 3 and 4: install and trust the certificate.
    let (row, pad) = (s(42), s(6));
    let steps_top = top + column_h + s(12);
    let steps_h = row * TRUST_STEPS.len() as i32 + 2 * pad;
    c.round_rect(
        s(16),
        steps_top,
        w - s(32),
        steps_h,
        s(8) as f32,
        p.card,
        p.card_alpha,
    );
    for (i, (label, detail)) in TRUST_STEPS.iter().enumerate() {
        cx.heading(
            s(28),
            steps_top + pad + i as i32 * row,
            w - s(28),
            i + 3,
            label,
            detail,
            p.text,
        );
    }

    // Footer: where Apple devices connect, and a reminder that the pairing code is a key.
    let fy = steps_top + steps_h + s(8);
    let footer = format!("{}  \u{00B7}  Keep the pairing code private", info.address);
    let r = RECT {
        left: s(24),
        top: fy,
        right: w - s(24),
        bottom: fy + s(20),
    };
    text(hdc, theme, cx.hint, &footer, r, p.muted, DT_CENTER);

    for f in [title, body, cx.step, cx.hint, cx.number] {
        DeleteObject(f as _);
    }
    if theme != 0 {
        CloseThemeData(theme);
    }
}

unsafe fn paint(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);
    let params = BP_PAINTPARAMS {
        cbSize: std::mem::size_of::<BP_PAINTPARAMS>() as u32,
        dwFlags: BPPF_ERASE,
        prcExclude: null(),
        pBlendFunction: null(),
    };
    let mut mem: HDC = null_mut();
    let buffer = BeginBufferedPaint(hdc, &client, BPBF_TOPDOWNDIB, &params, &mut mem);
    if buffer != 0 {
        let mut bits: *mut RGBQUAD = null_mut();
        let mut row = 0;
        if GetBufferedPaintBits(buffer, &mut bits, &mut row) >= 0 && !bits.is_null() {
            let canvas = Canvas {
                px: bits as *mut u32,
                stride: row as usize,
                width: client.right,
                height: client.bottom,
            };
            draw(hwnd, mem, &canvas);
        }
        EndBufferedPaint(buffer, 1);
    }
    EndPaint(hwnd, &ps);
}

fn in_link(x: i32, y: i32) -> bool {
    let r = *LINK.lock().unwrap();
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    const VK_ESCAPE: usize = 0x1B;
    match msg {
        WM_PAINT => {
            paint(hwnd);
            0
        }
        WM_ERASEBKGND => 1,
        WM_SETCURSOR if (lparam & 0xFFFF) as u32 == HTCLIENT => {
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            ScreenToClient(hwnd, &mut pt);
            if in_link(pt.x, pt.y) {
                SetCursor(LoadCursorW(null_mut(), IDC_HAND));
                1
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_LBUTTONUP => {
            let (x, y) = (
                (lparam & 0xFFFF) as i16 as i32,
                ((lparam >> 16) & 0xFFFF) as i16 as i32,
            );
            if in_link(x, y) {
                shell_open(SHORTCUTS_URL, None);
            }
            0
        }
        WM_KEYDOWN if wparam == VK_ESCAPE => {
            DestroyWindow(hwnd);
            0
        }
        WM_SETTINGCHANGE if theme::is_theme_change(lparam) => {
            apply_theme(hwnd);
            InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_DPICHANGED => {
            let r = &*(lparam as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            HWND_PAIR.store(0, Ordering::SeqCst);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
