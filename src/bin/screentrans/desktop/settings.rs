//! The preferences file is never itself authorization to transmit OCR text.
use super::*;
use screentrans_ocr::translation::{
    Advanced, Outcome, Preferences, Request, Service, THINKING, vault,
};
use windows_sys::Win32::UI::Controls::{EM_EMPTYUNDOBUFFER, EM_SETLIMITTEXT};
use zeroize::Zeroizing;

const ADDRESS: i32 = 201;
const MODEL: i32 = 202;
const TOKEN: i32 = 203;
const TARGET: i32 = 204;
const AUTO: i32 = 205;
const APPLY: i32 = 206;
const TEST: i32 = 207;
const CANCEL_FORM: i32 = 208;
const DISABLE: i32 = 209;
const INFO: i32 = 210;
const KEY_LABEL: i32 = 211;
const PAGE: i32 = 216;
const TEMP: i32 = 217;
const MODE: i32 = 218;
const PROMPT: i32 = 219;
const LOG: i32 = 224;
thread_local! {
    pub(super) static SESSION_MONITOR:Cell<bool>=const{Cell::new(false)};
    static WINDOW:Cell<HWND>=const {Cell::new(null_mut())};
    static SERVICE:RefCell<Option<Service>>=const{RefCell::new(None)};
    static FONT:Cell<HFONT>=const{Cell::new(null_mut())};
    static PROBE:RefCell<Option<Request>>=const{RefCell::new(None)};
}

const SECURITY: i32 = 225;
const CURRENT: i32 = 226;
const NEW: i32 = 227;
const CONFIRM: i32 = 228;
const IDLE: i32 = 229;
const UNLOCK: i32 = 230;
const SAVE: i32 = 231;
const RESET: i32 = 232;
const SS_NOPREFIX: u32 = 0x80;
const DEST: i32 = 233;
const HINT: i32 = 238;
const SEND: i32 = 239;
thread_local! {
    static PROMPTED:Cell<bool>=const{Cell::new(false)};
    static QUICK:Cell<bool>=const{Cell::new(false)};
    static PENDING:RefCell<Option<(u64,String)>>=const{RefCell::new(None)};
}
enum Completed {
    Unlock(Service),
    Save(vault::Prepared),
}
thread_local! {
    static JOB:RefCell<Option<std::sync::mpsc::Receiver<Outcome<Completed>>>>=const{RefCell::new(None)};
    static USED:Cell<Option<std::time::Instant>>=const{Cell::new(None)};
}
fn path() -> Outcome<std::path::PathBuf> {
    file()
        .map(|p| p.with_file_name("secrets.bin"))
        .ok_or("无法定位程序目录")
}
fn stored() -> bool {
    path().is_ok_and(|p| p.try_exists().unwrap_or(true))
}
pub(super) fn locked() -> bool {
    service().is_none() && stored()
}
pub(super) fn touch() {
    USED.set(Some(std::time::Instant::now()));
}
pub(super) unsafe fn expire() {
    if let Some(api) = service()
        && api.has_token()
        && USED.get().is_some_and(|t| {
            t.elapsed().as_secs() >= u64::from(api.preferences().idle_minutes) * 60
        })
    {
        lock();
    }
}
pub(super) unsafe fn lock() {
    let hwnd = WINDOW.get();
    if !hwnd.is_null() {
        close(hwnd);
    }
    PROMPTED.set(false);
    SERVICE.set(None);
    USED.set(None);
    editor::settings_changed(VIEW.get());
    screentrans_ocr::interaction::clear();
}
pub(super) unsafe fn prompt(manual: bool) {
    if !locked() || (!manual && PROMPTED.get()) {
        return;
    }
    if visible() {
        if manual {
            open();
        }
        return;
    }
    show(true);
    if visible() {
        PROMPTED.set(true);
    }
}
pub(super) unsafe fn dismiss_prompt() {
    if QUICK.get() {
        close(WINDOW.get());
    }
}
pub(super) unsafe fn unlock_form() {
    if QUICK.get() {
        close(WINDOW.get());
    }
    open();
    let hwnd = WINDOW.get();
    if !hwnd.is_null() && !busy() {
        page(hwnd, SECURITY);
    }
}
fn busy() -> bool {
    JOB.with_borrow(Option::is_some)
}
unsafe fn freeze(hwnd: HWND, on: bool) {
    for id in [
        SECURITY, PAGE, APPLY, TEST, DISABLE, UNLOCK, SAVE, RESET, CURRENT, NEW, CONFIRM, IDLE,
        SEND,
    ] {
        EnableWindow(GetDlgItem(hwnd, id), (!on) as i32);
    }
}
unsafe fn begin(hwnd: HWND, save: bool) -> Outcome<()> {
    let path = path()?;
    let prefs = preferences(hwnd)?;
    let secret = |id| Zeroizing::new(control_text(GetDlgItem(hwnd, id)));
    let current = secret(CURRENT);
    let new = secret(NEW);
    let api = if save {
        if new.as_str() != secret(CONFIRM).as_str() {
            return Err("两次输入的新主密码不一致");
        }
        if stored() {
            Some(Service::new(prefs.clone(), secret(TOKEN))?)
        } else {
            Some(make_service(hwnd, true)?)
        }
    } else {
        if !secret(TOKEN).is_empty() || !new.is_empty() || !secret(CONFIRM).is_empty() {
            return Err("解锁只需当前主密码，请清空新密码和 Token");
        }
        None
    };
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("credentials".into())
        .spawn(move || {
            let result = if let Some(api) = api {
                vault::prepare(&path, api, &current, &new).map(Completed::Save)
            } else {
                vault::unlock(&path, &current, prefs).map(Completed::Unlock)
            };
            let _ = tx.send(result);
        })
        .map_err(|_| "无法启动主密码处理线程")?;
    KillTimer(hwnd, 1);
    PROBE.set(None);
    if SetTimer(hwnd, 2, 60, None) == 0 {
        return Err("无法启动凭据任务");
    }
    JOB.set(Some(rx));
    freeze(hwnd, true);
    set(hwnd, INFO, "正在处理主密码…");
    Ok(())
}
unsafe fn poll_job(hwnd: HWND) {
    let result = JOB.with_borrow(|rx| match rx.as_ref()?.try_recv() {
        Ok(res) => Some(res),
        Err(std::sync::mpsc::TryRecvError::Empty) => None,
        Err(_) => Some(Err("主密码任务已中断")),
    });
    let Some(result) = result else { return };
    KillTimer(hwnd, 2);
    JOB.set(None);
    freeze(hwnd, false);
    let result = result.and_then(|done| match done {
        Completed::Unlock(api) => Ok(api),
        Completed::Save(pending) => pending.commit(&path()?),
    });
    match result {
        Ok(api) if QUICK.get() => {
            let pending = PENDING.take();
            touch();
            SERVICE.set(Some(api));
            close(hwnd);
            editor::settings_changed(VIEW.get());
            if let Some(snapshot) = pending {
                editor::resume(snapshot);
            }
        }
        Ok(api) => apply(hwnd, api),
        Err(e) => {
            PENDING.set(None);
            set(hwnd, INFO, e);
            let exists = stored();
            for id in [CURRENT, UNLOCK, RESET] {
                EnableWindow(GetDlgItem(hwnd, id), exists as i32);
            }
            SetFocus(GetDlgItem(hwnd, if exists { CURRENT } else { NEW }));
        }
    }
}
unsafe fn reset(hwnd: HWND) {
    if MessageBoxW(
        hwnd,
        w!("确认删除程序目录的 secrets.bin 并锁定翻译？此操作无法撤销。服务商的 Token 仍然有效。"),
        w!("重置本地凭据"),
        MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
    ) == IDYES
    {
        if path().is_ok_and(|p| std::fs::remove_file(p).is_ok()) {
            lock();
        } else {
            set(hwnd, INFO, "删除失败，请检查程序目录权限");
        }
    }
}

pub(super) fn service() -> Option<Service> {
    SERVICE.with_borrow(Clone::clone)
}
fn file() -> Option<std::path::PathBuf> {
    Some(
        std::env::current_exe()
            .ok()?
            .with_file_name("translation.json"),
    )
}
pub(super) fn default_target() -> String {
    service()
        .map(|api| api.preferences().target.clone())
        .unwrap_or_else(|| read().target)
}
fn read() -> Preferences {
    file()
        .and_then(|p| std::fs::read(p).ok())
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
unsafe fn set(hwnd: HWND, id: i32, s: &str) {
    SetWindowTextW(GetDlgItem(hwnd, id), wide(s).as_ptr());
}
unsafe fn wipe(hwnd: HWND) {
    for id in [TOKEN, CURRENT, NEW, CONFIRM] {
        set(hwnd, id, "");
        SendMessageW(GetDlgItem(hwnd, id), EM_EMPTYUNDOBUFFER, 0, 0);
    }
}
unsafe fn close(hwnd: HWND) {
    QUICK.set(false);
    PENDING.set(None);
    KillTimer(hwnd, 2);
    JOB.set(None);
    freeze(hwnd, false);
    KillTimer(hwnd, 1);
    PROBE.set(None);
    wipe(hwnd);
    ShowWindow(hwnd, SW_HIDE);
}
unsafe fn preferences(hwnd: HWND) -> Outcome<Preferences> {
    let field = |id| control_text(GetDlgItem(hwnd, id)).trim().to_owned();
    let temp = field(TEMP);
    let mode = SendMessageW(GetDlgItem(hwnd, MODE), CB_GETCURSEL, 0, 0);
    let idle_minutes = field(IDLE)
        .parse::<u16>()
        .ok()
        .filter(|n| (1..=1440).contains(n))
        .ok_or("请在主密码页设置 1–1440 分钟的空闲时间")?;
    let prefs = Preferences {
        idle_minutes,
        advanced: Advanced {
            temperature: if temp.is_empty() {
                None
            } else {
                Some(temp.parse().map_err(|_| "温度请留空或填写数字，例如 0.2")?)
            },
            thinking: THINKING.get(mode as usize).ok_or("请选择思考模式")?.0,
            prompt: field(PROMPT),
        },
        endpoint: field(ADDRESS),
        model: field(MODEL),
        target: field(TARGET),
        automatic: SendMessageW(GetDlgItem(hwnd, AUTO), BM_GETCHECK, 0, 0) != 0,
    };
    Ok(prefs)
}
unsafe fn make_service(hwnd: HWND, saving: bool) -> Outcome<Service> {
    let prefs = preferences(hwnd)?;
    let key = Zeroizing::new(control_text(GetDlgItem(hwnd, TOKEN)));
    if key.is_empty()
        && let Some(previous) = service().filter(Service::has_token)
    {
        return previous.reconfigure(prefs);
    }
    if !saving && stored() && prefs.endpoint != read().endpoint {
        return Err("更换接口前请先重置已保存的凭据");
    }
    if !saving && key.is_empty() && stored() {
        return Err("请在主密码页解锁，或输入本次使用的 Token");
    }
    Service::new(prefs, key)
}
unsafe fn apply(hwnd: HWND, api: Service) {
    let written = file().is_some_and(|p| {
        serde_json::to_vec_pretty(api.preferences())
            .is_ok_and(|data| vault::replace(&p, &data).is_ok())
    });
    touch();
    SERVICE.set(Some(api));
    close(hwnd);
    editor::settings_changed(VIEW.get());
    if !written {
        warn("无法保存普通设置，本次运行仍可使用。")
    }
}

unsafe fn page(hwnd: HWND, which: i32) {
    let secure = which == SECURITY;
    for id in ADDRESS..=SEND {
        let visible = match id {
            ADDRESS..=AUTO | KEY_LABEL..=215 => which == ADDRESS,
            TEMP..=223 => which == PAGE,
            CURRENT..=HINT => secure,
            SEND => false,
            TEST | DISABLE | APPLY => !secure,
            _ => continue,
        };
        ShowWindow(
            GetDlgItem(hwnd, id),
            if visible { SW_SHOW } else { SW_HIDE },
        );
    }
    set(
        hwnd,
        PAGE,
        if which == PAGE {
            "返回接口"
        } else {
            "高级设置"
        },
    );
    set(hwnd, SECURITY, if secure { "返回接口" } else { "主密码" });
    if secure {
        let exists = stored();
        set(
            hwnd,
            DEST,
            &format!("发送地址  ·  {}", control_text(GetDlgItem(hwnd, ADDRESS))),
        );
        for id in [CURRENT, UNLOCK, RESET] {
            EnableWindow(GetDlgItem(hwnd, id), exists as i32);
        }
        set(
            hwnd,
            HINT,
            if exists {
                "解锁仅填当前密码。改密或更新 Token 需验证当前密码。\r\n主密码无法找回，忘记后须重置并重新输入 Token。"
            } else {
                "先在接口页填 Token，再输入两次新密码（至少 8 个字符）。\r\n主密码无法找回。仅本次使用请返回接口并点击应用设置。"
            },
        );
        set(
            hwnd,
            INFO,
            if exists {
                "已保存凭据。解锁后请手动确认当前翻译。"
            } else {
                "尚未保存凭据。"
            },
        );
        SetFocus(GetDlgItem(hwnd, if exists { CURRENT } else { NEW }));
    } else {
        set(hwnd, INFO, "应用设置不写入 Token。长期保存请点主密码。");
        SetFocus(GetDlgItem(hwnd, if which == PAGE { TEMP } else { ADDRESS }));
    }
}

unsafe fn action(hwnd: HWND, id: i32) {
    if matches!(id, TEST | APPLY | UNLOCK | SAVE | SEND) {
        expire();
        if !visible() {
            return;
        }
    }
    if busy() && id != CANCEL_FORM {
        return;
    }
    match id {
        PAGE | SECURITY => {
            let first = if id == PAGE { TEMP } else { CURRENT };
            page(
                hwnd,
                if IsWindowVisible(GetDlgItem(hwnd, first)) == 0 {
                    id
                } else {
                    ADDRESS
                },
            );
        }
        SAVE | UNLOCK | SEND => {
            if id == SEND {
                if !QUICK.get() {
                    return;
                }
                let Some(snapshot) = editor::snapshot() else {
                    set(hwnd, INFO, "原文不可用，请选择仅解锁。");
                    return;
                };
                PENDING.set(Some(snapshot));
            } else {
                PENDING.set(None);
            }
            let result = begin(hwnd, id == SAVE);
            for field in [CURRENT, NEW, CONFIRM] {
                set(hwnd, field, "");
                SendMessageW(GetDlgItem(hwnd, field), EM_EMPTYUNDOBUFFER, 0, 0);
            }
            if let Err(e) = result {
                PENDING.set(None);
                set(hwnd, INFO, e);
            }
        }
        RESET => reset(hwnd),
        LOG => log::toggle(),
        CANCEL_FORM => close(hwnd),
        DISABLE => lock(),
        TEST | APPLY => {
            let api = match make_service(hwnd, false) {
                Ok(v) => v,
                Err(error) => {
                    set(hwnd, INFO, error);
                    return;
                }
            };
            if id == APPLY {
                apply(hwnd, api);
                return;
            }
            if PROBE.with_borrow(Option::is_some) {
                return;
            }
            touch();
            match Request::start(api, "Hello, ScreenTrans!".into()) {
                Ok(req) => {
                    PROBE.set(Some(req));
                    set(hwnd, INFO, "正在测试连接…");
                    SetTimer(hwnd, 1, 60, None);
                }
                Err(error) => set(hwnd, INFO, error),
            }
        }
        _ => {}
    }
}

unsafe fn layout(hwnd: HWND) {
    let dpi = GetDpiForWindow(hwnd) as i32;
    let px = |n: i32| n * dpi / 96;
    let font = CreateFontW(
        -px(15),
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
    for (id, x, y, width, height) in [
        (212, 18, 16, 520, 24),
        (ADDRESS, 18, 42, 520, 28),
        (213, 18, 84, 310, 22),
        (MODEL, 18, 108, 308, 28),
        (214, 342, 84, 196, 22),
        (TARGET, 342, 108, 196, 28),
        (KEY_LABEL, 18, 151, 520, 23),
        (TOKEN, 18, 176, 520, 28),
        (AUTO, 18, 218, 520, 26),
        (215, 18, 250, 520, 47),
        (INFO, 18, 306, 210, 50),
        (SECURITY, 232, 306, 90, 34),
        (DEST, 18, 12, 520, 45),
        (234, 18, 62, 150, 25),
        (CURRENT, 168, 60, 370, 28),
        (235, 18, 100, 150, 25),
        (NEW, 168, 98, 370, 28),
        (236, 18, 138, 150, 25),
        (CONFIRM, 168, 136, 370, 28),
        (237, 18, 178, 278, 25),
        (IDLE, 300, 174, 90, 28),
        (HINT, 18, 216, 520, 76),
        (SEND, 18, 164, 148, 34),
        (UNLOCK, 18, 362, 90, 34),
        (SAVE, 116, 362, 142, 34),
        (RESET, 266, 362, 112, 34),
        (PAGE, 330, 306, 100, 34),
        (LOG, 438, 306, 100, 34),
        (220, 18, 16, 190, 24),
        (TEMP, 18, 42, 180, 28),
        (221, 214, 16, 324, 24),
        (MODE, 214, 42, 324, 280),
        (222, 18, 82, 520, 48),
        (PROMPT, 18, 132, 520, 112),
        (223, 18, 250, 520, 48),
        (TEST, 18, 362, 108, 34),
        (DISABLE, 136, 362, 120, 34),
        (CANCEL_FORM, 382, 362, 64, 34),
        (APPLY, 452, 362, 86, 34),
    ] {
        let h = GetDlgItem(hwnd, id);
        if !font.is_null() {
            SendMessageW(h, WM_SETFONT, font as usize, 1);
        }
        let (x, y, width, height) = match (QUICK.get(), id) {
            (true, INFO) => (18, 101, 520, 54),
            (true, UNLOCK) => (176, 164, 110, 34),
            (true, CANCEL_FORM) => (442, 164, 96, 34),
            _ => (x, y, width, height),
        };
        MoveWindow(h, px(x), px(y), px(width), px(height), 1);
    }
    if !font.is_null() {
        let old = FONT.replace(font);
        if !old.is_null() {
            DeleteObject(old);
        }
    }
}

unsafe fn create(hwnd: HWND) -> bool {
    for (id, label) in [
        (212, "API 地址   ·   完整 Chat Completions 地址或 /v1 基址"),
        (ADDRESS, ""),
        (213, "模型名称"),
        (MODEL, ""),
        (214, "目标语言"),
        (TARGET, ""),
        (KEY_LABEL, ""),
        (TOKEN, ""),
        (AUTO, "截图后自动将整理的原文发送到上述地址翻译"),
        (
            215,
            "仅发送文字。点击「主密码」可加密保存或解锁 Token。\r\n测试连接会发送固定短句，可能产生费用。",
        ),
        (INFO, ""),
        (SECURITY, "主密码"),
        (CURRENT, ""),
        (NEW, ""),
        (CONFIRM, ""),
        (IDLE, ""),
        (SEND, "解锁并翻译  Enter"),
        (UNLOCK, "解锁"),
        (SAVE, "加密保存并应用"),
        (RESET, "重置凭据"),
        (DEST, ""),
        (234, "当前主密码"),
        (235, "新主密码"),
        (236, "确认新主密码"),
        (237, "未使用翻译时自动锁定（分钟）"),
        (HINT, ""),
        (PAGE, "高级设置"),
        (LOG, "API 日志"),
        (220, "温度  ·  留空或 0–2"),
        (TEMP, ""),
        (221, "思考模式  ·  按接口和模型选择"),
        (MODE, ""),
        (
            222,
            "翻译提示词（系统消息） ·  留空恢复内置提示词\r\n{source} 源语言，{target} 目标语言。原文单独发送。",
        ),
        (PROMPT, ""),
        (
            223,
            "思考模式可能增加费用或不支持温度。建议先留空温度。\r\n提示词将明文保存，请勿填写密钥。",
        ),
        (TEST, "测试连接"),
        (DISABLE, "停用并锁定"),
        (CANCEL_FORM, "取消"),
        (APPLY, "应用设置"),
    ] {
        let edit = (ADDRESS..=TARGET).contains(&id) || matches!(id, TEMP | PROMPT | CURRENT..=IDLE);
        let (class, style) = if id == MODE {
            (
                w!("COMBOBOX"),
                WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST as u32,
            )
        } else if id == PROMPT {
            (
                w!("EDIT"),
                WS_TABSTOP | WS_VSCROLL | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            )
        } else if edit {
            (
                w!("EDIT"),
                WS_TABSTOP
                    | ES_AUTOHSCROLL as u32
                    | if matches!(id, TOKEN | CURRENT..=CONFIRM) {
                        ES_PASSWORD as u32
                    } else {
                        0
                    },
            )
        } else if (AUTO..=DISABLE).contains(&id)
            || matches!(id, PAGE | LOG | SECURITY | SEND | UNLOCK..=RESET)
        {
            (
                w!("BUTTON"),
                WS_TABSTOP
                    | if id == AUTO {
                        BS_AUTOCHECKBOX as u32
                    } else {
                        0
                    },
            )
        } else {
            (w!("STATIC"), if id == DEST { SS_NOPREFIX } else { 0 })
        };
        let control = CreateWindowExW(
            if edit { WS_EX_CLIENTEDGE } else { 0 },
            class,
            wide(label).as_ptr(),
            WS_CHILD | WS_VISIBLE | style,
            0,
            0,
            1,
            1,
            hwnd,
            id as HMENU,
            GetModuleHandleW(null()),
            null(),
        );
        if control.is_null() {
            return false;
        }
        if id == MODE {
            for (_, name) in THINKING {
                SendMessageW(control, CB_ADDSTRING, 0, wide(name).as_ptr() as isize);
            }
        }
        if edit {
            SendMessageW(
                control,
                EM_SETLIMITTEXT,
                match id {
                    TARGET => 48,
                    MODEL => 256,
                    _ => 4096,
                },
                0,
            );
        }
    }
    layout(hwnd);
    true
}

unsafe extern "system" fn procedure(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match msg {
        WM_CREATE => {
            if !create(hwnd) {
                return -1;
            }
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
            layout(hwnd);
        }
        WM_COMMAND if w >> 16 == BN_CLICKED as usize => action(hwnd, (w & 0xffff) as i32),
        WM_TIMER if w == 2 => poll_job(hwnd),
        WM_TIMER => {
            let result = PROBE.with_borrow(|r| r.as_ref()?.poll());
            if let Some(result) = result {
                PROBE.set(None);
                KillTimer(hwnd, 1);
                set(
                    hwnd,
                    INFO,
                    match result {
                        Ok(_) => "连接成功，已收到模型回复。请点击应用设置。",
                        Err(e) => e,
                    },
                );
            }
        }
        WM_CLOSE => close(hwnd),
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

pub(super) unsafe fn key(msg: &MSG) -> bool {
    let hwnd = WINDOW.get();
    if hwnd.is_null() || (msg.hwnd != hwnd && IsChild(hwnd, msg.hwnd) == 0) {
        return false;
    }
    if QUICK.get()
        && msg.hwnd == GetDlgItem(hwnd, CURRENT)
        && msg.message == WM_KEYDOWN
        && msg.wParam == VK_RETURN as usize
    {
        if msg.lParam & (1 << 30) == 0 {
            action(hwnd, SEND);
        }
        return true;
    }
    if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
        close(hwnd);
        return true;
    }
    if msg.message == WM_KEYDOWN
        && msg.wParam == b'A' as usize
        && GetKeyState(VK_CONTROL as i32) < 0
    {
        SendMessageW(msg.hwnd, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, -1);
        return true;
    }
    IsDialogMessageW(hwnd, msg) != 0
}

pub(super) unsafe fn open() {
    show(false);
}
unsafe fn show(quick: bool) {
    let mut hwnd = WINDOW.get();
    if hwnd.is_null() {
        let instance = GetModuleHandleW(null());
        let class = w!("ScreenTrans.Settings");
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(procedure),
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let dpi = GetDpiForSystem();
        let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: 556 * dpi as i32 / 96,
            bottom: 414 * dpi as i32 / 96,
        };
        AdjustWindowRectExForDpi(&mut rect, style, 0, 0, dpi);
        hwnd = CreateWindowExW(
            0,
            class,
            w!("ScreenTrans  ·  翻译设置"),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            warn("无法打开翻译设置");
            return;
        }
        WINDOW.set(hwnd);
    }
    if IsWindowVisible(hwnd) == 0 {
        let active = service();
        let prefs = active
            .as_ref()
            .map(|s| s.preferences().clone())
            .unwrap_or_else(read);
        QUICK.set(quick);
        SetWindowTextW(
            hwnd,
            wide(if quick {
                "ScreenTrans  ·  请输入主密码解锁翻译"
            } else {
                "ScreenTrans  ·  翻译设置"
            })
            .as_ptr(),
        );
        set(hwnd, UNLOCK, if quick { "仅解锁" } else { "解锁" });
        for id in [PAGE, LOG, SECURITY] {
            ShowWindow(GetDlgItem(hwnd, id), if quick { SW_HIDE } else { SW_SHOW });
        }
        page(hwnd, ADDRESS);
        set(hwnd, IDLE, &prefs.idle_minutes.to_string());
        set(
            hwnd,
            TEMP,
            &prefs
                .advanced
                .temperature
                .map(|v| v.to_string())
                .unwrap_or_default(),
        );
        set(hwnd, PROMPT, &prefs.advanced.prompt);
        let index = THINKING
            .iter()
            .position(|p| p.0 == prefs.advanced.thinking)
            .unwrap_or_default();
        SendMessageW(GetDlgItem(hwnd, MODE), CB_SETCURSEL, index, 0);
        set(hwnd, ADDRESS, &prefs.endpoint);
        set(hwnd, MODEL, &prefs.model);
        set(hwnd, TARGET, &prefs.target);
        set(
            hwnd,
            KEY_LABEL,
            if active.as_ref().is_some_and(Service::has_token) {
                "API Token  ·  留空沿用当前密钥，仅限相同地址"
            } else {
                "API Token  ·  仅输入密钥，不含 Bearer 前缀"
            },
        );
        wipe(hwnd);
        SendMessageW(
            GetDlgItem(hwnd, AUTO),
            BM_SETCHECK,
            prefs.automatic as usize,
            0,
        );
        set(
            hwnd,
            INFO,
            if locked() {
                "已锁定，点击主密码解锁。"
            } else {
                "应用设置仅本次使用 Token。"
            },
        );
        if quick {
            for id in ADDRESS..=SEND {
                let show = matches!(
                    id,
                    DEST | 234 | CURRENT | INFO | SEND | UNLOCK | CANCEL_FORM
                );
                ShowWindow(GetDlgItem(hwnd, id), if show { SW_SHOW } else { SW_HIDE });
            }
            set(hwnd, DEST, &format!("发送地址  ·  {}", prefs.endpoint));
            set(
                hwnd,
                INFO,
                "按回车解锁并翻译当前原文。暂不发送请点「仅解锁」。\r\n取消后仍可离线识别和编辑。",
            );
        }
        let dpi = GetDpiForWindow(hwnd);
        let mut r = RECT {
            right: 556 * dpi as i32 / 96,
            bottom: if quick { 216 } else { 414 } * dpi as i32 / 96,
            ..Default::default()
        };
        AdjustWindowRectExForDpi(&mut r, WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, 0, 0, dpi);
        SetWindowPos(
            hwnd,
            null_mut(),
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        layout(hwnd);
        ShowWindow(hwnd, SW_SHOW);
    }
    if !SESSION_MONITOR.get() {
        set(hwnd, INFO, "锁屏监听未就绪，请用托盘立即锁定。");
    }
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE);
    SetForegroundWindow(hwnd);
    if QUICK.get() {
        SetFocus(GetDlgItem(hwnd, CURRENT));
    } else if IsWindowVisible(GetDlgItem(hwnd, ADDRESS)) != 0 {
        SetFocus(GetDlgItem(hwnd, ADDRESS));
    }
}

pub(super) unsafe fn visible() -> bool {
    let hwnd = WINDOW.get();
    !hwnd.is_null() && IsWindowVisible(hwnd) != 0
}
