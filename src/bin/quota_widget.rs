#![windows_subsystem = "windows"]

use core::ffi::c_void;
use quota_widget::model::{QuotaSnapshot, ToolQuota, ToolStatus, WindowQuota};
use quota_widget::store::{
    clamp_zoom, normalize_font, round_zoom, WidgetConfig, DEFAULT_FONT, FONT_CHOICES, ZOOM_MIN,
};
use quota_widget::{fetch_selected, time};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
};
use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWCP_ROUND, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateFontW, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, EnumFontFamiliesExW, GdiFlush, GetDC, GetMonitorInfoW,
    InvalidateRect, MonitorFromPoint, ReleaseDC, SelectObject, SetBkMode, SetTextColor, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET,
    DEFAULT_PITCH, DIB_RGB_COLORS, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE,
    DT_VCENTER, FF_DONTCARE, FW_NORMAL, FW_SEMIBOLD, HBITMAP, HDC, HFONT, HGDIOBJ, LOGFONTW,
    MONITORINFO, MONITOR_DEFAULTTONEAREST, OUT_DEFAULT_PRECIS, PAINTSTRUCT, RGBQUAD, SRCCOPY,
    TEXTMETRICW, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_READ, KEY_WRITE, REG_DWORD, REG_SZ,
};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::HiDpi::{
    GetDpiForMonitor, GetDpiForSystem, GetDpiForWindow, GetSystemMetricsForDpi,
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconGetRect, Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP,
    NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NINF_KEY, NIN_SELECT, NOTIFYICONDATAW,
    NOTIFYICONDATAW_0, NOTIFYICONIDENTIFIER,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetCursorPos, GetForegroundWindow,
    GetMessageW, GetSystemMetrics, GetWindowLongPtrW, GetWindowRect, KillTimer, LoadCursorW,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SendMessageW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow,
    TrackPopupMenu, TranslateMessage, CS_HREDRAW, CS_VREDRAW, GWL_EXSTYLE, HTCAPTION, HWND_TOPMOST,
    ICONINFO, IDC_ARROW, IDC_HAND, IDC_SIZENWSE, MA_NOACTIVATE, MF_CHECKED, MF_GRAYED, MF_POPUP,
    MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG, SM_CXSMICON, SM_CXVIRTUALSCREEN, SM_CYSMICON,
    SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WA_INACTIVE, WM_ACTIVATE, WM_APP, WM_CAPTURECHANGED, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_DPICHANGED, WM_EXITSIZEMOVE, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_NCLBUTTONDOWN, WM_NULL, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WM_SETTINGCHANGE, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

const WINDOW_CLASS: &str = "QuotaWidgetWindow";
const SINGLETON_MUTEX: &str = "Local\\QuotaWidgetSingleton";
const TRAY_ICON_ID: u32 = 1;

const CARD_W: f32 = 276.0;
const HEADER_H: f32 = 42.0;
const SECTION_H: f32 = 66.0;
const BOTTOM_PAD: f32 = 4.0;
const SHOT_MARGIN: f32 = 10.0;

fn card_height(shown_count: usize) -> f32 {
    HEADER_H + shown_count.clamp(1, 3) as f32 * SECTION_H + BOTTOM_PAD
}

fn shown_indices(shown: [bool; 3]) -> Vec<usize> {
    let idxs: Vec<usize> = (0..3).filter(|&i| shown[i]).collect();
    if idxs.is_empty() {
        vec![0]
    } else {
        idxs
    }
}

const RELOAD_X0: f32 = 216.0;
const RELOAD_Y0: f32 = 10.0;
const RELOAD_X1: f32 = 236.0;
const RELOAD_Y1: f32 = 30.0;

const PIN_X0: f32 = 240.0;
const PIN_Y0: f32 = 10.0;
const PIN_X1: f32 = 260.0;
const PIN_Y1: f32 = 30.0;

const WM_APP_DATA_READY: u32 = WM_APP + 1;
const WM_APP_TRAY: u32 = WM_APP + 2;
const WM_APP_SHOW_POPUP: u32 = WM_APP + 3;
const WM_MOUSELEAVE: u32 = 0x02A3;
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

const TIMER_REFRESH: usize = 1;
const TIMER_RESET: usize = 2;
const TIMER_TICK: usize = 3;

const REFRESH_INTERVAL_MS: u32 = 5 * 60 * 1000;
const TICK_INTERVAL_MS: u32 = 60 * 1000;
const BLUR_DEBOUNCE_MS: u64 = 350;
const MAX_RESET_TIMER_SECS: i64 = 7 * 86_400;

const CMD_REFRESH: u32 = 1001;
const CMD_PIN: u32 = 1002;
const CMD_AUTOSTART: u32 = 1003;
const CMD_QUIT: u32 = 1004;
const CMD_SHOW_CODEX: u32 = 1005;
const CMD_SHOW_AGY: u32 = 1006;
const CMD_SHOW_CLAUDE: u32 = 1007;
const CMD_NOTIFY: u32 = 1008;
const CMD_LANG_EN: u32 = 1009;
const CMD_LANG_VI: u32 = 1010;
const CMD_ZOOM_80: u32 = 1011;
const CMD_ZOOM_100: u32 = 1012;
const CMD_ZOOM_125: u32 = 1013;
const CMD_ZOOM_150: u32 = 1014;
const CMD_ZOOM_200: u32 = 1015;
const CMD_FONT_BASE: u32 = 1020;

const ZOOM_PRESETS: &[(u32, f32, &str)] = &[
    (CMD_ZOOM_80, 0.8, "80%"),
    (CMD_ZOOM_100, 1.0, "100%"),
    (CMD_ZOOM_125, 1.25, "125%"),
    (CMD_ZOOM_150, 1.5, "150%"),
    (CMD_ZOOM_200, 2.0, "200%"),
];

const GRIP_SIZE: f32 = 16.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Lang {
    En,
    Vi,
}

impl Lang {
    fn from_code(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "en" => Some(Self::En),
            "vi" => Some(Self::Vi),
            _ => None,
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }
}

fn lang_from_lcid(lang_id: u16) -> Lang {
    if (lang_id & 0x03FF) == 0x2A {
        Lang::Vi
    } else {
        Lang::En
    }
}

fn detect_system_lang() -> Lang {
    lang_from_lcid(unsafe { GetUserDefaultUILanguage() })
}

fn resolve_lang(cli: Option<Lang>, cfg: &WidgetConfig) -> Lang {
    cli.or_else(|| cfg.lang.as_deref().and_then(Lang::from_code))
        .unwrap_or_else(detect_system_lang)
}

const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE_NAME: &str = "QuotaWidget";
const THEME_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const THEME_VALUE_NAME: &str = "AppsUseLightTheme";
const TASKBAR_THEME_VALUE_NAME: &str = "SystemUsesLightTheme";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ThemeKind {
    Dark,
    Light,
}

#[derive(Clone, Copy)]
struct Rgb(u8, u8, u8);

impl Rgb {
    fn to_dib(self) -> u32 {
        ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | (self.2 as u32)
    }

    fn to_colorref(self) -> COLORREF {
        ((self.2 as u32) << 16) | ((self.1 as u32) << 8) | (self.0 as u32)
    }
}

struct Palette {
    matte: Rgb,
    bg: Rgb,
    border: Rgb,
    divider: Rgb,
    text: Rgb,
    muted: Rgb,
    track: Rgb,
    badge_bg: Rgb,
    green: Rgb,
    amber: Rgb,
    red: Rgb,
    dark_mode: bool,
}

impl Palette {
    fn for_theme(kind: ThemeKind) -> Self {
        match kind {
            ThemeKind::Dark => Self {
                matte: Rgb(0, 0, 0),
                bg: Rgb(0, 0, 0),
                border: Rgb(40, 40, 40),
                divider: Rgb(30, 30, 30),
                text: Rgb(240, 242, 246),
                muted: Rgb(150, 156, 168),
                track: Rgb(36, 36, 36),
                badge_bg: Rgb(18, 18, 18),
                green: Rgb(52, 199, 89),
                amber: Rgb(245, 166, 35),
                red: Rgb(235, 77, 61),
                dark_mode: true,
            },
            ThemeKind::Light => Self {
                matte: Rgb(229, 232, 238),
                bg: Rgb(250, 251, 253),
                border: Rgb(214, 219, 228),
                divider: Rgb(232, 235, 241),
                text: Rgb(26, 29, 36),
                muted: Rgb(104, 112, 126),
                track: Rgb(226, 230, 237),
                badge_bg: Rgb(238, 241, 246),
                green: Rgb(24, 158, 70),
                amber: Rgb(204, 128, 12),
                red: Rgb(214, 52, 42),
                dark_mode: false,
            },
        }
    }

    fn bar_color(&self, left_pct: u8) -> Rgb {
        if left_pct > 50 {
            self.green
        } else if left_pct >= 20 {
            self.amber
        } else {
            self.red
        }
    }
}

struct CliArgs {
    shot: Option<PathBuf>,
    theme: Option<ThemeKind>,
    scale: Option<f32>,
    pos: Option<(i32, i32)>,
    pinned: bool,
    hide: Option<[bool; 3]>,
    lang: Option<Lang>,
    zoom: Option<f32>,
    font: Option<&'static str>,
}

fn parse_hide_list(list: &str) -> [bool; 3] {
    let mut shown = [true, true, true];
    for part in list.split(',') {
        match part.trim().to_ascii_lowercase().as_str() {
            "codex" => shown[0] = false,
            "agy" => shown[1] = false,
            "claude" => shown[2] = false,
            _ => {}
        }
    }
    if !shown[0] && !shown[1] && !shown[2] {
        shown[0] = true;
    }
    shown
}

fn parse_args() -> CliArgs {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = CliArgs {
        shot: None,
        theme: None,
        scale: None,
        pos: None,
        pinned: false,
        hide: None,
        lang: None,
        zoom: None,
        font: None,
    };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--shot" => {
                if let Some(p) = args.get(i + 1) {
                    out.shot = Some(PathBuf::from(p));
                    i += 1;
                }
            }
            "--theme" => {
                if let Some(t) = args.get(i + 1) {
                    out.theme = match t.to_ascii_lowercase().as_str() {
                        "dark" => Some(ThemeKind::Dark),
                        "light" => Some(ThemeKind::Light),
                        _ => None,
                    };
                    i += 1;
                }
            }
            "--scale" => {
                if let Some(s) = args.get(i + 1) {
                    if let Ok(v) = s.parse::<f32>() {
                        if v.is_finite() {
                            out.scale = Some(v.clamp(0.5, 4.0));
                        }
                    }
                    i += 1;
                }
            }
            "--zoom" => {
                if let Some(z) = args.get(i + 1) {
                    if let Ok(v) = z.parse::<f32>() {
                        if v.is_finite() {
                            out.zoom = Some(round_zoom(v));
                        }
                    }
                    i += 1;
                }
            }
            "--font" => {
                if let Some(f) = args.get(i + 1) {
                    out.font = normalize_font(f);
                    i += 1;
                }
            }
            "--pos" => {
                if let Some(p) = args.get(i + 1) {
                    if let Some((xs, ys)) = p.split_once(',') {
                        if let (Ok(x), Ok(y)) = (xs.trim().parse::<i32>(), ys.trim().parse::<i32>())
                        {
                            out.pos = Some((x, y));
                        }
                    }
                    i += 1;
                }
            }
            "--pinned" => {
                out.pinned = true;
            }
            "--hide" => {
                if let Some(list) = args.get(i + 1) {
                    out.hide = Some(parse_hide_list(list));
                    i += 1;
                }
            }
            "--lang" => {
                if let Some(l) = args.get(i + 1) {
                    out.lang = Lang::from_code(l);
                    i += 1;
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

fn detect_theme_value(value_name: &str) -> ThemeKind {
    let subkey = wide(THEME_KEY_PATH);
    let val_name = wide(value_name);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return ThemeKind::Dark;
        }
        let mut data: u32 = 0;
        let mut data_size: u32 = std::mem::size_of::<u32>() as u32;
        let mut val_type: u32 = 0;
        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut val_type,
            (&mut data as *mut u32).cast::<u8>(),
            &mut data_size,
        );
        RegCloseKey(hkey);
        if res == 0 && val_type == REG_DWORD {
            if data == 1 {
                ThemeKind::Light
            } else {
                ThemeKind::Dark
            }
        } else {
            ThemeKind::Dark
        }
    }
}

fn detect_system_theme() -> ThemeKind {
    detect_theme_value(THEME_VALUE_NAME)
}

fn detect_taskbar_theme() -> ThemeKind {
    detect_theme_value(TASKBAR_THEME_VALUE_NAME)
}

fn is_autostart_enabled() -> bool {
    let subkey = wide(RUN_KEY_PATH);
    let val_name = wide(RUN_VALUE_NAME);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return false;
        }
        let mut data_size: u32 = 0;
        let mut val_type: u32 = 0;
        let res = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            std::ptr::null_mut(),
            &mut val_type,
            std::ptr::null_mut(),
            &mut data_size,
        );
        RegCloseKey(hkey);
        res == 0 && val_type == REG_SZ && data_size > 2
    }
}

fn set_autostart(enabled: bool) {
    let subkey = wide(RUN_KEY_PATH);
    let val_name = wide(RUN_VALUE_NAME);
    let mut hkey: HKEY = std::ptr::null_mut();
    unsafe {
        let rc = RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_WRITE, &mut hkey);
        let rc = if rc != 0 {
            RegCreateKeyW(HKEY_CURRENT_USER, subkey.as_ptr(), &mut hkey)
        } else {
            rc
        };
        if rc != 0 {
            return;
        }
        if enabled {
            if let Ok(exe) = std::env::current_exe() {
                let mut cmd: Vec<u16> = Vec::new();
                cmd.push(b'"' as u16);
                let mut exe_w = wide_os(exe.as_os_str());
                exe_w.pop();
                cmd.extend_from_slice(&exe_w);
                cmd.push(b'"' as u16);
                cmd.push(0);
                let byte_len = (cmd.len() * 2) as u32;
                let _ = RegSetValueExW(
                    hkey,
                    val_name.as_ptr(),
                    0,
                    REG_SZ,
                    cmd.as_ptr().cast::<u8>(),
                    byte_len,
                );
            }
        } else {
            let _ = RegDeleteValueW(hkey, val_name.as_ptr());
        }
        RegCloseKey(hkey);
    }
}

fn blend_pixel(dst: u32, src: Rgb, alpha: f32) -> u32 {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.001 {
        return dst;
    }
    if a >= 0.999 {
        return src.to_dib();
    }
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let r = (dr + (src.0 as f32 - dr) * a).round() as u32;
    let g = (dg + (src.1 as f32 - dg) * a).round() as u32;
    let b = (db + (src.2 as f32 - db) * a).round() as u32;
    (r << 16) | (g << 8) | b
}

fn rounded_rect_sdf(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, radius: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hx = ((x1 - x0) * 0.5 - radius).max(0.0);
    let hy = ((y1 - y0) * 0.5 - radius).max(0.0);
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0) - radius
}

fn fill_rounded_rect(
    pixels: &mut [u32],
    buf_w: usize,
    buf_h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
    color: Rgb,
    opacity: f32,
) {
    let r = radius.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(0.0);
    let min_x = (x0 - 1.5).floor().max(0.0) as usize;
    let max_x = (x1 + 1.5).ceil().min(buf_w as f32) as usize;
    let min_y = (y0 - 1.5).floor().max(0.0) as usize;
    let max_y = (y1 + 1.5).ceil().min(buf_h as f32) as usize;

    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        let row = y * buf_w;
        for x in min_x..max_x {
            let px = x as f32 + 0.5;
            let d = rounded_rect_sdf(px, py, x0, y0, x1, y1, r);
            let cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if cov > 0.001 {
                pixels[row + x] = blend_pixel(pixels[row + x], color, cov);
            }
        }
    }
}

fn stroke_rounded_rect(
    pixels: &mut [u32],
    buf_w: usize,
    buf_h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
    thickness: f32,
    color: Rgb,
    opacity: f32,
) {
    let r = radius.min((x1 - x0) * 0.5).min((y1 - y0) * 0.5).max(0.0);
    let half_t = thickness * 0.5;
    let min_x = (x0 - thickness - 1.5).floor().max(0.0) as usize;
    let max_x = (x1 + thickness + 1.5).ceil().min(buf_w as f32) as usize;
    let min_y = (y0 - thickness - 1.5).floor().max(0.0) as usize;
    let max_y = (y1 + thickness + 1.5).ceil().min(buf_h as f32) as usize;

    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        let row = y * buf_w;
        for x in min_x..max_x {
            let px = x as f32 + 0.5;
            let d = rounded_rect_sdf(px, py, x0, y0, x1, y1, r);
            let band = (d + half_t).abs() - half_t;
            let cov = (0.5 - band).clamp(0.0, 1.0) * opacity;
            if cov > 0.001 {
                pixels[row + x] = blend_pixel(pixels[row + x], color, cov);
            }
        }
    }
}

fn fill_shadow(
    pixels: &mut [u32],
    buf_w: usize,
    buf_h: usize,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
    radius: f32,
    spread: f32,
    max_alpha: f32,
) {
    let shadow = Rgb(0, 0, 0);
    let min_x = (x0 - spread).floor().max(0.0) as usize;
    let max_x = (x1 + spread).ceil().min(buf_w as f32) as usize;
    let min_y = (y0 - spread).floor().max(0.0) as usize;
    let max_y = (y1 + spread + 2.0).ceil().min(buf_h as f32) as usize;

    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        let row = y * buf_w;
        for x in min_x..max_x {
            let px = x as f32 + 0.5;
            let d = rounded_rect_sdf(px, py, x0, y0 + 2.0, x1, y1 + 2.0, radius);
            if d > 0.0 && d < spread {
                let t = 1.0 - d / spread;
                let a = t * t * max_alpha;
                pixels[row + x] = blend_pixel(pixels[row + x], shadow, a);
            }
        }
    }
}

fn fill_rect_px(
    pixels: &mut [u32],
    buf_w: usize,
    buf_h: usize,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: Rgb,
) {
    let min_x = x0.max(0) as usize;
    let max_x = (x1.max(0) as usize).min(buf_w);
    let min_y = y0.max(0) as usize;
    let max_y = (y1.max(0) as usize).min(buf_h);
    let c = color.to_dib();
    for y in min_y..max_y {
        let row = y * buf_w;
        for x in min_x..max_x {
            pixels[row + x] = c;
        }
    }
}

struct DibSurface {
    hdc: HDC,
    bitmap: HBITMAP,
    old_obj: HGDIOBJ,
    bits: *mut u32,
    w: i32,
    h: i32,
}

impl DibSurface {
    unsafe fn new(w: i32, h: i32) -> Option<Self> {
        let hdc = CreateCompatibleDC(std::ptr::null_mut());
        if hdc.is_null() {
            return None;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [RGBQUAD {
                rgbBlue: 0,
                rgbGreen: 0,
                rgbRed: 0,
                rgbReserved: 0,
            }],
        };
        let mut raw_bits: *mut c_void = std::ptr::null_mut();
        let bitmap = CreateDIBSection(
            hdc,
            &bmi,
            DIB_RGB_COLORS,
            &mut raw_bits,
            std::ptr::null_mut(),
            0,
        );
        if bitmap.is_null() || raw_bits.is_null() {
            DeleteDC(hdc);
            return None;
        }
        let old_obj = SelectObject(hdc, bitmap);
        Some(Self {
            hdc,
            bitmap,
            old_obj,
            bits: raw_bits.cast::<u32>(),
            w,
            h,
        })
    }

    unsafe fn pixels_mut(&mut self) -> &mut [u32] {
        std::slice::from_raw_parts_mut(self.bits, (self.w * self.h) as usize)
    }

    unsafe fn pixels(&self) -> &[u32] {
        std::slice::from_raw_parts(self.bits, (self.w * self.h) as usize)
    }
}

impl Drop for DibSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.old_obj.is_null() {
                SelectObject(self.hdc, self.old_obj);
            }
            if !self.bitmap.is_null() {
                DeleteObject(self.bitmap);
            }
            if !self.hdc.is_null() {
                DeleteDC(self.hdc);
            }
        }
    }
}

struct FontGuard(HFONT);

impl FontGuard {
    unsafe fn create(face_name: &str, px_height: i32, bold: bool) -> Self {
        let face = wide(face_name);
        let weight = if bold { FW_SEMIBOLD } else { FW_NORMAL } as i32;
        let hfont = CreateFontW(
            -px_height.max(8),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        );
        Self(hfont)
    }
}

unsafe extern "system" fn font_enum_proc(
    _lf: *const LOGFONTW,
    _tm: *const TEXTMETRICW,
    _font_type: u32,
    lparam: LPARAM,
) -> i32 {
    if lparam != 0 {
        let found = &mut *(lparam as *mut bool);
        *found = true;
    }
    0
}

fn is_font_installed(hdc: HDC, name: &str) -> bool {
    let mut lf: LOGFONTW = unsafe { std::mem::zeroed() };
    lf.lfCharSet = DEFAULT_CHARSET as u8;
    fill_wide_buf(&mut lf.lfFaceName, name);
    let mut found = false;
    unsafe {
        EnumFontFamiliesExW(
            hdc,
            &lf,
            Some(font_enum_proc),
            (&mut found as *mut bool) as LPARAM,
            0,
        );
    }
    found
}

fn installed_fonts() -> Vec<&'static str> {
    let hdc = unsafe { GetDC(std::ptr::null_mut()) };
    if hdc.is_null() {
        return vec![DEFAULT_FONT];
    }
    let list: Vec<&'static str> = FONT_CHOICES
        .iter()
        .copied()
        .filter(|name| is_font_installed(hdc, name))
        .collect();
    unsafe {
        ReleaseDC(std::ptr::null_mut(), hdc);
    }
    if list.is_empty() {
        vec![DEFAULT_FONT]
    } else {
        list
    }
}

fn resolve_font(
    cli: Option<&'static str>,
    cfg: &WidgetConfig,
    installed: &[&'static str],
) -> &'static str {
    if let Some(f) = cli {
        if installed.contains(&f) {
            return f;
        }
    }
    if let Some(cfg_f) = cfg.font.as_deref().and_then(normalize_font) {
        if installed.contains(&cfg_f) {
            return cfg_f;
        }
    }
    if installed.contains(&DEFAULT_FONT) {
        DEFAULT_FONT
    } else {
        installed.first().copied().unwrap_or(DEFAULT_FONT)
    }
}

impl Drop for FontGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.0.is_null() {
                DeleteObject(self.0);
            }
        }
    }
}

unsafe fn draw_text(
    hdc: HDC,
    font: HFONT,
    color: Rgb,
    text: &str,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    flags: u32,
) {
    let old = SelectObject(hdc, font);
    SetTextColor(hdc, color.to_colorref());
    let mut wtext = wide(text);
    let mut rect = RECT {
        left,
        top,
        right,
        bottom,
    };
    DrawTextW(
        hdc,
        wtext.as_mut_ptr(),
        (wtext.len().saturating_sub(1)) as i32,
        &mut rect,
        flags | DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS,
    );
    SelectObject(hdc, old);
}

fn tool_display_name(name: &str) -> &'static str {
    match name {
        "codex" => "Codex",
        "agy" => "agy",
        "claude" => "Claude",
        _ => "Tool",
    }
}

fn status_label(status: &ToolStatus, lang: Lang) -> &'static str {
    match (lang, status) {
        (_, ToolStatus::Ok) => "",
        (Lang::En, ToolStatus::NoData) => "No data yet",
        (Lang::Vi, ToolStatus::NoData) => "Chưa có dữ liệu",
        (Lang::En, ToolStatus::Missing) => "Not installed",
        (Lang::Vi, ToolStatus::Missing) => "Chưa cài đặt",
        (Lang::En, ToolStatus::LoggedOut) => "Not signed in",
        (Lang::Vi, ToolStatus::LoggedOut) => "Chưa đăng nhập",
        (Lang::En, ToolStatus::Timeout) => "Timed out",
        (Lang::Vi, ToolStatus::Timeout) => "Hết thời gian chờ",
        (Lang::En, ToolStatus::Error(_)) => "Read error",
        (Lang::Vi, ToolStatus::Error(_)) => "Lỗi đọc dữ liệu",
    }
}

fn box_sdf(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hx = (x1 - x0) * 0.5;
    let hy = (y1 - y0) * 0.5;
    let dx = (px - cx).abs() - hx;
    let dy = (py - cy).abs() - hy;
    let ox = dx.max(0.0);
    let oy = dy.max(0.0);
    (ox * ox + oy * oy).sqrt() + dx.max(dy).min(0.0)
}

fn segment_sdf(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = bax * bax + bay * bay;
    let h = if denom > 0.0 {
        ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt()
}

fn draw_pin_button(
    pixels: &mut [u32],
    buf_w: usize,
    buf_h: usize,
    ox: f32,
    oy: f32,
    scale: f32,
    pal: &Palette,
    pinned: bool,
    hovered: bool,
) {
    let bx0 = ox + PIN_X0 * scale;
    let by0 = oy + PIN_Y0 * scale;
    let bx1 = ox + PIN_X1 * scale;
    let by1 = oy + PIN_Y1 * scale;
    let radius = 5.0 * scale;
    let stroke_w = 1.0 * scale.clamp(1.0, 1.5);

    let icon_color = if pinned {
        let (bg, border, icon) = if pal.dark_mode {
            (Rgb(28, 44, 68), Rgb(68, 120, 196), Rgb(120, 184, 255))
        } else {
            (Rgb(224, 236, 252), Rgb(152, 188, 240), Rgb(24, 98, 210))
        };
        fill_rounded_rect(pixels, buf_w, buf_h, bx0, by0, bx1, by1, radius, bg, 1.0);
        stroke_rounded_rect(
            pixels,
            buf_w,
            buf_h,
            bx0 + 0.5,
            by0 + 0.5,
            bx1 - 0.5,
            by1 - 0.5,
            radius,
            stroke_w,
            border,
            1.0,
        );
        icon
    } else if hovered {
        fill_rounded_rect(
            pixels,
            buf_w,
            buf_h,
            bx0,
            by0,
            bx1,
            by1,
            radius,
            pal.badge_bg,
            1.0,
        );
        stroke_rounded_rect(
            pixels,
            buf_w,
            buf_h,
            bx0 + 0.5,
            by0 + 0.5,
            bx1 - 0.5,
            by1 - 0.5,
            radius,
            stroke_w,
            pal.border,
            1.0,
        );
        pal.text
    } else {
        pal.muted
    };

    let cx = (bx0 + bx1) * 0.5;
    let cy = (by0 + by1) * 0.5;
    let (cos_a, sin_a) = if pinned {
        (1.0_f32, 0.0_f32)
    } else {
        // Rotate +45 deg clockwise so the pin tilts toward bottom-left.
        let inv = std::f32::consts::FRAC_1_SQRT_2;
        (inv, inv)
    };

    let min_x = bx0.floor().max(0.0) as usize;
    let max_x = bx1.ceil().min(buf_w as f32) as usize;
    let min_y = by0.floor().max(0.0) as usize;
    let max_y = by1.ceil().min(buf_h as f32) as usize;
    let inv_s = 1.0 / scale.max(0.5);

    for y in min_y..max_y {
        let dy = (y as f32 + 0.5 - cy) * inv_s;
        let row = y * buf_w;
        for x in min_x..max_x {
            let dx = (x as f32 + 0.5 - cx) * inv_s;
            let lx = dx * cos_a + dy * sin_a;
            let ly = -dx * sin_a + dy * cos_a;

            let d_cap = box_sdf(lx, ly, -3.2, -5.0, 3.2, -3.5) - 0.3;
            let d_neck = box_sdf(lx, ly, -1.6, -3.7, 1.6, 0.7);
            let d_collar = box_sdf(lx, ly, -4.1, 0.3, 4.1, 1.8) - 0.35;
            let d_needle = segment_sdf(lx, ly, 0.0, 1.8, 0.0, 5.2) - 0.65;
            let d_px = d_cap.min(d_neck).min(d_collar).min(d_needle) * scale;
            let cov = (0.5 - d_px).clamp(0.0, 1.0);
            if cov > 0.001 {
                pixels[row + x] = blend_pixel(pixels[row + x], icon_color, cov);
            }
        }
    }
}

fn pin_hit_test(x: i32, y: i32, scale: f32) -> bool {
    let fx = x as f32;
    let fy = y as f32;
    fx >= PIN_X0 * scale && fx < PIN_X1 * scale && fy >= PIN_Y0 * scale && fy < PIN_Y1 * scale
}

fn reload_hit_test(x: i32, y: i32, scale: f32) -> bool {
    let fx = x as f32;
    let fy = y as f32;
    fx >= RELOAD_X0 * scale
        && fx < RELOAD_X1 * scale
        && fy >= RELOAD_Y0 * scale
        && fy < RELOAD_Y1 * scale
}

fn draw_reload_button(
    pixels: &mut [u32],
    buf_w: usize,
    buf_h: usize,
    ox: f32,
    oy: f32,
    scale: f32,
    pal: &Palette,
    loading: bool,
    hovered: bool,
) {
    let bx0 = ox + RELOAD_X0 * scale;
    let by0 = oy + RELOAD_Y0 * scale;
    let bx1 = ox + RELOAD_X1 * scale;
    let by1 = oy + RELOAD_Y1 * scale;
    let radius = 5.0 * scale;
    let stroke_w = 1.0 * scale.clamp(1.0, 1.5);

    let icon_color = if loading {
        fill_rounded_rect(
            pixels,
            buf_w,
            buf_h,
            bx0,
            by0,
            bx1,
            by1,
            radius,
            pal.badge_bg,
            1.0,
        );
        stroke_rounded_rect(
            pixels,
            buf_w,
            buf_h,
            bx0 + 0.5,
            by0 + 0.5,
            bx1 - 0.5,
            by1 - 0.5,
            radius,
            stroke_w,
            pal.border,
            1.0,
        );
        if pal.dark_mode {
            Rgb(120, 184, 255)
        } else {
            Rgb(24, 98, 210)
        }
    } else if hovered {
        fill_rounded_rect(
            pixels,
            buf_w,
            buf_h,
            bx0,
            by0,
            bx1,
            by1,
            radius,
            pal.badge_bg,
            1.0,
        );
        stroke_rounded_rect(
            pixels,
            buf_w,
            buf_h,
            bx0 + 0.5,
            by0 + 0.5,
            bx1 - 0.5,
            by1 - 0.5,
            radius,
            stroke_w,
            pal.border,
            1.0,
        );
        pal.text
    } else {
        pal.muted
    };

    let cx = (bx0 + bx1) * 0.5;
    let cy = (by0 + by1) * 0.5;
    let min_x = bx0.floor().max(0.0) as usize;
    let max_x = bx1.ceil().min(buf_w as f32) as usize;
    let min_y = by0.floor().max(0.0) as usize;
    let max_y = by1.ceil().min(buf_h as f32) as usize;
    let inv_s = 1.0 / scale.max(0.5);

    if loading {
        let dot_r = 1.35;
        let dot_xs = [-4.2_f32, 0.0_f32, 4.2_f32];
        for y in min_y..max_y {
            let ly = (y as f32 + 0.5 - cy) * inv_s;
            let row = y * buf_w;
            for x in min_x..max_x {
                let lx = (x as f32 + 0.5 - cx) * inv_s;
                let mut d = f32::MAX;
                for dx0 in dot_xs {
                    let dx = lx - dx0;
                    d = d.min((dx * dx + ly * ly).sqrt() - dot_r);
                }
                let cov = (0.5 - d * scale).clamp(0.0, 1.0);
                if cov > 0.001 {
                    pixels[row + x] = blend_pixel(pixels[row + x], icon_color, cov);
                }
            }
        }
        return;
    }

    // Circular arrow (RotateCw): arc leaves a gap in lower-right around angle 0.
    let r = 4.5_f32;
    let half_w = 0.72_f32;
    let gap = 0.55_f32;
    let tip_x = r * (-gap).cos();
    let tip_y = r * (-gap).sin();
    let tail_x = r * gap.cos();
    let tail_y = r * gap.sin();

    for y in min_y..max_y {
        let ly = (y as f32 + 0.5 - cy) * inv_s;
        let row = y * buf_w;
        for x in min_x..max_x {
            let lx = (x as f32 + 0.5 - cx) * inv_s;
            let dist = (lx * lx + ly * ly).sqrt();
            let angle = ly.atan2(lx);
            let d_arc = if angle.abs() >= gap {
                (dist - r).abs() - half_w
            } else {
                let dt = ((lx - tip_x).powi(2) + (ly - tip_y).powi(2)).sqrt();
                let dl = ((lx - tail_x).powi(2) + (ly - tail_y).powi(2)).sqrt();
                dt.min(dl) - half_w
            };
            let d_h1 = segment_sdf(lx, ly, tip_x, tip_y, tip_x, tip_y - 2.6) - half_w;
            let d_h2 = segment_sdf(lx, ly, tip_x, tip_y, tip_x - 2.6, tip_y) - half_w;
            let d_px = d_arc.min(d_h1).min(d_h2) * scale;
            let cov = (0.5 - d_px).clamp(0.0, 1.0);
            if cov > 0.001 {
                pixels[row + x] = blend_pixel(pixels[row + x], icon_color, cov);
            }
        }
    }
}

fn header_right_text(snapshot: Option<&QuotaSnapshot>, loading: bool, lang: Lang) -> String {
    if let Some(s) = snapshot {
        time::format_hhmm(s.fetched_at)
    } else if loading {
        match lang {
            Lang::En => "Loading...".to_string(),
            Lang::Vi => "Đang tải...".to_string(),
        }
    } else {
        "--:--".to_string()
    }
}

fn grip_hit_test(x: i32, y: i32, card_h: f32, eff_scale: f32) -> bool {
    let fx = x as f32;
    let fy = y as f32;
    fx >= (CARD_W - GRIP_SIZE) * eff_scale
        && fx < CARD_W * eff_scale
        && fy >= (card_h - GRIP_SIZE) * eff_scale
        && fy < card_h * eff_scale
}

fn draw_resize_grip(
    pixels: &mut [u32],
    buf_w: usize,
    buf_h: usize,
    ox: f32,
    oy: f32,
    card_h: f32,
    scale: f32,
    pal: &Palette,
    hovered: bool,
) {
    let (color, opacity) = if hovered {
        (pal.text, 0.85_f32)
    } else {
        (pal.muted, 0.55_f32)
    };
    let min_x = (ox + (CARD_W - GRIP_SIZE) * scale).floor().max(0.0) as usize;
    let max_x = (ox + CARD_W * scale).ceil().min(buf_w as f32) as usize;
    let min_y = (oy + (card_h - GRIP_SIZE) * scale).floor().max(0.0) as usize;
    let max_y = (oy + card_h * scale).ceil().min(buf_h as f32) as usize;
    let inv_s = 1.0 / scale.max(0.5);
    let half_w = 0.62_f32;

    let a1x = CARD_W - 11.5;
    let a1y = card_h - 4.5;
    let b1x = CARD_W - 4.5;
    let b1y = card_h - 11.5;
    let a2x = CARD_W - 7.5;
    let a2y = card_h - 4.5;
    let b2x = CARD_W - 4.5;
    let b2y = card_h - 7.5;

    for y in min_y..max_y {
        let ly = (y as f32 + 0.5 - oy) * inv_s;
        let row = y * buf_w;
        for x in min_x..max_x {
            let lx = (x as f32 + 0.5 - ox) * inv_s;
            let d1 = segment_sdf(lx, ly, a1x, a1y, b1x, b1y) - half_w;
            let d2 = segment_sdf(lx, ly, a2x, a2y, b2x, b2y) - half_w;
            let d_px = d1.min(d2) * scale;
            let cov = (0.5 - d_px).clamp(0.0, 1.0) * opacity;
            if cov > 0.001 {
                pixels[row + x] = blend_pixel(pixels[row + x], color, cov);
            }
        }
    }
}

fn render_into_surface(
    surface: &mut DibSurface,
    snapshot: Option<&QuotaSnapshot>,
    loading: bool,
    theme: ThemeKind,
    scale: f32,
    framed: bool,
    pinned: bool,
    pin_hovered: bool,
    reload_hovered: bool,
    grip_hovered: bool,
    shown: [bool; 3],
    lang: Lang,
    font_face: &str,
) {
    let active = shown_indices(shown);
    let pal = Palette::for_theme(theme);
    let w = surface.w as usize;
    let h = surface.h as usize;
    let margin = if framed { (SHOT_MARGIN * scale).round() } else { 0.0 };
    let ox = margin;
    let oy = margin;
    let cw = CARD_W * scale;
    let ch = card_height(active.len()) * scale;
    let px = |v: f32| -> i32 { (ox + v * scale).round() as i32 };
    let py = |v: f32| -> i32 { (oy + v * scale).round() as i32 };
    let sc = |v: f32| -> i32 { (v * scale).round() as i32 };

    let now = time::now_unix();

    unsafe {
        GdiFlush();
        let pixels = surface.pixels_mut();
        if framed {
            pixels.fill(pal.matte.to_dib());
            let radius = 10.0 * scale;
            fill_shadow(
                pixels,
                w,
                h,
                ox,
                oy,
                ox + cw,
                oy + ch,
                radius,
                8.0 * scale,
                if pal.dark_mode { 0.45 } else { 0.16 },
            );
            fill_rounded_rect(pixels, w, h, ox, oy, ox + cw, oy + ch, radius, pal.bg, 1.0);
            stroke_rounded_rect(
                pixels,
                w,
                h,
                ox + 0.5,
                oy + 0.5,
                ox + cw - 0.5,
                oy + ch - 0.5,
                radius,
                1.0 * scale.max(1.0).min(1.5),
                pal.border,
                1.0,
            );
        } else {
            pixels.fill(pal.bg.to_dib());
        }

        let pad_x = 16.0;
        let right_x = CARD_W - pad_x;
        let bar_x0 = 40.0;
        let bar_x1 = 146.0;
        let bar_h = 7.0;

        // Header divider
        let div_h = scale.round().max(1.0) as i32;
        fill_rect_px(pixels, w, h, px(pad_x), py(36.0), px(right_x), py(36.0) + div_h, pal.divider);

        draw_reload_button(pixels, w, h, ox, oy, scale, &pal, loading, reload_hovered);
        draw_pin_button(pixels, w, h, ox, oy, scale, &pal, pinned, pin_hovered);
        if !pinned {
            draw_resize_grip(
                pixels,
                w,
                h,
                ox,
                oy,
                card_height(active.len()),
                scale,
                &pal,
                grip_hovered,
            );
        }

        let sections: [Option<&ToolQuota>; 3] = match snapshot {
            Some(s) => [Some(&s.codex), Some(&s.agy), Some(&s.claude)],
            None => [None, None, None],
        };

        // Section dividers and bar tracks/fills
        for (pos, &idx) in active.iter().enumerate() {
            let sec_y = HEADER_H + pos as f32 * SECTION_H;
            if pos + 1 < active.len() {
                let dy = sec_y + 60.0;
                fill_rect_px(pixels, w, h, px(pad_x), py(dy), px(right_x), py(dy) + div_h, pal.divider);
            }
            let Some(q) = sections[idx] else {
                continue;
            };
            if q.status != ToolStatus::Ok {
                let bx0 = ox + pad_x * scale;
                let by0 = oy + (sec_y + 24.0) * scale;
                let bx1 = ox + right_x * scale;
                let by1 = oy + (sec_y + 49.0) * scale;
                fill_rounded_rect(pixels, w, h, bx0, by0, bx1, by1, 5.0 * scale, pal.badge_bg, 1.0);
                continue;
            }

            let windows: [Option<WindowQuota>; 2] = [q.five_hour, q.weekly];
            for (wi, win) in windows.iter().enumerate() {
                let row_y = sec_y + 21.0 + wi as f32 * 18.0;
                let track_y0 = oy + (row_y + (16.0 - bar_h) * 0.5) * scale;
                let track_y1 = track_y0 + bar_h * scale;
                let bx0 = ox + bar_x0 * scale;
                let bx1 = ox + bar_x1 * scale;
                let radius = bar_h * 0.5 * scale;
                fill_rounded_rect(pixels, w, h, bx0, track_y0, bx1, track_y1, radius, pal.track, 1.0);

                if let Some(wq) = win {
                    if wq.left_pct > 0 {
                        let frac = (wq.left_pct as f32 / 100.0).clamp(0.0, 1.0);
                        let fill_w = ((bx1 - bx0) * frac).max(bar_h * scale * 0.65);
                        let fx1 = (bx0 + fill_w).min(bx1);
                        fill_rounded_rect(
                            pixels,
                            w,
                            h,
                            bx0,
                            track_y0,
                            fx1,
                            track_y1,
                            radius,
                            pal.bar_color(wq.left_pct),
                            1.0,
                        );
                    }
                }
            }
        }

        GdiFlush();
        SetBkMode(surface.hdc, TRANSPARENT as i32);

        let f_title = FontGuard::create(font_face, sc(13.0), true);
        let f_tool = FontGuard::create(font_face, sc(12.5), true);
        let f_body = FontGuard::create(font_face, sc(11.5), false);
        let f_pct = FontGuard::create(font_face, sc(11.5), true);
        let f_small = FontGuard::create(font_face, sc(10.5), false);

        let (title_txt, loading_txt, row_labels) = match lang {
            Lang::En => ("Quota", "Loading...", ["5h", "7d"]),
            Lang::Vi => ("Hạn mức", "Đang tải...", ["5g", "7n"]),
        };

        // Header text
        draw_text(
            surface.hdc,
            f_title.0,
            pal.text,
            title_txt,
            px(pad_x),
            py(10.0),
            px(112.0),
            py(31.0),
            DT_LEFT,
        );
        let header_right = header_right_text(snapshot, loading, lang);
        draw_text(
            surface.hdc,
            f_small.0,
            pal.muted,
            &header_right,
            px(114.0),
            py(10.0),
            px(210.0),
            py(31.0),
            DT_RIGHT,
        );

        let default_names = ["Codex", "agy", "Claude"];
        for (pos, &idx) in active.iter().enumerate() {
            let sec_y = HEADER_H + pos as f32 * SECTION_H;
            let name = sections[idx]
                .map(|q| tool_display_name(q.name))
                .unwrap_or(default_names[idx]);
            draw_text(
                surface.hdc,
                f_tool.0,
                pal.text,
                name,
                px(pad_x),
                py(sec_y),
                px(128.0),
                py(sec_y + 18.0),
                DT_LEFT,
            );

            let Some(q) = sections[idx] else {
                draw_text(
                    surface.hdc,
                    f_small.0,
                    pal.muted,
                    loading_txt,
                    px(pad_x),
                    py(sec_y + 24.0),
                    px(right_x),
                    py(sec_y + 46.0),
                    DT_LEFT,
                );
                continue;
            };

            if q.status != ToolStatus::Ok {
                draw_text(
                    surface.hdc,
                    f_body.0,
                    pal.muted,
                    status_label(&q.status, lang),
                    px(pad_x + 8.0),
                    py(sec_y + 24.0),
                    px(right_x - 8.0),
                    py(sec_y + 49.0),
                    DT_LEFT,
                );
                continue;
            }

            // Show cached age next to Claude name
            if q.name == "claude" {
                if let Some(saved_at) = q.updated_at {
                    let age = match lang {
                        Lang::En => time::format_en_age(saved_at, now),
                        Lang::Vi => time::format_vi_age(saved_at, now),
                    };
                    draw_text(
                        surface.hdc,
                        f_small.0,
                        pal.muted,
                        &age,
                        px(130.0),
                        py(sec_y),
                        px(right_x),
                        py(sec_y + 18.0),
                        DT_RIGHT,
                    );
                }
            }

            let rows = [(row_labels[0], q.five_hour), (row_labels[1], q.weekly)];
            for (wi, (lbl, win)) in rows.iter().enumerate() {
                let ry0 = sec_y + 21.0 + wi as f32 * 18.0;
                let ry1 = ry0 + 16.0;
                draw_text(
                    surface.hdc,
                    f_small.0,
                    pal.muted,
                    lbl,
                    px(pad_x),
                    py(ry0),
                    px(bar_x0 - 4.0),
                    py(ry1),
                    DT_LEFT,
                );

                match win {
                    Some(wq) => {
                        let pct_color = if wq.left_pct == 0 {
                            pal.red
                        } else {
                            pal.text
                        };
                        let pct_str = format!("{}%", wq.left_pct);
                        draw_text(
                            surface.hdc,
                            f_pct.0,
                            pct_color,
                            &pct_str,
                            px(152.0),
                            py(ry0),
                            px(192.0),
                            py(ry1),
                            DT_RIGHT,
                        );
                        if let Some(ts) = wq.resets_at {
                            let rem = match lang {
                                Lang::En => time::format_en_remaining(ts, now),
                                Lang::Vi => time::format_vi_remaining(ts, now),
                            };
                            draw_text(
                                surface.hdc,
                                f_small.0,
                                pal.muted,
                                &rem,
                                px(196.0),
                                py(ry0),
                                px(right_x),
                                py(ry1),
                                DT_RIGHT,
                            );
                        }
                    }
                    None => {
                        draw_text(
                            surface.hdc,
                            f_body.0,
                            pal.muted,
                            "--",
                            px(152.0),
                            py(ry0),
                            px(192.0),
                            py(ry1),
                            DT_RIGHT,
                        );
                    }
                }
            }
        }
        GdiFlush();
    }
}

fn save_bmp_24(surface: &DibSurface, path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let w = surface.w as usize;
    let h = surface.h as usize;
    let row_bytes = w * 3;
    let stride = (row_bytes + 3) & !3;
    let img_size = stride * h;
    let file_size = 54 + img_size;

    let mut buf = Vec::with_capacity(file_size);
    // BMP file header (14 bytes)
    buf.extend_from_slice(b"BM");
    buf.extend_from_slice(&(file_size as u32).to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&54u32.to_le_bytes());
    // DIB header BITMAPINFOHEADER (40 bytes)
    buf.extend_from_slice(&40u32.to_le_bytes());
    buf.extend_from_slice(&(w as i32).to_le_bytes());
    buf.extend_from_slice(&(h as i32).to_le_bytes()); // bottom-up
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&24u16.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&(img_size as u32).to_le_bytes());
    buf.extend_from_slice(&2835u32.to_le_bytes());
    buf.extend_from_slice(&2835u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());

    let pixels = unsafe { surface.pixels() };
    let pad = stride - row_bytes;
    for y in (0..h).rev() {
        let row = &pixels[y * w..(y + 1) * w];
        for &p in row {
            let r = ((p >> 16) & 0xFF) as u8;
            let g = ((p >> 8) & 0xFF) as u8;
            let b = (p & 0xFF) as u8;
            buf.push(b);
            buf.push(g);
            buf.push(r);
        }
        for _ in 0..pad {
            buf.push(0);
        }
    }
    fs::write(path, buf)
}

fn run_shot(
    path: &Path,
    theme: ThemeKind,
    scale: f32,
    pinned: bool,
    shown: [bool; 3],
    lang: Lang,
    font_face: &str,
) -> i32 {
    let active = shown_indices(shown);
    let snapshot = fetch_selected(shown[0], shown[1], shown[2]);
    let w = ((CARD_W + SHOT_MARGIN * 2.0) * scale).round() as i32;
    let h = ((card_height(active.len()) + SHOT_MARGIN * 2.0) * scale).round() as i32;
    let Some(mut surface) = (unsafe { DibSurface::new(w, h) }) else {
        return 1;
    };
    render_into_surface(
        &mut surface,
        Some(&snapshot),
        false,
        theme,
        scale,
        true,
        pinned,
        false,
        false,
        false,
        shown,
        lang,
        font_face,
    );
    if save_bmp_24(&surface, path).is_ok() {
        0
    } else {
        1
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrayBarLayout {
    bar_w: i32,
    gap: i32,
    start_x: i32,
    top_y: i32,
    bot_y: i32,
    bar_h: i32,
}

fn tray_bar_layout(w: i32, h: i32, count: usize) -> TrayBarLayout {
    let n = count.clamp(1, 3) as i32;
    let size = w.min(h).max(16);
    let pad_x = (size / 12).max(1);
    let gap = (size / 10).max(2);
    let bar_w = if n == 1 {
        (size * 5 / 12).clamp(4, (w - 2 * pad_x).max(4))
    } else {
        ((w - 2 * pad_x - (n - 1) * gap) / n).max(2)
    };
    let total_w = bar_w * n + gap * (n - 1);
    let start_x = (w - total_w) / 2;
    let pad_y = (size / 10).max(1);
    let top_y = pad_y;
    let bot_y = h - pad_y;
    let bar_h = (bot_y - top_y).max(4);
    TrayBarLayout {
        bar_w,
        gap,
        start_x,
        top_y,
        bot_y,
        bar_h,
    }
}

fn premul_bgra(rgb: Rgb, alpha: u8) -> u32 {
    let a = alpha as u32;
    let r = (rgb.0 as u32 * a + 127) / 255;
    let g = (rgb.1 as u32 * a + 127) / 255;
    let b = (rgb.2 as u32 * a + 127) / 255;
    (a << 24) | (r << 16) | (g << 8) | b
}

fn tool_five_hour_pct(q: &ToolQuota) -> Option<u8> {
    if q.status == ToolStatus::Ok {
        q.five_hour.map(|w| w.left_pct)
    } else {
        None
    }
}

fn snapshot_tools(s: &QuotaSnapshot) -> [&ToolQuota; 3] {
    [&s.codex, &s.agy, &s.claude]
}

fn format_tray_tooltip(snapshot: Option<&QuotaSnapshot>, shown: [bool; 3], lang: Lang) -> String {
    let Some(s) = snapshot else {
        return match lang {
            Lang::En => "Quota (loading...)".to_string(),
            Lang::Vi => "Hạn mức (đang tải...)".to_string(),
        };
    };
    let tools = snapshot_tools(s);
    let parts: Vec<String> = shown_indices(shown)
        .into_iter()
        .map(|i| {
            let q = tools[i];
            let val = match tool_five_hour_pct(q) {
                Some(p) => format!("{p}%"),
                None => "--".to_string(),
            };
            format!("{} {val}", tool_display_name(q.name))
        })
        .collect();
    match lang {
        Lang::En => format!("{} (left, 5h)", parts.join(" \u{00B7} ")),
        Lang::Vi => format!("{} (còn lại, 5 giờ)", parts.join(" \u{00B7} ")),
    }
}

fn taskbar_icon_size() -> (i32, i32) {
    unsafe {
        let tb_class = wide("Shell_TrayWnd");
        let tb = FindWindowW(tb_class.as_ptr(), std::ptr::null());
        let dpi = if !tb.is_null() {
            GetDpiForWindow(tb)
        } else {
            GetDpiForSystem()
        }
        .max(96);
        let w = GetSystemMetricsForDpi(SM_CXSMICON, dpi).clamp(16, 64);
        let h = GetSystemMetricsForDpi(SM_CYSMICON, dpi).clamp(16, 64);
        (w, h)
    }
}

fn render_tray_icon(
    snapshot: Option<&QuotaSnapshot>,
    shown: [bool; 3],
    taskbar_theme: ThemeKind,
) -> isize {
    let (w, h) = taskbar_icon_size();
    let Some(mut surface) = (unsafe { DibSurface::new(w, h) }) else {
        return 0;
    };

    let active = shown_indices(shown);
    let values: Vec<Option<u8>> = match snapshot {
        Some(s) => {
            let tools = snapshot_tools(s);
            active.iter().map(|&i| tool_five_hour_pct(tools[i])).collect()
        }
        None => vec![None; active.len()],
    };

    let layout = tray_bar_layout(w, h, values.len());
    let (track_color, grey_color, green, amber, red) = match taskbar_theme {
        ThemeKind::Dark => (
            premul_bgra(Rgb(220, 226, 236), 90),
            premul_bgra(Rgb(132, 138, 148), 185),
            Rgb(52, 208, 96),
            Rgb(250, 174, 38),
            Rgb(242, 82, 66),
        ),
        ThemeKind::Light => (
            premul_bgra(Rgb(60, 68, 82), 90),
            premul_bgra(Rgb(126, 132, 142), 185),
            Rgb(22, 162, 70),
            Rgb(210, 130, 10),
            Rgb(218, 52, 42),
        ),
    };

    let bar_color = |pct: u8| -> Rgb {
        if pct > 50 {
            green
        } else if pct >= 20 {
            amber
        } else {
            red
        }
    };

    unsafe {
        GdiFlush();
        let pixels = surface.pixels_mut();
        pixels.fill(0);

        let min_fill = (layout.bar_h / 6).max(2);
        for (i, val) in values.iter().enumerate() {
            let x0 = (layout.start_x + i as i32 * (layout.bar_w + layout.gap)).max(0) as usize;
            let x1 = (x0 as i32 + layout.bar_w).min(w) as usize;
            let top = layout.top_y.max(0) as usize;
            let bot = layout.bot_y.min(h) as usize;

            match *val {
                None => {
                    for y in top..bot {
                        let row = y * w as usize;
                        for x in x0..x1 {
                            pixels[row + x] = grey_color;
                        }
                    }
                }
                Some(pct) => {
                    for y in top..bot {
                        let row = y * w as usize;
                        for x in x0..x1 {
                            pixels[row + x] = track_color;
                        }
                    }
                    let raw_h = ((layout.bar_h * pct as i32) + 50) / 100;
                    let fill_h = raw_h.clamp(min_fill, layout.bar_h);
                    let fill_top = (layout.bot_y - fill_h).max(layout.top_y) as usize;
                    let fill_px = premul_bgra(bar_color(pct), 255);
                    for y in fill_top..bot {
                        let row = y * w as usize;
                        for x in x0..x1 {
                            pixels[row + x] = fill_px;
                        }
                    }
                }
            }
        }
        GdiFlush();

        let mask_stride = ((w + 15) / 16) * 2;
        let zero_mask = vec![0u8; (mask_stride * h) as usize];
        let hbm_mask = CreateBitmap(w, h, 1, 1, zero_mask.as_ptr().cast::<c_void>());
        if hbm_mask.is_null() {
            return 0;
        }
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: surface.bitmap,
        };
        let hicon = CreateIconIndirect(&ii);
        DeleteObject(hbm_mask);
        hicon as isize
    }
}

fn fill_wide_buf(buf: &mut [u16], text: &str) {
    buf.fill(0);
    let max_units = buf.len().saturating_sub(1);
    for (dst, unit) in buf.iter_mut().take(max_units).zip(text.encode_utf16()) {
        *dst = unit;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolId {
    Codex = 0,
    Agy = 1,
    Claude = 2,
}

impl ToolId {
    fn from_index(idx: usize) -> Self {
        match idx {
            0 => Self::Codex,
            1 => Self::Agy,
            _ => Self::Claude,
        }
    }

    fn display(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Agy => "agy",
            Self::Claude => "Claude",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WindowKind {
    FiveHour = 0,
    Weekly = 1,
}

impl WindowKind {
    fn label(self, lang: Lang) -> &'static str {
        match (lang, self) {
            (Lang::En, Self::FiveHour) => "5h",
            (Lang::Vi, Self::FiveHour) => "5 giờ",
            (Lang::En, Self::Weekly) => "7d",
            (Lang::Vi, Self::Weekly) => "7 ngày",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlotState {
    Unknown,
    Usable,
    Exhausted { resets_at: Option<i64> },
    NotifiedAfterReset { resets_at: i64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RecoveryEvent {
    tool: ToolId,
    window: WindowKind,
    new_pct: Option<u8>,
}

#[derive(Debug, Clone)]
struct RecoveryTracker {
    initialized: bool,
    slots: [[SlotState; 2]; 3],
}

impl Default for RecoveryTracker {
    fn default() -> Self {
        Self {
            initialized: false,
            slots: [[SlotState::Unknown; 2]; 3],
        }
    }
}

impl RecoveryTracker {
    fn seed_slot(wq: Option<WindowQuota>, now: i64) -> SlotState {
        match wq {
            None => SlotState::Unknown,
            Some(w) if w.left_pct > 0 => SlotState::Usable,
            Some(w) => match w.resets_at {
                Some(ts) if ts <= now => SlotState::NotifiedAfterReset { resets_at: ts },
                other => SlotState::Exhausted { resets_at: other },
            },
        }
    }

    fn update(&mut self, snapshot: &QuotaSnapshot, shown: [bool; 3], now: i64) -> Vec<RecoveryEvent> {
        let tools = snapshot_tools(snapshot);
        let first = !self.initialized;
        let mut events = Vec::new();

        for idx in 0..3 {
            if !shown[idx] {
                self.slots[idx] = [SlotState::Unknown; 2];
                continue;
            }
            let q = tools[idx];
            let tool = ToolId::from_index(idx);
            match &q.status {
                ToolStatus::Timeout | ToolStatus::Error(_) => {
                    // Keep prior state across transient fetch failures.
                    continue;
                }
                ToolStatus::NoData => {
                    // claude::load_default drops expired windows and turns an all-expired cache
                    // into NoData, so still fire once when a previously exhausted reset has passed.
                    if !first {
                        for (wi, kind) in [(0, WindowKind::FiveHour), (1, WindowKind::Weekly)] {
                            match self.slots[idx][wi] {
                                SlotState::Exhausted { resets_at: Some(ts) } if ts <= now => {
                                    events.push(RecoveryEvent {
                                        tool,
                                        window: kind,
                                        new_pct: None,
                                    });
                                    self.slots[idx][wi] =
                                        SlotState::NotifiedAfterReset { resets_at: ts };
                                }
                                SlotState::NotifiedAfterReset { .. } => {}
                                _ => {
                                    self.slots[idx][wi] = SlotState::Unknown;
                                }
                            }
                        }
                    } else {
                        self.slots[idx] = [SlotState::Unknown; 2];
                    }
                    continue;
                }
                ToolStatus::Missing | ToolStatus::LoggedOut => {
                    self.slots[idx] = [SlotState::Unknown; 2];
                    continue;
                }
                ToolStatus::Ok => {}
            }

            let windows = [
                (WindowKind::FiveHour, q.five_hour),
                (WindowKind::Weekly, q.weekly),
            ];
            for (kind, wq) in windows {
                let wi = kind as usize;
                if first {
                    self.slots[idx][wi] = Self::seed_slot(wq, now);
                    continue;
                }

                let prev = self.slots[idx][wi];
                self.slots[idx][wi] = match wq {
                    None => match prev {
                        SlotState::Exhausted { resets_at: Some(ts) } if ts <= now => {
                            events.push(RecoveryEvent {
                                tool,
                                window: kind,
                                new_pct: None,
                            });
                            SlotState::NotifiedAfterReset { resets_at: ts }
                        }
                        SlotState::NotifiedAfterReset { .. } => prev,
                        _ => SlotState::Unknown,
                    },
                    Some(w) if w.left_pct > 0 => {
                        if matches!(prev, SlotState::Exhausted { .. }) {
                            events.push(RecoveryEvent {
                                tool,
                                window: kind,
                                new_pct: Some(w.left_pct),
                            });
                        }
                        SlotState::Usable
                    }
                    Some(w) => match prev {
                        SlotState::Exhausted { resets_at: prev_ts } => {
                            let new_future = w.resets_at.is_some_and(|ts| ts > now);
                            let passed_ts = if new_future {
                                None
                            } else {
                                w.resets_at
                                    .filter(|&ts| ts <= now)
                                    .or_else(|| prev_ts.filter(|&ts| ts <= now))
                            };
                            if let Some(ts) = passed_ts {
                                events.push(RecoveryEvent {
                                    tool,
                                    window: kind,
                                    new_pct: None,
                                });
                                SlotState::NotifiedAfterReset { resets_at: ts }
                            } else {
                                SlotState::Exhausted {
                                    resets_at: w.resets_at.or(prev_ts),
                                }
                            }
                        }
                        SlotState::NotifiedAfterReset { resets_at: old_ts } => match w.resets_at {
                            Some(nts) if nts > now && nts > old_ts => {
                                SlotState::Exhausted { resets_at: Some(nts) }
                            }
                            _ => prev,
                        },
                        SlotState::Unknown | SlotState::Usable => Self::seed_slot(Some(w), now),
                    },
                };
            }
        }

        self.initialized = true;
        events
    }
}

fn format_recovery_balloon(events: &[RecoveryEvent], lang: Lang) -> Option<(String, String)> {
    match events {
        [] => None,
        [ev] => {
            let (title, body) = match lang {
                Lang::En => (
                    format!("{} available ({})", ev.tool.display(), ev.window.label(lang)),
                    match ev.new_pct {
                        Some(pct) => format!("{pct}% left."),
                        None => "Reset time passed.".to_string(),
                    },
                ),
                Lang::Vi => (
                    format!("{} đã hồi ({})", ev.tool.display(), ev.window.label(lang)),
                    match ev.new_pct {
                        Some(pct) => format!("Còn lại {pct}%."),
                        None => "Đã qua giờ đặt lại.".to_string(),
                    },
                ),
            };
            Some((title, body))
        }
        many => {
            let title = match lang {
                Lang::En => "Quota available".to_string(),
                Lang::Vi => "Hạn mức đã hồi".to_string(),
            };
            let lines: Vec<String> = many
                .iter()
                .map(|ev| match (lang, ev.new_pct) {
                    (_, Some(pct)) => {
                        format!("{} ({}): {pct}%", ev.tool.display(), ev.window.label(lang))
                    }
                    (Lang::En, None) => {
                        format!("{} ({}): reset", ev.tool.display(), ev.window.label(lang))
                    }
                    (Lang::Vi, None) => {
                        format!("{} ({}): đã đặt lại", ev.tool.display(), ev.window.label(lang))
                    }
                })
                .collect();
            Some((title, lines.join("\n")))
        }
    }
}

fn show_recovery_balloon(hwnd: HWND, title: &str, body: &str) {
    let added = APP
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|s| s.tray_added))
        .unwrap_or(false);
    if !added {
        return;
    }

    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_INFO,
        uCallbackMessage: 0,
        hIcon: std::ptr::null_mut(),
        szTip: [0u16; 128],
        dwState: 0,
        dwStateMask: 0,
        szInfo: [0u16; 256],
        Anonymous: NOTIFYICONDATAW_0 { uTimeout: 0 },
        szInfoTitle: [0u16; 64],
        dwInfoFlags: NIIF_INFO,
        guidItem: unsafe { std::mem::zeroed() },
        hBalloonIcon: std::ptr::null_mut(),
    };
    fill_wide_buf(&mut nid.szInfoTitle, title);
    fill_wide_buf(&mut nid.szInfo, body);
    unsafe {
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

fn add_or_update_tray_icon(hwnd: HWND, add: bool) {
    let (snapshot, shown, lang, old_icon, was_added) = {
        let Ok(guard) = APP.lock() else {
            return;
        };
        let Some(state) = guard.as_ref() else {
            return;
        };
        let snap = state.shared.lock().ok().and_then(|s| s.snapshot.clone());
        (
            snap,
            state.config.shown_mask(),
            state.lang,
            state.tray_icon,
            state.tray_added,
        )
    };

    let taskbar_theme = detect_taskbar_theme();
    let new_icon = render_tray_icon(snapshot.as_ref(), shown, taskbar_theme);
    let tip = format_tray_tooltip(snapshot.as_ref(), shown, lang);

    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP,
        uCallbackMessage: WM_APP_TRAY,
        hIcon: new_icon as _,
        szTip: [0u16; 128],
        dwState: 0,
        dwStateMask: 0,
        szInfo: [0u16; 256],
        Anonymous: NOTIFYICONDATAW_0 { uVersion: 0 },
        szInfoTitle: [0u16; 64],
        dwInfoFlags: 0,
        guidItem: unsafe { std::mem::zeroed() },
        hBalloonIcon: std::ptr::null_mut(),
    };
    fill_wide_buf(&mut nid.szTip, &tip);

    let msg = if add || !was_added { NIM_ADD } else { NIM_MODIFY };
    let ok = unsafe { Shell_NotifyIconW(msg, &nid) != 0 };
    if ok {
        if let Ok(mut guard) = APP.lock() {
            if let Some(state) = guard.as_mut() {
                state.tray_icon = new_icon;
                state.tray_added = true;
            }
        }
        if old_icon != 0 && old_icon != new_icon {
            unsafe {
                DestroyIcon(old_icon as _);
            }
        }
    } else if new_icon != 0 {
        unsafe {
            DestroyIcon(new_icon as _);
        }
    }
}

fn remove_tray_icon(hwnd: HWND) {
    let (old_icon, added) = {
        let Ok(mut guard) = APP.lock() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        let icon = state.tray_icon;
        let was_added = state.tray_added;
        state.tray_icon = 0;
        state.tray_added = false;
        (icon, was_added)
    };

    if added {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TRAY_ICON_ID,
            uFlags: 0,
            uCallbackMessage: 0,
            hIcon: std::ptr::null_mut(),
            szTip: [0u16; 128],
            dwState: 0,
            dwStateMask: 0,
            szInfo: [0u16; 256],
            Anonymous: NOTIFYICONDATAW_0 { uVersion: 0 },
            szInfoTitle: [0u16; 64],
            dwInfoFlags: 0,
            guidItem: unsafe { std::mem::zeroed() },
            hBalloonIcon: std::ptr::null_mut(),
        };
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
        }
    }
    if old_icon != 0 {
        unsafe {
            DestroyIcon(old_icon as _);
        }
    }
}

struct SharedState {
    snapshot: Option<QuotaSnapshot>,
    loading: bool,
}

#[derive(Clone, Copy)]
struct ResizeDrag {
    start_cursor: POINT,
    origin_x: i32,
    origin_y: i32,
    start_zoom: f32,
    work_rect: RECT,
}

struct AppState {
    shared: Arc<Mutex<SharedState>>,
    config: WidgetConfig,
    theme: ThemeKind,
    theme_override: Option<ThemeKind>,
    dpi_scale: f32,
    pos_override: Option<(i32, i32)>,
    visible: bool,
    menu_open: bool,
    pin_hovered: bool,
    reload_hovered: bool,
    grip_hovered: bool,
    resizing: Option<ResizeDrag>,
    last_blur_hide: Option<Instant>,
    suppress_next_lbuttonup: bool,
    tray_icon: isize,
    tray_added: bool,
    msg_taskbar_created: u32,
    recovery: RecoveryTracker,
    refresh_pending: bool,
    lang: Lang,
    font: &'static str,
    installed_fonts: Vec<&'static str>,
}

impl AppState {
    fn eff_scale(&self) -> f32 {
        self.dpi_scale * self.config.zoom
    }
}

fn clamp_to_rect(x: i32, y: i32, win_w: i32, win_h: i32, bounds: RECT) -> (i32, i32) {
    let bw = (bounds.right - bounds.left).max(0);
    let bh = (bounds.bottom - bounds.top).max(0);
    let max_x = bounds.left + bw - win_w.min(bw);
    let max_y = bounds.top + bh - win_h.min(bh);
    (x.clamp(bounds.left, max_x), y.clamp(bounds.top, max_y))
}

fn drag_resize_zoom(start_zoom: f32, dpi_scale: f32, card_h: f32, dx: i32, dy: i32) -> f32 {
    let base_w = (CARD_W * dpi_scale).max(1.0);
    let base_h = (card_h * dpi_scale).max(1.0);
    let z_w = (base_w * start_zoom + dx as f32) / base_w;
    let z_h = (base_h * start_zoom + dy as f32) / base_h;
    clamp_zoom((z_w + z_h) * 0.5)
}

fn cap_zoom_to_work(zoom: f32, dpi_scale: f32, card_h: f32, work: RECT) -> f32 {
    let z = clamp_zoom(zoom);
    let avail_w = (work.right - work.left).max(1) as f32;
    let avail_h = (work.bottom - work.top).max(1) as f32;
    let max_zw = avail_w / (CARD_W * dpi_scale).max(1.0);
    let max_zh = avail_h / (card_h * dpi_scale).max(1.0);
    z.min(max_zw).min(max_zh).max(ZOOM_MIN)
}

static APP: Mutex<Option<AppState>> = Mutex::new(None);

fn apply_dwm_style(hwnd: HWND, theme: ThemeKind) {
    let pal = Palette::for_theme(theme);
    let corner: u32 = DWMWCP_ROUND as u32;
    let dark: i32 = if pal.dark_mode { 1 } else { 0 };
    let border: COLORREF = pal.border.to_colorref();
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&corner as *const u32).cast::<c_void>(),
            std::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE as u32,
            (&dark as *const i32).cast::<c_void>(),
            std::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR as u32,
            (&border as *const COLORREF).cast::<c_void>(),
            std::mem::size_of::<COLORREF>() as u32,
        );
    }
}

fn next_reset_delay_ms(snapshot: &QuotaSnapshot, shown: [bool; 3], now: i64) -> Option<u32> {
    let tools = snapshot_tools(snapshot);
    let earliest = (0..3)
        .filter(|&i| shown[i])
        .filter_map(|i| tools[i].next_reset_after(now))
        .min()?;
    let delta = (earliest - now + 5).clamp(1, MAX_RESET_TIMER_SECS);
    Some((delta as u32) * 1000)
}

fn schedule_reset_timer(hwnd: HWND, snapshot: &QuotaSnapshot, shown: [bool; 3]) {
    unsafe {
        let _ = KillTimer(hwnd, TIMER_RESET);
    }
    if let Some(ms) = next_reset_delay_ms(snapshot, shown, time::now_unix()) {
        unsafe {
            SetTimer(hwnd, TIMER_RESET, ms, None);
        }
    }
}

fn apply_window_mode(hwnd: HWND, pinned: bool) {
    unsafe {
        let mut ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        ex |= (WS_EX_TOOLWINDOW | WS_EX_TOPMOST) as isize;
        if pinned {
            ex |= WS_EX_NOACTIVATE as isize;
        } else {
            ex &= !(WS_EX_NOACTIVATE as isize);
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex);
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

fn tray_corner_pos(rc_monitor: RECT, rc_work: RECT, win_w: i32, win_h: i32, scale: f32) -> (i32, i32) {
    let margin = (12.0 * scale).round() as i32;
    let (x, y) = if rc_work.top > rc_monitor.top {
        (rc_work.right - win_w - margin, rc_work.top + margin)
    } else if rc_work.left > rc_monitor.left {
        (rc_work.left + margin, rc_work.bottom - win_h - margin)
    } else {
        (rc_work.right - win_w - margin, rc_work.bottom - win_h - margin)
    };
    let max_x = (rc_work.right - win_w).max(rc_work.left);
    let max_y = (rc_work.bottom - win_h).max(rc_work.top);
    (x.clamp(rc_work.left, max_x), y.clamp(rc_work.top, max_y))
}

fn tray_anchor_point(hwnd: HWND, from_click: bool) -> POINT {
    let id = NOTIFYICONIDENTIFIER {
        cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
        hWnd: hwnd,
        uID: TRAY_ICON_ID,
        guidItem: unsafe { std::mem::zeroed() },
    };
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let hr = unsafe { Shell_NotifyIconGetRect(&id, &mut rect) };
    if hr >= 0 && rect.right > rect.left && rect.bottom > rect.top {
        return POINT {
            x: (rect.left + rect.right) / 2,
            y: (rect.top + rect.bottom) / 2,
        };
    }
    if from_click {
        let mut pt = POINT { x: 0, y: 0 };
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            return pt;
        }
    }
    POINT { x: 0, y: 0 }
}

fn monitor_info_and_scale(anchor: POINT) -> (MONITORINFO, f32) {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        rcMonitor: RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        },
        rcWork: RECT {
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
        },
        dwFlags: 0,
    };
    let mut dpi_x: u32 = 96;
    let mut dpi_y: u32 = 96;
    unsafe {
        let hmon = MonitorFromPoint(anchor, MONITOR_DEFAULTTONEAREST);
        if !hmon.is_null() {
            let _ = GetMonitorInfoW(hmon, &mut mi);
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) < 0 {
                dpi_x = GetDpiForSystem().max(96);
            }
        } else {
            dpi_x = GetDpiForSystem().max(96);
        }
    }
    (mi, (dpi_x.max(96) as f32 / 96.0).clamp(0.75, 4.0))
}

fn show_card(hwnd: HWND, from_click: bool) {
    let (pinned, pos_override, saved_pos, theme, shown_count, zoom) = {
        let Ok(guard) = APP.lock() else {
            return;
        };
        let Some(state) = guard.as_ref() else {
            return;
        };
        (
            state.config.pinned,
            state.pos_override,
            (state.config.x, state.config.y),
            state.theme,
            state.config.shown_count(),
            state.config.zoom,
        )
    };
    let card_h = card_height(shown_count);

    let (x, y, dpi_scale, eff_zoom) = if let Some((px, py)) = pos_override {
        let (mi, sc) = monitor_info_and_scale(POINT { x: px, y: py });
        let z = cap_zoom_to_work(zoom, sc, card_h, mi.rcWork);
        let eff = sc * z;
        let win_w = (CARD_W * eff).round() as i32;
        let win_h = (card_h * eff).round() as i32;
        let (cx, cy) = clamp_position(px, py, win_w, win_h);
        (cx, cy, sc, z)
    } else if let (Some(sx), Some(sy)) = saved_pos {
        let (mi, sc) = monitor_info_and_scale(POINT { x: sx, y: sy });
        let z = cap_zoom_to_work(zoom, sc, card_h, mi.rcWork);
        let eff = sc * z;
        let win_w = (CARD_W * eff).round() as i32;
        let win_h = (card_h * eff).round() as i32;
        let (cx, cy) = clamp_to_rect(sx, sy, win_w, win_h, mi.rcWork);
        (cx, cy, sc, z)
    } else {
        let anchor = tray_anchor_point(hwnd, from_click);
        let (mi, sc) = monitor_info_and_scale(anchor);
        let z = cap_zoom_to_work(zoom, sc, card_h, mi.rcWork);
        let eff = sc * z;
        let win_w = (CARD_W * eff).round() as i32;
        let win_h = (card_h * eff).round() as i32;
        let (cx, cy) = tray_corner_pos(mi.rcMonitor, mi.rcWork, win_w, win_h, eff);
        (cx, cy, sc, z)
    };

    if let Ok(mut guard) = APP.lock() {
        if let Some(state) = guard.as_mut() {
            state.dpi_scale = dpi_scale;
            state.config.zoom = eff_zoom;
            state.visible = true;
            state.last_blur_hide = None;
            state.suppress_next_lbuttonup = false;
        }
    }

    let eff = dpi_scale * eff_zoom;
    let win_w = (CARD_W * eff).round() as i32;
    let win_h = (card_h * eff).round() as i32;
    apply_dwm_style(hwnd, theme);
    apply_window_mode(hwnd, pinned);
    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, win_w, win_h, SWP_NOACTIVATE);
        SetTimer(hwnd, TIMER_TICK, TICK_INTERVAL_MS, None);
        InvalidateRect(hwnd, std::ptr::null(), 0);
        if pinned {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }
    }
}

fn hide_card(hwnd: HWND, from_blur: bool) {
    if let Ok(mut guard) = APP.lock() {
        if let Some(state) = guard.as_mut() {
            state.visible = false;
            state.pin_hovered = false;
            state.reload_hovered = false;
            state.grip_hovered = false;
            state.resizing = None;
            state.last_blur_hide = if from_blur { Some(Instant::now()) } else { None };
        }
    }
    unsafe {
        KillTimer(hwnd, TIMER_TICK);
        ShowWindow(hwnd, SW_HIDE);
    }
}

fn apply_zoom(hwnd: HWND, new_zoom: f32) {
    let z = round_zoom(new_zoom);
    let (visible, dpi_scale, shown_count, pinned) = {
        let Ok(mut guard) = APP.lock() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        state.config.zoom = z;
        let _ = state.config.save();
        (
            state.visible,
            state.dpi_scale,
            state.config.shown_count(),
            state.config.pinned,
        )
    };
    if !visible {
        return;
    }

    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    unsafe {
        GetWindowRect(hwnd, &mut rect);
    }
    let card_h = card_height(shown_count);
    let anchor = POINT {
        x: (rect.left + rect.right) / 2,
        y: (rect.top + rect.bottom) / 2,
    };
    let (mi, mon_dpi) = monitor_info_and_scale(anchor);
    let dpi = if mon_dpi > 0.0 { mon_dpi } else { dpi_scale };
    let capped_z = cap_zoom_to_work(z, dpi, card_h, mi.rcWork);
    let eff = dpi * capped_z;
    let win_w = (CARD_W * eff).round() as i32;
    let win_h = (card_h * eff).round() as i32;
    let (nx, ny) = clamp_to_rect(rect.left, rect.top, win_w, win_h, mi.rcWork);
    if let Ok(mut guard) = APP.lock() {
        if let Some(state) = guard.as_mut() {
            state.dpi_scale = dpi;
            state.config.zoom = round_zoom(capped_z);
            if nx != rect.left || ny != rect.top {
                state.config.x = Some(nx);
                state.config.y = Some(ny);
            }
            let _ = state.config.save();
        }
    }
    unsafe {
        SetWindowPos(hwnd, HWND_TOPMOST, nx, ny, win_w, win_h, SWP_NOACTIVATE);
        InvalidateRect(hwnd, std::ptr::null(), 0);
        if !pinned {
            SetForegroundWindow(hwnd);
        }
    }
}

fn apply_font(hwnd: HWND, font_name: &'static str) {
    let visible = {
        let Ok(mut guard) = APP.lock() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        state.font = font_name;
        state.config.font = Some(font_name.to_string());
        let _ = state.config.save();
        state.visible
    };
    if visible {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

fn finish_resize(hwnd: HWND) {
    let had_resize = APP
        .lock()
        .ok()
        .and_then(|mut g| g.as_mut().map(|s| s.resizing.take().is_some()))
        .unwrap_or(false);
    if !had_resize {
        return;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let got_rect = unsafe { GetWindowRect(hwnd, &mut rect) } != 0;
    if let Ok(mut guard) = APP.lock() {
        if let Some(state) = guard.as_mut() {
            state.config.zoom = round_zoom(state.config.zoom);
            if got_rect {
                state.config.x = Some(rect.left);
                state.config.y = Some(rect.top);
            }
            let _ = state.config.save();
        }
    }
    unsafe {
        ReleaseCapture();
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

fn toggle_pin(hwnd: HWND, from_tray: bool) {
    let (new_pinned, was_visible) = {
        let Ok(mut guard) = APP.lock() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        let new_pinned = !state.config.pinned;
        let was_visible = state.visible;
        state.config.pinned = new_pinned;
        if new_pinned && was_visible {
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if unsafe { GetWindowRect(hwnd, &mut rect) } != 0 {
                state.config.x = Some(rect.left);
                state.config.y = Some(rect.top);
            }
        }
        let _ = state.config.save();
        (new_pinned, was_visible)
    };

    apply_window_mode(hwnd, new_pinned);
    if new_pinned {
        if !was_visible {
            show_card(hwnd, from_tray);
        } else {
            unsafe {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
        }
    } else if was_visible {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
        }
    }
}

fn toggle_tool_visibility(hwnd: HWND, idx: usize, from_tray: bool) {
    let (turned_on, shown, visible, pinned, pos_override, scale, snap_opt) = {
        let Ok(mut guard) = APP.lock() else {
            return;
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        let mut mask = state.config.shown_mask();
        let currently_on = mask[idx];
        let count = mask.into_iter().filter(|&v| v).count();
        if currently_on && count <= 1 {
            return;
        }
        let turned_on = !currently_on;
        mask[idx] = turned_on;
        state.config.show_codex = mask[0];
        state.config.show_agy = mask[1];
        state.config.show_claude = mask[2];
        let _ = state.config.save();
        if !turned_on {
            state.recovery.slots[idx] = [SlotState::Unknown; 2];
        }
        let snap_opt = state.shared.lock().ok().and_then(|s| s.snapshot.clone());
        (
            turned_on,
            mask,
            state.visible,
            state.config.pinned,
            state.pos_override,
            state.eff_scale(),
            snap_opt,
        )
    };

    if let Some(snap) = snap_opt.as_ref() {
        schedule_reset_timer(hwnd, snap, shown);
    }
    add_or_update_tray_icon(hwnd, false);

    if visible {
        let count = shown.into_iter().filter(|&v| v).count();
        let win_w = (CARD_W * scale).round() as i32;
        let win_h = (card_height(count) * scale).round() as i32;
        let (x, y) = if !pinned && pos_override.is_none() {
            let anchor = tray_anchor_point(hwnd, from_tray);
            let (mi, _) = monitor_info_and_scale(anchor);
            tray_corner_pos(mi.rcMonitor, mi.rcWork, win_w, win_h, scale)
        } else {
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            unsafe {
                GetWindowRect(hwnd, &mut rect);
            }
            clamp_position(rect.left, rect.top, win_w, win_h)
        };
        unsafe {
            SetWindowPos(hwnd, HWND_TOPMOST, x, y, win_w, win_h, SWP_NOACTIVATE);
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }

    if turned_on {
        trigger_refresh(hwnd);
    }
}

fn trigger_refresh(hwnd: HWND) {
    let (shared, visible, shown) = {
        let mut guard = match APP.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        let Some(state) = guard.as_mut() else {
            return;
        };
        let shown = state.config.shown_mask();
        let mut s = match state.shared.lock() {
            Ok(g) => g,
            Err(_) => return,
        };
        if s.loading {
            state.refresh_pending = true;
            return;
        }
        s.loading = true;
        (Arc::clone(&state.shared), state.visible, shown)
    };
    if visible {
        unsafe {
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
    let hwnd_val = hwnd as isize;
    std::thread::spawn(move || {
        let snap = fetch_selected(shown[0], shown[1], shown[2]);
        if let Ok(mut s) = shared.lock() {
            s.snapshot = Some(snap);
            s.loading = false;
        }
        unsafe {
            PostMessageW(hwnd_val as HWND, WM_APP_DATA_READY, 0, 0);
        }
    });
}

fn paint_window(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.is_null() {
        return;
    }

    let (
        visible,
        snapshot,
        loading,
        theme,
        scale,
        pinned,
        pin_hovered,
        reload_hovered,
        grip_hovered,
        shown,
        lang,
        font_face,
    ) = {
        let Ok(guard) = APP.lock() else {
            unsafe { EndPaint(hwnd, &ps) };
            return;
        };
        let Some(state) = guard.as_ref() else {
            unsafe { EndPaint(hwnd, &ps) };
            return;
        };
        if !state.visible {
            unsafe { EndPaint(hwnd, &ps) };
            return;
        }
        let Ok(s) = state.shared.lock() else {
            unsafe { EndPaint(hwnd, &ps) };
            return;
        };
        (
            state.visible,
            s.snapshot.clone(),
            s.loading,
            state.theme,
            state.eff_scale(),
            state.config.pinned,
            state.pin_hovered,
            state.reload_hovered,
            state.grip_hovered,
            state.config.shown_mask(),
            state.lang,
            state.font,
        )
    };

    if !visible {
        unsafe { EndPaint(hwnd, &ps) };
        return;
    }

    let count = shown_indices(shown).len();
    let w = (CARD_W * scale).round() as i32;
    let h = (card_height(count) * scale).round() as i32;
    if let Some(mut surface) = unsafe { DibSurface::new(w, h) } {
        render_into_surface(
            &mut surface,
            snapshot.as_ref(),
            loading,
            theme,
            scale,
            false,
            pinned,
            pin_hovered,
            reload_hovered,
            grip_hovered,
            shown,
            lang,
            font_face,
        );
        unsafe {
            BitBlt(hdc, 0, 0, w, h, surface.hdc, 0, 0, SRCCOPY);
        }
    }
    unsafe {
        EndPaint(hwnd, &ps);
    }
}

fn show_context_menu(hwnd: HWND, from_tray: bool) {
    let (pinned, shown, notify_recovery, lang, zoom, font, fonts) = APP
        .lock()
        .ok()
        .and_then(|g| {
            g.as_ref().map(|s| {
                (
                    s.config.pinned,
                    s.config.shown_mask(),
                    s.config.notify_recovery,
                    s.lang,
                    s.config.zoom,
                    s.font,
                    s.installed_fonts.clone(),
                )
            })
        })
        .unwrap_or_else(|| {
            (
                false,
                [true, true, true],
                true,
                Lang::En,
                1.0,
                DEFAULT_FONT,
                vec![DEFAULT_FONT],
            )
        });
    let shown_count = shown.into_iter().filter(|&v| v).count();
    let autostart = is_autostart_enabled();

    if let Ok(mut guard) = APP.lock() {
        if let Some(state) = guard.as_mut() {
            state.menu_open = true;
        }
    }

    let cmd = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            if let Ok(mut guard) = APP.lock() {
                if let Some(state) = guard.as_mut() {
                    state.menu_open = false;
                }
            }
            return;
        }
        let (lbl_refresh, lbl_pin, lbl_codex, lbl_agy, lbl_claude, lbl_notify, lbl_autostart, lbl_quit) =
            match lang {
                Lang::En => (
                    "Refresh",
                    "Pin",
                    "Show Codex",
                    "Show agy",
                    "Show Claude",
                    "Notify on reset",
                    "Start with Windows",
                    "Quit",
                ),
                Lang::Vi => (
                    "Làm mới",
                    "Ghim",
                    "Hiện Codex",
                    "Hiện agy",
                    "Hiện Claude",
                    "Thông báo khi hồi",
                    "Chạy cùng Windows",
                    "Thoát",
                ),
            };
        let s_refresh = wide(lbl_refresh);
        let s_pin = wide(lbl_pin);
        let s_codex = wide(lbl_codex);
        let s_agy = wide(lbl_agy);
        let s_claude = wide(lbl_claude);
        let s_notify = wide(lbl_notify);
        let s_lang_menu = wide("Language / Ngôn ngữ");
        let s_lang_en = wide("English");
        let s_lang_vi = wide("Tiếng Việt");
        let s_size_menu = wide("Kích cỡ / Size");
        let s_font_menu = wide("Phông chữ / Font");
        let s_autostart = wide(lbl_autostart);
        let s_quit = wide(lbl_quit);

        AppendMenuW(menu, MF_STRING, CMD_REFRESH as usize, s_refresh.as_ptr());
        AppendMenuW(
            menu,
            MF_STRING | if pinned { MF_CHECKED } else { MF_UNCHECKED },
            CMD_PIN as usize,
            s_pin.as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        let tool_items = [
            (CMD_SHOW_CODEX, shown[0], &s_codex),
            (CMD_SHOW_AGY, shown[1], &s_agy),
            (CMD_SHOW_CLAUDE, shown[2], &s_claude),
        ];
        for (id, checked, label) in tool_items {
            let mut flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            if checked && shown_count == 1 {
                flags |= MF_GRAYED;
            }
            AppendMenuW(menu, flags, id as usize, label.as_ptr());
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(
            menu,
            MF_STRING | if notify_recovery { MF_CHECKED } else { MF_UNCHECKED },
            CMD_NOTIFY as usize,
            s_notify.as_ptr(),
        );
        let lang_sub = CreatePopupMenu();
        if !lang_sub.is_null() {
            AppendMenuW(
                lang_sub,
                MF_STRING | if lang == Lang::En { MF_CHECKED } else { MF_UNCHECKED },
                CMD_LANG_EN as usize,
                s_lang_en.as_ptr(),
            );
            AppendMenuW(
                lang_sub,
                MF_STRING | if lang == Lang::Vi { MF_CHECKED } else { MF_UNCHECKED },
                CMD_LANG_VI as usize,
                s_lang_vi.as_ptr(),
            );
            AppendMenuW(menu, MF_POPUP, lang_sub as usize, s_lang_menu.as_ptr());
        }
        let size_sub = CreatePopupMenu();
        if !size_sub.is_null() {
            for &(id, preset, label) in ZOOM_PRESETS {
                let s_lbl = wide(label);
                let checked = (zoom - preset).abs() < 0.015;
                AppendMenuW(
                    size_sub,
                    MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED },
                    id as usize,
                    s_lbl.as_ptr(),
                );
            }
            AppendMenuW(menu, MF_POPUP, size_sub as usize, s_size_menu.as_ptr());
        }
        let font_sub = CreatePopupMenu();
        if !font_sub.is_null() {
            for (idx, &fname) in fonts.iter().enumerate() {
                let s_lbl = wide(fname);
                let checked = fname == font;
                AppendMenuW(
                    font_sub,
                    MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED },
                    (CMD_FONT_BASE + idx as u32) as usize,
                    s_lbl.as_ptr(),
                );
            }
            AppendMenuW(menu, MF_POPUP, font_sub as usize, s_font_menu.as_ptr());
        }
        AppendMenuW(
            menu,
            MF_STRING | if autostart { MF_CHECKED } else { MF_UNCHECKED },
            CMD_AUTOSTART as usize,
            s_autostart.as_ptr(),
        );
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        AppendMenuW(menu, MF_STRING, CMD_QUIT as usize, s_quit.as_ptr());

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY,
            pt.x,
            pt.y,
            0,
            hwnd,
            std::ptr::null(),
        ) as u32;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        cmd
    };

    if let Ok(mut guard) = APP.lock() {
        if let Some(state) = guard.as_mut() {
            state.menu_open = false;
        }
    }

    match cmd {
        CMD_REFRESH => {
            trigger_refresh(hwnd);
            if !from_tray && !pinned {
                let vis = APP
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.visible))
                    .unwrap_or(false);
                if vis {
                    unsafe {
                        SetForegroundWindow(hwnd);
                    }
                }
            }
        }
        CMD_PIN => toggle_pin(hwnd, from_tray),
        CMD_SHOW_CODEX => toggle_tool_visibility(hwnd, 0, from_tray),
        CMD_SHOW_AGY => toggle_tool_visibility(hwnd, 1, from_tray),
        CMD_SHOW_CLAUDE => toggle_tool_visibility(hwnd, 2, from_tray),
        CMD_NOTIFY => {
            if let Ok(mut guard) = APP.lock() {
                if let Some(state) = guard.as_mut() {
                    state.config.notify_recovery = !state.config.notify_recovery;
                    let _ = state.config.save();
                }
            }
        }
        CMD_LANG_EN | CMD_LANG_VI => {
            let new_lang = if cmd == CMD_LANG_VI { Lang::Vi } else { Lang::En };
            let visible = APP
                .lock()
                .ok()
                .and_then(|mut g| {
                    g.as_mut().map(|state| {
                        state.lang = new_lang;
                        state.config.lang = Some(new_lang.code().to_string());
                        let _ = state.config.save();
                        state.visible
                    })
                })
                .unwrap_or(false);
            add_or_update_tray_icon(hwnd, false);
            if visible {
                unsafe {
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
        }
        CMD_ZOOM_80 | CMD_ZOOM_100 | CMD_ZOOM_125 | CMD_ZOOM_150 | CMD_ZOOM_200 => {
            if let Some(&(_, z, _)) = ZOOM_PRESETS.iter().find(|&&(id, _, _)| id == cmd) {
                apply_zoom(hwnd, z);
            }
        }
        id if id >= CMD_FONT_BASE && (id - CMD_FONT_BASE) < fonts.len() as u32 => {
            apply_font(hwnd, fonts[(id - CMD_FONT_BASE) as usize]);
        }
        CMD_AUTOSTART => set_autostart(!autostart),
        CMD_QUIT => unsafe {
            DestroyWindow(hwnd);
        },
        0 => {
            if !from_tray && !pinned {
                let vis = APP
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| s.visible))
                    .unwrap_or(false);
                if vis && unsafe { GetForegroundWindow() } != hwnd {
                    hide_card(hwnd, false);
                }
            }
        }
        _ => {}
    }
}

fn handle_tray_message(hwnd: HWND, lparam: LPARAM) {
    let ev = (lparam as u32) & 0xFFFF;
    match ev {
        WM_LBUTTONDOWN => {
            if let Ok(mut guard) = APP.lock() {
                if let Some(state) = guard.as_mut() {
                    let recent_blur = state
                        .last_blur_hide
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(300));
                    if !state.visible && recent_blur {
                        state.suppress_next_lbuttonup = true;
                    }
                }
            }
        }
        WM_LBUTTONUP | NIN_SELECT | NIN_KEYSELECT => {
            enum Action {
                Ignore,
                Show,
                Hide,
            }
            let action = {
                let Ok(mut guard) = APP.lock() else {
                    return;
                };
                let Some(state) = guard.as_mut() else {
                    return;
                };
                if state.suppress_next_lbuttonup {
                    state.suppress_next_lbuttonup = false;
                    state.last_blur_hide = None;
                    Action::Ignore
                } else if !state.visible
                    && state
                        .last_blur_hide
                        .is_some_and(|t| t.elapsed() < Duration::from_millis(BLUR_DEBOUNCE_MS))
                {
                    state.last_blur_hide = None;
                    Action::Ignore
                } else if state.visible {
                    Action::Hide
                } else {
                    Action::Show
                }
            };
            match action {
                Action::Ignore => {}
                Action::Show => show_card(hwnd, true),
                Action::Hide => hide_card(hwnd, false),
            }
        }
        WM_RBUTTONUP | WM_CONTEXTMENU => {
            show_context_menu(hwnd, true);
        }
        _ => {}
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint_window(hwnd);
            0
        }
        WM_ACTIVATE => {
            let active = (wparam & 0xFFFF) as u32;
            if active == WA_INACTIVE {
                finish_resize(hwnd);
                let should_hide = APP
                    .lock()
                    .ok()
                    .and_then(|g| {
                        g.as_ref()
                            .map(|s| !s.config.pinned && s.visible && !s.menu_open)
                    })
                    .unwrap_or(false);
                if should_hide {
                    hide_card(hwnd, true);
                }
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                let should_hide = APP
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().map(|s| !s.config.pinned && s.visible))
                    .unwrap_or(false);
                if should_hide {
                    hide_card(hwnd, false);
                    return 0;
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEACTIVATE => {
            let pinned = APP
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|s| s.config.pinned))
                .unwrap_or(false);
            if pinned {
                MA_NOACTIVATE as LRESULT
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_MOUSEMOVE => {
            let resize_info = APP.lock().ok().and_then(|g| {
                g.as_ref().and_then(|s| {
                    s.resizing
                        .map(|rd| (rd, s.dpi_scale, card_height(s.config.shown_count())))
                })
            });
            if let Some((rd, dpi_scale, card_h)) = resize_info {
                let mut pt = POINT { x: 0, y: 0 };
                if GetCursorPos(&mut pt) != 0 {
                    let dx = pt.x - rd.start_cursor.x;
                    let dy = pt.y - rd.start_cursor.y;
                    let raw_z = drag_resize_zoom(rd.start_zoom, dpi_scale, card_h, dx, dy);
                    let new_z = cap_zoom_to_work(raw_z, dpi_scale, card_h, rd.work_rect);
                    let eff = dpi_scale * new_z;
                    let new_w = (CARD_W * eff).round() as i32;
                    let new_h = (card_h * eff).round() as i32;
                    let (nx, ny) =
                        clamp_to_rect(rd.origin_x, rd.origin_y, new_w, new_h, rd.work_rect);
                    let changed = APP
                        .lock()
                        .ok()
                        .and_then(|mut g| {
                            g.as_mut().map(|s| {
                                let c = (s.config.zoom - new_z).abs() > 0.002;
                                s.config.zoom = new_z;
                                c
                            })
                        })
                        .unwrap_or(false);
                    if changed {
                        SetWindowPos(hwnd, HWND_TOPMOST, nx, ny, new_w, new_h, SWP_NOACTIVATE);
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                }
                return 0;
            }

            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (changed, visible) = {
                let Ok(mut guard) = APP.lock() else {
                    return 0;
                };
                let Some(state) = guard.as_mut() else {
                    return 0;
                };
                let eff = state.eff_scale();
                let card_h = card_height(state.config.shown_count());
                let over_pin = state.visible && pin_hit_test(x, y, eff);
                let over_reload = state.visible && reload_hit_test(x, y, eff);
                let over_grip =
                    state.visible && !state.config.pinned && grip_hit_test(x, y, card_h, eff);
                let changed = over_pin != state.pin_hovered
                    || over_reload != state.reload_hovered
                    || over_grip != state.grip_hovered;
                state.pin_hovered = over_pin;
                state.reload_hovered = over_reload;
                state.grip_hovered = over_grip;
                (changed, state.visible)
            };
            if visible {
                let mut tme = TRACKMOUSEEVENT {
                    cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut tme);
            }
            if changed {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_MOUSELEAVE => {
            let changed = APP
                .lock()
                .ok()
                .and_then(|mut g| {
                    g.as_mut().map(|s| {
                        let c = s.pin_hovered || s.reload_hovered || s.grip_hovered;
                        s.pin_hovered = false;
                        s.reload_hovered = false;
                        s.grip_hovered = false;
                        c
                    })
                })
                .unwrap_or(false);
            if changed {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_SETCURSOR => {
            enum CursorKind {
                Default,
                Hand,
                Resize,
            }
            let kind = APP
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|s| {
                        if !s.visible {
                            return CursorKind::Default;
                        }
                        if s.resizing.is_some() || (!s.config.pinned && s.grip_hovered) {
                            return CursorKind::Resize;
                        }
                        if s.pin_hovered {
                            return CursorKind::Hand;
                        }
                        if s.reload_hovered {
                            let loading = s.shared.lock().map(|sh| sh.loading).unwrap_or(false);
                            if !loading {
                                return CursorKind::Hand;
                            }
                        }
                        CursorKind::Default
                    })
                })
                .unwrap_or(CursorKind::Default);
            match kind {
                CursorKind::Resize => {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_SIZENWSE));
                    1
                }
                CursorKind::Hand => {
                    SetCursor(LoadCursorW(std::ptr::null_mut(), IDC_HAND));
                    1
                }
                CursorKind::Default => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_LBUTTONDOWN => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (hit_pin, hit_reload, hit_grip, loading, pinned, start_zoom) = APP
                .lock()
                .ok()
                .and_then(|g| {
                    g.as_ref().map(|s| {
                        let eff = s.eff_scale();
                        let card_h = card_height(s.config.shown_count());
                        let loading = s.shared.lock().map(|sh| sh.loading).unwrap_or(false);
                        (
                            pin_hit_test(x, y, eff),
                            reload_hit_test(x, y, eff),
                            grip_hit_test(x, y, card_h, eff),
                            loading,
                            s.config.pinned,
                            s.config.zoom,
                        )
                    })
                })
                .unwrap_or((false, false, false, false, false, 1.0));
            if hit_pin {
                toggle_pin(hwnd, false);
            } else if hit_reload {
                if !loading {
                    trigger_refresh(hwnd);
                }
            } else if !pinned && hit_grip {
                let mut cursor = POINT { x: 0, y: 0 };
                let mut rect = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                if GetCursorPos(&mut cursor) != 0 && GetWindowRect(hwnd, &mut rect) != 0 {
                    let (mi, _) = monitor_info_and_scale(POINT {
                        x: (rect.left + rect.right) / 2,
                        y: (rect.top + rect.bottom) / 2,
                    });
                    if let Ok(mut guard) = APP.lock() {
                        if let Some(state) = guard.as_mut() {
                            state.resizing = Some(ResizeDrag {
                                start_cursor: cursor,
                                origin_x: rect.left,
                                origin_y: rect.top,
                                start_zoom,
                                work_rect: mi.rcWork,
                            });
                        }
                    }
                    SetCapture(hwnd);
                }
            } else if !pinned {
                ReleaseCapture();
                SendMessageW(hwnd, WM_NCLBUTTONDOWN, HTCAPTION as WPARAM, 0);
            }
            0
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            finish_resize(hwnd);
            0
        }
        WM_EXITSIZEMOVE => {
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            if GetWindowRect(hwnd, &mut rect) != 0 {
                if let Ok(mut guard) = APP.lock() {
                    if let Some(state) = guard.as_mut() {
                        state.config.x = Some(rect.left);
                        state.config.y = Some(rect.top);
                        let _ = state.config.save();
                    }
                }
            }
            0
        }
        WM_RBUTTONUP => {
            show_context_menu(hwnd, false);
            0
        }
        WM_APP_TRAY => {
            handle_tray_message(hwnd, lparam);
            0
        }
        WM_APP_SHOW_POPUP => {
            let (visible, pinned) = APP
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|s| (s.visible, s.config.pinned)))
                .unwrap_or((false, false));
            if !visible {
                show_card(hwnd, false);
            } else if !pinned {
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
            }
            0
        }
        WM_DPICHANGED => {
            let new_dpi = (wparam & 0xFFFF) as f32;
            let new_dpi_scale = (new_dpi / 96.0).clamp(0.75, 4.0);
            let (visible, shown_count, zoom) = APP
                .lock()
                .ok()
                .and_then(|mut g| {
                    g.as_mut().map(|state| {
                        state.dpi_scale = new_dpi_scale;
                        (state.visible, state.config.shown_count(), state.config.zoom)
                    })
                })
                .unwrap_or((false, 3, 1.0));
            if visible {
                let suggested = &*(lparam as *const RECT);
                let eff = new_dpi_scale * zoom;
                let w = (CARD_W * eff).round() as i32;
                let h = (card_height(shown_count) * eff).round() as i32;
                SetWindowPos(
                    hwnd,
                    std::ptr::null_mut(),
                    suggested.left,
                    suggested.top,
                    w,
                    h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            add_or_update_tray_icon(hwnd, false);
            0
        }
        WM_SETTINGCHANGE => {
            let (new_theme, visible) = {
                let Ok(mut guard) = APP.lock() else {
                    return 0;
                };
                let Some(state) = guard.as_mut() else {
                    return 0;
                };
                let changed = if state.theme_override.is_none() {
                    let t = detect_system_theme();
                    if t != state.theme {
                        state.theme = t;
                        Some(t)
                    } else {
                        None
                    }
                } else {
                    None
                };
                (changed, state.visible)
            };
            if visible {
                if let Some(t) = new_theme {
                    apply_dwm_style(hwnd, t);
                    InvalidateRect(hwnd, std::ptr::null(), 0);
                }
            }
            add_or_update_tray_icon(hwnd, false);
            0
        }
        WM_APP_DATA_READY => {
            let now = time::now_unix();
            let (snap_opt, shown, visible, notify, lang, events, pending) = APP
                .lock()
                .ok()
                .and_then(|mut g| {
                    g.as_mut().map(|s| {
                        let snap = s.shared.lock().ok().and_then(|sh| sh.snapshot.clone());
                        let shown = s.config.shown_mask();
                        let events = snap
                            .as_ref()
                            .map(|sp| s.recovery.update(sp, shown, now))
                            .unwrap_or_default();
                        let pending = s.refresh_pending;
                        s.refresh_pending = false;
                        (
                            snap,
                            shown,
                            s.visible,
                            s.config.notify_recovery,
                            s.lang,
                            events,
                            pending,
                        )
                    })
                })
                .unwrap_or((None, [true, true, true], false, true, Lang::En, Vec::new(), false));
            if let Some(snap) = snap_opt {
                schedule_reset_timer(hwnd, &snap, shown);
            }
            add_or_update_tray_icon(hwnd, false);
            if notify {
                if let Some((title, body)) = format_recovery_balloon(&events, lang) {
                    show_recovery_balloon(hwnd, &title, &body);
                }
            }
            if visible {
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            if pending {
                trigger_refresh(hwnd);
            }
            0
        }
        WM_TIMER => {
            match wparam {
                TIMER_REFRESH => trigger_refresh(hwnd),
                TIMER_RESET => {
                    KillTimer(hwnd, TIMER_RESET);
                    trigger_refresh(hwnd);
                }
                TIMER_TICK => {
                    let visible = APP
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|s| s.visible))
                        .unwrap_or(false);
                    if visible {
                        InvalidateRect(hwnd, std::ptr::null(), 0);
                    }
                }
                _ => {}
            }
            0
        }
        WM_CLOSE => {
            DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            remove_tray_icon(hwnd);
            KillTimer(hwnd, TIMER_REFRESH);
            KillTimer(hwnd, TIMER_RESET);
            KillTimer(hwnd, TIMER_TICK);
            PostQuitMessage(0);
            0
        }
        _ => {
            let taskbar_msg = APP
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|s| s.msg_taskbar_created))
                .unwrap_or(0);
            if taskbar_msg != 0 && msg == taskbar_msg {
                add_or_update_tray_icon(hwnd, true);
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
    }
}

fn clamp_position(x: i32, y: i32, win_w: i32, win_h: i32) -> (i32, i32) {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw <= 0 || vh <= 0 {
            return (x, y);
        }
        let max_x = vx + vw - win_w.min(vw);
        let max_y = vy + vh - win_h.min(vh);
        (x.clamp(vx, max_x), y.clamp(vy, max_y))
    }
}

fn run_widget(args: CliArgs) -> i32 {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let mutex_name = wide(SINGLETON_MUTEX);
        let mutex = CreateMutexW(std::ptr::null(), 0, mutex_name.as_ptr());
        if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
            let class_name = wide(WINDOW_CLASS);
            let existing = FindWindowW(class_name.as_ptr(), std::ptr::null());
            if !existing.is_null() {
                PostMessageW(existing, WM_APP_SHOW_POPUP, 0, 0);
            }
            CloseHandle(mutex);
            return 0;
        }

        let config = WidgetConfig::load();
        let lang = resolve_lang(args.lang, &config);
        let fonts = installed_fonts();
        let font = resolve_font(args.font, &config, &fonts);
        let dpi = GetDpiForSystem().max(96) as f32;
        let dpi_scale = dpi / 96.0;
        let eff_scale = dpi_scale * config.zoom;
        let win_w = (CARD_W * eff_scale).round() as i32;
        let win_h = (card_height(config.shown_count()) * eff_scale).round() as i32;
        let theme = args.theme.unwrap_or_else(detect_system_theme);
        let start_pinned = config.pinned;
        let msg_taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());

        if let Ok(mut guard) = APP.lock() {
            *guard = Some(AppState {
                shared: Arc::new(Mutex::new(SharedState {
                    snapshot: None,
                    loading: false,
                })),
                config,
                theme,
                theme_override: args.theme,
                dpi_scale,
                pos_override: args.pos,
                visible: false,
                menu_open: false,
                pin_hovered: false,
                reload_hovered: false,
                grip_hovered: false,
                resizing: None,
                last_blur_hide: None,
                suppress_next_lbuttonup: false,
                tray_icon: 0,
                tray_added: false,
                msg_taskbar_created,
                recovery: RecoveryTracker::default(),
                refresh_pending: false,
                lang,
                font,
                installed_fonts: fonts,
            });
        }

        let hinstance = GetModuleHandleW(std::ptr::null());
        let class_name = wide(WINDOW_CLASS);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: std::ptr::null_mut(),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: std::ptr::null_mut(),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: std::ptr::null_mut(),
        };
        if RegisterClassExW(&wc) == 0 {
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            return 1;
        }

        let mut ex_style = WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        if start_pinned {
            ex_style |= WS_EX_NOACTIVATE;
        }
        let title = wide(match lang {
            Lang::En => "Quota",
            Lang::Vi => "Hạn mức",
        });
        let hwnd = CreateWindowExW(
            ex_style,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
            return 1;
        }

        apply_dwm_style(hwnd, theme);
        add_or_update_tray_icon(hwnd, true);
        if start_pinned {
            show_card(hwnd, false);
        }
        SetTimer(hwnd, TIMER_REFRESH, REFRESH_INTERVAL_MS, None);
        trigger_refresh(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        if !mutex.is_null() {
            CloseHandle(mutex);
        }
        0
    }
}

fn main() {
    let args = parse_args();
    let code = if let Some(path) = args.shot {
        let cfg = WidgetConfig::load();
        let shown = args.hide.unwrap_or_else(|| cfg.shown_mask());
        let lang = resolve_lang(args.lang, &cfg);
        let theme = args.theme.unwrap_or_else(detect_system_theme);
        let scale = args.scale.unwrap_or(1.0);
        let zoom = args.zoom.unwrap_or(cfg.zoom);
        let fonts = installed_fonts();
        let font = resolve_font(args.font, &cfg, &fonts);
        run_shot(&path, theme, scale * zoom, args.pinned, shown, lang, font)
    } else {
        run_widget(args)
    };
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;
    use quota_widget::store::ZOOM_MAX;

    fn mk_tool(name: &'static str, status: ToolStatus, five_hour: Option<u8>) -> ToolQuota {
        ToolQuota {
            name,
            status,
            five_hour: five_hour.map(|left_pct| WindowQuota {
                left_pct,
                resets_at: None,
            }),
            weekly: None,
            updated_at: None,
        }
    }

    fn mk_tool_win(
        name: &'static str,
        five_hour: Option<(u8, Option<i64>)>,
        weekly: Option<(u8, Option<i64>)>,
    ) -> ToolQuota {
        ToolQuota {
            name,
            status: ToolStatus::Ok,
            five_hour: five_hour.map(|(left_pct, resets_at)| WindowQuota {
                left_pct,
                resets_at,
            }),
            weekly: weekly.map(|(left_pct, resets_at)| WindowQuota {
                left_pct,
                resets_at,
            }),
            updated_at: None,
        }
    }

    #[test]
    fn lang_detection_from_lcid() {
        assert_eq!(lang_from_lcid(0x042A), Lang::Vi);
        assert_eq!(lang_from_lcid(0x0409), Lang::En);
        assert_eq!(lang_from_lcid(0x0411), Lang::En);
    }

    #[test]
    fn tray_tooltip_formatting() {
        assert_eq!(
            format_tray_tooltip(None, [true, true, true], Lang::Vi),
            "Hạn mức (đang tải...)"
        );
        assert_eq!(
            format_tray_tooltip(None, [true, true, true], Lang::En),
            "Quota (loading...)"
        );

        let snap = QuotaSnapshot {
            codex: mk_tool("codex", ToolStatus::Ok, Some(0)),
            agy: mk_tool("agy", ToolStatus::Ok, Some(72)),
            claude: mk_tool("claude", ToolStatus::Ok, Some(20)),
            fetched_at: 0,
        };
        let tip_vi = format_tray_tooltip(Some(&snap), [true, true, true], Lang::Vi);
        assert_eq!(tip_vi, "Codex 0% · agy 72% · Claude 20% (còn lại, 5 giờ)");
        assert!(!tip_vi.contains('\u{2014}'));
        let tip_en = format_tray_tooltip(Some(&snap), [true, true, true], Lang::En);
        assert_eq!(tip_en, "Codex 0% · agy 72% · Claude 20% (left, 5h)");
        assert!(!tip_en.contains('\u{2014}'));

        assert_eq!(
            format_tray_tooltip(Some(&snap), [true, false, true], Lang::Vi),
            "Codex 0% · Claude 20% (còn lại, 5 giờ)"
        );
        assert_eq!(
            format_tray_tooltip(Some(&snap), [false, true, false], Lang::En),
            "agy 72% (left, 5h)"
        );

        let partial = QuotaSnapshot {
            codex: mk_tool("codex", ToolStatus::Missing, None),
            agy: mk_tool("agy", ToolStatus::Ok, None),
            claude: mk_tool("claude", ToolStatus::Ok, Some(100)),
            fetched_at: 0,
        };
        assert_eq!(
            format_tray_tooltip(Some(&partial), [true, true, true], Lang::Vi),
            "Codex -- · agy -- · Claude 100% (còn lại, 5 giờ)"
        );
    }

    #[test]
    fn card_height_shrinks_with_hidden_tools() {
        assert_eq!(card_height(3), 244.0);
        assert_eq!(card_height(2), 178.0);
        assert_eq!(card_height(1), 112.0);
        assert_eq!(card_height(0), 112.0);
        assert_eq!(parse_hide_list("codex,agy,claude"), [true, false, false]);
        assert_eq!(parse_hide_list("AGY, claude"), [true, false, false]);
    }

    #[test]
    fn next_reset_delay_handles_over_five_minutes_and_hides_tools() {
        let now = 1_000;
        let snap = QuotaSnapshot {
            codex: mk_tool_win("codex", Some((0, Some(now + 120))), None),
            agy: mk_tool_win("agy", Some((0, Some(now + 1_200))), None),
            claude: mk_tool_win("claude", Some((0, Some(now + 3_600))), None),
            fetched_at: now,
        };
        assert_eq!(next_reset_delay_ms(&snap, [true, true, true], now), Some(125_000));
        // Hidden codex reset is ignored; 20-minute agy reset still schedules.
        assert_eq!(next_reset_delay_ms(&snap, [false, true, true], now), Some(1_205_000));
        // Only claude shown (1 hour away).
        assert_eq!(next_reset_delay_ms(&snap, [false, false, true], now), Some(3_605_000));
    }

    #[test]
    fn recovery_detection_all_cases() {
        let mut tracker = RecoveryTracker::default();
        let shown = [true, true, true];

        // 1. First start at 0% (future and past resets) -> no notification.
        let s0 = QuotaSnapshot {
            codex: mk_tool_win("codex", Some((0, Some(2_000))), Some((0, Some(5_000)))),
            agy: mk_tool_win("agy", Some((50, Some(2_000))), None),
            claude: mk_tool_win("claude", Some((0, Some(900))), None),
            fetched_at: 1_000,
        };
        assert!(tracker.update(&s0, shown, 1_000).is_empty());

        // 2. Transient error preserves Exhausted state.
        let s_err = QuotaSnapshot {
            codex: ToolQuota::error("codex", "boom"),
            agy: s0.agy.clone(),
            claude: s0.claude.clone(),
            fetched_at: 1_050,
        };
        assert!(tracker.update(&s_err, shown, 1_050).is_empty());

        // 3. 0% -> >0% on codex 5h notifies once with pct; repeat does not.
        let s1 = QuotaSnapshot {
            codex: mk_tool_win("codex", Some((85, Some(20_000))), Some((0, Some(5_000)))),
            agy: s0.agy.clone(),
            claude: s0.claude.clone(),
            fetched_at: 1_100,
        };
        let ev1 = tracker.update(&s1, shown, 1_100);
        assert_eq!(
            ev1,
            vec![RecoveryEvent {
                tool: ToolId::Codex,
                window: WindowKind::FiveHour,
                new_pct: Some(85),
            }]
        );
        assert!(tracker.update(&s1, shown, 1_150).is_empty());

        // 4. Weekly recovery detected identically.
        let s2 = QuotaSnapshot {
            codex: mk_tool_win("codex", Some((80, Some(20_000))), Some((100, Some(99_000)))),
            agy: s0.agy.clone(),
            claude: s0.claude.clone(),
            fetched_at: 1_200,
        };
        assert_eq!(
            tracker.update(&s2, shown, 1_200),
            vec![RecoveryEvent {
                tool: ToolId::Codex,
                window: WindowKind::Weekly,
                new_pct: Some(100),
            }]
        );

        // 5. Claude stale 0% cache whose saved reset time passes -> one notification with None.
        let s3 = QuotaSnapshot {
            codex: s2.codex.clone(),
            agy: s0.agy.clone(),
            claude: mk_tool_win("claude", Some((0, Some(2_000))), None),
            fetched_at: 1_300,
        };
        assert!(tracker.update(&s3, shown, 1_300).is_empty());
        let ev_claude = tracker.update(&s3, shown, 2_005);
        assert_eq!(
            ev_claude,
            vec![RecoveryEvent {
                tool: ToolId::Claude,
                window: WindowKind::FiveHour,
                new_pct: None,
            }]
        );
        // Same stale cache -> no repeat.
        assert!(tracker.update(&s3, shown, 2_300).is_empty());
        // Fresh >0% after already notified at reset -> no duplicate.
        let s4 = QuotaSnapshot {
            codex: s2.codex.clone(),
            agy: s0.agy.clone(),
            claude: mk_tool_win("claude", Some((60, Some(9_000))), None),
            fetched_at: 2_400,
        };
        assert!(tracker.update(&s4, shown, 2_400).is_empty());

        // New future exhaustion after NotifiedAfterReset re-arms.
        let s5 = QuotaSnapshot {
            codex: s2.codex.clone(),
            agy: s0.agy.clone(),
            claude: mk_tool_win("claude", Some((0, Some(3_000))), None),
            fetched_at: 2_500,
        };
        assert!(tracker.update(&s5, shown, 2_500).is_empty());
        let s5_past = tracker.update(&s5, shown, 3_010);
        assert_eq!(s5_past.len(), 1);
        let s5_rearm = QuotaSnapshot {
            codex: s2.codex.clone(),
            agy: s0.agy.clone(),
            claude: mk_tool_win("claude", Some((0, Some(8_000))), None),
            fetched_at: 3_100,
        };
        assert!(tracker.update(&s5_rearm, shown, 3_100).is_empty());
        let s5_back = QuotaSnapshot {
            codex: s2.codex.clone(),
            agy: s0.agy.clone(),
            claude: mk_tool_win("claude", Some((40, Some(15_000))), None),
            fetched_at: 3_200,
        };
        assert_eq!(
            tracker.update(&s5_back, shown, 3_200),
            vec![RecoveryEvent {
                tool: ToolId::Claude,
                window: WindowKind::FiveHour,
                new_pct: Some(40),
            }]
        );

        // 6. Hidden tool never triggers recovery notification.
        let mut t_hidden = RecoveryTracker::default();
        let h0 = QuotaSnapshot {
            codex: mk_tool_win("codex", Some((0, Some(2_000))), None),
            agy: mk_tool_win("agy", Some((0, Some(2_000))), None),
            claude: mk_tool_win("claude", Some((50, Some(2_000))), None),
            fetched_at: 1_000,
        };
        assert!(t_hidden.update(&h0, [true, false, true], 1_000).is_empty());
        let h1 = QuotaSnapshot {
            codex: mk_tool_win("codex", Some((0, Some(2_000))), None),
            agy: mk_tool_win("agy", Some((100, Some(9_000))), None),
            claude: mk_tool_win("claude", Some((50, Some(2_000))), None),
            fetched_at: 1_100,
        };
        assert!(t_hidden.update(&h1, [true, false, true], 1_100).is_empty());

        // 7. Claude NoData/None after load_default filters expired windows -> fires once.
        let mut t_nodata = RecoveryTracker::default();
        let n0 = QuotaSnapshot {
            codex: mk_tool_win("codex", Some((50, Some(9_000))), None),
            agy: mk_tool_win("agy", Some((50, Some(9_000))), None),
            claude: mk_tool_win("claude", Some((0, Some(2_000))), None),
            fetched_at: 1_000,
        };
        assert!(t_nodata.update(&n0, shown, 1_000).is_empty());
        let n1 = QuotaSnapshot {
            codex: n0.codex.clone(),
            agy: n0.agy.clone(),
            claude: ToolQuota::with_status("claude", ToolStatus::NoData),
            fetched_at: 2_005,
        };
        assert_eq!(
            t_nodata.update(&n1, shown, 2_005),
            vec![RecoveryEvent {
                tool: ToolId::Claude,
                window: WindowKind::FiveHour,
                new_pct: None,
            }]
        );
        assert!(t_nodata.update(&n1, shown, 2_300).is_empty());

        // 8. Balloon formatting in VI and EN, no em dash.
        assert_eq!(format_recovery_balloon(&[], Lang::Vi), None);
        assert_eq!(format_recovery_balloon(&[], Lang::En), None);
        let (t1, b1) = format_recovery_balloon(&ev1, Lang::Vi).unwrap();
        assert_eq!(t1, "Codex đã hồi (5 giờ)");
        assert_eq!(b1, "Còn lại 85%.");
        assert!(!t1.contains('\u{2014}') && !b1.contains('\u{2014}'));
        let (t2, b2) = format_recovery_balloon(&ev_claude, Lang::Vi).unwrap();
        assert_eq!(t2, "Claude đã hồi (5 giờ)");
        assert_eq!(b2, "Đã qua giờ đặt lại.");
        let (tm, bm) = format_recovery_balloon(&[ev1[0], ev_claude[0]], Lang::Vi).unwrap();
        assert_eq!(tm, "Hạn mức đã hồi");
        assert_eq!(bm, "Codex (5 giờ): 85%\nClaude (5 giờ): đã đặt lại");

        let (et1, eb1) = format_recovery_balloon(&ev1, Lang::En).unwrap();
        assert_eq!(et1, "Codex available (5h)");
        assert_eq!(eb1, "85% left.");
        let (et2, eb2) = format_recovery_balloon(&ev_claude, Lang::En).unwrap();
        assert_eq!(et2, "Claude available (5h)");
        assert_eq!(eb2, "Reset time passed.");
        let (etm, ebm) = format_recovery_balloon(&[ev1[0], ev_claude[0]], Lang::En).unwrap();
        assert_eq!(etm, "Quota available");
        assert_eq!(ebm, "Codex (5h): 85%\nClaude (5h): reset");
        assert!(!et1.contains('\u{2014}') && !eb1.contains('\u{2014}'));
        assert!(!etm.contains('\u{2014}') && !ebm.contains('\u{2014}'));
    }

    #[test]
    fn tray_corner_pos_all_edges_and_clamp() {
        let mon = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        let w = 276;
        let h = 244;

        // Bottom taskbar
        let work_bot = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        assert_eq!(tray_corner_pos(mon, work_bot, w, h, 1.0), (1632, 776));

        // Top taskbar
        let work_top = RECT {
            left: 0,
            top: 48,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(tray_corner_pos(mon, work_top, w, h, 1.0), (1632, 60));

        // Left taskbar
        let work_left = RECT {
            left: 60,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        assert_eq!(tray_corner_pos(mon, work_left, w, h, 1.0), (72, 824));

        // Right taskbar
        let work_right = RECT {
            left: 0,
            top: 0,
            right: 1860,
            bottom: 1080,
        };
        assert_eq!(tray_corner_pos(mon, work_right, w, h, 1.0), (1572, 824));

        // Work area smaller than card clamps to top-left
        let tiny = RECT {
            left: 10,
            top: 20,
            right: 100,
            bottom: 100,
        };
        assert_eq!(tray_corner_pos(tiny, tiny, w, h, 1.0), (10, 20));
    }

    #[test]
    fn pin_button_hit_test_scales() {
        assert!(pin_hit_test(240, 10, 1.0));
        assert!(pin_hit_test(259, 29, 1.0));
        assert!(!pin_hit_test(239, 15, 1.0));
        assert!(!pin_hit_test(260, 15, 1.0));
        assert!(!pin_hit_test(250, 9, 1.0));
        assert!(!pin_hit_test(250, 30, 1.0));

        assert!(pin_hit_test(360, 15, 1.5));
        assert!(pin_hit_test(389, 44, 1.5));
        assert!(!pin_hit_test(359, 30, 1.5));
        assert!(!pin_hit_test(390, 30, 1.5));
    }

    #[test]
    fn reload_button_hit_test_scales() {
        assert!(reload_hit_test(216, 10, 1.0));
        assert!(reload_hit_test(235, 29, 1.0));
        assert!(!reload_hit_test(215, 15, 1.0));
        assert!(!reload_hit_test(236, 15, 1.0));
        assert!(!reload_hit_test(225, 9, 1.0));
        assert!(!reload_hit_test(225, 30, 1.0));
        // Must not overlap pin button.
        assert!(!pin_hit_test(226, 20, 1.0));
        assert!(!reload_hit_test(250, 20, 1.0));

        assert!(reload_hit_test(324, 15, 1.5));
        assert!(reload_hit_test(353, 44, 1.5));
        assert!(!reload_hit_test(323, 30, 1.5));
        assert!(!reload_hit_test(354, 30, 1.5));
    }

    #[test]
    fn header_time_stays_readable_while_loading() {
        let snap = QuotaSnapshot {
            codex: mk_tool("codex", ToolStatus::Ok, Some(50)),
            agy: mk_tool("agy", ToolStatus::Ok, Some(50)),
            claude: mk_tool("claude", ToolStatus::Ok, Some(50)),
            fetched_at: 1_798_444_779,
        };
        let idle = header_right_text(Some(&snap), false, Lang::En);
        let busy = header_right_text(Some(&snap), true, Lang::En);
        assert_eq!(busy, idle);
        assert_ne!(busy, "Loading...");
        assert_eq!(header_right_text(None, true, Lang::En), "Loading...");
        assert_eq!(header_right_text(None, true, Lang::Vi), "Đang tải...");
        assert_eq!(header_right_text(None, false, Lang::En), "--:--");
    }

    #[test]
    fn grip_hit_test_scales() {
        for count in 1..=3 {
            let h = card_height(count);
            assert!(grip_hit_test(275, (h - 1.0) as i32, h, 1.0));
            assert!(grip_hit_test(260, (h - 16.0) as i32, h, 1.0));
            assert!(!grip_hit_test(259, (h - 5.0) as i32, h, 1.0));
            assert!(!grip_hit_test(270, (h - 17.0) as i32, h, 1.0));
        }
        let h3 = card_height(3);
        assert!(grip_hit_test(390, (h3 * 1.5 - 24.0) as i32, h3, 1.5));
        assert!(!grip_hit_test(389, (h3 * 1.5 - 10.0) as i32, h3, 1.5));
    }

    #[test]
    fn drag_resize_zoom_clamps_and_scales() {
        let h = card_height(3);
        assert!((drag_resize_zoom(1.0, 1.0, h, 0, 0) - 1.0).abs() < 0.001);
        assert!(drag_resize_zoom(1.0, 1.0, h, 69, 61) > 1.2);
        assert!(drag_resize_zoom(1.0, 1.0, h, -69, -61) < 0.85);
        assert_eq!(drag_resize_zoom(1.0, 1.0, h, 1000, 1000), ZOOM_MAX);
        assert_eq!(drag_resize_zoom(1.0, 1.0, h, -1000, -1000), ZOOM_MIN);
    }

    #[test]
    fn clamp_to_rect_keeps_card_inside_screen() {
        let bounds = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1032,
        };
        assert_eq!(clamp_to_rect(1800, 900, 276, 244, bounds), (1644, 788));
        assert_eq!(clamp_to_rect(-50, -20, 276, 244, bounds), (0, 0));
        assert_eq!(clamp_to_rect(500, 300, 276, 244, bounds), (500, 300));
    }

    #[test]
    fn installed_fonts_returns_non_empty_valid_choices() {
        let list = installed_fonts();
        assert!(!list.is_empty());
        for f in list {
            assert!(FONT_CHOICES.contains(&f));
        }
    }

    #[test]
    fn tray_bar_layout_is_symmetric_and_valid() {
        for count in 1..=3 {
            let n = count as i32;
            for size in [16, 20, 24, 32] {
                let l = tray_bar_layout(size, size, count);
                assert!(l.bar_w >= 2);
                assert!(l.gap >= 2);
                assert!(l.bar_h >= 4);
                let total_w = l.bar_w * n + l.gap * (n - 1);
                assert!(l.start_x >= 0);
                assert!(l.start_x + total_w <= size);
                let right_pad = size - (l.start_x + total_w);
                assert!((l.start_x - right_pad).abs() <= 1);
                assert!(l.top_y >= 1);
                assert!(l.bot_y <= size - 1);
                assert_eq!(l.bot_y - l.top_y, l.bar_h);
            }
        }
    }
}
