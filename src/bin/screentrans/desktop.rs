//! Win32 callbacks execute on one UI thread. Keep RefCell borrows out of
//! calls that can synchronously dispatch another window message.
#![allow(unsafe_op_in_unsafe_fn)]
use windows_sys::Win32::System::RemoteDesktop::{
    NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
};
mod editor;
mod log;
mod settings;
mod ui;
mod worker;
use super::Area;
use std::{
    cell::{Cell, RefCell},
    mem::size_of,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::{Dwm::DwmFlush, Gdi::*},
        System::{DataExchange::*, LibraryLoader::GetModuleHandleW},
        UI::{HiDpi::*, Input::KeyboardAndMouse::*, Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};

const TRAY: u32 = WM_APP + 1;
const START: u32 = WM_APP + 2;
const CANCEL: u32 = WM_APP + 3;
const HOTKEY: i32 = 1;
const CF_BITMAP: u32 = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
unsafe fn control_text(control: HWND) -> String {
    let len = GetWindowTextLengthW(control).max(0) as usize;
    let mut buf = zeroize::Zeroizing::new(vec![0u16; len + 1]);
    let n = GetWindowTextW(control, buf.as_mut_ptr(), buf.len() as i32);
    String::from_utf16_lossy(&buf[..n as usize])
}
unsafe fn warn(message: &str) {
    MessageBoxW(
        null_mut(),
        wide(message).as_ptr(),
        w!("ScreenTrans"),
        MB_OK | MB_ICONWARNING | MB_TOPMOST,
    );
}

struct Bitmap {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    area: Area,
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
impl Bitmap {
    unsafe fn grab(source: HDC, area: Area, flags: u32) -> Option<Self> {
        let dc = CreateCompatibleDC(source);
        if dc.is_null() {
            return None;
        }
        let bitmap = CreateCompatibleBitmap(source, area.w, area.h);
        if bitmap.is_null() {
            DeleteDC(dc);
            return None;
        }
        let previous = SelectObject(dc, bitmap);
        let image = Self {
            dc,
            bitmap,
            previous,
            area,
        };
        if previous.is_null()
            || BitBlt(dc, 0, 0, area.w, area.h, source, area.x, area.y, flags) == 0
        {
            return None;
        }
        Some(image)
    }
    unsafe fn screen() -> Option<Self> {
        let area = Area {
            x: GetSystemMetrics(SM_XVIRTUALSCREEN),
            y: GetSystemMetrics(SM_YVIRTUALSCREEN),
            w: GetSystemMetrics(SM_CXVIRTUALSCREEN),
            h: GetSystemMetrics(SM_CYVIRTUALSCREEN),
        };
        let screen = GetDC(null_mut());
        if screen.is_null() {
            return None;
        }
        let photo = Self::grab(screen, area, SRCCOPY | CAPTUREBLT);
        ReleaseDC(null_mut(), screen);
        photo
    }
    unsafe fn rgb(&self) -> Option<image::RgbImage> {
        let (w, h) = (self.area.w as u32, self.area.h as u32);
        // Top-down, 32 bpp avoids row padding. GDI requires the bitmap
        // detached from its memory DC while GetDIBits reads it.
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bytes = vec![0u8; w as usize * h as usize * 4];
        if SelectObject(self.dc, self.previous).is_null() {
            return None;
        }
        let rows = GetDIBits(
            self.dc,
            self.bitmap,
            0,
            h,
            bytes.as_mut_ptr().cast(),
            &mut info,
            DIB_RGB_COLORS,
        );
        SelectObject(self.dc, self.bitmap);
        if rows != h as i32 {
            return None;
        }
        for i in 0..w as usize * h as usize {
            let rgb = [bytes[i * 4 + 2], bytes[i * 4 + 1], bytes[i * 4]];
            bytes[i * 3..i * 3 + 3].copy_from_slice(&rgb);
        }
        bytes.truncate(w as usize * h as usize * 3);
        image::RgbImage::from_raw(w, h, bytes)
    }

    unsafe fn copy(&self, hwnd: HWND) -> bool {
        let duplicate = CopyImage(self.bitmap, IMAGE_BITMAP, 0, 0, LR_CREATEDIBSECTION);
        if duplicate.is_null() {
            return false;
        }
        let mut ok = false;
        if OpenClipboard(hwnd) != 0 {
            ok = EmptyClipboard() != 0 && !SetClipboardData(CF_BITMAP, duplicate).is_null();
            CloseClipboard();
        }
        // Clipboard takes ownership only on success.
        if !ok {
            DeleteObject(duplicate);
        }
        ok
    }
}

struct Overlay {
    photo: Bitmap,
    frame: Bitmap,
    anchor: Option<((i32, i32), Area)>,
    selection: Option<Area>,
}
impl Area {
    fn rect(self) -> RECT {
        RECT {
            left: self.x,
            top: self.y,
            right: self.x + self.w,
            bottom: self.y + self.h,
        }
    }
}

impl Overlay {
    unsafe fn new(photo: Bitmap) -> Option<Self> {
        let bounds = photo.area.local(photo.area);
        let frame = Bitmap::grab(photo.dc, bounds, BLACKNESS)?;
        let overlay = Self {
            photo,
            frame,
            anchor: None,
            selection: None,
        };
        // The first frame is ready before the popup becomes visible.
        overlay.dim(bounds);
        Some(overlay)
    }

    unsafe fn dim(&self, r: Area) {
        let Area { x, y, w, h } = r;
        let dc = self.frame.dc;
        PatBlt(dc, x, y, w, h, BLACKNESS);
        let blend = BLENDFUNCTION {
            BlendOp: 0,
            BlendFlags: 0,
            SourceConstantAlpha: 135,
            AlphaFormat: 0,
        };
        if GdiAlphaBlend(dc, x, y, w, h, self.photo.dc, x, y, w, h, blend) == 0 {
            BitBlt(dc, x, y, w, h, self.photo.dc, x, y, SRCCOPY);
        }
    }

    fn label(&self, r: Area) -> Area {
        Area {
            x: r.x.min((self.frame.area.w - 260).max(0)),
            y: if r.y >= 24 {
                r.y - 24
            } else {
                (r.y + r.h + 2).min((self.frame.area.h - 24).max(0))
            },
            w: 260,
            h: 24,
        }
    }

    // The frozen photo is immutable. Restore only changed strips, including
    // the old label even when it overlapped the selection at a screen edge.
    unsafe fn compose(&mut self, next: Option<Area>, mut dirty: impl FnMut(Area)) {
        let old = self.selection;
        if old == next {
            return;
        }
        let dc = self.frame.dc;
        let mut update = |area: Area| {
            let Some(r) = area.intersection(self.frame.area) else {
                return;
            };
            let bright = next.and_then(|n| r.intersection(n));
            if bright != Some(r) {
                self.dim(r)
            }
            if let Some(Area { x, y, w, h }) = bright {
                BitBlt(dc, x, y, w, h, self.photo.dc, x, y, SRCCOPY);
            }
            dirty(r);
        };
        if let Some(prev) = old {
            prev.border().outside(next, &mut update);
            update(self.label(prev));
        }
        if let Some(r) = next {
            r.border().outside(old, &mut update);
            let brush = CreateSolidBrush(0x00c8c000);
            FrameRect(dc, &r.border().rect(), brush);
            DeleteObject(brush);
            let label = wide(&format!(" {} × {} px    ·    Esc / 右键取消 ", r.w, r.h));
            let pos = self.label(r);
            SetBkColor(dc, 0x0034251c);
            SetTextColor(dc, 0xffffff);
            ExtTextOutW(
                dc,
                pos.x,
                pos.y,
                ETO_CLIPPED,
                &pos.rect(),
                label.as_ptr(),
                label.len() as u32 - 1,
                null(),
            );
            dirty(pos);
        }
        self.selection = next;
    }
}

thread_local! {
    static OVERLAY:RefCell<Option<Overlay>>=const {RefCell::new(None)};
    static PREVIEW:RefCell<Option<Bitmap>>=const {RefCell::new(None)};
    static ICON:Cell<HICON>=const{Cell::new(null_mut())};
    static HOST:Cell<HWND>=const {Cell::new(null_mut())};
    static VIEW:Cell<HWND>=const {Cell::new(null_mut())};
    static RESTART:Cell<u32>=const {Cell::new(0)};
    static KEY:Cell<u8>=const {Cell::new(0)};
}

// A small opaque T with crop marks, rendered once for tray and window icons.
unsafe fn app_icon() -> HICON {
    let mut pixels = [0u32; 32 * 32];
    for y in 0..32usize {
        for x in 0..32usize {
            let (u, v) = (x.min(31 - x), y.min(31 - y));
            let bracket = ((4..=5).contains(&u) && (4..=10).contains(&v))
                || ((4..=5).contains(&v) && (4..=10).contains(&u));
            let glyph = (u >= 9 && (10..=12).contains(&y))
                || (u >= 14 && (10..=22).contains(&y))
                || (u >= 11 && (21..=22).contains(&y));
            pixels[(31 - y) * 32 + x] = if bracket || glyph {
                0xffffffff
            } else {
                0xff006c69
            };
        }
    }
    let icon = CreateIcon(
        GetModuleHandleW(null()),
        32,
        32,
        1,
        32,
        [0u8; 128].as_ptr(),
        pixels.as_ptr().cast(),
    );
    if icon.is_null() {
        LoadIconW(null_mut(), IDI_APPLICATION)
    } else {
        icon
    }
}

unsafe fn tray(hwnd: HWND, action: u32) -> bool {
    let mut icon = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: TRAY,
        hIcon: ICON.get(),
        ..Default::default()
    };
    let label = wide("ScreenTrans · 单击截图，右键菜单");
    icon.szTip[..label.len()].copy_from_slice(&label);
    Shell_NotifyIconW(action, &icon) != 0
}

fn config() -> Option<std::path::PathBuf> {
    Some(std::env::current_exe().ok()?.with_file_name("hotkey.txt"))
}

unsafe fn register(hwnd: HWND, key: u8) -> bool {
    let old = KEY.get();
    if key == old {
        return true;
    }
    if RegisterHotKey(
        hwnd,
        HOTKEY + key as i32,
        MOD_CONTROL | MOD_ALT | MOD_NOREPEAT,
        key as u32,
    ) == 0
    {
        return false;
    }
    if old != 0 {
        UnregisterHotKey(hwnd, HOTKEY + old as i32);
    }
    KEY.set(key);
    true
}

unsafe fn menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }
    let key = KEY.get();
    let label = if key == 0 {
        "框选截图".to_owned()
    } else {
        format!("框选截图\tCtrl + Alt + {}", key as char)
    };
    AppendMenuW(menu, MF_STRING, 1, wide(&label).as_ptr());
    AppendMenuW(menu, MF_STRING, 3, w!("设置…"));
    AppendMenuW(menu, MF_STRING, 6, w!("API 日志…"));
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    if settings::locked() {
        AppendMenuW(menu, MF_STRING, 5, w!("解锁翻译…"));
    } else {
        AppendMenuW(menu, MF_STRING, 4, w!("立即锁定"));
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, null());
    AppendMenuW(menu, MF_STRING, 2, w!("退出 ScreenTrans"));
    let mut point = POINT::default();
    GetCursorPos(&mut point);
    SetForegroundWindow(hwnd);
    let command = TrackPopupMenu(
        menu,
        TPM_RETURNCMD | TPM_RIGHTBUTTON,
        point.x,
        point.y,
        0,
        hwnd,
        null(),
    );
    DestroyMenu(menu);
    PostMessageW(hwnd, WM_NULL, 0, 0);
    if command != 0 && settings::welcoming() {
        settings::dismiss_welcome();
    }
    match command {
        6 => log::toggle(),
        3 => settings::open(),
        4 => settings::lock(),
        5 => settings::unlock_form(),
        1 => {
            PostMessageW(hwnd, START, 0, 0);
        }
        2 => {
            DestroyWindow(hwnd);
        }
        _ => {}
    }
}

unsafe fn start(hwnd: HWND) {
    if settings::welcoming() {
        settings::dismiss_welcome();
        DwmFlush();
    }
    if settings::visible() {
        settings::open();
        return;
    }
    if OVERLAY.with_borrow(Option::is_some) {
        return;
    }
    let view = VIEW.get();
    let restore = IsWindowVisible(view) != 0;
    if restore {
        ShowWindow(view, SW_HIDE);
    }
    if log::hide_for_capture() || restore {
        DwmFlush();
    }
    let Some(overlay) = Bitmap::screen().and_then(|p| Overlay::new(p)) else {
        log::restore();
        if restore {
            ShowWindow(view, SW_SHOW);
        }
        warn("无法获取桌面图像。");
        return;
    };
    let a = overlay.photo.area;
    OVERLAY.set(Some(overlay));
    if SetWindowPos(hwnd, HWND_TOPMOST, a.x, a.y, a.w, a.h, SWP_SHOWWINDOW) == 0 {
        close_overlay(hwnd, None);
        warn("无法打开截图选区。");
        return;
    }
    InvalidateRect(hwnd, null(), 0);
    UpdateWindow(hwnd);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
}

unsafe fn close_overlay(hwnd: HWND, chosen: Option<Bitmap>) {
    let Some(overlay) = OVERLAY.take() else {
        return;
    };
    let desktop = overlay.photo.area;
    drop(overlay);
    if GetCapture() == hwnd {
        ReleaseCapture();
    }
    ShowWindow(hwnd, SW_HIDE);
    log::restore();
    let view = VIEW.get();
    if let Some(bitmap) = chosen {
        let mut area = bitmap.area;
        area.x += desktop.x;
        area.y += desktop.y;
        PREVIEW.set(Some(bitmap));
        editor::show(view, area);
    }
    if PREVIEW.with_borrow(Option::is_some) {
        ShowWindow(view, SW_RESTORE);
        SetForegroundWindow(view);
    }
}

unsafe fn pointer(hwnd: HWND, l: LPARAM) -> POINT {
    let mut pt = POINT {
        x: l as i16 as i32,
        y: (l >> 16) as i16 as i32,
    };
    ClientToScreen(hwnd, &mut pt);
    pt
}
unsafe fn begin(hwnd: HWND, l: LPARAM) {
    let p = pointer(hwnd, l);
    let mut m = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONULL), &mut m) == 0 {
        return;
    }
    let r = m.rcMonitor;
    OVERLAY.with_borrow_mut(|state| {
        if let Some(o) = state {
            o.anchor = Some((
                (p.x, p.y),
                Area {
                    x: r.left,
                    y: r.top,
                    w: r.right - r.left,
                    h: r.bottom - r.top,
                },
            ));
        }
    });
    SetCapture(hwnd);
}
unsafe fn drag(hwnd: HWND, l: LPARAM, finish: bool) {
    let p = pointer(hwnd, l);
    let active = OVERLAY.with_borrow(|state| {
        let o = state.as_ref()?;
        let (origin, monitor) = o.anchor?;
        Some(
            monitor
                .select(origin, (p.x, p.y))
                .map(|a| a.local(o.photo.area)),
        )
    });
    let Some(selected) = active else { return };
    if !finish {
        OVERLAY.with_borrow_mut(|state| {
            if let Some(o) = state {
                o.compose(selected, |area| {
                    InvalidateRect(hwnd, &area.rect(), 0);
                });
            }
        });
        return;
    }
    let crop = OVERLAY.with_borrow(|s| Bitmap::grab(s.as_ref()?.photo.dc, selected?, SRCCOPY));
    let failed = selected.is_some() && crop.is_none();
    close_overlay(hwnd, crop);
    if failed {
        warn("无法截取选中区域。");
    }
}

unsafe fn paint_overlay(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    OVERLAY.with_borrow(|s| {
        if let Some(o) = s {
            // BeginPaint clips the transfer to the accumulated update region.
            // Never expose intermediate clears, dimming or label drawing.
            let r = ps.rcPaint;
            BitBlt(
                dc,
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                o.frame.dc,
                r.left,
                r.top,
                SRCCOPY,
            );
        }
    });
    EndPaint(hwnd, &ps);
}

unsafe extern "system" fn events(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        TRAY if l as u32 == WM_LBUTTONUP => {
            PostMessageW(hwnd, START, 0, 0);
        }
        TRAY if l as u32 == WM_RBUTTONUP => menu(hwnd),
        WM_WTSSESSION_CHANGE if w == WTS_SESSION_LOCK as usize => settings::lock(),
        WM_TIMER if w == 2 => {
            if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) != 0 {
                KillTimer(hwnd, 2);
                settings::SESSION_MONITOR.set(true);
            }
        }
        WM_TIMER => settings::expire(),
        START | WM_HOTKEY => start(hwnd),
        WM_LBUTTONDOWN => begin(hwnd, l),
        WM_MOUSEMOVE => drag(hwnd, l, false),
        WM_LBUTTONUP => drag(hwnd, l, true),
        WM_PAINT => paint_overlay(hwnd),
        WM_ERASEBKGND => return 1,
        WM_KEYDOWN if w == VK_ESCAPE as usize => close_overlay(hwnd, None),
        WM_RBUTTONDOWN | WM_CLOSE | WM_CANCELMODE | WM_DISPLAYCHANGE | CANCEL => {
            close_overlay(hwnd, None)
        }
        WM_CAPTURECHANGED | WM_KILLFOCUS if OVERLAY.with_borrow(Option::is_some) => {
            PostMessageW(hwnd, CANCEL, 0, 0);
        }
        WM_DESTROY => {
            WTSUnRegisterSessionNotification(hwnd);
            settings::lock();
            tray(hwnd, NIM_DELETE);
            UnregisterHotKey(hwnd, HOTKEY + KEY.get() as i32);
            OVERLAY.set(None);
            PREVIEW.set(None);
            DestroyWindow(VIEW.get());
            PostQuitMessage(0);
        }
        _ if msg != 0 && msg == RESTART.get() => {
            tray(hwnd, NIM_ADD);
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}

pub fn run() {
    unsafe {
        use windows_sys::Win32::System::LibraryLoader::{
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
            SetDefaultDllDirectories,
        };
        SetDefaultDllDirectories(
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        );
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(null());
        let overlay = w!("ScreenTrans.Select");
        let view = w!("ScreenTrans.Preview");
        let base = WNDCLASSW {
            hInstance: instance,
            lpszClassName: overlay,
            lpfnWndProc: Some(events),
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            ..Default::default()
        };
        ICON.set(app_icon());
        let viewer = WNDCLASSW {
            hIcon: ICON.get(),
            lpszClassName: view,
            lpfnWndProc: Some(editor::procedure),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            style: CS_HREDRAW | CS_VREDRAW,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..base
        };
        if RegisterClassW(&base) == 0 || RegisterClassW(&viewer) == 0 {
            warn("注册窗口失败。");
            return;
        }
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            overlay,
            w!("ScreenTrans"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        let viewer = CreateWindowExW(
            0,
            view,
            w!("ScreenTrans  ·  截图翻译"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            646 * GetDpiForSystem() as i32 / 96,
            575 * GetDpiForSystem() as i32 / 96,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        HOST.set(hwnd);
        VIEW.set(viewer);
        RESTART.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        if hwnd.is_null() || viewer.is_null() || !tray(hwnd, NIM_ADD) {
            warn("无法创建托盘或预览窗口。");
            return;
        }
        if WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION) == 0 {
            // Remote Desktop Services can still be starting at sign-in.
            // Retry without putting a modal dialog in front of the tray.
            SetTimer(hwnd, 2, 5000, None);
        } else {
            settings::SESSION_MONITOR.set(true);
        }
        if SetTimer(hwnd, 1, 1000, None) == 0 {
            warn("空闲计时不可用，请手动锁定。");
        }
        let key = config()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|v| v.first().copied())
            .filter(u8::is_ascii_uppercase)
            .unwrap_or(b'Q');
        if !register(hwnd, key) {
            warn("快捷键注册失败。请右键托盘图标更换快捷键，或左键单击图标截图。")
        }
        if KEY.get() != 0 && config().is_some_and(|p| !p.exists()) && settings::first_run() {
            settings::welcome();
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if log::key(&msg) || settings::key(&msg) || editor::key(&msg) {
                continue;
            }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn incremental_drag_matches_fresh_frames_and_preserves_original() {
        unsafe {
            let a = Area {
                x: 0,
                y: 0,
                w: 320,
                h: 180,
            };
            let dc = GetDC(null_mut());
            assert!(!dc.is_null());
            let photo = Bitmap::grab(dc, a, WHITENESS);
            ReleaseDC(null_mut(), dc);
            let mut overlay = Overlay::new(photo.unwrap()).unwrap();
            let displayed = Bitmap::grab(overlay.frame.dc, a, SRCCOPY).unwrap();
            let dimmed = GetPixel(displayed.dc, 0, 0);
            assert_ne!(dimmed, 0);
            assert_ne!(dimmed, 0xffffff);
            let anchor = (155, 94);
            for end in [
                (260, 165),
                (261, 165),
                (200, 110),
                (0, 0),
                (300, 1),
                (15, 170),
                (155, 94),
            ] {
                let next = a.select(anchor, end);
                let mut dirty = Vec::new();
                overlay.compose(next, |r| dirty.push(r));
                for r in dirty {
                    assert_ne!(
                        BitBlt(
                            displayed.dc,
                            r.x,
                            r.y,
                            r.w,
                            r.h,
                            overlay.frame.dc,
                            r.x,
                            r.y,
                            SRCCOPY
                        ),
                        0
                    );
                }
                let mut reference =
                    Overlay::new(Bitmap::grab(overlay.photo.dc, a, SRCCOPY).unwrap()).unwrap();
                reference.compose(next, |_| {});
                for y in (0..a.h).step_by(3) {
                    for x in (0..a.w).step_by(3) {
                        assert_eq!(
                            GetPixel(displayed.dc, x, y),
                            GetPixel(reference.frame.dc, x, y),
                            "stale pixel at ({x}, {y}) after moving to {end:?}"
                        );
                    }
                }
                assert_eq!(GetPixel(overlay.photo.dc, 154, 94), 0xffffff);
                overlay.compose(next, |_| panic!("stationary pointer invalidated frame"));
            }
        }
    }

    #[test]
    fn crop_owns_exact_pixels_even_after_source_changes() {
        unsafe {
            let dc = GetDC(null_mut());
            assert!(!dc.is_null());
            let source = Bitmap::grab(
                dc,
                Area {
                    x: 0,
                    y: 0,
                    w: 32,
                    h: 32,
                },
                BLACKNESS,
            );
            ReleaseDC(null_mut(), dc);
            let source = source.expect("create memory bitmap");
            let start = 0x00112233;
            let end = 0x00998877;
            SetPixel(source.dc, 5, 7, start);
            SetPixel(source.dc, 12, 10, end);
            let crop = Bitmap::grab(
                source.dc,
                Area {
                    x: 5,
                    y: 7,
                    w: 8,
                    h: 4,
                },
                SRCCOPY,
            )
            .unwrap();
            PatBlt(source.dc, 0, 0, 32, 32, WHITENESS);
            drop(source);
            let rgb = crop.rgb().unwrap();
            assert_eq!(rgb.get_pixel(0, 0).0, [0x33, 0x22, 0x11]);
            assert_eq!(rgb.get_pixel(7, 3).0, [0x77, 0x88, 0x99]);
            assert_eq!(GetPixel(crop.dc, 0, 0), start);
            assert_eq!(GetPixel(crop.dc, 7, 3), end);
            assert_eq!(GetPixel(crop.dc, 2, 2), 0);
        }
    }
}
