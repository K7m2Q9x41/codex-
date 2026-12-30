//! Windows-specific layered overlay helpers: topmost tool window, per-region
//! hit-through (`WM_NCHITTEST -> HTTRANSPARENT`) and work-area geometry.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    CombineRgn, CreateEllipticRgn, CreateRoundRectRgn, CreateRectRgn, DeleteObject,
    GetMonitorInfoW, MonitorFromPoint, ScreenToClient, HGDIOBJ, HRGN, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, RGN_OR, SetWindowRgn,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, PostMessageW, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, TrackPopupMenu, GWL_EXSTYLE, GWLP_WNDPROC,
    MF_SEPARATOR, MF_STRING, TPM_RIGHTBUTTON, TPM_RETURNCMD, WM_CLOSE, WM_NULL, HTCAPTION,
    HTCLIENT, HTTRANSPARENT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, HWND_TOPMOST,
};
use windows::core::PCWSTR;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum HitMode {
    Orb,
    Details,
}

static PROCS: Mutex<Option<HashMap<isize, isize>>> = Mutex::new(None);
static MODES: Mutex<Option<HashMap<isize, HitMode>>> = Mutex::new(None);
static EXPANDED: Mutex<Option<HashMap<isize, f32>>> = Mutex::new(None);

fn map_get<T: Copy>(slot: &Mutex<Option<HashMap<isize, T>>>, key: isize) -> Option<T> {
    slot.lock().unwrap().as_ref().and_then(|m| m.get(&key).copied())
}

fn map_insert<T: Copy>(slot: &Mutex<Option<HashMap<isize, T>>>, key: isize, value: T) {
    let mut guard = slot.lock().unwrap();
    guard.get_or_insert_with(HashMap::new).insert(key, value);
}

fn map_remove<T>(slot: &Mutex<Option<HashMap<isize, T>>>, key: isize) {
    if let Some(m) = slot.lock().unwrap().as_mut() {
        m.remove(&key);
    }
}

pub fn hwnd_of<W: HasWindowHandle>(window: &W) -> Option<HWND> {
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(HWND(h.hwnd.get() as *mut core::ffi::c_void)),
        _ => None,
    }
}

pub fn apply_window_style(hwnd: HWND) {
    unsafe {
        let ex = get_window_long_ptr_wrapper(hwnd, GWL_EXSTYLE);
        let wanted = (ex as u32) | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, wanted as isize);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
        re_enable_pixel_alpha(hwnd);
    }
}

/// Some GPU drivers lose the per-pixel-alpha composition request made at window
/// creation once the GL context is ready; without it DWM composites the whole
/// window as a frosted pane. Re-applying the empty-region blur-behind restores
/// true per-pixel transparency.
fn re_enable_pixel_alpha(hwnd: HWND) {
    use windows::Win32::Graphics::Dwm::{DwmEnableBlurBehindWindow, DWM_BB_BLURREGION, DWM_BB_ENABLE, DWM_BLURBEHIND};
    use windows::Win32::Graphics::Gdi::{CreateRectRgn, DeleteObject, HRGN};
    unsafe {
        let region: HRGN = CreateRectRgn(0, 0, -1, -1); // empty region
        let bb = DWM_BLURBEHIND {
            dwFlags: DWM_BB_ENABLE | DWM_BB_BLURREGION,
            fEnable: true.into(),
            hRgnBlur: region,
            fTransitionOnMaximized: false.into(),
        };
        let _ = DwmEnableBlurBehindWindow(hwnd, &bb);
        let _ = DeleteObject(region.into());
    }
}

fn get_window_long_ptr_wrapper(
    hwnd: HWND,
    index: windows::Win32::UI::WindowsAndMessaging::WINDOW_LONG_PTR_INDEX,
) -> isize {
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(hwnd, index) }
}

pub fn install_hit_test(hwnd: HWND, mode: HitMode) {
    let key = hwnd.0 as isize;
    map_insert(&MODES, key, mode);
    map_insert(&EXPANDED, key, 0.0);
    unsafe {
        let original = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass_proc as *const () as usize as isize);
        if original != 0 {
            map_insert(&PROCS, key, original);
        }
    }
}

pub fn set_expanded_alpha(hwnd: HWND, alpha: f32) {
    map_insert(&EXPANDED, hwnd.0 as isize, alpha);
}

/// Clip the orb window to the union of (orb disc + capsule round-rect), so no
/// pixels exist outside the visible shapes. This is the bullet-proof fallback
/// for machines where per-pixel GL alpha is not composited (frosted pane bug):
/// a window region physically removes everything outside the shapes.
/// The window is a fixed 362x140 with static orb/capsule, so this is set once.
pub fn apply_orb_window_region(hwnd: HWND) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let s = dpi / 96.0;
        let scaled = |v: f32| (v * s).round() as i32;

        // Orb + its two soft shadow discs (drawn up to radius 68 around (70,72)).
        let (cx, cy, r) = (scaled(70.0), scaled(72.0), scaled(69.0));
        let orb = CreateEllipticRgn(cx - r, cy - r, cx + r, cy + r);

        // Capsule (140,30)-(356,110) plus its 1px offset shadow to (358,114).
        let (x1, y1, x2, y2) = (scaled(139.0), scaled(29.0), scaled(359.0), scaled(114.0));
        let rr = scaled(42.0);
        let capsule = CreateRoundRectRgn(x1, y1, x2, y2, rr * 2, rr * 2);

        let combined: HRGN = CreateRectRgn(0, 0, 0, 0);
        let _ = CombineRgn(Some(combined), Some(orb), Some(capsule), RGN_OR);
        if SetWindowRgn(hwnd, Some(combined), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(combined.0));
        }
        // orb/capsule handles were copied by CombineRgn; free the originals.
        let _ = DeleteObject(HGDIOBJ(orb.0));
        let _ = DeleteObject(HGDIOBJ(capsule.0));
    }
}

/// Clip the details window (fixed 360x300) to a round-rect matching the
/// painted 18px-radius panel. Without this, machines that fail per-pixel
/// GL alpha show square frosted corners outside the painted rounded panel.
pub fn apply_details_window_region(hwnd: HWND) {
    unsafe {
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let s = dpi / 96.0;
        let scaled = |v: f32| (v * s).round() as i32;
        let (w, h) = (scaled(360.0), scaled(300.0));
        let rr = scaled(18.0);
        let rgn = CreateRoundRectRgn(0, 0, w, h, rr * 2, rr * 2);
        if SetWindowRgn(hwnd, Some(rgn), true) == 0 {
            let _ = DeleteObject(HGDIOBJ(rgn.0));
        }
    }
}

/// Pending actions from the native right-click menu: 1 = open details, 2 = refresh.
static PENDING_CMD: AtomicU32 = AtomicU32::new(0);

pub fn take_pending_cmd() -> u32 {
    PENDING_CMD.swap(0, Ordering::Relaxed)
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Native popup menu on orb right-click (not clipped by the egui surface).
unsafe fn show_orb_menu(hwnd: HWND) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(menu, MF_STRING, 1, PCWSTR(wide("打开详情").as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, 2, PCWSTR(wide("立即刷新").as_ptr()));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, 9, PCWSTR(wide("退出悬浮球").as_ptr()));
        let mut pt = POINT { x: 0, y: 0 };
        let _ = GetCursorPos(&mut pt);
        // Classic tray-menu focus fix so the menu dismisses when clicking elsewhere.
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON,
            pt.x,
            pt.y,
            Some(0),
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match cmd.0 {
            1 => PENDING_CMD.store(1, Ordering::Relaxed),
            2 => PENDING_CMD.store(2, Ordering::Relaxed),
            9 => {
                // WM_CLOSE reaches winit -> CloseRequested -> eframe exits cleanly.
                let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            _ => {}
        }
    }
}

pub fn bring_to_front(hwnd: HWND) {
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        );
    }
}

pub fn in_rounded_rect(x: f32, y: f32, left: f32, top: f32, width: f32, height: f32, radius: f32) -> bool {
    if x < left || y < top || x > left + width || y > top + height {
        return false;
    }
    let r = radius.min(width * 0.5).min(height * 0.5);
    let cx = (left + r).max(x.min(left + width - r));
    let cy = (top + r).max(y.min(top + height - r));
    let dx = x - cx;
    let dy = y - cy;
    dx * dx + dy * dy <= r * r
}

pub fn orb_hit(x: f32, y: f32) -> bool {
    let dx = x - 70.0;
    let dy = y - 70.0;
    dx * dx + dy * dy <= 66.0 * 66.0
}

pub fn capsule_hit(x: f32, y: f32) -> bool {
    in_rounded_rect(x, y, 140.0, 30.0, 216.0, 80.0, 40.0)
}

pub fn details_hit(x: f32, y: f32) -> bool {
    in_rounded_rect(x, y, 0.0, 0.0, 360.0, 300.0, 18.0)
}

unsafe extern "system" fn subclass_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    const WM_NCHITTEST: u32 = 0x0084;
    const WM_NCDESTROY: u32 = 0x0082;
    const WM_RBUTTONUP: u32 = 0x0205;
    let key = hwnd.0 as isize;

    if msg == WM_NCDESTROY {
        let original = map_get(&PROCS, key);
        map_remove(&PROCS, key);
        map_remove(&MODES, key);
        map_remove(&EXPANDED, key);
        if let Some(orig) = original {
            let orig_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                unsafe { std::mem::transmute(orig) };
            return unsafe { orig_fn(hwnd, msg, wparam, lparam) };
        }
        return LRESULT(0);
    }

    if msg == WM_RBUTTONUP && map_get(&MODES, key) == Some(HitMode::Orb) {
        unsafe { show_orb_menu(hwnd) };
        return LRESULT(0);
    }

    if msg == WM_NCHITTEST {
        if let Some(mode) = map_get(&MODES, key) {
            let bits = lparam.0 as u32;
            let sx = (bits & 0xffff) as i16 as i32;
            let sy = ((bits >> 16) & 0xffff) as i16 as i32;
            let mut pt = POINT { x: sx, y: sy };
            let _ = unsafe { ScreenToClient(hwnd, &mut pt as *mut POINT) };
            let dpi = unsafe { GetDpiForWindow(hwnd) }.max(96) as f32;
            let scale = dpi / 96.0;
            let x = pt.x as f32 / scale;
            let y = pt.y as f32 / scale;
            let hit = match mode {
                HitMode::Orb => {
                    let expanded = map_get(&EXPANDED, key).unwrap_or(0.0);
                    orb_hit(x, y) || (expanded > 0.02 && capsule_hit(x, y))
                }
                HitMode::Details => details_hit(x, y),
            };
            if !hit {
                return LRESULT(HTTRANSPARENT as isize);
            }
            if mode == HitMode::Details && y <= 52.0 && x <= 312.0 {
                return LRESULT(HTCAPTION as isize);
            }
            return LRESULT(HTCLIENT as isize);
        }
    }

    if let Some(orig) = map_get(&PROCS, key) {
        let orig_fn: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
            unsafe { std::mem::transmute(orig) };
        return unsafe { orig_fn(hwnd, msg, wparam, lparam) };
    }
    LRESULT(0)
}

pub fn cursor_screen_pos() -> Option<(f32, f32)> {
    let mut pt = POINT { x: 0, y: 0 };
    unsafe {
        GetCursorPos(&mut pt).ok()?;
    }
    Some((pt.x as f32, pt.y as f32))
}

pub fn screen_to_client(hwnd: HWND, screen: (f32, f32)) -> Option<(f32, f32)> {
    let mut pt = POINT {
        x: screen.0.round() as i32,
        y: screen.1.round() as i32,
    };
    unsafe {
        let _ = ScreenToClient(hwnd, &mut pt as *mut POINT);
        let dpi = GetDpiForWindow(hwnd).max(96) as f32;
        let scale = dpi / 96.0;
        Some((pt.x as f32 / scale, pt.y as f32 / scale))
    }
}

/// Work area `[x, y, width, height]` of the monitor containing `(x, y)`.
pub fn work_area_for_point(x: f32, y: f32) -> (f32, f32, f32, f32) {
    unsafe {
        let pt = POINT { x: x.round() as i32, y: y.round() as i32 };
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            rcMonitor: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            rcWork: RECT { left: 0, top: 0, right: 0, bottom: 0 },
            dwFlags: 0,
        };
        if GetMonitorInfoW(monitor, &mut info as *mut MONITORINFO).as_bool() {
            let w = info.rcWork;
            return (
                w.left as f32,
                w.top as f32,
                (w.right - w.left) as f32,
                (w.bottom - w.top) as f32,
            );
        }
    }
    (0.0, 0.0, 1280.0, 720.0)
}
