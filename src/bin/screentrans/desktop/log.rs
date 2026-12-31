use super::*;
use screentrans_ocr::interaction;
use windows_sys::Win32::UI::Controls::{EM_SCROLLCARET, EM_SETLIMITTEXT, EM_SETSEL};
const BODY: i32 = 301;
const CLEAR: i32 = 302;
const PAUSE: i32 = 303;
const CLOSE: i32 = 304;
thread_local! {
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
    if let Some((rev, paused, s)) = interaction::snapshot(REV.get()) {
        REV.set(rev);
        let edit = GetDlgItem(hwnd, BODY);
        SetWindowTextW(
            GetDlgItem(hwnd, PAUSE),
            wide(if paused {
                "恢复记录"
            } else {
                "暂停并清空"
            })
            .as_ptr(),
        );
        SetWindowTextW(
            edit,
            wide(if paused {
                "已暂停记录"
            } else if s.is_empty() {
                "暂无记录。测试连接或翻译后，可在这里查看请求和响应。"
            } else {
                &s
            })
            .as_ptr(),
        );
        let end = GetWindowTextLengthW(edit);
        SendMessageW(edit, EM_SETSEL, end as usize, end as isize);
        SendMessageW(edit, EM_SCROLLCARET, 0, 0);
    }
}
unsafe fn layout(hwnd: HWND) {
    let mut r = RECT::default();
    GetClientRect(hwnd, &mut r);
    let px = |n: i32| n * GetDpiForWindow(hwnd) as i32 / 96;
    MoveWindow(
        GetDlgItem(hwnd, BODY),
        px(12),
        px(12),
        r.right - px(24),
        r.bottom - px(70),
        1,
    );
    for (id, x) in [
        (CLEAR, px(12)),
        (PAUSE, px(126)),
        (CLOSE, r.right - px(116)),
    ] {
        MoveWindow(
            GetDlgItem(hwnd, id),
            x,
            r.bottom - px(46),
            px(104),
            px(34),
            1,
        );
    }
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
        for id in BODY..=CLOSE {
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
                    (w!("BUTTON"), 0)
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
                x: 390 * dpi / 96,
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
        WM_COMMAND if w >> 16 == BN_CLICKED as usize => {
            match (w & 0xffff) as i32 {
                CLEAR => interaction::clear(),
                PAUSE => interaction::toggle_pause(),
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
            740 * dpi / 96,
            470 * dpi / 96,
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
