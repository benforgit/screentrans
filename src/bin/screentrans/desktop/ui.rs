//! Shared Win32 drawing. Child controls retain their native focus, input and
//! accessibility behavior. All colors below are COLORREF (BGR).
use super::*;
use windows_sys::Win32::UI::Controls::{
    DRAWITEMSTRUCT, ODS_DISABLED, ODS_FOCUS, ODS_NOFOCUSRECT, ODS_SELECTED,
};

pub const PAPER: u32 = 0xffffff;
pub const BASE: u32 = 0xf9f7f5;
pub const RAIL: u32 = 0xf6f2ee;
pub const INK: u32 = 0x382719;
pub const TEAL: u32 = 0x696c00;
pub const SOFT: u32 = 0xf0f5df;
pub const RULE: u32 = 0xe3dcd5;

pub unsafe fn fill(dc: HDC, r: RECT, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, &r, GetStockObject(DC_BRUSH));
}
pub unsafe fn color(w: WPARAM, bg: u32, fg: u32) -> LRESULT {
    let dc = w as HDC;
    SetBkColor(dc, bg);
    SetTextColor(dc, fg);
    SetDCBrushColor(dc, bg);
    GetStockObject(DC_BRUSH) as LRESULT
}
pub unsafe fn card(dc: HDC, r: RECT, radius: i32, bg: u32, border: u32) {
    let oldpen = SelectObject(dc, GetStockObject(DC_PEN));
    let oldbrush = SelectObject(dc, GetStockObject(DC_BRUSH));
    SetDCPenColor(dc, border);
    SetDCBrushColor(dc, bg);
    RoundRect(dc, r.left, r.top, r.right, r.bottom, radius, radius);
    SelectObject(dc, oldbrush);
    SelectObject(dc, oldpen);
}
pub unsafe fn button(l: LPARAM, primary: bool, selected: bool, bg: u32) -> LRESULT {
    let d = &*(l as *const DRAWITEMSTRUCT);
    let dc = d.hDC;
    let mut r = d.rcItem;
    let saved = SaveDC(dc);
    let off = d.itemState & ODS_DISABLED != 0;
    let down = d.itemState & ODS_SELECTED != 0;
    let (face, ink) = if off {
        (bg, 0x958879)
    } else if primary {
        (if down { 0x484b00 } else { TEAL }, PAPER)
    } else if selected || down {
        (SOFT, TEAL)
    } else {
        (bg, INK)
    };
    fill(dc, r, bg);
    let dpi = GetDpiForWindow(d.hwndItem) as i32;
    card(
        dc,
        r,
        9 * dpi / 96,
        face,
        if primary || selected || bg == PAPER {
            face
        } else {
            RULE
        },
    );
    SetBkMode(dc, TRANSPARENT as i32);
    SetTextColor(dc, ink);
    let font = SendMessageW(d.hwndItem, WM_GETFONT, 0, 0) as HFONT;
    if !font.is_null() {
        SelectObject(dc, font);
    }
    let mut text = wide(&control_text(d.hwndItem));
    DrawTextW(
        dc,
        text.as_mut_ptr(),
        -1,
        &mut r,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
    );
    if d.itemState & (ODS_FOCUS | ODS_NOFOCUSRECT) == ODS_FOCUS {
        InflateRect(&mut r, -3, -3);
        DrawFocusRect(dc, &r);
    }
    RestoreDC(dc, saved);
    1
}
pub unsafe fn font(hwnd: HWND, height: i32) -> HFONT {
    CreateFontW(
        -height * GetDpiForWindow(hwnd) as i32 / 96,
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
    )
}
pub unsafe fn replace_font(slot: &'static std::thread::LocalKey<Cell<HFONT>>, f: HFONT) {
    if !f.is_null() {
        let old = slot.replace(f);
        if !old.is_null() {
            DeleteObject(old);
        }
    }
}
