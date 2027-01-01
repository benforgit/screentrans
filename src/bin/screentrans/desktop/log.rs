use super::*;
use screentrans_ocr::interaction;
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETSEL};
const LIST: i32 = 305;
const BOTH: i32 = 306;
const REQUEST: i32 = 307;
const RESPONSE: i32 = 308;
const TOGGLE: i32 = 309;
const NOTE: i32 = 310;
const BODY: i32 = 301;
const CLEAR: i32 = 302;
const PAUSE: i32 = 303;
const CLOSE: i32 = 304;
thread_local! {
    static PART:Cell<interaction::Part>=const{Cell::new(interaction::Part::Both)};
    static SELECTED:Cell<Option<u64>>=const{Cell::new(None)};
    static WINDOW:Cell<HWND>=const{Cell::new(null_mut())};
    static REV:Cell<u64>=const{Cell::new(0)};
    static RESTORE:Cell<bool>=const{Cell::new(false)};
    static FONT:Cell<HFONT>=const{Cell::new(null_mut())};
}
pub(super) unsafe fn hide_for_capture() -> bool {
    let hwnd = WINDOW.get();
    let visible = !hwnd.is_null() && IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0;
    RESTORE.set(visible);
    if visible {
        ShowWindow(hwnd, SW_HIDE);
    }
    visible
}
pub(super) unsafe fn restore() {
    if RESTORE.take() {
        ShowWindow(WINDOW.get(), SW_SHOWNOACTIVATE);
    }
}
unsafe fn refresh(hwnd: HWND) {
    let Some(s) = interaction::snapshot(REV.get(), SELECTED.get(), PART.get()) else {
        return;
    };
    REV.set(s.revision);
    let list = GetDlgItem(hwnd, LIST);
    SendMessageW(list, WM_SETREDRAW, 0, 0);
    SendMessageW(list, LB_RESETCONTENT, 0, 0);
    SendMessageW(list, LB_ADDSTRING, 0, w!("全部记录") as isize);
    let mut pos = 0;
    for (id, name) in s.items {
        let index = SendMessageW(list, LB_ADDSTRING, 0, wide(&name).as_ptr() as isize);
        if index > 0 {
            SendMessageW(list, LB_SETITEMDATA, index as usize, id as isize);
            if SELECTED.get() == Some(id) {
                pos = index as usize;
            }
        }
    }
    if pos == 0 {
        SELECTED.set(None);
    }
    SendMessageW(list, LB_SETCURSEL, pos, 0);
    SendMessageW(list, WM_SETREDRAW, 1, 0);
    InvalidateRect(list, null(), 1);
    SetWindowTextW(
        GetDlgItem(hwnd, TOGGLE),
        if s.paused {
            w!("恢复记录")
        } else {
            w!("暂停记录")
        },
    );
    SetWindowTextW(
        GetDlgItem(hwnd, NOTE),
        if s.paused {
            w!("已暂停记录 · 仅内存")
        } else {
            w!("记录中 · 含原文和回复")
        },
    );
    let body = if !s.text.is_empty() {
        &s.text
    } else if s.paused {
        "已暂停记录"
    } else {
        "暂无记录。测试连接或翻译后，可在这里查看请求和响应。"
    };
    SetWindowTextW(GetDlgItem(hwnd, BODY), wide(body).as_ptr());
    InvalidateRect(hwnd, null(), 1);
    for id in BOTH..=RESPONSE {
        InvalidateRect(GetDlgItem(hwnd, id), null(), 1);
    }
}
unsafe fn layout(hwnd: HWND) {
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let px = |n: i32| n * GetDpiForWindow(hwnd) as i32 / 96;
    let (w, h) = (r.right, r.bottom);
    let place = |id, x, y, width, height| {
        MoveWindow(GetDlgItem(hwnd, id), x, y, width, height, 1);
    };
    place(LIST, px(14), px(54), px(201), h - px(113));
    place(BODY, px(227), px(54), w - px(241), h - px(113));
    place(NOTE, px(16), px(17), px(208), px(29));
    for (id, x) in [(BOTH, 227), (REQUEST, 314), (RESPONSE, 401)] {
        place(id, px(x), px(10), px(80), px(33));
    }
    for (id, x) in [(TOGGLE, 14), (CLEAR, 128), (PAUSE, 242)] {
        place(id, px(x), h - px(46), px(108), px(33));
    }
    place(CLOSE, w - px(108), h - px(46), px(94), px(33));
}
unsafe fn font(hwnd: HWND) {
    let f = CreateFontW(
        -15 * GetDpiForWindow(hwnd) as i32 / 96,
        0,
        0,
        0,
        400,
        0,
        0,
        0,
        DEFAULT_CHARSET as u32,
        0,
        0,
        0,
        0,
        w!("Microsoft YaHei UI"),
    );
    if !f.is_null() {
        for id in BODY..=NOTE {
            SendMessageW(GetDlgItem(hwnd, id), WM_SETFONT, f as usize, 1);
        }
        let old = FONT.replace(f);
        if !old.is_null() {
            DeleteObject(old);
        }
    }
}
unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            for (id, label) in [
                (BODY, ""),
                (LIST, ""),
                (NOTE, ""),
                (BOTH, "全部"),
                (REQUEST, "请求"),
                (RESPONSE, "响应"),
                (TOGGLE, "暂停记录"),
                (CLEAR, "清空日志"),
                (PAUSE, "暂停并清空"),
                (CLOSE, "关闭"),
            ] {
                let (class, style) = if id == BODY {
                    (
                        w!("EDIT"),
                        WS_VSCROLL
                            | (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY | ES_NOHIDESEL) as u32,
                    )
                } else {
                    if id == LIST {
                        (
                            w!("LISTBOX"),
                            WS_VSCROLL | (LBS_NOTIFY | LBS_NOINTEGRALHEIGHT) as u32,
                        )
                    } else if id == NOTE {
                        (w!("STATIC"), 0)
                    } else {
                        (w!("BUTTON"), BS_OWNERDRAW as u32)
                    }
                };
                let c = CreateWindowExW(
                    if id == BODY { WS_EX_CLIENTEDGE } else { 0 },
                    class,
                    wide(label).as_ptr(),
                    WS_VISIBLE | WS_CHILD | WS_TABSTOP | style,
                    0,
                    0,
                    1,
                    1,
                    hwnd,
                    id as HMENU,
                    GetModuleHandleW(null()),
                    null(),
                );
                if c.is_null() {
                    return -1;
                }
            }
            SendMessageW(GetDlgItem(hwnd, BODY), EM_SETLIMITTEXT, 9 * 1024 * 1024, 0);
            font(hwnd);
        }
        WM_GETMINMAXINFO => {
            let dpi = GetDpiForWindow(hwnd) as i32;
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: 560 * dpi / 96,
                y: 240 * dpi / 96,
            };
        }
        WM_DPICHANGED => {
            let r = &*(l as *const RECT);
            SetWindowPos(
                hwnd,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            font(hwnd);
            layout(hwnd);
        }
        WM_SIZE => layout(hwnd),
        WM_DRAWITEM => {
            let selected = match PART.get() {
                interaction::Part::Both => BOTH,
                interaction::Part::Request => REQUEST,
                interaction::Part::Response => RESPONSE,
            };
            return ui::button(l, w as i32 == CLOSE, w as i32 == selected, ui::BASE);
        }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            ui::fill(w as HDC, r, ui::BASE);
            return 1;
        }
        WM_CTLCOLORSTATIC => {
            return if GetDlgCtrlID(l as HWND) == BODY {
                ui::color(w, ui::PAPER, ui::INK)
            } else {
                ui::color(w, ui::BASE, ui::TEAL)
            };
        }
        WM_COMMAND if w >> 16 == LBN_SELCHANGE as usize && (w & 0xffff) == LIST as usize => {
            let list = GetDlgItem(hwnd, LIST);
            let pos = SendMessageW(list, LB_GETCURSEL, 0, 0);
            SELECTED
                .set((pos > 0).then(|| SendMessageW(list, LB_GETITEMDATA, pos as usize, 0) as u64));
            REV.set(0);
            refresh(hwnd);
        }
        WM_COMMAND if w >> 16 == BN_CLICKED as usize => {
            match (w & 0xffff) as i32 {
                CLEAR => interaction::clear(),
                PAUSE => interaction::pause(true),
                TOGGLE => interaction::pause(false),
                BOTH..=RESPONSE => {
                    PART.set(match w as i32 {
                        REQUEST => interaction::Part::Request,
                        RESPONSE => interaction::Part::Response,
                        _ => interaction::Part::Both,
                    });
                    REV.set(0);
                }
                CLOSE => {
                    SendMessageW(hwnd, WM_CLOSE, 0, 0);
                    return 0;
                }
                _ => return 0,
            }
            refresh(hwnd);
        }
        WM_TIMER => refresh(hwnd),
        WM_CLOSE => {
            PART.set(interaction::Part::Both);
            SELECTED.set(None);
            SendMessageW(GetDlgItem(hwnd, LIST), LB_RESETCONTENT, 0, 0);
            KillTimer(hwnd, 1);
            ShowWindow(hwnd, SW_HIDE);
            SetWindowTextW(GetDlgItem(hwnd, BODY), w!(""));
            REV.set(0);
        }
        WM_DESTROY => {
            let f = FONT.take();
            if !f.is_null() {
                DeleteObject(f);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}
pub(super) unsafe fn key(msg: &MSG) -> bool {
    let hwnd = WINDOW.get();
    if hwnd.is_null() || (msg.hwnd != hwnd && IsChild(hwnd, msg.hwnd) == 0) {
        return false;
    }
    if msg.message == WM_KEYDOWN {
        if msg.wParam == VK_ESCAPE as usize {
            SendMessageW(hwnd, WM_CLOSE, 0, 0);
            return true;
        }
        if msg.wParam == b'A' as usize && GetKeyState(VK_CONTROL as i32) < 0 {
            SendMessageW(GetDlgItem(hwnd, BODY), EM_SETSEL, 0, -1);
            return true;
        }
    }
    IsDialogMessageW(hwnd, msg) != 0
}
pub(super) unsafe fn toggle() {
    let mut hwnd = WINDOW.get();
    if hwnd.is_null() {
        let class = w!("ScreenTrans.Log");
        let instance = GetModuleHandleW(null());
        RegisterClassW(&WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(procedure),
            hIcon: ICON.get(),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        });
        let dpi = GetDpiForSystem() as i32;
        hwnd = CreateWindowExW(
            0,
            class,
            w!("ScreenTrans  ·  API 日志  ·  仅内存，含原文及回复（最近 20 条 / 8 MiB）"),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            800 * dpi / 96,
            510 * dpi / 96,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            warn("无法打开 API 日志");
            return;
        }
        WINDOW.set(hwnd);
    }
    if IsWindowVisible(hwnd) != 0 && IsIconic(hwnd) == 0 {
        SendMessageW(hwnd, WM_CLOSE, 0, 0);
        return;
    }
    refresh(hwnd);
    SetTimer(hwnd, 1, 200, None);
    ShowWindow(hwnd, SW_RESTORE);
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE);
    SetForegroundWindow(hwnd);
    SetFocus(GetDlgItem(hwnd, BODY));
}
