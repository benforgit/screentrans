//! Floating native editor. Raw and edited text live in separate controls.
use super::worker::{Output, Worker};
use super::*;
use screentrans_ocr::{
    language::{self, Language, SOURCES, TARGETS},
    translation::Request,
};
use windows_sys::Win32::UI::Controls::{
    EM_GETMODIFY, EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETREADONLY, EM_SETSEL,
};

const EDIT: i32 = 101;
const RAW: i32 = 102;
const STATUS: i32 = 103;
const TOGGLE: i32 = 104;
const COPY: i32 = 105;
const IMAGE: i32 = 106;
const PIN: i32 = 107;
const RETRY: i32 = 108;
const TRANSLATED: i32 = 109;
const TRANSLATE: i32 = 110;
const COPY_RESULT: i32 = 111;
const SETTINGS: i32 = 112;
const TRANSLATION_STATUS: i32 = 113;
const LOG: i32 = 114;
const SOURCE: i32 = 115;
const TARGET: i32 = 116;
const ARROW: i32 = 117;
const DETECT_TIMER: usize = 44;
const TIMER: usize = 42;
const TRANSLATION_TIMER: usize = 43;
thread_local! {
    static REQUEST:RefCell<Option<(String,Request)>>=const{RefCell::new(None)};
    static OCR_BUSY:Cell<bool>=const{Cell::new(false)};
    static WORKER:RefCell<Option<Worker>>=const{RefCell::new(None)};
    static GENERATION:Cell<u64>=const{Cell::new(0)};
    static FONT:Cell<HFONT>=const{Cell::new(null_mut())};
    static ORIGINAL:Cell<bool>=const{Cell::new(false)};
}
unsafe fn child(view: HWND, id: i32) -> HWND {
    GetDlgItem(view, id)
}
unsafe fn caption(view: HWND, id: i32, label: &str) {
    SetWindowTextW(child(view, id), wide(label).as_ptr());
}
unsafe fn active(view: HWND) -> HWND {
    child(view, if ORIGINAL.get() { RAW } else { EDIT })
}

unsafe fn create(view: HWND) -> bool {
    for (id, class, label, style) in [
        (STATUS, w!("STATIC"), "原文", 0),
        (
            SOURCE,
            w!("COMBOBOX"),
            "",
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        ),
        (ARROW, w!("STATIC"), "→", 0),
        (
            TARGET,
            w!("COMBOBOX"),
            "",
            WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
        ),
        (TRANSLATION_STATUS, w!("STATIC"), "译文", 0),
        (
            TRANSLATED,
            w!("EDIT"),
            "",
            (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY) as u32 | WS_VSCROLL | WS_TABSTOP,
        ),
        (SETTINGS, w!("BUTTON"), "翻译设置", WS_TABSTOP),
        (TRANSLATE, w!("BUTTON"), "重新翻译  Ctrl+Enter", WS_TABSTOP),
        (COPY_RESULT, w!("BUTTON"), "复制译文", WS_TABSTOP),
        (
            EDIT,
            w!("EDIT"),
            "",
            (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32 | WS_VSCROLL | WS_TABSTOP,
        ),
        (
            RAW,
            w!("EDIT"),
            "",
            (ES_MULTILINE | ES_AUTOVSCROLL | ES_READONLY) as u32 | WS_VSCROLL | WS_TABSTOP,
        ),
        (TOGGLE, w!("BUTTON"), "查看原始 OCR", WS_TABSTOP),
        (COPY, w!("BUTTON"), "复制文字", WS_TABSTOP),
        (LOG, w!("BUTTON"), "API 日志", WS_TABSTOP),
        (IMAGE, w!("BUTTON"), "复制截图", WS_TABSTOP),
        (RETRY, w!("BUTTON"), "重新识别", WS_TABSTOP),
        (
            PIN,
            w!("BUTTON"),
            "置顶",
            BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        ),
    ] {
        let edit = matches!(id, EDIT | RAW | TRANSLATED);
        let h = CreateWindowExW(
            if edit { WS_EX_CLIENTEDGE } else { 0 },
            class,
            wide(label).as_ptr(),
            WS_CHILD | style | if id == RAW { 0 } else { WS_VISIBLE },
            0,
            0,
            1,
            1,
            view,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        if h.is_null() {
            return false;
        }
        if edit {
            SendMessageW(h, EM_SETLIMITTEXT, 4_000_000, 0);
        }
    }
    for id in [SOURCE, TARGET] {
        let combo = child(view, id);
        SendMessageW(combo, CB_ADDSTRING, 0, wide("自动").as_ptr() as isize);
        let items: Vec<&str> = if id == SOURCE {
            SOURCES.iter().map(|v| v.name()).collect()
        } else {
            TARGETS.to_vec()
        };
        for label in items {
            SendMessageW(combo, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
        }
        SendMessageW(combo, CB_SETCURSEL, 0, 0);
    }
    set_font(view);
    true
}
unsafe fn set_font(view: HWND) {
    let dpi = GetDpiForWindow(view) as i32;
    let font = CreateFontW(
        -16 * dpi / 96,
        0,
        0,
        0,
        FW_NORMAL as i32,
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
    if !font.is_null() {
        for id in EDIT..=ARROW {
            SendMessageW(child(view, id), WM_SETFONT, font as usize, 1);
        }
        for id in [EDIT, RAW, TRANSLATED] {
            SendMessageW(
                child(view, id),
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                (8 * dpi / 96 * 0x10001) as isize,
            );
        }
        let old = FONT.replace(font);
        if !old.is_null() {
            DeleteObject(old);
        }
    }
}
unsafe fn layout(view: HWND) {
    let mut rc = RECT::default();
    GetClientRect(view, &mut rc);
    let dpi = GetDpiForWindow(view) as i32;
    let px = |n: i32| n * dpi / 96;
    let (w, h) = (rc.right, rc.bottom);
    let place = |id, x, y, width, height| {
        MoveWindow(child(view, id), x, y, width, height, 1);
    };
    let half = (h - px(218)) / 2;
    place(SOURCE, px(14), px(10), px(166), px(310));
    place(ARROW, px(187), px(12), px(25), px(26));
    place(TARGET, px(214), px(10), w - px(422), px(340));
    place(STATUS, px(16), px(46), w - px(32), px(25));
    place(SETTINGS, w - px(196), px(8), px(100), px(30));
    place(PIN, w - px(82), px(10), px(70), px(28));
    for id in [EDIT, RAW] {
        place(id, px(14), px(76), w - px(28), half);
    }
    let y = half + px(84);
    place(TOGGLE, px(14), y, px(132), px(32));
    place(RETRY, px(152), y, px(94), px(32));
    place(COPY, w - px(308), y, px(100), px(32));
    place(TRANSLATE, w - px(200), y, px(186), px(32));
    place(TRANSLATION_STATUS, px(16), y + px(46), w - px(32), px(25));
    place(TRANSLATED, px(14), y + px(76), w - px(28), h - y - px(134));
    place(LOG, px(124), h - px(47), px(100), px(34));
    place(IMAGE, px(14), h - px(47), px(100), px(34));
    place(COPY_RESULT, w - px(114), h - px(47), px(100), px(34));
}

unsafe fn original(view: HWND, on: bool) {
    ORIGINAL.set(on);
    EnableWindow(child(view, TRANSLATE), (!on && !OCR_BUSY.get()) as i32);
    caption(view, COPY, if on { "复制原稿" } else { "复制原文" });
    ShowWindow(child(view, if on { EDIT } else { RAW }), SW_HIDE);
    ShowWindow(active(view), SW_SHOW);
    caption(
        view,
        TOGGLE,
        if on {
            "返回编辑"
        } else {
            "查看原始 OCR"
        },
    );
}
unsafe fn busy(view: HWND, on: bool) {
    OCR_BUSY.set(on);
    SendMessageW(child(view, EDIT), EM_SETREADONLY, on as usize, 0);
    EnableWindow(child(view, TRANSLATE), (!on && !ORIGINAL.get()) as i32);
    for id in [RETRY, TOGGLE, COPY] {
        EnableWindow(child(view, id), (!on) as i32);
    }
}

unsafe fn selected(view: HWND, id: i32) -> usize {
    SendMessageW(child(view, id), CB_GETCURSEL, 0, 0).max(0) as usize
}
unsafe fn first_item(view: HWND, id: i32, label: &str) {
    let combo = child(view, id);
    let pos = selected(view, id);
    SendMessageW(combo, CB_DELETESTRING, 0, 0);
    SendMessageW(combo, CB_INSERTSTRING, 0, wide(label).as_ptr() as isize);
    SendMessageW(combo, CB_SETCURSEL, pos, 0);
}
unsafe fn detect(view: HWND, source: &str) -> Language {
    KillTimer(view, DETECT_TIMER);
    let lang = language::detect(source);
    first_item(view, SOURCE, &format!("自动 · {}", lang.name()));
    lang
}
unsafe fn target_override(view: HWND) -> Option<&'static str> {
    TARGETS.get(selected(view, TARGET).wrapping_sub(1)).copied()
}
unsafe fn target_name(view: HWND) -> String {
    target_override(view)
        .map(str::to_owned)
        .unwrap_or_else(settings::default_target)
}
unsafe fn done(view: HWND, result: Output) {
    if GENERATION.get() != result.id {
        return;
    }
    KillTimer(view, TIMER);
    busy(view, false);
    caption(view, RAW, &result.raw.replace('\n', "\r\n"));
    caption(view, EDIT, &result.clean.replace('\n', "\r\n"));
    caption(view, STATUS, &format!("原文  ·  {}", result.status));
    let lang = detect(view, &result.clean);
    if result.clean.trim().is_empty() {
        translation_idle(view);
    } else if result.review || lang == Language::NoText {
        translation_idle(view);
        caption(
            view,
            TRANSLATION_STATUS,
            if result.review {
                "译文  ·  识别置信度较低，请校对后手动翻译"
            } else {
                "译文  ·  未检测到正文，已跳过自动翻译，可手动提交"
            },
        );
    } else if settings::service().is_some_and(|s| s.preferences().automatic) {
        translate(view);
    } else {
        translation_idle(view);
        if IsWindowVisible(view) != 0 {
            settings::prompt(false);
        }
    }
    if GetForegroundWindow() == view {
        SetFocus(child(view, EDIT));
    }
}

unsafe fn submit(view: HWND) {
    settings::dismiss_prompt();
    KillTimer(view, DETECT_TIMER);
    let id = GENERATION.get().wrapping_add(1);
    GENERATION.set(id);
    invalidate(view);
    original(view, false);
    caption(view, RAW, "");
    caption(view, EDIT, "");
    caption(view, STATUS, "原文  ·  正在本地识别…");
    caption(view, TRANSLATION_STATUS, "译文  ·  等待识别");
    busy(view, true);
    let pixels = PREVIEW.with_borrow(|s| s.as_ref()?.rgb());
    let ok = WORKER.with_borrow_mut(|slot| {
        if slot.is_none() {
            *slot = Worker::start().ok();
        }
        pixels.is_some_and(|img| slot.as_ref().is_some_and(|worker| worker.submit(id, img)))
    });
    if !ok || SetTimer(view, TIMER, 30, None) == 0 {
        busy(view, false);
        caption(view, STATUS, "无法读取截图，请重新框选");
        translation_idle(view);
    }
}

pub(super) unsafe fn show(view: HWND, crop: Area) {
    for id in [SOURCE, TARGET] {
        SendMessageW(child(view, id), CB_SETCURSEL, 0, 0);
    }
    first_item(view, SOURCE, "自动 · 待判断");
    first_item(
        view,
        TARGET,
        &format!("默认 · {}", settings::default_target()),
    );
    let center = POINT {
        x: crop.x + crop.w / 2,
        y: crop.y + crop.h / 2,
    };
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(
        MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST),
        &mut monitor,
    ) != 0
    {
        let a = monitor.rcWork;
        let mut r = RECT::default();
        GetWindowRect(view, &mut r);
        let width = (r.right - r.left).min(a.right - a.left);
        let height = (r.bottom - r.top).min(a.bottom - a.top);
        let x = crop.x.clamp(a.left, a.right - width);
        let below = crop.y + crop.h + 10;
        let y = if below + height <= a.bottom {
            below
        } else {
            crop.y - height - 10
        }
        .clamp(a.top, a.bottom - height);
        SetWindowPos(
            view,
            null_mut(),
            x,
            y,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    submit(view);
}
unsafe fn invalidate(view: HWND) {
    KillTimer(view, TRANSLATION_TIMER);
    REQUEST.set(None);
    caption(view, TRANSLATED, "");
    EnableWindow(child(view, COPY_RESULT), 0);
    EnableWindow(
        child(view, TRANSLATE),
        (!ORIGINAL.get() && !OCR_BUSY.get()) as i32,
    );
}

unsafe fn translation_idle(view: HWND) {
    let locked = settings::locked();
    caption(
        view,
        TRANSLATE,
        if locked {
            "解锁并翻译…"
        } else {
            "重新翻译  Ctrl+Enter"
        },
    );
    let label = if locked {
        "译文  ·  已锁定，按 Ctrl+Enter 打开解锁对话框".into()
    } else if settings::service().is_some() {
        format!("译文  ·  {}   ·   按 Ctrl+Enter 翻译", target_name(view))
    } else {
        "译文  ·  请先打开翻译设置并应用 API 配置".into()
    };
    caption(view, TRANSLATION_STATUS, &label);
}

pub(super) unsafe fn settings_changed(view: HWND) {
    first_item(
        view,
        TARGET,
        &format!("默认 · {}", settings::default_target()),
    );
    invalidate(view);
    translation_idle(view);
}

pub(super) unsafe fn snapshot() -> Option<(u64, String)> {
    let view = VIEW.get();
    if IsWindowVisible(view) == 0 || OCR_BUSY.get() || ORIGINAL.get() {
        return None;
    }
    let text = control_text(child(view, EDIT));
    (!text.trim().is_empty()).then(|| (GENERATION.get(), text))
}
pub(super) unsafe fn resume(sent: (u64, String)) {
    if snapshot().as_ref() == Some(&sent) {
        translate(VIEW.get());
    }
}
unsafe fn translate(view: HWND) {
    if OCR_BUSY.get() || ORIGINAL.get() {
        return;
    }
    settings::expire();
    let Some(service) = settings::service() else {
        if settings::locked() {
            settings::prompt(true);
        } else {
            settings::open();
        }
        return;
    };
    let source = control_text(child(view, EDIT)).replace("\r\n", "\n");
    // WM_SETTEXT on a multiline edit can skip EN_CHANGE. Deduplicate by
    // the exact input rather than blocking a replacement until timeout.
    if REQUEST.with_borrow(|pending| pending.as_ref().is_some_and(|(old, _)| old == &source)) {
        return;
    }
    invalidate(view);
    if source.trim().is_empty() {
        caption(view, TRANSLATION_STATUS, "译文  ·  请先输入原文");
        return;
    }
    let manual = SOURCES.get(selected(view, SOURCE).wrapping_sub(1)).copied();
    let service = service.for_capture(detect(view, &source), manual, target_override(view));
    let target = service.preferences().target.clone();
    settings::touch();
    match Request::start(service, source.clone()) {
        Ok(req) if SetTimer(view, TRANSLATION_TIMER, 50, None) != 0 => {
            REQUEST.set(Some((source, req)));
            caption(
                view,
                TRANSLATION_STATUS,
                &format!("译文  ·  正在翻译为{target}…"),
            );
        }
        _ => caption(view, TRANSLATION_STATUS, "无法启动翻译任务，请重试"),
    }
}

unsafe fn poll_translation(view: HWND) {
    let Some(reply) = REQUEST.with_borrow(|r| r.as_ref()?.1.poll()) else {
        return;
    };
    let Some((sent, _)) = REQUEST.take() else {
        return;
    };
    KillTimer(view, TRANSLATION_TIMER);
    if control_text(child(view, EDIT)).replace("\r\n", "\n") != sent {
        translation_idle(view);
        return;
    }
    EnableWindow(child(view, TRANSLATE), (!ORIGINAL.get()) as i32);
    match reply {
        Ok(s) => {
            let target = target_name(view);
            caption(
                view,
                TRANSLATED,
                &s.replace("\r\n", "\n").replace('\n', "\r\n"),
            );
            caption(view, TRANSLATION_STATUS, &format!("译文  ·  {target}"));
            EnableWindow(child(view, COPY_RESULT), 1);
        }
        Err(error) => caption(view, TRANSLATION_STATUS, &format!("译文  ·  {error}")),
    }
}

unsafe fn command(view: HWND, id: i32) {
    match id {
        TRANSLATE => translate(view),
        LOG => log::toggle(),
        SETTINGS => settings::open(),
        PIN => {
            let top = SendMessageW(child(view, PIN), BM_GETCHECK, 0, 0) != 0;
            SetWindowPos(
                view,
                if top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
        TOGGLE => {
            original(view, !ORIGINAL.get());
            SetFocus(active(view));
        }
        RETRY => {
            if SendMessageW(child(view, EDIT), EM_GETMODIFY, 0, 0) == 0
                || MessageBoxW(
                    view,
                    w!("重新识别将替换当前编辑内容。继续吗？"),
                    w!("ScreenTrans"),
                    MB_YESNO | MB_DEFBUTTON2,
                ) == IDYES
            {
                submit(view);
            }
        }
        IMAGE => {
            if !PREVIEW.with_borrow(|s| s.as_ref().is_some_and(|img| img.copy(view))) {
                warn("无法复制截图，请稍后重试。")
            }
        }
        COPY | COPY_RESULT => {
            let h = if id == COPY_RESULT {
                child(view, TRANSLATED)
            } else {
                active(view)
            };
            let (mut a, mut b) = (0u32, 0u32);
            SendMessageW(
                h,
                windows_sys::Win32::UI::Controls::EM_GETSEL,
                (&mut a as *mut u32) as usize,
                (&mut b as *mut u32) as isize,
            );
            SendMessageW(h, EM_SETSEL, 0, -1);
            SendMessageW(h, WM_COPY, 0, 0);
            SendMessageW(h, EM_SETSEL, a as usize, b as isize);
            SetFocus(h);
        }
        _ => {}
    }
}

pub(super) unsafe fn key(msg: &MSG) -> bool {
    let view = VIEW.get();
    thread_local! {
        static DOUBLE:Cell<Option<(HWND,u32,POINT)>>=const{Cell::new(None)};
    }
    if matches!(msg.message, WM_LBUTTONDBLCLK | WM_LBUTTONDOWN) {
        let previous = DOUBLE.take();
        if GetParent(msg.hwnd) == view && matches!(GetDlgCtrlID(msg.hwnd), EDIT | RAW | TRANSLATED)
        {
            if msg.message == WM_LBUTTONDBLCLK {
                DOUBLE.set(Some((msg.hwnd, msg.time, msg.pt)));
            } else if let Some((hwnd, time, pt)) = previous
                && hwnd == msg.hwnd
                && msg.time.wrapping_sub(time) <= GetDoubleClickTime()
                && (msg.pt.x - pt.x).abs() <= GetSystemMetrics(SM_CXDOUBLECLK) / 2
                && (msg.pt.y - pt.y).abs() <= GetSystemMetrics(SM_CYDOUBLECLK) / 2
            {
                SetFocus(hwnd);
                SendMessageW(hwnd, EM_SETSEL, 0, -1);
                return true;
            }
        }
    }
    if msg.message != WM_KEYDOWN || (view != msg.hwnd && IsChild(view, msg.hwnd) == 0) {
        return false;
    }
    if matches!(GetDlgCtrlID(msg.hwnd), SOURCE | TARGET)
        && SendMessageW(msg.hwnd, CB_GETDROPPEDSTATE, 0, 0) != 0
    {
        return false;
    }
    if msg.wParam == VK_ESCAPE as usize {
        PostMessageW(view, WM_CLOSE, 0, 0);
        return true;
    }
    if msg.wParam == VK_RETURN as usize && GetKeyState(VK_CONTROL as i32) < 0 {
        if msg.lParam & (1 << 30) == 0 {
            translate(view);
        }
        return true;
    }
    if msg.wParam == b'A' as usize && GetKeyState(VK_CONTROL as i32) < 0 {
        SendMessageW(msg.hwnd, EM_SETSEL, 0, -1);
        return true;
    }
    if msg.wParam == VK_TAB as usize {
        let next = GetNextDlgTabItem(view, msg.hwnd, (GetKeyState(VK_SHIFT as i32) < 0) as i32);
        SetFocus(next);
        return true;
    }
    false
}

pub(super) unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    w: WPARAM,
    l: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            if !create(hwnd) {
                return -1;
            }
        }
        WM_GETMINMAXINFO => {
            let dpi = GetDpiForWindow(hwnd) as i32;
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: 600 * dpi / 96,
                y: 410 * dpi / 96,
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
            set_font(hwnd);
            layout(hwnd);
        }
        WM_SIZE if w != SIZE_MINIMIZED as usize => layout(hwnd),
        WM_TIMER if w == DETECT_TIMER => {
            detect(hwnd, &control_text(child(hwnd, EDIT)));
        }
        WM_COMMAND
            if w >> 16 == CBN_SELCHANGE as usize
                && matches!((w & 0xffff) as i32, SOURCE | TARGET) =>
        {
            settings::dismiss_prompt();
            invalidate(hwnd);
            translation_idle(hwnd);
        }
        WM_TIMER if w == TRANSLATION_TIMER => poll_translation(hwnd),
        WM_TIMER if w == TIMER => {
            let result = WORKER.with_borrow(|s| s.as_ref()?.results.try_iter().last());
            if let Some(output) = result {
                done(hwnd, output);
            }
        }
        WM_COMMAND
            if w >> 16 == EN_CHANGE as usize
                && (w & 0xffff) == EDIT as usize
                && !OCR_BUSY.get() =>
        {
            invalidate(hwnd);
            SetTimer(hwnd, DETECT_TIMER, 200, None);
            translation_idle(hwnd);
        }
        WM_COMMAND if w >> 16 == BN_CLICKED as usize => command(hwnd, (w & 0xffff) as i32),
        WM_CLOSE => {
            settings::dismiss_prompt();
            invalidate(hwnd);
            KillTimer(hwnd, DETECT_TIMER);
            KillTimer(hwnd, TIMER);
            GENERATION.set(GENERATION.get().wrapping_add(1));
            WORKER.with_borrow(|s| {
                if let Some(worker) = s {
                    worker.cancel()
                }
            });
            ShowWindow(hwnd, SW_HIDE);
            PREVIEW.set(None);
            caption(hwnd, EDIT, "");
            caption(hwnd, RAW, "");
        }
        WM_DESTROY => {
            let font = FONT.replace(null_mut());
            if !font.is_null() {
                DeleteObject(font);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}
