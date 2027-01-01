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
const MORE: i32 = 118;
const AGAIN: i32 = 119;
const LOCK: i32 = 120;
const STATE: i32 = 121;
const FOOT: i32 = 122;
const HELP: i32 = 123;
const OPEN_SERVICE: i32 = 124;
const OPEN_LOG: i32 = 125;
const COPY_TIMER: usize = 45;
const DETECT_TIMER: usize = 44;
const TIMER: usize = 42;
const TRANSLATION_TIMER: usize = 43;
thread_local! {
    static REQUEST:RefCell<Option<(String,Request)>>=const{RefCell::new(None)};
    static OCR_BUSY:Cell<bool>=const{Cell::new(false)};
    static WORKER:RefCell<Option<Worker>>=const{RefCell::new(None)};
    static GENERATION:Cell<u64>=const{Cell::new(0)};
    static FONT:Cell<HFONT>=const{Cell::new(null_mut())};
    static BODY_FONT:Cell<HFONT>=const{Cell::new(null_mut())};
    static COPIED:Cell<i32>=const{Cell::new(0)};
    static STARTED:Cell<Option<std::time::Instant>>=const{Cell::new(None)};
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
        (SETTINGS, w!("BUTTON"), "设置", WS_TABSTOP),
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
        (TOGGLE, w!("BUTTON"), "原始 OCR", WS_TABSTOP),
        (COPY, w!("BUTTON"), "复制文字", WS_TABSTOP),
        (FOOT, w!("STATIC"), "", 0),
        (HELP, w!("STATIC"), "", 1), // SS_CENTER
        (OPEN_SERVICE, w!("BUTTON"), "配置翻译服务…", WS_TABSTOP),
        (OPEN_LOG, w!("BUTTON"), "查看 API 日志", WS_TABSTOP),
        (STATE, w!("BUTTON"), "本机识别", WS_TABSTOP),
        (MORE, w!("BUTTON"), "•••", WS_TABSTOP),
        (
            PIN,
            w!("BUTTON"),
            "置顶",
            BS_AUTOCHECKBOX as u32 | WS_TABSTOP,
        ),
    ] {
        let edit = matches!(id, EDIT | RAW | TRANSLATED);
        let h = CreateWindowExW(
            0,
            class,
            wide(label).as_ptr(),
            WS_CHILD
                | style
                | if matches!(
                    id,
                    STATE
                        | TOGGLE
                        | COPY
                        | COPY_RESULT
                        | SETTINGS
                        | TRANSLATE
                        | MORE
                        | OPEN_SERVICE
                        | OPEN_LOG
                ) {
                    BS_OWNERDRAW as u32
                } else {
                    0
                }
                | if matches!(id, RAW | HELP | OPEN_SERVICE | OPEN_LOG) {
                    0
                } else {
                    WS_VISIBLE
                },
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
    let font = ui::font(view, 14);
    let body = ui::font(view, 17);
    if !font.is_null() {
        for id in EDIT..=OPEN_LOG {
            let h = child(view, id);
            if !h.is_null() {
                SendMessageW(
                    h,
                    WM_SETFONT,
                    if matches!(id, EDIT | RAW | TRANSLATED) && !body.is_null() {
                        body
                    } else {
                        font
                    } as usize,
                    1,
                );
            }
        }
        for id in [EDIT, RAW, TRANSLATED] {
            SendMessageW(
                child(view, id),
                EM_SETMARGINS,
                (EC_LEFTMARGIN | EC_RIGHTMARGIN) as usize,
                (8 * dpi / 96 * 0x10001) as isize,
            );
        }
        ui::replace_font(&FONT, font);
    }
    ui::replace_font(&BODY_FONT, body);
}
fn panels(w: i32, h: i32, dpi: i32) -> [RECT; 2] {
    let px = |n: i32| n * dpi / 96;
    let mid = (h - px(10)) / 2;
    [
        RECT {
            left: px(14),
            right: w - px(14),
            top: px(52),
            bottom: mid - px(5),
        },
        RECT {
            left: px(14),
            right: w - px(14),
            top: mid + px(5),
            bottom: h - px(62),
        },
    ]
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
    let [a, b] = panels(w, h, dpi);
    place(SOURCE, px(16), px(13), px(152), px(310));
    place(ARROW, px(176), px(13), px(22), px(26));
    place(TARGET, px(201), px(13), px(150), px(340));
    place(PIN, w - px(203), px(13), px(66), px(24));
    place(SETTINGS, w - px(133), px(9), px(65), px(32));
    place(MORE, w - px(61), px(9), px(46), px(32));
    place(STATUS, px(28), a.top + px(10), w - px(240), px(24));
    place(TOGGLE, w - px(205), a.top + px(4), px(96), px(32));
    place(COPY, w - px(106), a.top + px(4), px(84), px(32));
    for id in [EDIT, RAW] {
        place(
            id,
            px(20),
            a.top + px(42),
            w - px(40),
            a.bottom - a.top - px(51),
        );
    }
    place(
        TRANSLATION_STATUS,
        px(28),
        b.top + px(10),
        w - px(144),
        px(24),
    );
    place(COPY_RESULT, w - px(106), b.top + px(4), px(84), px(32));
    place(
        TRANSLATED,
        px(20),
        b.top + px(42),
        w - px(40),
        b.bottom - b.top - px(51),
    );
    let center = (b.bottom + b.top + px(38)) / 2;
    place(HELP, px(34), center - px(32), w - px(68), px(24));
    place(OPEN_SERVICE, w / 2 - px(76), center, px(152), px(32));
    place(OPEN_LOG, w / 2 + px(8), center, px(146), px(32));
    if IsWindowVisible(child(view, OPEN_LOG)) != 0 {
        place(OPEN_SERVICE, w / 2 - px(154), center, px(146), px(32));
    }
    place(STATE, px(14), h - px(48), px(109), px(36));
    place(FOOT, px(138), h - px(40), w - px(354), px(24));
    place(TRANSLATE, w - px(207), h - px(48), px(192), px(36));
    InvalidateRect(view, null(), 1);
}
unsafe fn paint(view: HWND, dc: HDC) {
    let mut rc = RECT::default();
    GetClientRect(view, &mut rc);
    ui::fill(dc, rc, ui::BASE);
    let dpi = GetDpiForWindow(view) as i32;
    for r in panels(rc.right, rc.bottom, dpi) {
        ui::card(dc, r, 12 * dpi / 96, ui::PAPER, ui::RULE);
    }
    rc.top = rc.bottom - 55 * dpi / 96;
    ui::fill(dc, rc, ui::RAIL);
}
unsafe fn more(view: HWND) {
    let menu = CreatePopupMenu();
    let mut r = RECT::default();
    GetWindowRect(child(view, MORE), &mut r);
    for (id, label) in [
        (AGAIN, "再次框选"),
        (IMAGE, "复制截图"),
        (RETRY, "重新识别(&R)"),
        (0, ""),
        (LOG, "API 日志(&L)…"),
        (LOCK, "立即锁定"),
    ] {
        let flags = if id == 0 {
            MF_SEPARATOR
        } else if id == RETRY && OCR_BUSY.get() {
            MF_GRAYED
        } else {
            MF_STRING
        };
        AppendMenuW(menu, flags, id as usize, wide(label).as_ptr());
    }
    SetForegroundWindow(view);
    TrackPopupMenu(
        menu,
        TPM_RIGHTALIGN | TPM_RIGHTBUTTON,
        r.right,
        r.bottom,
        0,
        view,
        null(),
    );
    DestroyMenu(menu);
}
unsafe fn restore_copy(view: HWND) {
    KillTimer(view, COPY_TIMER);
    match COPIED.take() {
        COPY => caption(
            view,
            COPY,
            if ORIGINAL.get() {
                "复制原稿"
            } else {
                "复制原文"
            },
        ),
        COPY_RESULT => caption(view, COPY_RESULT, "复制译文"),
        MORE => caption(view, MORE, "•••"),
        _ => {}
    }
}
unsafe fn copied(view: HWND, id: i32) {
    restore_copy(view);
    caption(view, id, if id == MORE { "✓" } else { "已复制" });
    COPIED.set(id);
    SetTimer(view, COPY_TIMER, 1200, None);
}

unsafe fn original(view: HWND, on: bool) {
    ORIGINAL.set(on);
    EnableWindow(child(view, TRANSLATE), (!on && !OCR_BUSY.get()) as i32);
    caption(view, COPY, if on { "复制原稿" } else { "复制原文" });
    ShowWindow(child(view, if on { EDIT } else { RAW }), SW_HIDE);
    ShowWindow(active(view), SW_SHOW);
    caption(view, TOGGLE, if on { "返回编辑" } else { "原始 OCR" });
}
unsafe fn busy(view: HWND, on: bool) {
    OCR_BUSY.set(on);
    SendMessageW(child(view, EDIT), EM_SETREADONLY, on as usize, 0);
    EnableWindow(child(view, TRANSLATE), (!on && !ORIGINAL.get()) as i32);
    for id in [TOGGLE, COPY] {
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
    caption(
        view,
        STATUS,
        &format!(
            "原文  ·  {}",
            result.status.replace("本地识别完成   ·   ", "")
        ),
    );
    let lang = detect(view, &result.clean);
    if result.clean.trim().is_empty() {
        translation_idle(view);
        caption(view, FOOT, "未检测到文字");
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
// Keep guidance outside the read-only output so it can never be copied as a translation.
unsafe fn guidance(view: HWND, error: bool) {
    ShowWindow(child(view, TRANSLATED), SW_HIDE);
    caption(
        view,
        HELP,
        if error {
            "原文已保留，检查接口后可重试。"
        } else {
            "文字已在本机识别，连接翻译服务后可在这里查看译文。"
        },
    );
    caption(
        view,
        OPEN_SERVICE,
        if error {
            "检查设置…"
        } else {
            "配置翻译服务…"
        },
    );
    ShowWindow(child(view, OPEN_LOG), if error { SW_SHOW } else { SW_HIDE });
    ShowWindow(child(view, OPEN_SERVICE), SW_SHOW);
    ShowWindow(child(view, HELP), SW_SHOW);
    layout(view);
}
unsafe fn invalidate(view: HWND) {
    for id in [HELP, OPEN_SERVICE, OPEN_LOG] {
        ShowWindow(child(view, id), SW_HIDE);
    }
    ShowWindow(child(view, TRANSLATED), SW_SHOW);

    KillTimer(view, TRANSLATION_TIMER);
    REQUEST.set(None);
    caption(view, STATE, "再次框选");
    caption(view, FOOT, "");
    restore_copy(view);
    caption(view, TRANSLATE, "翻译  Ctrl+Enter");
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
        } else if settings::service().is_none() {
            "配置翻译服务…"
        } else {
            "翻译  Ctrl+Enter"
        },
    );
    let label = if locked {
        "译文  ·  已锁定，按 Ctrl+Enter 打开解锁对话框".into()
    } else if settings::service().is_some() {
        format!("译文  ·  {}   ·   按 Ctrl+Enter 翻译", target_name(view))
    } else {
        "译文  ·  仅本机识别，配置翻译服务后即可翻译".into()
    };
    caption(
        view,
        FOOT,
        if locked {
            "已锁定"
        } else if settings::service().is_some() {
            "待翻译  ·  尚未发送"
        } else {
            "仅本机识别"
        },
    );
    caption(view, TRANSLATION_STATUS, &label);
    if !locked
        && GetFocus() != child(view, EDIT)
        && settings::service().is_none()
        && IsWindowVisible(view) != 0
        && GetWindowTextLengthW(child(view, EDIT)) > 0
    {
        guidance(view, false);
    }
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
            caption(view, FOOT, "正在翻译…");
            caption(view, STATE, "取消翻译");
            STARTED.set(Some(std::time::Instant::now()));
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
    caption(view, STATE, "再次框选");
    caption(view, FOOT, "");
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
            let ms = STARTED
                .take()
                .map(|t| t.elapsed().as_millis())
                .unwrap_or_default();
            caption(view, FOOT, &format!("✓  已翻译  ·  {ms} ms"));
            caption(view, TRANSLATE, "重新翻译  Ctrl+Enter");
            caption(view, TRANSLATION_STATUS, &format!("译文  ·  {target}"));
            EnableWindow(child(view, COPY_RESULT), 1);
        }
        Err(error) => {
            guidance(view, true);
            caption(view, FOOT, "翻译失败  ·  原文已保留");
            caption(view, TRANSLATE, "重试  Ctrl+Enter");
            caption(view, TRANSLATION_STATUS, &format!("译文  ·  {error}"));
        }
    }
}

unsafe fn command(view: HWND, id: i32) {
    match id {
        MORE => more(view),
        STATE if REQUEST.with_borrow(Option::is_some) => {
            invalidate(view);
            translation_idle(view);
        }
        STATE | AGAIN => {
            PostMessageW(HOST.get(), START, 0, 0);
        }
        LOCK => settings::lock(),

        TRANSLATE => translate(view),
        LOG | OPEN_LOG => log::toggle(),
        SETTINGS | OPEN_SERVICE => settings::open(),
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
            } else {
                copied(view, MORE)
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
            let before = GetClipboardSequenceNumber();
            SendMessageW(h, WM_COPY, 0, 0);
            if GetClipboardSequenceNumber() != before {
                copied(view, id);
            }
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
        WM_TIMER if w == COPY_TIMER => restore_copy(hwnd),
        WM_ERASEBKGND => {
            paint(hwnd, w as HDC);
            return 1;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT | WM_CTLCOLORBTN => {
            let id = GetDlgCtrlID(l as HWND);
            if id == HELP {
                return ui::color(w, ui::PAPER, 0x776553);
            }
            if id == FOOT {
                return ui::color(w, ui::RAIL, ui::TEAL);
            }
            return ui::color(
                w,
                if matches!(id, ARROW | PIN) {
                    ui::BASE
                } else {
                    ui::PAPER
                },
                if id == TRANSLATION_STATUS {
                    ui::TEAL
                } else {
                    ui::INK
                },
            );
        }
        WM_DRAWITEM => {
            return ui::button(
                l,
                w == TRANSLATE as usize,
                false,
                if matches!(w as i32, SETTINGS | MORE | OPEN_SERVICE | OPEN_LOG) {
                    ui::BASE
                } else if matches!(w as i32, TRANSLATE | STATE) {
                    ui::RAIL
                } else {
                    ui::PAPER
                },
            );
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
            if settings::service().is_some() {
                caption(
                    hwnd,
                    TRANSLATION_STATUS,
                    "译文  ·  原文已修改，按 Ctrl+Enter 翻译",
                );
            }
        }
        // Both menu commands and button clicks carry zero in the high word.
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
            let body = BODY_FONT.take();
            if !body.is_null() {
                DeleteObject(body);
            }
            let font = FONT.replace(null_mut());
            if !font.is_null() {
                DeleteObject(font);
            }
        }
        _ => return DefWindowProcW(hwnd, msg, w, l),
    }
    0
}
