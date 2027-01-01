//! The preferences file is never itself authorization to transmit OCR text.
use super::*;
use screentrans_ocr::translation::{
    Advanced, Outcome, Preferences, Request, Service, THINKING, vault,
};
use windows_sys::Win32::UI::Controls::{EM_EMPTYUNDOBUFFER, EM_SETLIMITTEXT};
use zeroize::Zeroizing;

const GENERAL: i32 = 240;
const API: i32 = 241;
const SHORTCUT: i32 = 242;
const LABEL_KEY: i32 = 243;
const STORAGE: i32 = 244;
const STORE_LABEL: i32 = 245;
const HEADING: i32 = 246;
const WELCOME: i32 = 247;
const TRY: i32 = 248;
const SETUP: i32 = 249;
const INTRO: i32 = 250;
const CHANGE: i32 = 251;
const UPDATE: i32 = 252;
const DEFAULTS: i32 = 253;
const INSERT_SRC: i32 = 254;
const INSERT_DST: i32 = 255;
const BACK: i32 = 256;
const DESCRIPTION: i32 = 257;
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
    static TITLE_FONT:Cell<HFONT>=const{Cell::new(null_mut())};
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
    static SECTION:Cell<i32>=const{Cell::new(ADDRESS)};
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
    show(true, false);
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
        SEND, GENERAL, API, SHORTCUT, STORAGE, CHANGE, UPDATE, BACK, TOKEN, ADDRESS, MODEL, TARGET,
        AUTO, TEMP, MODE, PROMPT, DEFAULTS, INSERT_SRC, INSERT_DST,
    ] {
        EnableWindow(GetDlgItem(hwnd, id), (!on) as i32);
    }
}
unsafe fn begin(hwnd: HWND, save: bool) -> Outcome<()> {
    let path = path()?;
    let prefs = preferences(hwnd)?;
    let secret = |id| Zeroizing::new(control_text(GetDlgItem(hwnd, id)));
    let current = secret(CURRENT);
    let new = if SECTION.get() == UPDATE {
        if secret(TOKEN).is_empty() {
            return Err("请填写新 API Token");
        }
        current.clone()
    } else {
        secret(NEW)
    };
    let api = if save {
        if SECTION.get() != UPDATE && new.as_str() != secret(CONFIRM).as_str() {
            return Err("两次输入的新主密码不一致");
        }
        if stored() {
            let token = if SECTION.get() == CHANGE {
                Zeroizing::new(String::new())
            } else {
                secret(TOKEN)
            };
            Some(Service::new(prefs.clone(), token)?)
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
    if welcoming()
        && let Some(p) = config()
    {
        let _ = std::fs::write(p, [KEY.get()]);
    }
    SECTION.set(ADDRESS);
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
        .ok_or("请在安全与凭据页设置 1–1440 分钟的空闲时间")?;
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
        return Err("请在安全与凭据页解锁，或输入本次使用的 Token");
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
    let last = SECTION.replace(which);
    let exists = stored();
    if last == UPDATE && which != UPDATE {
        set(hwnd, TOKEN, "");
        SendMessageW(GetDlgItem(hwnd, TOKEN), EM_EMPTYUNDOBUFFER, 0, 0);
    }
    if last != which {
        for id in [CURRENT, NEW, CONFIRM] {
            set(hwnd, id, "");
            SendMessageW(GetDlgItem(hwnd, id), EM_EMPTYUNDOBUFFER, 0, 0);
        }
    }
    let secure = matches!(which, SECURITY | CHANGE | UPDATE);
    let compact = QUICK.get() || which == WELCOME;
    let title = match which {
        GENERAL => "常规设置",
        PAGE => "模型与提示词",
        SECURITY => "安全与凭据",
        CHANGE if exists => "修改主密码",
        CHANGE => "设置主密码",
        UPDATE => "更新 API Token",
        WELCOME => "随时框选，提取屏幕文字",
        _ => "翻译服务",
    };
    set(hwnd, HEADING, title);
    set(hwnd, INFO, "");
    set(
        hwnd,
        DEST,
        &format!("发送地址  ·  {}", control_text(GetDlgItem(hwnd, ADDRESS))),
    );
    set(
        hwnd,
        HINT,
        match which {
            SECURITY if exists => "凭据已加密保存。重置只删除本地密文，服务商的密钥仍然有效。",
            SECURITY => "尚未保存凭据。先在翻译服务中填写接口和 Token，再设置主密码。",
            CHANGE => "至少 8 个字符。主密码无法找回，忘记后需重置凭据并重新填写密钥。",
            UPDATE => "使用当前主密码重新加密。要更换接口，请先重置凭据。",
            _ => "",
        },
    );
    set(
        hwnd,
        SAVE,
        if which == UPDATE {
            "更新并保存"
        } else {
            "加密保存并应用"
        },
    );
    set(
        hwnd,
        CHANGE,
        if exists {
            "修改主密码…"
        } else {
            "设置主密码…"
        },
    );
    set(
        hwnd,
        DISABLE,
        if secure {
            "立即锁定"
        } else {
            "停用并锁定"
        },
    );
    set(
        hwnd,
        APPLY,
        if encrypted(hwnd) {
            "下一步…"
        } else {
            "应用设置"
        },
    );
    for id in ADDRESS..=DESCRIPTION {
        let h = GetDlgItem(hwnd, id);
        if h.is_null() {
            continue;
        }
        let visible = if which == WELCOME {
            matches!(id, HEADING | INTRO | TRY | SETUP)
        } else if QUICK.get() {
            matches!(
                id,
                DEST | 234 | CURRENT | INFO | SEND | UNLOCK | CANCEL_FORM
            )
        } else {
            match id {
                GENERAL | API | PAGE | SECURITY | LOG | HEADING | CANCEL_FORM | INFO => true,
                SHORTCUT | LABEL_KEY | TARGET | 214 | AUTO | DESCRIPTION => which == GENERAL,
                ADDRESS | MODEL | 212 | 213 | STORE_LABEL | STORAGE | 215 => which == ADDRESS,
                KEY_LABEL | TOKEN => matches!(which, ADDRESS | UPDATE),
                TEMP..=223 | DEFAULTS | INSERT_SRC | INSERT_DST => which == PAGE,
                TEST => matches!(which, ADDRESS | PAGE),
                DISABLE => matches!(which, ADDRESS | SECURITY),
                APPLY => matches!(which, GENERAL | PAGE | ADDRESS | SECURITY),
                CURRENT | 234 => secure && exists,
                NEW | CONFIRM | 235 | 236 => which == CHANGE,
                DEST | HINT => secure,
                IDLE | 237 | CHANGE => which == SECURITY,
                RESET | UNLOCK | UPDATE => which == SECURITY && exists,
                SAVE | BACK => matches!(which, CHANGE | UPDATE),
                _ => false,
            }
        };
        ShowWindow(h, if visible { SW_SHOW } else { SW_HIDE });
    }
    if !compact {
        for id in [GENERAL, API, PAGE, SECURITY] {
            InvalidateRect(GetDlgItem(hwnd, id), null(), 1);
        }
        if which == UPDATE {
            set(hwnd, KEY_LABEL, "新 API Token");
        } else if which == ADDRESS {
            set(
                hwnd,
                KEY_LABEL,
                if service().is_some_and(|s| s.has_token()) {
                    "API Token  ·  留空沿用当前密钥，仅限相同地址"
                } else {
                    "API Token  ·  只填密钥，不含 Bearer 前缀"
                },
            );
        }
        if which == SECURITY && exists {
            set(
                hwnd,
                INFO,
                if locked() {
                    "已锁定，请输入当前主密码解锁。"
                } else {
                    "已解锁"
                },
            );
        }
        layout(hwnd);
        let focus = match which {
            GENERAL => SHORTCUT,
            PAGE => TEMP,
            SECURITY if !exists => IDLE,
            CHANGE if !exists => NEW,
            SECURITY | CHANGE | UPDATE => CURRENT,
            _ => ADDRESS,
        };
        SetFocus(GetDlgItem(hwnd, focus));
    }
    InvalidateRect(hwnd, null(), 1);
}
unsafe fn encrypted(hwnd: HWND) -> bool {
    SendMessageW(GetDlgItem(hwnd, STORAGE), CB_GETCURSEL, 0, 0) == 1
}
unsafe fn save_shortcut(hwnd: HWND) -> bool {
    let index = SendMessageW(GetDlgItem(hwnd, SHORTCUT), CB_GETCURSEL, 0, 0);
    let Some(&key) = b"QSW".get(index as usize) else {
        return true;
    };
    if key == KEY.get() {
        return true;
    }
    if !register(HOST.get(), key) {
        set(hwnd, INFO, "快捷键已被占用，请选择其他组合。");
        return false;
    }
    if config().is_none_or(|p| std::fs::write(p, [key]).is_err()) {
        warn("程序目录不可写，快捷键仅在本次运行中生效。");
    }
    true
}
pub(super) fn welcoming() -> bool {
    SECTION.get() == WELCOME
}
pub(super) unsafe fn welcome() {
    show(false, true);
}
unsafe fn resize(hwnd: HWND, width: i32, height: i32) {
    let dpi = GetDpiForWindow(hwnd);
    let mut r = RECT {
        right: width * dpi as i32 / 96,
        bottom: height * dpi as i32 / 96,
        ..Default::default()
    };
    AdjustWindowRectExForDpi(&mut r, WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN, 0, 0, dpi);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    let mut monitor = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let anchor = if IsWindowVisible(VIEW.get()) != 0 {
        VIEW.get()
    } else {
        hwnd
    };
    GetMonitorInfoW(
        MonitorFromWindow(anchor, MONITOR_DEFAULTTONEAREST),
        &mut monitor,
    );
    let a = monitor.rcWork;
    SetWindowPos(
        hwnd,
        null_mut(),
        a.left + (a.right - a.left - w).max(0) / 2,
        a.top + (a.bottom - a.top - h).max(0) / 2,
        w,
        h,
        SWP_NOZORDER | SWP_NOACTIVATE,
    );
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
        TRY => {
            close(hwnd);
            DwmFlush();
            PostMessageW(HOST.get(), START, 0, 0);
        }
        SETUP => {
            close(hwnd);
            open();
        }
        GENERAL | PAGE | SECURITY | CHANGE | UPDATE => page(hwnd, id),
        API => page(hwnd, ADDRESS),
        BACK => page(hwnd, SECURITY),
        DEFAULTS => {
            set(hwnd, TEMP, "");
            set(hwnd, PROMPT, "");
            SendMessageW(GetDlgItem(hwnd, MODE), CB_SETCURSEL, 0, 0);
        }
        INSERT_SRC | INSERT_DST => {
            let edit = GetDlgItem(hwnd, PROMPT);
            SetFocus(edit);
            SendMessageW(
                edit,
                windows_sys::Win32::UI::Controls::EM_REPLACESEL,
                1,
                wide(if id == INSERT_SRC {
                    "{source}"
                } else {
                    "{target}"
                })
                .as_ptr() as isize,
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
            if id != SEND && !QUICK.get() && !save_shortcut(hwnd) {
                return;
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
            if id == APPLY {
                if encrypted(hwnd) {
                    page(hwnd, if stored() { UPDATE } else { CHANGE });
                    return;
                }
                if matches!(SECTION.get(), GENERAL | SECURITY)
                    && service().is_none()
                    && GetWindowTextLengthW(GetDlgItem(hwnd, TOKEN)) == 0
                    && control_text(GetDlgItem(hwnd, ADDRESS)) == read().endpoint
                    && control_text(GetDlgItem(hwnd, MODEL)) == read().model
                {
                    let old = read();
                    let current = match preferences(hwnd) {
                        Ok(p) => p,
                        Err(e) => {
                            set(hwnd, INFO, e);
                            return;
                        }
                    };
                    if old.advanced != current.advanced {
                        set(hwnd, INFO, "请在翻译服务页验证模型设置后应用。");
                        return;
                    }
                    let prefs = current;
                    if prefs.target.is_empty() {
                        set(hwnd, INFO, "请填写默认目标语言");
                        return;
                    }
                    if !save_shortcut(hwnd) {
                        return;
                    }
                    if file().is_none_or(|p| {
                        serde_json::to_vec_pretty(&prefs)
                            .map_or(true, |b| vault::replace(&p, &b).is_err())
                    }) {
                        set(hwnd, INFO, "无法保存，请检查程序目录权限");
                        return;
                    }
                    close(hwnd);
                    editor::settings_changed(VIEW.get());
                    return;
                }
            }
            let api = match make_service(hwnd, false) {
                Ok(v) => v,
                Err(error) => {
                    set(hwnd, INFO, error);
                    return;
                }
            };
            if id == APPLY {
                if !save_shortcut(hwnd) {
                    return;
                }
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
    let font = ui::font(hwnd, 14);
    let heading = ui::font(hwnd, 19);
    let section = SECTION.get();
    let quick = QUICK.get();
    let first = section == WELCOME;
    for (id, x, y, width, height) in [
        (GENERAL, 10, 19, 136, 38),
        (API, 10, 63, 136, 38),
        (PAGE, 10, 107, 136, 38),
        (SECURITY, 10, 151, 136, 38),
        (LOG, 10, 213, 136, 38),
        (HEADING, 181, 21, 478, 26),
        (LABEL_KEY, 181, 75, 190, 24),
        (SHORTCUT, 419, 72, 236, 175),
        (214, 181, 138, 200, 24),
        (TARGET, 419, 134, 236, 285),
        (AUTO, 181, 204, 470, 28),
        (DESCRIPTION, 181, 250, 470, 86),
        (212, 181, 61, 480, 22),
        (ADDRESS, 181, 85, 474, 30),
        (213, 181, 128, 474, 22),
        (MODEL, 181, 152, 474, 30),
        (KEY_LABEL, 181, 195, 474, 22),
        (TOKEN, 181, 219, 474, 30),
        (STORE_LABEL, 181, 270, 133, 24),
        (STORAGE, 314, 266, 341, 150),
        (215, 181, 313, 475, 32),
        (INFO, 16, 397, 430, 50),
        (DEST, 181, 56, 474, 48),
        (234, 181, 115, 130, 23),
        (CURRENT, 313, 112, 342, 30),
        (235, 181, 163, 130, 23),
        (NEW, 313, 160, 342, 30),
        (236, 181, 211, 130, 23),
        (CONFIRM, 313, 208, 342, 30),
        (237, 181, 166, 255, 25),
        (IDLE, 450, 161, 92, 30),
        (HINT, 181, 265, 474, 59),
        (SEND, 285, 177, 155, 35),
        (UNLOCK, 181, 210, 106, 34),
        (CHANGE, 300, 210, 128, 34),
        (UPDATE, 441, 210, 150, 34),
        (RESET, 181, 330, 130, 34),
        (BACK, 451, 402, 68, 34),
        (SAVE, 528, 402, 135, 34),
        (220, 181, 62, 160, 24),
        (TEMP, 181, 89, 152, 30),
        (221, 346, 62, 312, 24),
        (MODE, 346, 89, 310, 300),
        (222, 181, 136, 475, 45),
        (PROMPT, 181, 184, 475, 99),
        (INSERT_SRC, 181, 291, 90, 32),
        (INSERT_DST, 282, 291, 90, 32),
        (DEFAULTS, 539, 291, 117, 32),
        (223, 181, 335, 475, 45),
        (TEST, 181, 350, 105, 32),
        (DISABLE, 536, 350, 118, 32),
        (CANCEL_FORM, 451, 402, 68, 34),
        (APPLY, 528, 402, 135, 34),
        (INTRO, 25, 61, 420, 121),
        (TRY, 324, 192, 121, 35),
        (SETUP, 24, 192, 155, 35),
    ] {
        let h = GetDlgItem(hwnd, id);
        if !font.is_null() {
            SendMessageW(
                h,
                WM_SETFONT,
                if id == HEADING && !heading.is_null() {
                    heading
                } else {
                    font
                } as usize,
                1,
            );
        }
        let (x, y, width, height) = match id {
            HEADING if first => (25, 19, 423, 34),
            DEST if quick => (20, 15, 420, 50),
            234 if quick => (20, 78, 100, 24),
            CURRENT if quick => (118, 74, 322, 32),
            INFO if quick => (20, 117, 420, 53),
            UNLOCK if quick => (164, 177, 110, 35),
            CANCEL_FORM if quick => (62, 177, 90, 35),
            CANCEL_FORM if matches!(section, CHANGE | UPDATE) => (366, 402, 72, 34),
            INFO if matches!(section, CHANGE | UPDATE) => (16, 397, 340, 50),
            TEST if section == PAGE => (408, 291, 117, 32),
            DISABLE if section == SECURITY => (524, 330, 130, 34),
            KEY_LABEL if section == UPDATE => (181, 168, 474, 22),
            TOKEN if section == UPDATE => (181, 194, 474, 30),
            _ => (x, y, width, height),
        };
        MoveWindow(h, px(x), px(y), px(width), px(height), 1);
    }
    ui::replace_font(&TITLE_FONT, heading);
    if !font.is_null() {
        let old = FONT.replace(font);
        if !old.is_null() {
            DeleteObject(old);
        }
    }
}

unsafe fn create(hwnd: HWND) -> bool {
    for (id, label) in [
        (GENERAL, "常规设置"),
        (API, "翻译服务"),
        (SHORTCUT, ""),
        (LABEL_KEY, "框选快捷键"),
        (STORE_LABEL, "Token 保存方式"),
        (STORAGE, ""),
        (HEADING, ""),
        (TRY, "试试截图"),
        (SETUP, "配置翻译服务…"),
        (
            INTRO,
            "ScreenTrans 已在系统托盘运行。\r\n\r\n按 Ctrl + Alt + Q 拖动框选，松开鼠标即可识别。\r\n文字识别在本机完成，启用翻译后只发送文字。\r\n右键托盘图标可以更改设置或退出。",
        ),
        (CHANGE, "修改主密码…"),
        (UPDATE, "更新密钥…"),
        (DEFAULTS, "恢复默认"),
        (INSERT_SRC, "＋源语言"),
        (INSERT_DST, "＋目标语言"),
        (BACK, "返回"),
        (
            DESCRIPTION,
            "关闭自动翻译后，可先校对原文，再按 Ctrl + Enter 发送。\r\n\r\n识别置信度低或仅有网址时会暂停自动发送。",
        ),
        (212, "API 地址   ·   完整 Chat Completions 地址或 /v1 基址"),
        (ADDRESS, ""),
        (213, "模型名称"),
        (MODEL, ""),
        (214, "目标语言"),
        (TARGET, ""),
        (KEY_LABEL, ""),
        (TOKEN, ""),
        (AUTO, "截图后自动将整理好的原文发送到已配置的服务"),
        (215, "仅发送文字。测试连接会发送固定短句，可能产生费用。"),
        (INFO, ""),
        (SECURITY, "安全与凭据"),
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
        (237, "自动锁定（1–1440 分钟）"),
        (HINT, ""),
        (PAGE, "模型与提示词"),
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
        let (class, style) = if id == TARGET {
            (
                w!("COMBOBOX"),
                WS_TABSTOP | WS_VSCROLL | (CBS_DROPDOWN | CBS_AUTOHSCROLL) as u32,
            )
        } else if matches!(id, MODE | SHORTCUT | STORAGE) {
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
            || matches!(id, PAGE | LOG | SECURITY | SEND | UNLOCK..=RESET | GENERAL | API | TRY | SETUP | CHANGE..=BACK)
        {
            (
                w!("BUTTON"),
                WS_TABSTOP
                    | if id == AUTO {
                        BS_AUTOCHECKBOX as u32
                    } else {
                        BS_OWNERDRAW as u32
                    },
            )
        } else {
            (w!("STATIC"), if id == DEST { SS_NOPREFIX } else { 0 })
        };
        let control = CreateWindowExW(
            if edit && id != TARGET {
                WS_EX_CLIENTEDGE
            } else {
                0
            },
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
        if id == TARGET {
            for label in screentrans_ocr::language::TARGETS {
                SendMessageW(control, CB_ADDSTRING, 0, wide(label).as_ptr() as isize);
            }
            SendMessageW(control, CB_LIMITTEXT, 48, 0);
        }
        if matches!(id, SHORTCUT | STORAGE) {
            let items: &[&str] = if id == SHORTCUT {
                &["Ctrl + Alt + Q", "Ctrl + Alt + S", "Ctrl + Alt + W"]
            } else {
                &["仅本次运行（不写入密钥）", "使用主密码加密保存"]
            };
            for item in items {
                SendMessageW(control, CB_ADDSTRING, 0, wide(item).as_ptr() as isize);
            }
        }
        if id == MODE {
            for (_, name) in THINKING {
                SendMessageW(control, CB_ADDSTRING, 0, wide(name).as_ptr() as isize);
            }
        }
        if edit && id != TARGET {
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
        WM_COMMAND if w >> 16 == CBN_SELCHANGE as usize && (w & 0xffff) == STORAGE as usize => {
            set(
                hwnd,
                APPLY,
                if encrypted(hwnd) {
                    "下一步…"
                } else {
                    "应用设置"
                },
            );
            set(
                hwnd,
                INFO,
                if encrypted(hwnd) {
                    "下一步将验证或设置主密码。"
                } else {
                    "仅在本次运行使用输入的密钥。"
                },
            );
        }
        WM_ERASEBKGND => {
            let mut r = RECT::default();
            GetClientRect(hwnd, &mut r);
            ui::fill(w as HDC, r, ui::PAPER);
            if !QUICK.get() && !welcoming() {
                let dpi = GetDpiForWindow(hwnd) as i32;
                ui::fill(
                    w as HDC,
                    RECT {
                        right: 156 * dpi / 96,
                        ..r
                    },
                    ui::RAIL,
                );
                r.top = 390 * dpi / 96;
                ui::fill(w as HDC, r, ui::BASE);
            }
            return 1;
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let id = GetDlgCtrlID(l as HWND);
            return ui::color(
                w,
                if id == INFO && !QUICK.get() {
                    ui::BASE
                } else {
                    ui::PAPER
                },
                if id == HEADING { ui::TEAL } else { ui::INK },
            );
        }
        WM_DRAWITEM => {
            let id = w as i32;
            let nav = matches!(id, GENERAL | PAGE | SECURITY | API | LOG);
            let active = match SECTION.get() {
                ADDRESS => API,
                CHANGE | UPDATE => SECURITY,
                s => s,
            };
            return ui::button(
                l,
                matches!(id, SEND | SAVE | APPLY | TRY),
                nav && active == id,
                if nav { ui::RAIL } else { ui::BASE },
            );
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
            let heading = TITLE_FONT.take();
            if !heading.is_null() {
                DeleteObject(heading);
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

pub(super) unsafe fn key(msg: &MSG) -> bool {
    let hwnd = WINDOW.get();
    if hwnd.is_null() || (msg.hwnd != hwnd && IsChild(hwnd, msg.hwnd) == 0) {
        return false;
    }
    if msg.message == WM_KEYDOWN
        && msg.wParam == VK_RETURN as usize
        && msg.hwnd == GetDlgItem(hwnd, CURRENT)
        && SECTION.get() == SECURITY
    {
        if msg.lParam & (1 << 30) == 0 {
            action(hwnd, UNLOCK);
        }
        return true;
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
    dismiss_welcome();
    show(false, false);
}
unsafe fn show(quick: bool, welcome: bool) {
    let mut hwnd = WINDOW.get();
    if hwnd.is_null() {
        let instance = GetModuleHandleW(null());
        let class = w!("ScreenTrans.Settings");
        let wc = WNDCLASSW {
            hInstance: instance,
            lpszClassName: class,
            lpfnWndProc: Some(procedure),
            hIcon: ICON.get(),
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
            right: 680 * dpi as i32 / 96,
            bottom: 452 * dpi as i32 / 96,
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
        SendMessageW(GetDlgItem(hwnd, STORAGE), CB_SETCURSEL, 0, 0);
        SendMessageW(
            GetDlgItem(hwnd, SHORTCUT),
            CB_SETCURSEL,
            b"QSW".iter().position(|k| *k == KEY.get()).unwrap_or(0),
            0,
        );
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
                "已锁定，请前往「安全与凭据」解锁。"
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
        if welcome {
            page(hwnd, WELCOME);
            SetWindowTextW(hwnd, w!("欢迎使用 ScreenTrans"));
            resize(hwnd, 470, 246);
        } else if quick {
            resize(hwnd, 460, 231);
        } else {
            resize(hwnd, 680, 452);
        }
        layout(hwnd);
        ShowWindow(hwnd, SW_SHOW);
    }
    if !SESSION_MONITOR.get() {
        set(hwnd, INFO, "锁屏监听未就绪，请用托盘立即锁定。");
    }
    SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOSIZE | SWP_NOMOVE);
    SetForegroundWindow(hwnd);
    if welcome {
        SetFocus(GetDlgItem(hwnd, TRY));
    } else if QUICK.get() {
        SetFocus(GetDlgItem(hwnd, CURRENT));
    } else if IsWindowVisible(GetDlgItem(hwnd, ADDRESS)) != 0 {
        SetFocus(GetDlgItem(hwnd, ADDRESS));
    }
}

pub(super) unsafe fn visible() -> bool {
    let hwnd = WINDOW.get();
    !hwnd.is_null() && IsWindowVisible(hwnd) != 0
}

pub(super) fn first_run() -> bool {
    !stored() && file().is_some_and(|p| !p.exists())
}
pub(super) unsafe fn dismiss_welcome() {
    if welcoming() {
        close(WINDOW.get());
    }
}
