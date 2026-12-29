use std::cell::RefCell;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Instant;

use cake_cursor::canvas::{Canvas2d, Rgba};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
    BLENDFUNCTION, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject, FF_SWISS, FW_BOLD,
    FW_NORMAL, FW_SEMIBOLD, GdiFlush, GetDC, GetDeviceCaps, GetMonitorInfoW,
    GetTextExtentPoint32W, HBITMAP, HDC, HFONT, LOGPIXELSX, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, OUT_TT_PRECIS, ReleaseDC, ScreenToClient, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT, TextOutW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetWindowRect, HWND_TOPMOST, IDC_ARROW, IDC_HAND, KillTimer, LoadCursorW, RegisterClassW,
    SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
    WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

#[link(name = "user32")]
extern "system" {
    fn SetCapture(hwnd: HWND) -> HWND;
    fn ReleaseCapture() -> i32;
}

const INFO_TIMER_ID: usize = 2;
const INFO_TIMER_MS: u32 = 20;
const VK_ESCAPE_CODE: usize = 0x1B;

const PAD_L: f64 = 24.0;
const PAD_R: f64 = 24.0;
const PAD_T: f64 = 20.0;
const PAD_B: f64 = 30.0;
const CARD_W: f64 = 446.0;
const CARD_H: f64 = 308.0;
const WIN_LOGICAL_W: f64 = CARD_W + PAD_L + PAD_R;
const WIN_LOGICAL_H: f64 = CARD_H + PAD_T + PAD_B;

const LINK_URLS: [&str; 3] = [
    "https://x.com/bitan_builds/",
    "https://github.com/MiroseVenner",
    "https://regenbot.tistory.com/",
];

#[derive(Clone, Copy)]
enum TextSeg {
    Plain(&'static str),
    Link(&'static str, usize),
}

const CREDIT_LINES: [&[TextSeg]; 5] = [
    &[
        TextSeg::Plain("Based on Original Project by Bitan Paul ("),
        TextSeg::Link("@bitan_builds", 0),
        TextSeg::Plain(")"),
    ],
    &[TextSeg::Plain("Copied & Edited with Gemini Neon on Anti Gravity")],
    &[TextSeg::Plain("Enhanced & Polished by MiroseV & ReGenBot 03")],
    &[
        TextSeg::Plain("MiroseV ("),
        TextSeg::Link("https://github.com/MiroseVenner", 1),
        TextSeg::Plain(")"),
    ],
    &[
        TextSeg::Plain("RGB03 ("),
        TextSeg::Link("https://regenbot.tistory.com/", 2),
        TextSeg::Plain(")"),
    ],
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum HoverTarget {
    None,
    CloseIcon,
    CloseBtn,
    Link(usize),
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_raw(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

const fn colorref(hex: u32) -> u32 {
    let r = (hex >> 16) & 0xFF;
    let g = (hex >> 8) & 0xFF;
    let b = hex & 0xFF;
    (b << 16) | (g << 8) | r
}

fn open_url(url: &str) {
    let op = wide_null("open");
    let target = wide_null(url);
    // SAFETY: Opens validated HTTPS URL via `ShellExecuteW`.
    unsafe {
        let _ = ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

fn smoothstep(edge0: f64, edge1: f64, x: f64) -> f64 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn duo_face_anim(elapsed_sec: f64) -> (f64, f64) {
    let u = (elapsed_sec / 4.4).rem_euclid(1.0);
    let deg = if u < 0.22 {
        -8.0
    } else if u < 0.46 {
        -8.0 + 16.0 * smoothstep(0.22, 0.46, u)
    } else if u < 0.72 {
        8.0
    } else if u < 0.92 {
        8.0 - 16.0 * smoothstep(0.72, 0.92, u)
    } else {
        -8.0
    };
    let blink_dip = |center: f64| -> f64 {
        let d = (u - center).abs();
        if d >= 0.024 {
            1.0
        } else {
            0.12 + 0.88 * smoothstep(0.0, 0.024, d)
        }
    };
    let blink_y = blink_dip(0.44).min(blink_dip(0.90));
    (deg * PI / 180.0, blink_y)
}

fn rounded_rect_path(cv: &mut Canvas2d, x: f64, y: f64, w: f64, h: f64, r: f64) {
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    cv.begin_path();
    cv.move_to(x + r, y);
    cv.line_to(x + w - r, y);
    cv.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cv.line_to(x + w, y + h - r);
    cv.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cv.line_to(x + r, y + h);
    cv.arc(x + r, y + h - r, r, FRAC_PI_2, PI);
    cv.line_to(x, y + r);
    cv.arc(x + r, y + r, r, PI, PI + FRAC_PI_2);
    cv.close_path();
}

/// Draws cute Gaetteok (peach floppy-eared puppy) face icon centered at `(cx, cy)`.
fn draw_gaetteok_face(cv: &mut Canvas2d, cx: f64, cy: f64, tilt_rad: f64, blink_y: f64) {
    cv.save();
    cv.translate(cx, cy);
    cv.rotate(tilt_rad);
    cv.set_round_caps_joins();

    // Sticker outline
    for &(ex, ey, rx, ry, rot) in &[
        (-19.5_f64, 1.0_f64, 9.2_f64, 12.2_f64, 0.42_f64),
        (19.5_f64, 1.0_f64, 9.2_f64, 12.2_f64, -0.42_f64),
    ] {
        cv.save();
        cv.translate(ex, ey);
        cv.rotate(rot);
        cv.begin_path();
        cv.ellipse(0.0, 0.0, rx + 3.0, ry + 3.0, 0.0, TAU);
        cv.set_fill_style(Rgba::from_hex(0xF6F6F3));
        cv.fill();
        cv.restore();
    }
    cv.begin_path();
    cv.ellipse(0.0, 0.0, 21.0, 17.5, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xF6F6F3));
    cv.fill();

    // Floppy peach ears
    for &(ex, ey, rx, ry, rot) in &[
        (-19.5_f64, 1.0_f64, 9.0_f64, 11.8_f64, 0.42_f64),
        (19.5_f64, 1.0_f64, 9.0_f64, 11.8_f64, -0.42_f64),
    ] {
        cv.save();
        cv.translate(ex, ey);
        cv.rotate(rot);
        cv.begin_path();
        cv.ellipse(0.0, 0.0, rx, ry, 0.0, TAU);
        cv.set_fill_style(Rgba::from_hex(0xF5D2C2));
        cv.fill();
        cv.restore();
    }

    // Main mochi head
    cv.begin_path();
    cv.ellipse(0.0, 0.0, 18.2, 14.8, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xFADFD2));
    cv.fill();

    // Sky-blue collar hint
    cv.begin_path();
    cv.move_to(-8.0, 14.0);
    cv.line_to(8.0, 14.0);
    cv.set_stroke_style(Rgba::from_hex(0x72C2EA));
    cv.set_line_width(3.4);
    cv.stroke();

    // Wide-set dot eyes + flat bar mouth (—)
    for ex in [-8.2_f64, 8.2_f64] {
        cv.begin_path();
        cv.ellipse(ex, 0.5, 2.8, (2.8 * blink_y).max(0.5), 0.0, TAU);
        cv.set_fill_style(Rgba::from_hex(0x1C1A19));
        cv.fill();
    }
    cv.set_stroke_style(Rgba::from_hex(0x231E1C));
    cv.set_line_width(2.0);
    cv.begin_path();
    cv.move_to(-3.6, 5.2);
    cv.line_to(3.6, 5.2);
    cv.stroke();
    cv.restore();
}

/// Draws cute Doknyang (charcoal cat with viewer-left bent ear tip & red collar) centered at `(cx, cy)`.
fn draw_doknyang_face(cv: &mut Canvas2d, cx: f64, cy: f64, tilt_rad: f64, blink_y: f64) {
    cv.save();
    cv.translate(cx, cy);
    cv.rotate(-tilt_rad);
    cv.set_round_caps_joins();

    // Sticker outline
    let draw_ears = |c: &mut Canvas2d, pad: f64, col: Rgba| {
        c.set_fill_style(col);
        // Right ear (viewer right): tall upright rounded
        c.begin_path();
        c.ellipse(8.8, -14.0, 5.2 + pad, 10.5 + pad, 0.14, TAU);
        c.fill();
        // Left ear (viewer left): bent/folded outward tip!
        c.begin_path();
        c.ellipse(-8.4, -12.5, 5.0 + pad, 8.2 + pad, -0.14, TAU);
        c.fill();
        c.begin_path();
        c.ellipse(-13.8, -17.6, 5.8 + pad, 3.6 + pad, -0.25, TAU);
        c.fill();
    };
    draw_ears(cv, 2.8, Rgba::from_hex(0xF6F6F3));
    cv.begin_path();
    cv.ellipse(0.0, 1.5, 20.8, 17.5, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xF6F6F3));
    cv.fill();

    // Charcoal ears & head
    draw_ears(cv, 0.0, Rgba::from_hex(0x212329));
    cv.begin_path();
    cv.ellipse(0.0, 1.5, 18.0, 14.8, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0x212329));
    cv.fill();

    // Crimson red collar hint
    cv.begin_path();
    cv.move_to(-8.0, 15.6);
    cv.line_to(8.0, 15.6);
    cv.set_stroke_style(Rgba::from_hex(0xC62626));
    cv.set_line_width(3.4);
    cv.stroke();

    // Glossy dark eyes with subtle specular shine
    for ex in [-8.2_f64, 8.2_f64] {
        cv.begin_path();
        cv.ellipse(ex, 2.2, 3.1, (3.1 * blink_y).max(0.5), 0.0, TAU);
        cv.set_fill_style(Rgba::from_hex(0x0E0F13));
        cv.fill();
        if blink_y > 0.35 {
            cv.begin_path();
            cv.arc(ex - 1.0, 1.1, 0.95, 0.0, TAU);
            cv.set_fill_style(Rgba::rgba(255, 255, 255, 0.72));
            cv.fill();
        }
    }
    // Subtle `:3` cat mouth
    cv.set_stroke_style(Rgba::from_hex(0x636875));
    cv.set_line_width(1.3);
    cv.begin_path();
    cv.arc(-2.0, 5.8, 2.0, 0.1 * PI, 0.9 * PI);
    cv.stroke();
    cv.begin_path();
    cv.arc(2.0, 5.8, 2.0, 0.1 * PI, 0.9 * PI);
    cv.stroke();

    cv.restore();
}

struct FontBundle {
    title: HFONT,
    body: HFONT,
    link: HFONT,
    link_hover: HFONT,
    button: HFONT,
}

impl FontBundle {
    fn create(dpi_scale: f64) -> Self {
        let face = wide_null("Segoe UI");
        let make = |px_logical: f64, weight: i32, underline: u32| -> HFONT {
            let h = -((px_logical * dpi_scale).round().max(10.0) as i32);
            // SAFETY: Valid null-terminated font family name passed to Win32 `CreateFontW`.
            unsafe {
                CreateFontW(
                    h,
                    0,
                    0,
                    0,
                    weight,
                    0,
                    underline,
                    0,
                    DEFAULT_CHARSET as u32,
                    OUT_TT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32,
                    ANTIALIASED_QUALITY as u32,
                    (DEFAULT_PITCH | FF_SWISS) as u32,
                    face.as_ptr(),
                )
            }
        };
        Self {
            title: make(21.0, FW_BOLD as i32, 0),
            body: make(14.5, FW_NORMAL as i32, 0),
            link: make(14.5, FW_SEMIBOLD as i32, 0),
            link_hover: make(14.5, FW_SEMIBOLD as i32, 1),
            button: make(13.5, FW_SEMIBOLD as i32, 0),
        }
    }

    fn destroy(&mut self) {
        // SAFETY: Deletes owned GDI `HFONT` handles once.
        unsafe {
            for f in [
                &mut self.title,
                &mut self.body,
                &mut self.link,
                &mut self.link_hover,
                &mut self.button,
            ] {
                if !f.is_null() {
                    DeleteObject(*f as _);
                    *f = null_mut();
                }
            }
        }
    }
}

impl Drop for FontBundle {
    fn drop(&mut self) {
        self.destroy();
    }
}

struct DibBuffer {
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: *mut std::ffi::c_void,
    bits: *mut u8,
    w: u32,
    h: u32,
    canvas: Canvas2d,
    alpha_mask: Vec<u8>,
}

impl DibBuffer {
    fn new(w: u32, h: u32) -> Self {
        let mut s = Self {
            mem_dc: null_mut(),
            dib: null_mut(),
            old_bmp: null_mut(),
            bits: null_mut(),
            w: 0,
            h: 0,
            canvas: Canvas2d::new(w, h),
            alpha_mask: Vec::new(),
        };
        s.resize(w, h);
        s
    }

    fn free_dib(&mut self) {
        // SAFETY: Restores previous bitmap before freeing GDI resources.
        unsafe {
            if !self.mem_dc.is_null() {
                if !self.old_bmp.is_null() {
                    SelectObject(self.mem_dc, self.old_bmp);
                    self.old_bmp = null_mut();
                }
                if !self.dib.is_null() {
                    DeleteObject(self.dib as _);
                    self.dib = null_mut();
                }
                DeleteDC(self.mem_dc);
                self.mem_dc = null_mut();
            }
            self.bits = null_mut();
        }
    }

    fn resize(&mut self, w: u32, h: u32) {
        let w = w.max(1);
        let h = h.max(1);
        if self.w == w && self.h == h && !self.mem_dc.is_null() {
            return;
        }
        self.free_dib();
        self.canvas.ensure_size(w, h);
        self.alpha_mask.resize((w * h) as usize, 0);
        // SAFETY: Allocates top-down 32-bit BGRA DIB section compatible with screen DC.
        unsafe {
            let screen_dc = GetDC(null_mut());
            let mem_dc = CreateCompatibleDC(screen_dc);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                biSizeImage: w * h * 4,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            };
            let mut bits: *mut std::ffi::c_void = null_mut();
            let dib = CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            ReleaseDC(null_mut(), screen_dc);
            if !mem_dc.is_null() && !dib.is_null() && !bits.is_null() {
                let old_bmp = SelectObject(mem_dc, dib as _);
                self.mem_dc = mem_dc;
                self.dib = dib;
                self.old_bmp = old_bmp;
                self.bits = bits as *mut u8;
                self.w = w;
                self.h = h;
            }
        }
    }
}

impl Drop for DibBuffer {
    fn drop(&mut self) {
        self.free_dib();
    }
}

struct HitLayout {
    card_rect: RECT,
    close_icon_rect: RECT,
    close_btn_rect: RECT,
    link_rects: [RECT; 3],
}

impl Default for HitLayout {
    fn default() -> Self {
        let z = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        Self {
            card_rect: z,
            close_icon_rect: z,
            close_btn_rect: z,
            link_rects: [z; 3],
        }
    }
}

fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn render_info_into_dib(
    dib: &mut DibBuffer,
    fonts: &FontBundle,
    dpi_scale: f64,
    elapsed_sec: f64,
    hover: HoverTarget,
) -> HitLayout {
    let s = dpi_scale;
    let w_px = (WIN_LOGICAL_W * s).round().max(64.0) as u32;
    let h_px = (WIN_LOGICAL_H * s).round().max(64.0) as u32;
    dib.resize(w_px, h_px);

    let cv = &mut dib.canvas;
    cv.clear();
    cv.save();
    cv.scale(s, s);

    // 1) Multi-layered soft drop shadow
    let shadow_layers: [(f64, f64, f32); 6] = [
        (14.0, 10.0, 0.032),
        (11.0, 8.0, 0.042),
        (8.5, 6.0, 0.052),
        (6.0, 4.5, 0.062),
        (4.0, 3.0, 0.072),
        (2.0, 1.5, 0.078),
    ];
    for &(expand, dy, alpha) in &shadow_layers {
        rounded_rect_path(
            cv,
            PAD_L - expand,
            PAD_T + dy - expand * 0.65,
            CARD_W + expand * 2.0,
            CARD_H + expand * 1.65,
            24.0 + expand * 0.55,
        );
        cv.set_fill_style(Rgba::rgba(14, 16, 24, alpha));
        cv.fill();
    }

    // 2) White sticker halo
    rounded_rect_path(
        cv,
        PAD_L - 3.5,
        PAD_T - 3.5,
        CARD_W + 7.0,
        CARD_H + 7.0,
        25.5,
    );
    cv.set_fill_style(Rgba::from_hex(0xF6F6F3));
    cv.fill();

    // 3) Warm cream card
    rounded_rect_path(cv, PAD_L, PAD_T, CARD_W, CARD_H, 22.0);
    cv.set_fill_style(Rgba::from_hex(0xFFFBF2));
    cv.fill();
    cv.set_stroke_style(Rgba::from_hex(0xEADBC8));
    cv.set_line_width(1.25);
    cv.stroke();

    // 4) Top-right circular × close button
    let xbtn_cx = PAD_L + CARD_W - 24.0;
    let xbtn_cy = PAD_T + 24.0;
    let xbtn_r = 12.0;
    cv.begin_path();
    cv.arc(xbtn_cx, xbtn_cy, xbtn_r, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(if hover == HoverTarget::CloseIcon {
        0xE7D5BC
    } else {
        0xF3E8D8
    }));
    cv.fill();
    cv.set_round_caps_joins();
    cv.set_stroke_style(Rgba::from_hex(0x7A6858));
    cv.set_line_width(1.75);
    cv.begin_path();
    cv.move_to(xbtn_cx - 3.8, xbtn_cy - 3.8);
    cv.line_to(xbtn_cx + 3.8, xbtn_cy + 3.8);
    cv.move_to(xbtn_cx + 3.8, xbtn_cy - 3.8);
    cv.line_to(xbtn_cx - 3.8, xbtn_cy + 3.8);
    cv.stroke();

    // 5) Center-top Gaetteok & Doknyang duo faces gently tilting & blinking!
    let (tilt_rad, blink_y) = duo_face_anim(elapsed_sec);
    let mid_x = PAD_L + CARD_W * 0.5;
    let face_y = PAD_T + 44.0;
    draw_gaetteok_face(cv, mid_x - 32.0, face_y, tilt_rad, blink_y);
    draw_doknyang_face(cv, mid_x + 32.0, face_y, tilt_rad, blink_y);

    // 6) Bottom charcoal pill Close button
    let btn_w = 88.0;
    let btn_h = 28.0;
    let btn_x = PAD_L + (CARD_W - btn_w) * 0.5;
    let btn_y = PAD_T + CARD_H - 46.0;
    rounded_rect_path(cv, btn_x, btn_y + 1.5, btn_w, btn_h, 14.0);
    cv.set_fill_style(Rgba::rgba(35, 30, 26, 0.16));
    cv.fill();
    rounded_rect_path(cv, btn_x, btn_y, btn_w, btn_h, 14.0);
    cv.set_fill_style(Rgba::from_hex(if hover == HoverTarget::CloseBtn {
        0x433D39
    } else {
        0x2B2826
    }));
    cv.fill();

    cv.restore();

    let px_count = (w_px * h_px) as usize;
    let src_rgba = dib.canvas.pixmap.data();
    for i in 0..px_count {
        dib.alpha_mask[i] = src_rgba[i * 4 + 3];
    }

    let mut layout = HitLayout::default();
    layout.card_rect = RECT {
        left: (PAD_L * s).floor() as i32,
        top: (PAD_T * s).floor() as i32,
        right: ((PAD_L + CARD_W) * s).ceil() as i32,
        bottom: ((PAD_T + CARD_H) * s).ceil() as i32,
    };
    layout.close_icon_rect = RECT {
        left: ((xbtn_cx - xbtn_r - 2.0) * s).floor() as i32,
        top: ((xbtn_cy - xbtn_r - 2.0) * s).floor() as i32,
        right: ((xbtn_cx + xbtn_r + 2.0) * s).ceil() as i32,
        bottom: ((xbtn_cy + xbtn_r + 2.0) * s).ceil() as i32,
    };
    layout.close_btn_rect = RECT {
        left: (btn_x * s).floor() as i32,
        top: (btn_y * s).floor() as i32,
        right: ((btn_x + btn_w) * s).ceil() as i32,
        bottom: ((btn_y + btn_h) * s).ceil() as i32,
    };

    if dib.bits.is_null() || dib.mem_dc.is_null() {
        return layout;
    }

    // SAFETY: `dib.bits` holds `w_px * h_px * 4` BGRA bytes; restoring `alpha_mask` after `GdiFlush`
    // keeps premultiplied alpha exact for `UpdateLayeredWindow`.
    unsafe {
        let dst = std::slice::from_raw_parts_mut(dib.bits, px_count * 4);
        dib.canvas.copy_premultiplied_bgra_into(dst);

        let dc = dib.mem_dc;
        SetBkMode(dc, TRANSPARENT as i32);
        let old_font = SelectObject(dc, fonts.title as _);

        let center_x = (PAD_L + CARD_W * 0.5) * s;

        let title_w = wide_raw("CakeCursor");
        let mut sz = SIZE { cx: 0, cy: 0 };
        let _ = GetTextExtentPoint32W(dc, title_w.as_ptr(), title_w.len() as i32, &mut sz);
        let title_x = (center_x - sz.cx as f64 * 0.5).round() as i32;
        let title_y = ((PAD_T + 78.0) * s).round() as i32;
        SetTextColor(dc, colorref(0x2B241E));
        let _ = TextOutW(dc, title_x, title_y, title_w.as_ptr(), title_w.len() as i32);

        let base_y = (PAD_T + 116.0) * s;
        let line_step = 24.5 * s;
        for (line_idx, segs) in CREDIT_LINES.iter().enumerate() {
            let mut seg_wides: Vec<Vec<u16>> = Vec::with_capacity(segs.len());
            let mut seg_sizes: Vec<SIZE> = Vec::with_capacity(segs.len());
            let mut total_w = 0i32;
            let mut max_h = 0i32;

            for seg in *segs {
                let (txt, fnt) = match *seg {
                    TextSeg::Plain(t) => (t, fonts.body),
                    TextSeg::Link(t, idx) => (
                        t,
                        if hover == HoverTarget::Link(idx) {
                            fonts.link_hover
                        } else {
                            fonts.link
                        },
                    ),
                };
                SelectObject(dc, fnt as _);
                let w = wide_raw(txt);
                let mut s_sz = SIZE { cx: 0, cy: 0 };
                let _ = GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut s_sz);
                total_w += s_sz.cx;
                max_h = max_h.max(s_sz.cy);
                seg_wides.push(w);
                seg_sizes.push(s_sz);
            }

            let mut cur_x = (center_x - total_w as f64 * 0.5).round() as i32;
            let cur_y = (base_y + line_idx as f64 * line_step).round() as i32;

            for ((seg, w), s_sz) in segs.iter().zip(seg_wides.iter()).zip(seg_sizes.iter()) {
                match *seg {
                    TextSeg::Plain(_) => {
                        SelectObject(dc, fonts.body as _);
                        SetTextColor(dc, colorref(0x3B322C));
                    }
                    TextSeg::Link(_, idx) => {
                        let hovered = hover == HoverTarget::Link(idx);
                        SelectObject(
                            dc,
                            if hovered { fonts.link_hover } else { fonts.link } as _,
                        );
                        SetTextColor(
                            dc,
                            colorref(if hovered { 0x1D507A } else { 0x2A6898 }),
                        );
                        layout.link_rects[idx] = RECT {
                            left: cur_x - 2,
                            top: cur_y - 1,
                            right: cur_x + s_sz.cx + 2,
                            bottom: cur_y + max_h + 1,
                        };
                    }
                }
                let _ = TextOutW(dc, cur_x, cur_y, w.as_ptr(), w.len() as i32);
                cur_x += s_sz.cx;
            }
        }

        SelectObject(dc, fonts.button as _);
        let close_w = wide_raw("Close");
        let mut b_sz = SIZE { cx: 0, cy: 0 };
        let _ = GetTextExtentPoint32W(dc, close_w.as_ptr(), close_w.len() as i32, &mut b_sz);
        let bx = ((btn_x + btn_w * 0.5) * s - b_sz.cx as f64 * 0.5).round() as i32;
        let by = ((btn_y + btn_h * 0.5) * s - b_sz.cy as f64 * 0.5).round() as i32;
        SetTextColor(dc, colorref(0xFFFBF2));
        let _ = TextOutW(dc, bx, by, close_w.as_ptr(), close_w.len() as i32);

        SelectObject(dc, old_font);
        let _ = GdiFlush();

        for i in 0..px_count {
            dst[i * 4 + 3] = dib.alpha_mask[i];
        }
    }

    layout
}

struct InfoWindowState {
    hwnd: HWND,
    dib: DibBuffer,
    fonts: FontBundle,
    dpi_scale: f64,
    visible: bool,
    opened_at: Instant,
    hover: HoverTarget,
    layout: HitLayout,
    dragging: bool,
    drag_offset_x: i32,
    drag_offset_y: i32,
    win_x: i32,
    win_y: i32,
}

impl InfoWindowState {
    fn hit_test(&self, cx: i32, cy: i32) -> HoverTarget {
        if pt_in_rect(self.layout.close_icon_rect, cx, cy) {
            return HoverTarget::CloseIcon;
        }
        if pt_in_rect(self.layout.close_btn_rect, cx, cy) {
            return HoverTarget::CloseBtn;
        }
        for (idx, &r) in self.layout.link_rects.iter().enumerate() {
            if pt_in_rect(r, cx, cy) {
                return HoverTarget::Link(idx);
            }
        }
        HoverTarget::None
    }

    fn update_dpi_from_window(&mut self) {
        // SAFETY: Queries DPI for valid HWND on Windows 10+.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        let scale = if (72..=480).contains(&dpi) {
            dpi as f64 / 96.0
        } else {
            // SAFETY: Fallback horizontal DPI via screen DC.
            unsafe {
                let sdc = GetDC(null_mut());
                let d = GetDeviceCaps(sdc, LOGPIXELSX as i32);
                ReleaseDC(null_mut(), sdc);
                if d >= 72 { d as f64 / 96.0 } else { 1.0 }
            }
        };
        if (scale - self.dpi_scale).abs() > 0.01 {
            self.dpi_scale = scale;
            self.fonts = FontBundle::create(scale);
        }
    }

    fn present(&mut self) {
        let elapsed = self.opened_at.elapsed().as_secs_f64();
        self.layout = render_info_into_dib(
            &mut self.dib,
            &self.fonts,
            self.dpi_scale,
            elapsed,
            self.hover,
        );
        if self.dib.mem_dc.is_null() {
            return;
        }
        let pt_dst = POINT {
            x: self.win_x,
            y: self.win_y,
        };
        let sz = SIZE {
            cx: self.dib.w as i32,
            cy: self.dib.h as i32,
        };
        let pt_src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: Presents premultiplied BGRA DIB to `self.hwnd` via `UpdateLayeredWindow`.
        unsafe {
            let screen_dc = GetDC(null_mut());
            let _ = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                &pt_dst,
                &sz,
                self.dib.mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(null_mut(), screen_dc);
        }
    }

    fn hide(&mut self) {
        if self.dragging {
            self.dragging = false;
            // SAFETY: Releases mouse capture owned by `self.hwnd`.
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.visible = false;
        self.hover = HoverTarget::None;
        // SAFETY: Stops animation timer and hides popup.
        unsafe {
            let _ = KillTimer(self.hwnd, INFO_TIMER_ID);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn show_centered_on_cursor_monitor(&mut self) {
        self.update_dpi_from_window();
        let w_px = (WIN_LOGICAL_W * self.dpi_scale).round() as i32;
        let h_px = (WIN_LOGICAL_H * self.dpi_scale).round() as i32;
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Queries monitor work area containing cursor.
        unsafe {
            let _ = GetCursorPos(&mut pt);
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
                let rc = mi.rcWork;
                self.win_x = rc.left + ((rc.right - rc.left) - w_px) / 2;
                self.win_y = rc.top + ((rc.bottom - rc.top) - h_px) / 2;
            } else {
                self.win_x = 200;
                self.win_y = 200;
            }
        }
        self.opened_at = Instant::now();
        self.hover = HoverTarget::None;
        self.visible = true;
        self.present();
        // SAFETY: Shows layered popup topmost and starts smooth face-tilt timer.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                self.win_x,
                self.win_y,
                0,
                0,
                SWP_NOSIZE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetTimer(self.hwnd, INFO_TIMER_ID, INFO_TIMER_MS, None);
        }
    }

    fn refresh_hover_from_cursor(&mut self) {
        if !self.visible || self.dragging {
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Converts screen cursor position to `self.hwnd` client coordinates.
        let ok = unsafe { GetCursorPos(&mut pt) != 0 && ScreenToClient(self.hwnd, &mut pt) != 0 };
        if !ok {
            return;
        }
        let next = if pt.x >= 0
            && pt.y >= 0
            && pt.x < self.dib.w as i32
            && pt.y < self.dib.h as i32
        {
            self.hit_test(pt.x, pt.y)
        } else {
            HoverTarget::None
        };
        if next != self.hover {
            self.hover = next;
        }
    }
}

thread_local! {
    static INFO_WIN: RefCell<Option<InfoWindowState>> = const { RefCell::new(None) };
    static INFO_CLASS_REGISTERED: RefCell<bool> = const { RefCell::new(false) };
}

unsafe extern "system" fn info_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam == INFO_TIMER_ID {
                INFO_WIN.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            if st.visible {
                                st.refresh_hover_from_cursor();
                                st.present();
                            }
                        }
                    }
                });
            }
            0
        }
        WM_MOUSEMOVE => {
            let lx = (lparam & 0xFFFF) as i16 as i32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            INFO_WIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.dragging {
                            let mut pt = POINT { x: 0, y: 0 };
                            if GetCursorPos(&mut pt) != 0 {
                                st.win_x = pt.x - st.drag_offset_x;
                                st.win_y = pt.y - st.drag_offset_y;
                                let _ = SetWindowPos(
                                    st.hwnd,
                                    null_mut(),
                                    st.win_x,
                                    st.win_y,
                                    0,
                                    0,
                                    SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                                );
                            }
                        } else {
                            let next = st.hit_test(lx, ly);
                            if next != st.hover {
                                st.hover = next;
                                st.present();
                            }
                        }
                    }
                }
            });
            0
        }
        WM_SETCURSOR => {
            let want_hand = INFO_WIN.with(|cell| {
                let Ok(guard) = cell.try_borrow() else {
                    return false;
                };
                guard
                    .as_ref()
                    .map(|st| st.hover != HoverTarget::None)
                    .unwrap_or(false)
            });
            let cur = LoadCursorW(null_mut(), if want_hand { IDC_HAND } else { IDC_ARROW });
            if !cur.is_null() {
                SetCursor(cur);
                return 1;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_LBUTTONDOWN => {
            let lx = (lparam & 0xFFFF) as i16 as i32;
            let ly = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let mut clicked_url: Option<&'static str> = None;
            INFO_WIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        match st.hit_test(lx, ly) {
                            HoverTarget::CloseIcon | HoverTarget::CloseBtn => st.hide(),
                            HoverTarget::Link(idx) => clicked_url = LINK_URLS.get(idx).copied(),
                            HoverTarget::None => {
                                if pt_in_rect(st.layout.card_rect, lx, ly) {
                                    let mut pt = POINT { x: 0, y: 0 };
                                    let mut rc: RECT = zeroed();
                                    if GetCursorPos(&mut pt) != 0
                                        && GetWindowRect(st.hwnd, &mut rc) != 0
                                    {
                                        st.win_x = rc.left;
                                        st.win_y = rc.top;
                                        st.drag_offset_x = pt.x - rc.left;
                                        st.drag_offset_y = pt.y - rc.top;
                                        st.dragging = true;
                                        let _ = SetCapture(st.hwnd);
                                    }
                                }
                            }
                        }
                    }
                }
            });
            if let Some(url) = clicked_url {
                open_url(url);
            }
            0
        }
        WM_LBUTTONUP => {
            INFO_WIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        if st.dragging {
                            st.dragging = false;
                            let _ = ReleaseCapture();
                        }
                    }
                }
            });
            0
        }
        WM_RBUTTONUP => {
            INFO_WIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.hide();
                    }
                }
            });
            0
        }
        WM_KEYDOWN => {
            if wparam == VK_ESCAPE_CODE {
                INFO_WIN.with(|cell| {
                    if let Ok(mut guard) = cell.try_borrow_mut() {
                        if let Some(st) = guard.as_mut() {
                            st.hide();
                        }
                    }
                });
                return 0;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            INFO_WIN.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(st) = guard.as_mut() {
                        st.hide();
                    }
                }
            });
            0
        }
        WM_DESTROY => 0,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn open_info_window() {
    let already_exists = INFO_WIN.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            if let Some(st) = guard.as_mut() {
                st.show_centered_on_cursor_monitor();
                return true;
            }
        }
        false
    });
    if already_exists {
        return;
    }

    let cls_name = wide_null("CakeCursorInfoWnd");
    let title = wide_null("CakeCursor Info");

    // SAFETY: Registers window class once and creates a layered topmost popup window on UI thread.
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(null());
        INFO_CLASS_REGISTERED.with(|reg| {
            let mut r = reg.borrow_mut();
            if !*r {
                let wc = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(info_wnd_proc),
                    cbClsExtra: 0,
                    cbWndExtra: 0,
                    hInstance: hinst,
                    hIcon: null_mut(),
                    hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                    hbrBackground: null_mut(),
                    lpszMenuName: null(),
                    lpszClassName: cls_name.as_ptr(),
                };
                RegisterClassW(&wc);
                *r = true;
            }
        });
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            WIN_LOGICAL_W as i32,
            WIN_LOGICAL_H as i32,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    };
    if hwnd.is_null() {
        return;
    }

    let mut st = InfoWindowState {
        hwnd,
        dib: DibBuffer::new(WIN_LOGICAL_W as u32, WIN_LOGICAL_H as u32),
        fonts: FontBundle::create(1.0),
        dpi_scale: 1.0,
        visible: false,
        opened_at: Instant::now(),
        hover: HoverTarget::None,
        layout: HitLayout::default(),
        dragging: false,
        drag_offset_x: 0,
        drag_offset_y: 0,
        win_x: 200,
        win_y: 200,
    };
    st.show_centered_on_cursor_monitor();

    INFO_WIN.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            *guard = Some(st);
        }
    });
}

pub fn destroy_info_window() {
    let hwnd_opt = INFO_WIN.with(|cell| {
        let Ok(mut guard) = cell.try_borrow_mut() else {
            return None;
        };
        guard.take().map(|mut st| {
            st.hide();
            st.hwnd
        })
    });
    if let Some(hwnd) = hwnd_opt {
        // SAFETY: Called outside `INFO_WIN` borrow during clean app shutdown.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

pub fn verify_and_render_preview(preview_out: Option<&str>) -> Result<(), String> {
    let dpi_scale = 1.5;
    let fonts = FontBundle::create(dpi_scale);
    let mut dib = DibBuffer::new(
        (WIN_LOGICAL_W * dpi_scale).round() as u32,
        (WIN_LOGICAL_H * dpi_scale).round() as u32,
    );
    let layout = render_info_into_dib(&mut dib, &fonts, dpi_scale, 0.35, HoverTarget::Link(0));
    for (idx, r) in layout.link_rects.iter().enumerate() {
        if r.right <= r.left + 20 || r.bottom <= r.top + 8 {
            return Err(format!(
                "Info popup hyperlink #{idx} ({}) invalid rect",
                LINK_URLS[idx]
            ));
        }
    }
    if let Some(out_path) = preview_out {
        let w = dib.w;
        let h = dib.h;
        let mut sheet = Canvas2d::new(w, h);
        sheet.begin_path();
        sheet.move_to(0.0, 0.0);
        sheet.line_to(w as f64, 0.0);
        sheet.line_to(w as f64, h as f64);
        sheet.line_to(0.0, h as f64);
        sheet.close_path();
        sheet.set_fill_style(Rgba::from_hex(0x181E2C));
        sheet.fill();

        // SAFETY: `dib.bits` holds `w * h * 4` premultiplied BGRA bytes.
        let src_bgra = unsafe { std::slice::from_raw_parts(dib.bits, (w * h * 4) as usize) };
        let dst_rgba = sheet.pixmap.data_mut();
        for i in 0..(w * h) as usize {
            let sb = src_bgra[i * 4] as u32;
            let sg = src_bgra[i * 4 + 1] as u32;
            let sr = src_bgra[i * 4 + 2] as u32;
            let sa = src_bgra[i * 4 + 3] as u32;
            let inv = 255 - sa;
            let dr = dst_rgba[i * 4] as u32;
            let dg = dst_rgba[i * 4 + 1] as u32;
            let db = dst_rgba[i * 4 + 2] as u32;
            dst_rgba[i * 4] = (sr + (dr * inv + 127) / 255).min(255) as u8;
            dst_rgba[i * 4 + 1] = (sg + (dg * inv + 127) / 255).min(255) as u8;
            dst_rgba[i * 4 + 2] = (sb + (db * inv + 127) / 255).min(255) as u8;
            dst_rgba[i * 4 + 3] = 255;
        }
        sheet
            .pixmap
            .save_png(out_path)
            .map_err(|e| format!("Failed to save Info popup preview PNG: {e}"))?;
    }
    Ok(())
}
