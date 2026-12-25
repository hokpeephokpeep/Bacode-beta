use rxing::common::{GlobalHistogramBinarizer, HybridBinarizer};
use rxing::{
    BarcodeFormat, BinaryBitmap, DecodeHints, Luma8LuminanceSource, MultiFormatReader, Reader,
};
use std::sync::mpsc;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen,
    CreateSolidBrush, DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetDC,
    GetStockObject, InvalidateRect, Rectangle, ReleaseDC, SelectObject, SetBkMode, SetTextColor,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH,
    DEFAULT_QUALITY, DIB_RGB_COLORS, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD,
    NULL_BRUSH, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, RegisterHotKey, ReleaseCapture, SendInput, SetCapture, INPUT, INPUT_0,
    INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, MOD_ALT, MOD_SHIFT, VIRTUAL_KEY, VK_CONTROL,
    VK_ESCAPE,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
    DispatchMessageW, FindWindowW, GetClassNameW, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetSystemMetrics, IsIconic, IsWindowVisible, LoadCursorW,
    LoadImageW, PeekMessageW, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
    SetLayeredWindowAttributes, ShowWindow, TrackPopupMenu, TranslateMessage, CS_HREDRAW,
    CS_VREDRAW, HICON, IDC_CROSS, IMAGE_ICON, LR_DEFAULTSIZE, LR_SHARED, LWA_ALPHA, MF_SEPARATOR,
    MF_STRING, MSG, PM_REMOVE, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_CONTEXTMENU, WM_DESTROY, WM_HOTKEY,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT,
    WM_RBUTTONDOWN, WM_RBUTTONUP, WM_USER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

#[derive(Debug, Clone, Copy)]
pub enum TrayAction {
    Read,
    Create,
    Focus,
    Quit,
}

const WM_TRAYICON: u32 = WM_USER + 101;
const WM_APP_READ: u32 = WM_USER + 201;
const WM_APP_CREATE: u32 = WM_USER + 202;
const IDM_READ: usize = 1001;
const IDM_CREATE: usize = 1002;
const IDM_OPEN: usize = 1003;
const IDM_EXIT: usize = 1004;
const HOTKEY_READ_ID: i32 = 1;
const HOTKEY_CREATE_ID: i32 = 2;

const BADGE_W: i32 = 340;
const BADGE_H: i32 = 36;

unsafe fn is_transient_shell_window(hwnd: HWND) -> bool {
    let mut cls = [0u16; 64];
    let len = GetClassNameW(hwnd, &mut cls);
    if len <= 0 {
        return false;
    }
    let name = String::from_utf16_lossy(&cls[..len as usize]);
    matches!(
        name.as_str(),
        "Shell_TrayWnd"
            | "Shell_SecondaryTrayWnd"
            | "TaskListThumbnailWnd"
            | "NotifyIconOverflowWindow"
            | "Progman"
            | "WorkerW"
            | "XamlExplorerHostWindow"
            | "MultitaskingViewFrame"
            | "Windows.UI.Core.CoreWindow"
            | "TopLevelWindowForOverflowXamlIsland"
    )
}

unsafe extern "system" fn wait_badge_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);

            let bg = CreateSolidBrush(COLORREF(0x002A_170F));
            FillRect(hdc, &rc, bg);
            let _ = DeleteObject(bg.into());

            let accent_rc = RECT {
                left: 0,
                top: 0,
                right: 4,
                bottom: rc.bottom,
            };
            let accent_br = CreateSolidBrush(COLORREF(0x00F8_BD38));
            FillRect(hdc, &accent_rc, accent_br);
            let _ = DeleteObject(accent_br.into());

            let pen = CreatePen(PS_SOLID, 1, COLORREF(0x00F8_BD38));
            let old_pen = SelectObject(hdc, pen.into());
            let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
            let _ = Rectangle(hdc, rc.left, rc.top, rc.right, rc.bottom);
            SelectObject(hdc, old_brush);
            SelectObject(hdc, old_pen);
            let _ = DeleteObject(pen.into());

            let font = CreateFontW(
                15,
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                DEFAULT_QUALITY,
                DEFAULT_PITCH.0 as u32,
                w!("Segoe UI"),
            );
            let old_font = SelectObject(hdc, font.into());
            let _ = SetBkMode(hdc, TRANSPARENT);
            let _ = SetTextColor(hdc, COLORREF(0x00F8_FAF8));

            let mut text_rc = RECT {
                left: 10,
                top: 0,
                right: rc.right - 8,
                bottom: rc.bottom,
            };
            let mut label: Vec<u16> = "Open or switch to target window... (Esc: cancel)"
                .encode_utf16()
                .collect();
            DrawTextW(
                hdc,
                &mut label,
                &mut text_rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );

            SelectObject(hdc, old_font);
            let _ = DeleteObject(font.into());
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn get_foreground_hwnd_raw() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

fn wait_for_target_window_auto(initial_hwnd_raw: Option<isize>) -> bool {
    unsafe {
        let initial_hwnd = initial_hwnd_raw
            .map(|h| HWND(h as *mut std::ffi::c_void))
            .unwrap_or_else(|| GetForegroundWindow());
        let Ok(hinst) = GetModuleHandleW(None) else {
            return true;
        };
        let class_name = w!("BarcodeStudioWaitBadge");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wait_badge_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(BADGE_W);
        let x = (screen_w - BADGE_W) / 2;
        let y = 14;

        let badge_hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED,
            class_name,
            w!("Barcode Studio Waiting"),
            WS_POPUP,
            x,
            y,
            BADGE_W,
            BADGE_H,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok();

        if let Some(hwnd) = badge_hwnd {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 235, LWA_ALPHA);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }

        let ready: bool;
        let mut msg = MSG::default();
        loop {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            if (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0 {
                ready = false;
                break;
            }

            let cur = GetForegroundWindow();
            if !cur.is_invalid()
                && cur != initial_hwnd
                && Some(cur) != badge_hwnd
                && !is_transient_shell_window(cur)
                && IsWindowVisible(cur).as_bool()
                && !IsIconic(cur).as_bool()
            {
                // Let the newly focused/restored window finish animating & painting
                std::thread::sleep(std::time::Duration::from_millis(200));
                ready = true;
                break;
            }

            std::thread::sleep(std::time::Duration::from_millis(40));
        }

        if let Some(hwnd) = badge_hwnd {
            let _ = ShowWindow(hwnd, SW_HIDE);
            let _ = DestroyWindow(hwnd);
        }
        if ready {
            std::thread::sleep(std::time::Duration::from_millis(60));
        }
        ready
    }
}

struct OverlayState {
    vx: i32,
    vy: i32,
    dragging: bool,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    result: Option<(i32, i32, i32, i32)>,
}

static mut OVERLAY_PTR: *mut OverlayState = std::ptr::null_mut();

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state = &mut *OVERLAY_PTR;
    match msg {
        WM_LBUTTONDOWN => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let x = pt.x - state.vx;
            let y = pt.y - state.vy;
            state.dragging = true;
            state.x0 = x;
            state.y0 = y;
            state.x1 = x;
            state.y1 = y;
            let _ = SetCapture(hwnd);
            let _ = InvalidateRect(Some(hwnd), None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if state.dragging {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                state.x1 = pt.x - state.vx;
                state.y1 = pt.y - state.vy;
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if state.dragging {
                state.dragging = false;
                let _ = ReleaseCapture();
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                state.x1 = pt.x - state.vx;
                state.y1 = pt.y - state.vy;
                let min_x = state.x0.min(state.x1);
                let min_y = state.y0.min(state.y1);
                let max_x = state.x0.max(state.x1);
                let max_y = state.y0.max(state.y1);
                if (max_x - min_x) >= 8 && (max_y - min_y) >= 8 {
                    state.result = Some((min_x, min_y, max_x, max_y));
                }
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            state.result = None;
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 as u16 == VK_ESCAPE.0 {
                state.result = None;
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut rc);
            let bg = CreateSolidBrush(COLORREF(0x0020110B));
            FillRect(hdc, &rc, bg);
            let _ = DeleteObject(bg.into());

            if state.dragging {
                let left = state.x0.min(state.x1);
                let top = state.y0.min(state.y1);
                let right = state.x0.max(state.x1);
                let bottom = state.y0.max(state.y1);
                let sel_rect = RECT {
                    left,
                    top,
                    right,
                    bottom,
                };
                let inner_bg = CreateSolidBrush(COLORREF(0x00482A16));
                FillRect(hdc, &sel_rect, inner_bg);
                let _ = DeleteObject(inner_bg.into());

                let pen = CreatePen(PS_SOLID, 2, COLORREF(0x00F8BD38));
                let old_pen = SelectObject(hdc, pen.into());
                let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
                let _ = Rectangle(hdc, left, top, right, bottom);
                SelectObject(hdc, old_brush);
                SelectObject(hdc, old_pen);
                let _ = DeleteObject(pen.into());
            }

            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn capture_virtual_screen_bgra() -> Result<(i32, i32, i32, i32, Vec<u8>), String> {
    unsafe {
        let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let vw = GetSystemMetrics(SM_CXVIRTUALSCREEN);
        let vh = GetSystemMetrics(SM_CYVIRTUALSCREEN);
        if vw <= 0 || vh <= 0 {
            return Err("Invalid virtual screen dimensions".into());
        }

        let hdc_screen = GetDC(None);
        if hdc_screen.is_invalid() {
            return Err("Failed to acquire screen DC".into());
        }
        let hdc_mem = CreateCompatibleDC(Some(hdc_screen));
        if hdc_mem.is_invalid() {
            ReleaseDC(None, hdc_screen);
            return Err("Failed to create memory DC".into());
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: vw,
                biHeight: -vh, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };

        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let hbmp = CreateDIBSection(
            Some(hdc_mem),
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        )
        .map_err(|e| format!("CreateDIBSection failed: {}", e))?;

        let old_bmp = SelectObject(hdc_mem, hbmp.into());
        let ok = BitBlt(hdc_mem, 0, 0, vw, vh, Some(hdc_screen), vx, vy, SRCCOPY).is_ok();

        let byte_len = (vw as usize) * (vh as usize) * 4;
        let mut out = vec![0u8; byte_len];
        if ok && !bits_ptr.is_null() {
            std::ptr::copy_nonoverlapping(bits_ptr as *const u8, out.as_mut_ptr(), byte_len);
        }

        SelectObject(hdc_mem, old_bmp);
        let _ = DeleteObject(hbmp.into());
        let _ = DeleteDC(hdc_mem);
        ReleaseDC(None, hdc_screen);

        if !ok {
            return Err("Screen BitBlt failed".into());
        }
        Ok((vx, vy, vw, vh, out))
    }
}

fn show_region_overlay(vx: i32, vy: i32, vw: i32, vh: i32) -> Option<(i32, i32, i32, i32)> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let class_name = w!("BarcodeStudioSnipOverlay");
        let cursor = LoadCursorW(None, IDC_CROSS).unwrap_or_default();
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinst.into(),
            hCursor: cursor,
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let mut state = Box::new(OverlayState {
            vx,
            vy,
            dragging: false,
            x0: 0,
            y0: 0,
            x1: 0,
            y1: 0,
            result: None,
        });
        OVERLAY_PTR = &mut *state;

        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED,
            class_name,
            w!("Barcode Studio Snip"),
            WS_POPUP,
            vx,
            vy,
            vw,
            vh,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .ok()?;

        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 125, LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        OVERLAY_PTR = std::ptr::null_mut();
        state.result
    }
}

fn try_decode_single_with_hints(
    w: usize,
    h: usize,
    luma: Vec<u8>,
    hints: &DecodeHints,
) -> Option<(BarcodeFormat, String)> {
    let mut reader = MultiFormatReader::default();

    if let Ok(src) = Luma8LuminanceSource::new(luma.clone(), w as u32, h as u32) {
        let mut bitmap = BinaryBitmap::new(HybridBinarizer::new(src));
        if let Ok(res) = reader.decode_with_hints(&mut bitmap, hints) {
            return Some((*res.getBarcodeFormat(), res.getText().to_string()));
        }
    }

    if let Ok(src) = Luma8LuminanceSource::new(luma, w as u32, h as u32) {
        let mut bitmap = BinaryBitmap::new(GlobalHistogramBinarizer::new(src));
        if let Ok(res) = reader.decode_with_hints(&mut bitmap, hints) {
            return Some((*res.getBarcodeFormat(), res.getText().to_string()));
        }
    }

    None
}

fn try_decode_single(w: usize, h: usize, luma: Vec<u8>) -> Option<(BarcodeFormat, String)> {
    let mut hints = DecodeHints::default();
    hints.TryHarder = Some(true);
    hints.AlsoInverted = Some(true);
    try_decode_single_with_hints(w, h, luma, &hints)
}

fn try_decode_rqrr(w: usize, h: usize, luma: &[u8]) -> Option<(String, String)> {
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| luma[y * w + x]);
    for grid in img.detect_grids() {
        if let Ok((_meta, content)) = grid.decode() {
            let sym = map_format_to_symbology(BarcodeFormat::QR_CODE, &content);
            return Some((sym, content));
        }
    }
    None
}

fn pad_luma_white(w: usize, h: usize, luma: &[u8], pad: usize) -> (usize, usize, Vec<u8>) {
    let nw = w + pad * 2;
    let nh = h + pad * 2;
    let mut out = vec![255u8; nw * nh];
    for y in 0..h {
        let src_row = &luma[y * w..(y + 1) * w];
        let dst_start = (y + pad) * nw + pad;
        out[dst_start..dst_start + w].copy_from_slice(src_row);
    }
    (nw, nh, out)
}

fn rotate_luma_90(w: usize, h: usize, luma: &[u8]) -> (usize, usize, Vec<u8>) {
    let nw = h;
    let nh = w;
    let mut out = vec![255u8; nw * nh];
    for y in 0..h {
        for x in 0..w {
            out[x * nw + (h - 1 - y)] = luma[y * w + x];
        }
    }
    (nw, nh, out)
}

fn flip_luma_h(w: usize, h: usize, luma: &[u8]) -> Vec<u8> {
    let mut out = vec![255u8; w * h];
    for y in 0..h {
        for x in 0..w {
            out[y * w + (w - 1 - x)] = luma[y * w + x];
        }
    }
    out
}

fn flip_luma_v(w: usize, h: usize, luma: &[u8]) -> Vec<u8> {
    let mut out = vec![255u8; w * h];
    for y in 0..h {
        let src = &luma[y * w..(y + 1) * w];
        let dst = &mut out[(h - 1 - y) * w..(h - y) * w];
        dst.copy_from_slice(src);
    }
    out
}

fn rotate_luma_angle(w: usize, h: usize, luma: &[u8], deg: f64) -> (usize, usize, Vec<u8>) {
    let rad = deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let nw = ((w as f64) * cos_a.abs() + (h as f64) * sin_a.abs()).ceil() as usize;
    let nh = ((w as f64) * sin_a.abs() + (h as f64) * cos_a.abs()).ceil() as usize;
    let mut out = vec![255u8; nw * nh];
    let cx = (w as f64) / 2.0;
    let cy = (h as f64) / 2.0;
    let ncx = (nw as f64) / 2.0;
    let ncy = (nh as f64) / 2.0;
    for ny in 0..nh {
        let dy = ny as f64 - ncy;
        for nx in 0..nw {
            let dx = nx as f64 - ncx;
            let sx = (dx * cos_a + dy * sin_a + cx).round() as isize;
            let sy = (-dx * sin_a + dy * cos_a + cy).round() as isize;
            if sx >= 0 && (sx as usize) < w && sy >= 0 && (sy as usize) < h {
                out[ny * nw + nx] = luma[sy as usize * w + sx as usize];
            }
        }
    }
    (nw, nh, out)
}

fn try_decode_with_orientations(w: usize, h: usize, luma: &[u8]) -> Option<(String, String)> {
    // 0°, 90°, 180°, 270°
    if let Some((fmt, text)) = try_decode_single(w, h, luma.to_vec()) {
        return Some((map_format_to_symbology(fmt, &text), text));
    }
    let (w90, h90, r90) = rotate_luma_90(w, h, luma);
    if let Some((fmt, text)) = try_decode_single(w90, h90, r90.clone()) {
        return Some((map_format_to_symbology(fmt, &text), text));
    }
    let (w180, h180, r180) = rotate_luma_90(w90, h90, &r90);
    if let Some((fmt, text)) = try_decode_single(w180, h180, r180.clone()) {
        return Some((map_format_to_symbology(fmt, &text), text));
    }
    let (w270, h270, r270) = rotate_luma_90(w180, h180, &r180);
    if let Some((fmt, text)) = try_decode_single(w270, h270, r270) {
        return Some((map_format_to_symbology(fmt, &text), text));
    }

    // Horizontal & Vertical flips (mirrored QR / barcodes)
    let fh = flip_luma_h(w, h, luma);
    if let Some((fmt, text)) = try_decode_single(w, h, fh) {
        return Some((map_format_to_symbology(fmt, &text), text));
    }
    let fv = flip_luma_v(w, h, luma);
    if let Some((fmt, text)) = try_decode_single(w, h, fv) {
        return Some((map_format_to_symbology(fmt, &text), text));
    }
    None
}

fn binarize_luma_stretched(luma: &[u8], th: u8) -> Vec<u8> {
    let min_l = luma.iter().copied().min().unwrap_or(0);
    let max_l = luma.iter().copied().max().unwrap_or(255);
    let span = (max_l.saturating_sub(min_l)).max(1) as u32;
    luma.iter()
        .map(|&v| {
            let s = (((v.saturating_sub(min_l)) as u32) * 255 / span) as u8;
            if s < th { 0 } else { 255 }
        })
        .collect()
}

fn erode_bars_h(w: usize, h: usize, bin: &[u8]) -> Vec<u8> {
    let mut out = bin.to_vec();
    for y in 0..h {
        for x in 0..w {
            if bin[y * w + x] == 0 && (x == 0 || bin[y * w + x - 1] == 255) {
                out[y * w + x] = 255;
            }
        }
    }
    out
}

fn dilate_bars_h(w: usize, h: usize, bin: &[u8]) -> Vec<u8> {
    let mut out = bin.to_vec();
    for y in 0..h {
        for x in 0..w {
            if bin[y * w + x] == 255 && x > 0 && bin[y * w + x - 1] == 0 {
                out[y * w + x] = 0;
            }
        }
    }
    out
}

fn decode_luma_region(w: usize, h: usize, luma: Vec<u8>) -> Option<(String, String)> {
    // 1. Fast path: rqrr QR detector (perspective/skew/any-angle QR in ~1-3ms)
    if let Some(res) = try_decode_rqrr(w, h, &luma) {
        return Some(res);
    }

    // 2. Direct rxing (1D + 2D, TryHarder + AlsoInverted) + 90/180/270 + flips
    if let Some(res) = try_decode_with_orientations(w, h, &luma) {
        return Some(res);
    }

    // 3. Synthetic white quiet zone + rqrr + all orientations/flips
    let (pw, ph, padded) = pad_luma_white(w, h, &luma, 28);
    if let Some(res) = try_decode_rqrr(pw, ph, &padded) {
        return Some(res);
    }
    let fh_p = flip_luma_h(pw, ph, &padded);
    if let Some(res) = try_decode_rqrr(pw, ph, &fh_p) {
        return Some(res);
    }
    let fv_p = flip_luma_v(pw, ph, &padded);
    if let Some(res) = try_decode_rqrr(pw, ph, &fv_p) {
        return Some(res);
    }
    if let Some(res) = try_decode_with_orientations(pw, ph, &padded) {
        return Some(res);
    }

    // 4. Contrast-stretched + bar-width-compensated (handles print ink gain / BWR)
    let bin = binarize_luma_stretched(&luma, 140);
    let eroded = erode_bars_h(w, h, &bin);
    let (epw, eph, epadded) = pad_luma_white(w, h, &eroded, 28);
    if let Some(res) = try_decode_with_orientations(epw, eph, &epadded) {
        return Some(res);
    }
    let dilated = dilate_bars_h(w, h, &bin);
    let (dpw, dph, dpadded) = pad_luma_white(w, h, &dilated, 28);
    if let Some(res) = try_decode_with_orientations(dpw, dph, &dpadded) {
        return Some(res);
    }

    // 5. Upscale 2x for small / dense screen captures
    if pw < 640 || ph < 640 {
        let (uw, uh, up) = upscale_luma_2x(pw, ph, &padded);
        if let Some(res) = try_decode_rqrr(uw, uh, &up) {
            return Some(res);
        }
        if let Some(res) = try_decode_with_orientations(uw, uh, &up) {
            return Some(res);
        }
    }

    // 6. Middle horizontal strip (avoids noisy text/graphics above/below 1D bars)
    if h >= 24 {
        let y_start = h / 4;
        let y_end = (h * 3) / 4;
        let sh = y_end - y_start;
        if sh >= 10 {
            let strip = luma[y_start * w..y_end * w].to_vec();
            let (sw, snh, spadded) = pad_luma_white(w, sh, &strip, 28);
            if let Some(res) = try_decode_with_orientations(sw, snh, &spadded) {
                return Some(res);
            }
            let sbin = binarize_luma_stretched(&strip, 140);
            let seroded = erode_bars_h(w, sh, &sbin);
            let (sew, seh, sepadded) = pad_luma_white(w, sh, &seroded, 28);
            if let Some(res) = try_decode_with_orientations(sew, seh, &sepadded) {
                return Some(res);
            }
        }
    }

    // 7. Arbitrary angle sweep for tilted 1D barcodes (1D-only hints for speed)
    let mut oned_hints = DecodeHints::default();
    oned_hints.TryHarder = Some(true);
    oned_hints.AlsoInverted = Some(true);
    oned_hints.PossibleFormats = Some(std::collections::HashSet::from([
        BarcodeFormat::EAN_13,
        BarcodeFormat::EAN_8,
        BarcodeFormat::UPC_A,
        BarcodeFormat::UPC_E,
        BarcodeFormat::CODE_128,
        BarcodeFormat::CODE_39,
        BarcodeFormat::CODE_93,
        BarcodeFormat::ITF,
        BarcodeFormat::CODABAR,
        BarcodeFormat::RSS_14,
        BarcodeFormat::RSS_EXPANDED,
    ]));
    for angle in [45.0, -45.0, 15.0, -15.0, 30.0, -30.0, 60.0, -60.0, 75.0, -75.0] {
        let (aw, ah, arot) = rotate_luma_angle(pw, ph, &padded, angle);
        if let Some((fmt, text)) = try_decode_single_with_hints(aw, ah, arot, &oned_hints) {
            return Some((map_format_to_symbology(fmt, &text), text));
        }
    }

    None
}

fn save_debug_snip_png(w: usize, h: usize, luma: &[u8]) {
    let path = std::env::temp_dir().join("bacode_last_snip.png");
    if let Ok(file) = std::fs::File::create(path) {
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Grayscale);
        enc.set_depth(png::BitDepth::Eight);
        if let Ok(mut writer) = enc.write_header() {
            let _ = writer.write_image_data(luma);
        }
    }
}

fn upscale_luma_2x(w: usize, h: usize, luma: &[u8]) -> (usize, usize, Vec<u8>) {
    let nw = w * 2;
    let nh = h * 2;
    let mut out = vec![0u8; nw * nh];
    for y in 0..h {
        for x in 0..w {
            let v = luma[y * w + x];
            let dst_y = y * 2;
            let dst_x = x * 2;
            out[dst_y * nw + dst_x] = v;
            out[dst_y * nw + dst_x + 1] = v;
            out[(dst_y + 1) * nw + dst_x] = v;
            out[(dst_y + 1) * nw + dst_x + 1] = v;
        }
    }
    (nw, nh, out)
}

fn map_format_to_symbology(fmt: BarcodeFormat, text: &str) -> String {
    match fmt {
        BarcodeFormat::QR_CODE => {
            if text.starts_with("WIFI:") {
                "wifi-qr".into()
            } else if text.starts_with("BEGIN:VCARD") {
                "qr-vcard".into()
            } else if text.starts_with("BCD\n") || text.starts_with("BCD\r\n") {
                "epc-qr".into()
            } else {
                "qr-code".into()
            }
        }
        BarcodeFormat::MICRO_QR_CODE => "micro-qr".into(),
        BarcodeFormat::DATA_MATRIX => "data-matrix".into(),
        BarcodeFormat::AZTEC => "aztec".into(),
        BarcodeFormat::PDF_417 => "pdf-417".into(),
        BarcodeFormat::EAN_13 => "ean-13".into(),
        BarcodeFormat::EAN_8 => "ean-8".into(),
        BarcodeFormat::UPC_A => "upc-a".into(),
        BarcodeFormat::UPC_E => "upc-e".into(),
        BarcodeFormat::CODE_128 => "code-128".into(),
        BarcodeFormat::CODE_39 => "code-39".into(),
        BarcodeFormat::CODE_93 => "code-93".into(),
        BarcodeFormat::ITF => {
            if text.len() == 14 && text.chars().all(|c| c.is_ascii_digit()) {
                "itf-14".into()
            } else {
                "interleaved-2-of-5".into()
            }
        }
        BarcodeFormat::CODABAR => "codabar".into(),
        BarcodeFormat::RSS_14 => "databar-omni".into(),
        BarcodeFormat::RSS_EXPANDED => "databar-expanded".into(),
        _ => "qr-code".into(),
    }
}

pub fn capture_and_decode_screen_region() -> Result<Option<(String, String)>, String> {
    capture_and_decode_from_hwnd(get_foreground_hwnd_raw())
}

pub fn capture_and_decode_from_hwnd(initial_hwnd_raw: isize) -> Result<Option<(String, String)>, String> {
    if !wait_for_target_window_auto(Some(initial_hwnd_raw)) {
        return Ok(None);
    }

    let (vx, vy, vw, vh, bgra) = capture_virtual_screen_bgra()?;
    let Some((x0, y0, x1, y1)) = show_region_overlay(vx, vy, vw, vh) else {
        return Ok(None);
    };

    let cw = (x1 - x0).max(0) as usize;
    let ch = (y1 - y0).max(0) as usize;
    if cw < 8 || ch < 8 {
        return Ok(None);
    }

    let stride = vw as usize;
    let mut luma = Vec::with_capacity(cw * ch);
    for row in 0..ch {
        let sy = (y0 as usize + row).min(vh as usize - 1);
        for col in 0..cw {
            let sx = (x0 as usize + col).min(vw as usize - 1);
            let idx = (sy * stride + sx) * 4;
            let b = bgra[idx] as u32;
            let g = bgra[idx + 1] as u32;
            let r = bgra[idx + 2] as u32;
            luma.push(((r * 77 + g * 150 + b * 29) >> 8) as u8);
        }
    }

    save_debug_snip_png(cw, ch, &luma);
    let min_l = luma.iter().copied().min().unwrap_or(0);
    let max_l = luma.iter().copied().max().unwrap_or(0);
    if max_l.saturating_sub(min_l) < 8 {
        return Err(format!(
            "Captured uniform/blank region ({}x{}, luma {}..{})",
            cw, ch, min_l, max_l
        ));
    }

    if let Some(decoded) = decode_luma_region(cw, ch, luma.clone()) {
        return Ok(Some(decoded));
    }
    if let Some(ocr_text) = ocr_luma_region(cw, ch, &luma) {
        return Ok(Some(("__ocr__".into(), ocr_text)));
    }
    Err(format!(
        "No barcode or QR detected in {}x{} region (luma {}..{})",
        cw, ch, min_l, max_l
    ))
}

fn normalize_ocr_text(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let non_ws: String = trimmed.chars().filter(|c| !c.is_whitespace()).collect();
    if !non_ws.is_empty() && non_ws.chars().all(|c| c.is_ascii_digit()) {
        return Some(non_ws);
    }
    let collapsed = trimmed
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() {
        None
    } else {
        Some(collapsed)
    }
}

fn ocr_luma_region(w: usize, h: usize, luma: &[u8]) -> Option<String> {
    use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;

    if w < 8 || h < 8 || luma.len() < w * h {
        return None;
    }

    let (uw, uh, up) = if w < 320 || h < 120 {
        upscale_luma_2x(w, h, luma)
    } else {
        (w, h, luma.to_vec())
    };

    // Add a 12px white margin so edge characters recognize reliably
    let pad = 12usize;
    let pw = uw + pad * 2;
    let ph = uh + pad * 2;
    let mut padded = vec![255u8; pw * ph];
    for row in 0..uh {
        let src_start = row * uw;
        let dst_start = (row + pad) * pw + pad;
        padded[dst_start..dst_start + uw].copy_from_slice(&up[src_start..src_start + uw]);
    }

    let writer = DataWriter::new().ok()?;
    writer.WriteBytes(&padded).ok()?;
    let buffer = writer.DetachBuffer().ok()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &buffer,
        BitmapPixelFormat::Gray8,
        pw as i32,
        ph as i32,
    )
    .ok()?;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok()?;
    let result = engine.RecognizeAsync(&bitmap).ok()?.join().ok()?;
    let text = result.Text().ok()?.to_string();
    normalize_ocr_text(&text)
}

pub fn grab_selection_or_clipboard() -> Option<String> {
    let prev = arboard::Clipboard::new()
        .ok()
        .and_then(|mut cb| cb.get_text().ok())
        .unwrap_or_default();

    // Send Ctrl+C to copy any active selection in the foreground window
    unsafe {
        let mk_key = |vk: VIRTUAL_KEY, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() },
                    ..Default::default()
                },
            },
        };
        let inputs = [
            mk_key(VK_CONTROL, false),
            mk_key(VIRTUAL_KEY(0x43), false), // 'C'
            mk_key(VIRTUAL_KEY(0x43), true),
            mk_key(VK_CONTROL, true),
        ];
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
    std::thread::sleep(std::time::Duration::from_millis(120));

    let cur = arboard::Clipboard::new()
        .ok()
        .and_then(|mut cb| cb.get_text().ok())
        .unwrap_or_default();

    let chosen = if !cur.trim().is_empty() { cur } else { prev };
    let trimmed = chosen.trim().to_string();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed)
    }
}

static mut TRAY_TX: Option<mpsc::Sender<TrayAction>> = None;

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_READ => {
            if let Some(ref tx) = TRAY_TX {
                let _ = tx.send(TrayAction::Read);
            }
            LRESULT(0)
        }
        WM_APP_CREATE => {
            if let Some(ref tx) = TRAY_TX {
                let _ = tx.send(TrayAction::Create);
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if let Some(ref tx) = TRAY_TX {
                if wparam.0 as i32 == HOTKEY_READ_ID {
                    let _ = tx.send(TrayAction::Read);
                } else if wparam.0 as i32 == HOTKEY_CREATE_ID {
                    let _ = tx.send(TrayAction::Create);
                }
            }
            LRESULT(0)
        }
        WM_TRAYICON => {
            let ev = (lparam.0 & 0xFFFF) as u32;
            if ev == WM_RBUTTONUP || ev == WM_CONTEXTMENU {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = SetForegroundWindow(hwnd);
                if let Ok(menu) = CreatePopupMenu() {
                    let _ = AppendMenuW(menu, MF_STRING, IDM_READ, w!("Read"));
                    let _ = AppendMenuW(menu, MF_STRING, IDM_CREATE, w!("Create"));
                    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
                    let _ = AppendMenuW(menu, MF_STRING, IDM_OPEN, w!("Open Barcode Studio"));
                    let _ = AppendMenuW(menu, MF_STRING, IDM_EXIT, w!("Exit"));
                    let cmd = TrackPopupMenu(
                        menu,
                        TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_RETURNCMD,
                        pt.x,
                        pt.y,
                        None,
                        hwnd,
                        None,
                    );
                    let _ = DestroyMenu(menu);
                    if let Some(ref tx) = TRAY_TX {
                        match cmd.0 as usize {
                            IDM_READ => { let _ = tx.send(TrayAction::Read); }
                            IDM_CREATE => { let _ = tx.send(TrayAction::Create); }
                            IDM_OPEN => { let _ = tx.send(TrayAction::Focus); }
                            IDM_EXIT => { let _ = tx.send(TrayAction::Quit); }
                            _ => {}
                        }
                    }
                }
            } else if ev == WM_LBUTTONDBLCLK {
                if let Some(ref tx) = TRAY_TX {
                    let _ = tx.send(TrayAction::Focus);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn spawn_tray_and_hotkeys(tx: mpsc::Sender<TrayAction>) {
    std::thread::spawn(move || unsafe {
        TRAY_TX = Some(tx);
        let Ok(hinst) = GetModuleHandleW(None) else { return };
        let class_name = w!("BarcodeStudioTrayClass");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray_wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let Ok(hwnd) = CreateWindowExW(
            Default::default(),
            class_name,
            w!("BarcodeStudioTray"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return;
        };

        let _ = RegisterHotKey(Some(hwnd), HOTKEY_READ_ID, MOD_ALT | MOD_SHIFT, 0x52); // R
        let _ = RegisterHotKey(Some(hwnd), HOTKEY_CREATE_ID, MOD_ALT | MOD_SHIFT, 0x43); // C

        let icon = LoadImageW(
            Some(hinst.into()),
            windows::core::PCWSTR(1 as *const u16),
            IMAGE_ICON,
            0,
            0,
            LR_DEFAULTSIZE | LR_SHARED,
        )
        .map(|h| HICON(h.0))
        .unwrap_or_default();

        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAYICON,
            hIcon: icon,
            ..Default::default()
        };
        let tip: Vec<u16> = "Barcode Studio (Alt+Shift+R: Read | Alt+Shift+C: Create)"
            .encode_utf16()
            .take(127)
            .collect();
        nid.szTip[..tip.len()].copy_from_slice(&tip);
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    });
}

pub fn forward_context_command_to_running_instance(is_read: bool) -> bool {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("BarcodeStudioTrayClass"), None) {
            if !hwnd.is_invalid() {
                let msg = if is_read { WM_APP_READ } else { WM_APP_CREATE };
                let _ = PostMessageW(Some(hwnd), msg, WPARAM(0), LPARAM(0));
                return true;
            }
        }
    }
    false
}

#[allow(dead_code)]
pub fn register_windows_context_menu() {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let Ok(exe_path) = std::env::current_exe() else { return };
    let exe = exe_path.display().to_string();
    let icon_val = format!("{},0", exe);
    let read_cmd = format!("\"{}\" --read", exe);
    let create_cmd = format!("\"{}\" --create-clipboard", exe);

    let bases = [
        r"HKCU\Software\Classes\Directory\Background\shell\BarcodeStudio",
        r"HKCU\Software\Classes\DesktopBackground\shell\BarcodeStudio",
        r"HKCU\Software\Classes\*\shell\BarcodeStudio",
    ];

    let reg_add = |key: &str, name: Option<&str>, val: &str| {
        let mut cmd = std::process::Command::new("reg");
        cmd.arg("add").arg(key);
        if let Some(n) = name {
            cmd.arg("/v").arg(n);
        } else {
            cmd.arg("/ve");
        }
        let _ = cmd
            .arg("/t")
            .arg("REG_SZ")
            .arg("/d")
            .arg(val)
            .arg("/f")
            .creation_flags(CREATE_NO_WINDOW)
            .status();
    };

    for base in &bases {
        reg_add(base, Some("MUIVerb"), "Barcode Studio");
        reg_add(base, Some("Icon"), &icon_val);
        reg_add(base, Some("SubCommands"), "");

        let read_key = format!(r"{}\shell\01Read", base);
        reg_add(&read_key, Some("MUIVerb"), "Read");
        reg_add(&read_key, Some("Icon"), &icon_val);
        reg_add(&format!(r"{}\command", read_key), None, &read_cmd);

        let create_key = format!(r"{}\shell\02Create", base);
        reg_add(&create_key, Some("MUIVerb"), "Create");
        reg_add(&create_key, Some("Icon"), &icon_val);
        reg_add(&format!(r"{}\command", create_key), None, &create_cmd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::encoders::build_geometry;
    use crate::models::BarcodeConfig;
    use crate::render::rasterize_rgba;

    fn rgba_to_luma(rgba: &[u8]) -> Vec<u8> {
        rgba.chunks_exact(4)
            .map(|px| ((px[0] as u32 * 77 + px[1] as u32 * 150 + px[2] as u32 * 29) >> 8) as u8)
            .collect()
    }

    #[test]
    fn decodes_ean13_and_qr_from_luma() {
        let mut ean_cfg = BarcodeConfig::default();
        ean_cfg.symbology = "ean-13".into();
        ean_cfg.data = "8857200707558".into();
        ean_cfg.resolution_dpi = 150.0;
        let ean_geom = build_geometry(&ean_cfg).unwrap();
        let (rgba, pw, ph) = rasterize_rgba(&ean_geom, &ean_cfg);
        let luma = rgba_to_luma(&rgba);
        let decoded = decode_luma_region(pw as usize, ph as usize, luma)
            .expect("EAN-13 should decode");
        assert_eq!(decoded.0, "ean-13");
        assert_eq!(decoded.1, "8857200707558");

        let mut qr_cfg = BarcodeConfig::default();
        qr_cfg.symbology = "qr-code".into();
        qr_cfg.data = "https://example.com".into();
        qr_cfg.resolution_dpi = 150.0;
        let qr_geom = build_geometry(&qr_cfg).unwrap();
        let (qrgba, qw, qh) = rasterize_rgba(&qr_geom, &qr_cfg);
        let qluma = rgba_to_luma(&qrgba);
        let qdecoded = decode_luma_region(qw as usize, qh as usize, qluma.clone())
            .expect("QR should decode");
        assert_eq!(qdecoded.0, "qr-code");
        assert_eq!(qdecoded.1, "https://example.com");

        // Flipped QR (horizontal mirror)
        let qflip = flip_luma_h(qw as usize, qh as usize, &qluma);
        let qf_dec = decode_luma_region(qw as usize, qh as usize, qflip)
            .expect("Flipped QR should decode");
        assert_eq!(qf_dec.0, "qr-code");
        assert_eq!(qf_dec.1, "https://example.com");

        // 45-degree rotated QR
        let (rw, rh, qrot) = rotate_luma_angle(qw as usize, qh as usize, &qluma, 45.0);
        let qr_dec = decode_luma_region(rw, rh, qrot)
            .expect("45-deg rotated QR should decode");
        assert_eq!(qr_dec.0, "qr-code");
        assert_eq!(qr_dec.1, "https://example.com");
    }
}
