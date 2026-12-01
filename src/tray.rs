//! Tray icon, menu, notifications and the native pairing window (Windows only).
//!
//! The UI runs on the main thread with a plain Win32 message loop; the HTTPS server runs on a
//! background thread and reports arrivals through `events`, which wakes this loop.

use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::Mutex;

use anyhow::Result;
use windows_sys::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    SelectObject, SetBkMode, SetTextColor, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, FF_SWISS, OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
    VARIABLE_PITCH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForSystem, GetDpiForWindow, SetProcessDpiAwarenessContext,
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows_sys::Win32::UI::Shell::{
    ExtractIconExW, ShellExecuteW, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP,
    NIF_TIP, NIIF_LARGE_ICON, NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_BALLOONUSERCLICK, NIN_SELECT, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos, GetMessageW,
    GetSystemMetrics, LoadCursorW, MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterWindowMessageW, SetForegroundWindow, SetWindowPos, ShowWindow, TrackPopupMenu,
    TranslateMessage, HICON, IDC_ARROW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION,
    MB_YESNO, MF_CHECKED, MF_GRAYED, MF_SEPARATOR, MF_STRING, MSG, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOWNORMAL, TPM_BOTTOMALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON,
    WM_APP, WM_CLOSE, WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_NULL, WM_PAINT, WNDCLASSW,
    WS_CAPTION, WS_MINIMIZEBOX, WS_OVERLAPPED, WS_SYSMENU,
};

use crate::config;
use crate::events::{self, Event};
use crate::install;

/// NIN_SELECT | NINF_KEY: tray icon activated with the keyboard (not exported by windows-sys).
const NIN_KEYSELECT: u32 = NIN_SELECT | 0x1;

const WM_TRAY: u32 = WM_APP + 1;
const WM_EVENTS: u32 = WM_APP + 2;
const WM_SHOW_PAIR: u32 = WM_APP + 3;

const TRAY_CLASS: &str = "SyncTa.Tray";
const PAIR_CLASS: &str = "SyncTa.Pair";

const ID_PAIR: usize = 1;
const ID_OPEN: usize = 2;
const ID_COPY_ADDRESS: usize = 3;
const ID_SIGN_IN: usize = 10;
const ID_CLIPBOARD: usize = 11;
const ID_NOTIFICATIONS: usize = 12;
const ID_CONTEXT_MENU: usize = 13;
const ID_START_MENU: usize = 14;
const ID_WIN11_MENU: usize = 15;
const ID_REMOVE: usize = 20;
const ID_QUIT: usize = 21;

static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static PAIR_HWND: AtomicIsize = AtomicIsize::new(0);
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static SMALL_ICON: AtomicIsize = AtomicIsize::new(0);
static LARGE_ICON: AtomicIsize = AtomicIsize::new(0);
static LAST_FILE: Mutex<Option<PathBuf>> = Mutex::new(None);
static PAIR: Mutex<Option<PairInfo>> = Mutex::new(None);

struct PairInfo {
    modules: Vec<bool>,
    width: usize,
    address: String,
    fingerprint: String,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn copy_into(dst: &mut [u16], s: &str) {
    let src: Vec<u16> = s.encode_utf16().take(dst.len() - 1).collect();
    dst[..src.len()].copy_from_slice(&src);
    dst[src.len()] = 0;
}

fn hwnd_of(a: &AtomicIsize) -> HWND {
    a.load(Ordering::SeqCst) as HWND
}

fn message_box(text: &str, flags: u32) -> i32 {
    unsafe {
        MessageBoxW(
            hwnd_of(&TRAY_HWND),
            wide(text).as_ptr(),
            wide("SyncTa").as_ptr(),
            flags,
        )
    }
}

/// Run the tray app. If SyncTa is already running, ask that instance to show the pairing window.
pub fn run(show_pair: bool) -> Result<()> {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _mutex = CreateMutexW(null(), 0, wide("Local\\SyncTa.App").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let other = FindWindowW(wide(TRAY_CLASS).as_ptr(), null());
            if !other.is_null() {
                PostMessageW(other, WM_SHOW_PAIR, 0, 0);
            }
            return Ok(());
        }

        crate::server::start_in_background();

        let hinst = GetModuleHandleW(null());
        let tray_class = wide(TRAY_CLASS);
        let pair_class = wide(PAIR_CLASS);
        let mut wc: WNDCLASSW = std::mem::zeroed();
        wc.hInstance = hinst;
        wc.lpfnWndProc = Some(tray_proc);
        wc.lpszClassName = tray_class.as_ptr();
        RegisterClassW(&wc);
        wc.lpfnWndProc = Some(pair_proc);
        wc.lpszClassName = pair_class.as_ptr();
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.hIcon = load_icons();
        RegisterClassW(&wc);

        let hwnd = CreateWindowExW(
            0,
            tray_class.as_ptr(),
            wide("SyncTa").as_ptr(),
            WS_OVERLAPPED,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        TRAY_HWND.store(hwnd as isize, Ordering::SeqCst);
        TASKBAR_CREATED.store(
            RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
            Ordering::SeqCst,
        );
        add_icon(hwnd);
        events::set_listener(|| {
            PostMessageW(hwnd_of(&TRAY_HWND), WM_EVENTS, 0, 0);
        });
        if show_pair {
            PostMessageW(hwnd, WM_SHOW_PAIR, 0, 0);
        }

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        remove_icon(hwnd);
    }
    Ok(())
}

/// The app icon embedded in SyncTa.exe (small for the tray, large for notifications).
unsafe fn load_icons() -> HICON {
    let exe = wide(
        &std::env::current_exe()
            .unwrap_or_default()
            .to_string_lossy(),
    );
    let (mut large, mut small): (HICON, HICON) = (null_mut(), null_mut());
    ExtractIconExW(exe.as_ptr(), 0, &mut large, &mut small, 1);
    SMALL_ICON.store(small as isize, Ordering::SeqCst);
    LARGE_ICON.store(large as isize, Ordering::SeqCst);
    large
}

unsafe fn icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid
}

unsafe fn add_icon(hwnd: HWND) {
    let mut nid = icon_data(hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = hwnd_of(&SMALL_ICON) as HICON;
    copy_into(
        &mut nid.szTip,
        "SyncTa: ready for your iPhone, iPad and Mac",
    );
    Shell_NotifyIconW(NIM_ADD, &nid);
    nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    Shell_NotifyIconW(NIM_SETVERSION, &nid);
}

unsafe fn remove_icon(hwnd: HWND) {
    let nid = icon_data(hwnd);
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

fn notify(title: &str, text: &str) {
    if !config::current().notifications {
        return;
    }
    unsafe {
        let mut nid = icon_data(hwnd_of(&TRAY_HWND));
        nid.uFlags = NIF_INFO;
        copy_into(&mut nid.szInfoTitle, title);
        copy_into(&mut nid.szInfo, text);
        nid.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON | NIIF_RESPECT_QUIET_TIME;
        nid.hBalloonIcon = hwnd_of(&LARGE_ICON) as HICON;
        Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn shell_open(file: &str, params: Option<&str>) {
    let file = wide(file);
    let params = params.map(wide);
    unsafe {
        ShellExecuteW(
            null_mut(),
            wide("open").as_ptr(),
            file.as_ptr(),
            params.as_ref().map_or(null(), |p| p.as_ptr()),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

fn handle_events() {
    for event in events::drain() {
        match event {
            Event::FileReceived(path) => {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                *LAST_FILE.lock().unwrap() = Some(path);
                notify(
                    "File received",
                    &format!("{name}\nClick to show it in Downloads."),
                );
            }
            Event::ClipboardReceived { chars } => notify(
                "Clipboard updated",
                &format!("{chars} characters from your Apple device are ready to paste."),
            ),
        }
    }
}

unsafe extern "system" fn tray_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TRAY => {
            match (lparam & 0xFFFF) as u32 {
                WM_CONTEXTMENU | NIN_SELECT | NIN_KEYSELECT => show_menu(hwnd),
                NIN_BALLOONUSERCLICK => {
                    if let Some(path) = LAST_FILE.lock().unwrap().clone() {
                        shell_open(
                            "explorer.exe",
                            Some(&format!("/select,\"{}\"", path.display())),
                        );
                    }
                }
                _ => {}
            }
            0
        }
        WM_EVENTS => {
            handle_events();
            0
        }
        WM_SHOW_PAIR => {
            show_pair_window();
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::SeqCst) => {
            add_icon(hwnd); // Explorer restarted: put the icon back
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe fn show_menu(hwnd: HWND) {
    let cfg = config::current();
    let menu = CreatePopupMenu();
    let add = |id: usize, text: &str, checked: Option<bool>| {
        let flags = MF_STRING | if checked == Some(true) { MF_CHECKED } else { 0 };
        AppendMenuW(menu, flags, id, wide(text).as_ptr());
    };
    let header = format!(
        "SyncTa {} · {}",
        env!("CARGO_PKG_VERSION"),
        config::mdns_name()
    );
    AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, wide(&header).as_ptr());
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(ID_PAIR, "Pair a device…", None);
    add(ID_OPEN, "Open received files", None);
    add(ID_COPY_ADDRESS, "Copy address", None);
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(
        ID_SIGN_IN,
        "Start at sign-in",
        Some(install::sign_in_enabled()),
    );
    add(
        ID_CLIPBOARD,
        "Share clipboard with Apple devices",
        Some(cfg.share_clipboard),
    );
    add(
        ID_NOTIFICATIONS,
        "Show notifications",
        Some(cfg.notifications),
    );
    let win11 = install::win11_menu_enabled();
    let flags = MF_STRING
        | if win11 { MF_CHECKED } else { 0 }
        | if install::win11_menu_available() || win11 {
            0
        } else {
            MF_GRAYED
        };
    AppendMenuW(
        menu,
        flags,
        ID_WIN11_MENU,
        wide("Right-click \"CopyTa\" (Windows 11 menu)").as_ptr(),
    );
    add(
        ID_CONTEXT_MENU,
        "Right-click \"CopyTa\" (classic menu)",
        Some(install::context_menu_enabled()),
    );
    add(
        ID_START_MENU,
        "Start menu shortcut",
        Some(install::start_menu_enabled()),
    );
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    add(ID_REMOVE, "Remove from Windows…", None);
    add(ID_QUIT, "Quit SyncTa", None);

    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(menu);
    if let Err(e) = run_command(hwnd, cmd as usize) {
        message_box(&format!("Something went wrong:\n{e}"), MB_ICONERROR);
    }
}

fn run_command(hwnd: HWND, cmd: usize) -> Result<()> {
    match cmd {
        ID_PAIR => show_pair_window(),
        ID_OPEN => shell_open(&config::current().receive_dir.to_string_lossy(), None),
        ID_COPY_ADDRESS => {
            let cfg = config::current();
            crate::clipboard::write_text(&format!(
                "https://{}:{}",
                config::mdns_name(),
                cfg.https_port
            ))?;
        }
        ID_SIGN_IN => install::set_sign_in(!install::sign_in_enabled())?,
        ID_CLIPBOARD => {
            config::update(|c| c.share_clipboard = !c.share_clipboard)?;
        }
        ID_NOTIFICATIONS => {
            config::update(|c| c.notifications = !c.notifications)?;
        }
        ID_CONTEXT_MENU => install::set_context_menu(!install::context_menu_enabled())?,
        ID_START_MENU => install::set_start_menu(!install::start_menu_enabled())?,
        ID_WIN11_MENU => {
            let turn_on = !install::win11_menu_enabled();
            install::set_win11_menu(turn_on)?;
            if turn_on {
                message_box(
                    "Done. Right-click any file and choose \"CopyTa to iPhone / Mac\" in the Windows 11 menu.\n\n\
                     If it doesn't appear yet, sign out and back in (or restart File Explorer).",
                    MB_ICONINFORMATION,
                );
            }
        }
        ID_REMOVE => {
            let question = "Remove SyncTa from this computer?\n\nThis removes the sign-in entry, the right-click \
                            item and the Start menu shortcut, then quits. Afterwards you can delete the \
                            SyncTa folder.";
            if message_box(question, MB_YESNO | MB_ICONQUESTION) == IDYES {
                install::remove_all()?;
                let exe_dir = std::env::current_exe()?
                    .parent()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default();
                message_box(
                    &format!(
                        "Removed. You can now delete {exe_dir}.\n\nYour settings and certificates are in {} \
                         (delete that folder too to forget all pairings).",
                        config::config_dir().display()
                    ),
                    MB_ICONINFORMATION,
                );
                unsafe { DestroyWindow(hwnd) };
            }
        }
        ID_QUIT => unsafe {
            DestroyWindow(hwnd);
        },
        _ => {}
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Pairing window: draws the QR code natively (no browser).
// ---------------------------------------------------------------------------------------------

fn pair_info() -> Result<PairInfo> {
    let cfg = config::current();
    let ca = std::fs::read(config::config_dir().join("tls").join("ca.cer"))?;
    let fingerprint = crate::tls::fingerprint(&ca);
    let payload = crate::setup::pairing_payload(&cfg, &fingerprint).to_string();
    let code =
        qrcode::QrCode::new(payload.as_bytes()).map_err(|e| anyhow::anyhow!("QR code: {e:?}"))?;
    let modules = code
        .to_colors()
        .into_iter()
        .map(|c| c == qrcode::Color::Dark)
        .collect();
    Ok(PairInfo {
        modules,
        width: code.width(),
        address: format!("{}:{}", config::mdns_name(), cfg.https_port),
        fingerprint,
    })
}

const PAIR_W: i32 = 440;
const PAIR_H: i32 = 590;

fn show_pair_window() {
    unsafe {
        let existing = hwnd_of(&PAIR_HWND);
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
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: PAIR_W * dpi / 96,
            bottom: PAIR_H * dpi / 96,
        };
        AdjustWindowRectEx(&mut rect, style, 0, 0);
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;
        let hwnd = CreateWindowExW(
            0,
            wide(PAIR_CLASS).as_ptr(),
            wide("Pair a device - SyncTa").as_ptr(),
            style,
            x,
            y,
            w,
            h,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null()),
            null(),
        );
        PAIR_HWND.store(hwnd as isize, Ordering::SeqCst);
        ShowWindow(hwnd, SW_SHOWNORMAL);
        SetForegroundWindow(hwnd);
    }
}

/// COLORREF from #RRGGBB.
const fn rgb(hex: u32) -> u32 {
    ((hex & 0xFF) << 16) | (hex & 0xFF00) | ((hex >> 16) & 0xFF)
}

unsafe fn font(px: i32, weight: i32) -> isize {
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
    ) as isize
}

unsafe fn draw_text(hdc: windows_sys::Win32::Graphics::Gdi::HDC, text: &str, rect: &mut RECT) {
    let mut w: Vec<u16> = text.encode_utf16().collect();
    DrawTextW(
        hdc,
        w.as_mut_ptr(),
        w.len() as i32,
        rect,
        DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
    );
}

unsafe fn paint_pair(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc = BeginPaint(hwnd, &mut ps);
    let dpi = GetDpiForWindow(hwnd) as i32;
    let s = |v: i32| v * dpi / 96;
    let mut client: RECT = std::mem::zeroed();
    GetClientRect(hwnd, &mut client);

    let white = CreateSolidBrush(rgb(0xFFFFFF));
    let dark = CreateSolidBrush(rgb(0x0F172A));
    FillRect(hdc, &client, white);
    SetBkMode(hdc, TRANSPARENT as _);

    let title = font(s(24), 600);
    let body = font(s(15), 400);
    let small = font(s(12), 400);

    let left = s(32);
    let right = client.right - s(32);
    let mut r = RECT {
        left,
        top: s(24),
        right,
        bottom: s(64),
    };
    SelectObject(hdc, title as _);
    SetTextColor(hdc, rgb(0x0F172A));
    draw_text(hdc, "Pair a device", &mut r);

    if let Some(info) = PAIR.lock().unwrap().as_ref() {
        let quiet = 2;
        let cells = (info.width + 2 * quiet) as i32;
        let size = s(320);
        let cell = (size / cells).max(1);
        let size = cell * cells;
        let ox = (client.right - size) / 2;
        let oy = s(76);
        for (i, &is_dark) in info.modules.iter().enumerate() {
            if is_dark {
                let (cx, cy) = (
                    (i % info.width) as i32 + quiet as i32,
                    (i / info.width) as i32 + quiet as i32,
                );
                let m = RECT {
                    left: ox + cx * cell,
                    top: oy + cy * cell,
                    right: ox + (cx + 1) * cell,
                    bottom: oy + (cy + 1) * cell,
                };
                FillRect(hdc, &m, dark);
            }
        }

        let mut r = RECT {
            left,
            top: oy + size + s(16),
            right,
            bottom: client.bottom,
        };
        SelectObject(hdc, body as _);
        SetTextColor(hdc, rgb(0x0F172A));
        draw_text(
            hdc,
            "1. On your iPhone or iPad, run the SyncTa Pair shortcut and scan this code.\n\
             2. When asked, install and trust the SyncTa certificate.\n\
             Your other Apple devices are paired through iCloud.",
            &mut r,
        );
        let mut r = RECT {
            left,
            top: client.bottom - s(64),
            right,
            bottom: client.bottom - s(12),
        };
        SelectObject(hdc, small as _);
        SetTextColor(hdc, rgb(0x475569));
        let fp: String = info.fingerprint.chars().take(23).collect();
        draw_text(
            hdc,
            &format!(
                "Address: {}   Certificate: {fp}…\nThis code is the key to this computer's clipboard and files. Keep it private.",
                info.address
            ),
            &mut r,
        );
    }

    for obj in [title, body, small, white as isize, dark as isize] {
        DeleteObject(obj as _);
    }
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn pair_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_pair(hwnd);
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
            PAIR_HWND.store(0, Ordering::SeqCst);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
