//! Redesigned 4-tab Settings Popup (`Characters` / `Toys` / `Settings` / `Credit`) for CakeCursor.
//!
//! Styled directly after the warm cream Info card (`#FFFBF2` bg, `#F5EDE0` cards, `#5C3B22` accent),
//! featuring a clean Master-Detail 2-column Characters view, 100% original procedurally generated
//! colored-pencil checkboxes & sliders, a live animated 3/4 walking `BipedRig` preview, live 3D
//! `YarnBall` model icons on the Toys tab, hook-free Pause Shortcut capture on Settings, and the
//! animated Gaetteok & Doknyang duo on Credit.

use std::cell::RefCell;
use std::f64::consts::{FRAC_PI_2, PI, TAU};
use std::mem::{size_of, zeroed};
use std::ptr::{null, null_mut};
use std::time::Instant;

use cake_cursor::anim_store::CustomAnimPack;
use cake_cursor::canvas::{Canvas2d, Rgba};
use cake_cursor::character::{
    Accessory, BellStyle, CharacterId, CharacterSlotConfig, HK_MOD_ALT, HK_MOD_CONTROL,
    HK_MOD_SHIFT, OutlineStyle, PauseHotkey, ToyKind, ToySet, WingStyle,
};
use cake_cursor::clips::{BuddyClips, ClipId};
use cake_cursor::rig::{BipedRig, DrawOpts};
use cake_cursor::yarn::YarnBall;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER,
    BLENDFUNCTION, CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW,
    DIB_RGB_COLORS, DEFAULT_CHARSET, DEFAULT_PITCH, DeleteDC, DeleteObject, FF_SWISS, FW_BOLD,
    FW_NORMAL, FW_SEMIBOLD, GdiFlush, GetDC, GetDeviceCaps, GetMonitorInfoW, GetTextExtentPoint32W,
    HBITMAP, HDC, HFONT, LOGPIXELSX, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    OUT_TT_PRECIS, ReleaseDC, ScreenToClient, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    TextOutW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos,
    GetWindowRect, IDC_ARROW, IDC_HAND, KillTimer, LoadCursorW, PostMessageW, RegisterClassW,
    SW_HIDE, SW_SHOW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetCursor,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, ULW_ALPHA, UpdateLayeredWindow,
    WM_CLOSE, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_SETCURSOR,
    WM_SYSKEYDOWN, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_POPUP,
};

#[link(name = "user32")]
extern "system" {
    fn SetCapture(hwnd: HWND) -> HWND;
    fn ReleaseCapture() -> i32;
    fn GetKeyState(n_virt_key: i32) -> i16;
}

const WIN_LOGICAL_W: f64 = 684.0;
const WIN_LOGICAL_H: f64 = 564.0;
const PAD_L: f64 = 18.0;
const PAD_R: f64 = 18.0;
const PAD_T: f64 = 16.0;
const PAD_B: f64 = 22.0;
const CARD_W: f64 = WIN_LOGICAL_W - PAD_L - PAD_R; // 648.0
const CARD_H: f64 = WIN_LOGICAL_H - PAD_T - PAD_B; // 526.0

const SETTINGS_TIMER_ID: usize = 92;
const SETTINGS_TIMER_MS: u32 = 33; // ~30 FPS for silky live walking preview & Credit duo tilt
const VK_ESCAPE_CODE: usize = 0x1B;

pub const WM_APP_SETTINGS_ACTION: u32 = 0x8000 + 47;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    Character = 0,
    Toy = 1,
    Settings = 2,
    Info = 3,
}

impl SettingsTab {
    pub const ALL: [SettingsTab; 4] = [
        SettingsTab::Character,
        SettingsTab::Toy,
        SettingsTab::Settings,
        SettingsTab::Info,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SettingsTab::Character => "Characters",
            SettingsTab::Toy => "Toys",
            SettingsTab::Settings => "Settings",
            SettingsTab::Info => "Credit",
        }
    }
}

/// Snapshot of application settings mirrored inside the Settings Popup.
#[derive(Clone, Copy, Debug)]
pub struct SettingsSnapshot {
    pub slots: [CharacterSlotConfig; 4],
    pub active_toys: ToySet,
    pub volume_pct: u32, // 0, 25, 50, 75, 100
    pub transparent_while_typing: bool,
    pub fade_on_cursor_hover: bool,
    pub pause_hotkey: PauseHotkey,
    pub paused: bool,
}

/// Actions emitted from Settings Popup UI to `main.rs` (`AppState`) asynchronously via `PostMessageW`.
#[derive(Clone, Copy, Debug)]
pub enum SettingsAction {
    ToggleCharacterEnabled(usize),
    SetCharacterAccessory(usize, Accessory),
    SetCharacterBell(usize, BellStyle),
    SetCharacterWings(usize, WingStyle),
    SetCharacterOutline(usize, OutlineStyle),
    SetCharacterScale(usize, f64),
    ToggleToy(ToyKind),
    AddAllToys,
    RemoveAllToys,
    SummonAllToysCenter,
    SetVolumePct(u32),
    ToggleTypingFade,
    ToggleHoverFade,
    SetPauseHotkey(PauseHotkey),
    TogglePauseNow,
    OpenEditor,
    OpenLocalFolder,
    CommitSettings,
    RevertSnapshot(SettingsSnapshot),
    ExitProgram,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TextSeg {
    Plain(&'static str),
    Link(&'static str, usize),
}

const LINK_URLS: [&str; 3] = [
    "https://x.com/bitan_builds/",
    "https://github.com/MiroseVenner",
    "https://regenbot.tistory.com/",
];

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

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_raw(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[inline]
fn colorref(rgb_hex: u32) -> u32 {
    let r = (rgb_hex >> 16) & 0xFF;
    let g = (rgb_hex >> 8) & 0xFF;
    let b = rgb_hex & 0xFF;
    (b << 16) | (g << 8) | r
}

fn open_url(url: &str) {
    let op = wide_null("open");
    let target = wide_null(url);
    // SAFETY: Standard Windows Shell URL opener.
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

fn pt_in_rect(r: RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn to_px_rect(x: f64, y: f64, w: f64, h: f64, s: f64) -> RECT {
    RECT {
        left: (x * s).floor() as i32,
        top: (y * s).floor() as i32,
        right: ((x + w) * s).ceil() as i32,
        bottom: ((y + h) * s).ceil() as i32,
    }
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

/// Deterministic fast hash in `[0.0, 1.0)` for organic colored-pencil paper grain.
#[inline]
fn grain_hash(mut n: u32) -> f64 {
    n ^= n >> 16;
    n = n.wrapping_mul(0x7feb_352d);
    n ^= n >> 15;
    n = n.wrapping_mul(0x846c_a68b);
    n ^= n >> 16;
    (n & 0x00FF_FFFF) as f64 / 16_777_216.0
}

/// Draws a 100% original procedurally generated colored-pencil / dry-brush stroke segment
/// from `(x0, y0)` to `(x1, y1)` with natural paper-grain stipple and optional tapering.
fn draw_crayon_segment(
    cv: &mut Canvas2d,
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
    w0: f64,
    w1: f64,
    dry0: f64,
    dry1: f64,
    col_main: Rgba,
    col_grain: Rgba,
    seed: u32,
) {
    let dx = x1 - x0;
    let dy = y1 - y0;
    let len = dx.hypot(dy);
    if len < 0.2 {
        return;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px = -uy;
    let py = ux;

    // Subtle solid core under-stroke so it never looks broken at small sizes
    let core_alpha = (1.0 - (dry0 + dry1) * 0.42).clamp(0.18, 0.78) as f32;
    cv.save();
    cv.set_round_caps_joins();
    cv.set_stroke_style(Rgba::rgba(col_main.r, col_main.g, col_main.b, core_alpha));
    cv.set_line_width(((w0 + w1) * 0.34).max(0.75));
    cv.begin_path();
    cv.move_to(x0, y0);
    cv.line_to(x1, y1);
    cv.stroke();

    // Batched organic dry-brush stipple dabs: grouped into 3 alpha/tone buckets
    // so the entire crayon stroke rasterizes in 3 fills instead of hundreds!
    let steps = ((len * 2.2).ceil() as usize).clamp(6, 140);
    let mut bucket_dark: Vec<(f64, f64, f64)> = Vec::with_capacity(steps * 2);
    let mut bucket_mid: Vec<(f64, f64, f64)> = Vec::with_capacity(steps * 2);
    let mut bucket_grain: Vec<(f64, f64, f64)> = Vec::with_capacity(steps);

    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let cx = x0 + dx * t;
        let cy = y0 + dy * t;
        let hw = (w0 + (w1 - w0) * t) * 0.5;
        let dry = (dry0 + (dry1 - dry0) * t).clamp(0.0, 0.92);
        let dabs = if hw > 1.8 { 4 } else { 3 };
        for d in 0..dabs {
            let h0 = grain_hash(seed.wrapping_add((i as u32) * 31 + (d as u32) * 131));
            let h1 = grain_hash(seed.wrapping_add((i as u32) * 73 + (d as u32) * 257));
            let h2 = grain_hash(seed.wrapping_add((i as u32) * 113 + (d as u32) * 389));
            // Higher dryness creates airy chalk/crayon paper gaps especially toward the edges
            let lat = (h0 * 2.0 - 1.0) * hw * (0.95 + dry * 0.45);
            let along = (h1 - 0.5) * 1.1;
            let edge_frac = (lat.abs() / hw.max(0.5)).clamp(0.0, 1.4);
            if h2 < dry * (0.28 + 0.52 * edge_frac) {
                continue;
            }
            let r = (hw * (0.24 + 0.34 * h1)).clamp(0.42, 1.45);
            let gx = cx + px * lat + ux * along;
            let gy = cy + py * lat + uy * along;
            if h1 > 0.68 {
                bucket_grain.push((gx, gy, r));
            } else if edge_frac < 0.55 && h2 > 0.38 {
                bucket_dark.push((gx, gy, r));
            } else {
                bucket_mid.push((gx, gy, r));
            }
        }
    }

    let dry_avg = ((dry0 + dry1) * 0.5).clamp(0.0, 0.92);
    let draw_bucket = |c: &mut Canvas2d, pts: &[(f64, f64, f64)], col: Rgba, alpha: f32| {
        if pts.is_empty() {
            return;
        }
        c.set_fill_style(Rgba::rgba(col.r, col.g, col.b, alpha));
        c.begin_path();
        for &(gx, gy, r) in pts {
            // Fast 6-vertex organic pebble/circle subpath (avoids 4-cubic overhead per stipple dot)
            c.move_to(gx + r, gy);
            c.line_to(gx + r * 0.5, gy + r * 0.866);
            c.line_to(gx - r * 0.5, gy + r * 0.866);
            c.line_to(gx - r, gy);
            c.line_to(gx - r * 0.5, gy - r * 0.866);
            c.line_to(gx + r * 0.5, gy - r * 0.866);
            c.close_path();
        }
        c.fill();
    };

    let a_dark = (0.90 * (1.0 - dry_avg * 0.22)).clamp(0.35, 0.96) as f32;
    let a_mid = (0.58 * (1.0 - dry_avg * 0.25)).clamp(0.24, 0.72) as f32;
    let a_grain = (0.72 * (1.0 - dry_avg * 0.25)).clamp(0.26, 0.86) as f32;
    draw_bucket(cv, &bucket_mid, col_main, a_mid);
    draw_bucket(cv, &bucket_grain, col_grain, a_grain);
    draw_bucket(cv, &bucket_dark, col_main, a_dark);
    cv.restore();
}

/// Draws a crisp square checkbox with a 100% original procedurally stippled colored-pencil checkmark
/// bursting boldly out the top-right (inspired by hand-drawn dry-brush crayon checks!).
fn draw_crayon_checkbox(
    cv: &mut Canvas2d,
    x: f64,
    y: f64,
    sz: f64,
    checked: bool,
    hovered: bool,
    seed: u32,
) {
    // Crisp warm-white square box with thin espresso-ink border
    cv.begin_path();
    cv.move_to(x, y);
    cv.line_to(x + sz, y);
    cv.line_to(x + sz, y + sz);
    cv.line_to(x, y + sz);
    cv.close_path();
    cv.set_fill_style(Rgba::from_hex(if hovered {
        0xF7ECE0
    } else {
        0xFFFDF8
    }));
    cv.fill();
    cv.set_stroke_style(Rgba::from_hex(if hovered {
        0x6B4A2E
    } else {
        0x362C24
    }));
    cv.set_line_width(1.25);
    cv.stroke();

    if checked {
        // Arm 1: bold entry slightly outside left edge -> sharp vertex near bottom-left-center
        let p0 = (x - sz * 0.08, y + sz * 0.42);
        let p1 = (x + sz * 0.37, y + sz * 0.84);
        // Arm 2: dynamic upward colored-pencil sweep extending past top-right corner of the box!
        let p2 = (x + sz * 1.18, y - sz * 0.32);

        let ink_dark = Rgba::from_hex(0x28211C);
        let ink_soft = Rgba::from_hex(0x4A3C32);
        draw_crayon_segment(
            cv,
            p0.0,
            p0.1,
            p1.0,
            p1.1,
            sz * 0.22,
            sz * 0.20,
            0.08,
            0.18,
            ink_dark,
            ink_soft,
            seed.wrapping_mul(17) ^ 0xA511,
        );
        draw_crayon_segment(
            cv,
            p1.0,
            p1.1,
            p2.0,
            p2.1,
            sz * 0.21,
            sz * 0.14,
            0.14,
            0.54,
            ink_dark,
            ink_soft,
            seed.wrapping_mul(37) ^ 0x5C33,
        );
    }
}

/// Draws a colored-pencil textured slider:
/// - Left of handle: rich dark brown (`#5C3B22`)
/// - Right of handle: soft light brown (`#D8C2A8`)
/// - Handle: light gray circle (`#D4D7DD`) with crisp white outline (`#FFFFFF`)!
fn draw_crayon_slider(
    cv: &mut Canvas2d,
    x0: f64,
    x1: f64,
    cy: f64,
    frac: f64,
    steps: usize,
    hovered: bool,
    dragging: bool,
    seed: u32,
) {
    let frac = frac.clamp(0.0, 1.0);
    let hx = x0 + (x1 - x0) * frac;

    // Subtle step notch ticks under the crayon track
    if steps >= 2 {
        cv.set_fill_style(Rgba::rgba(130, 108, 86, 0.36));
        for i in 0..steps {
            let tx = x0 + (x1 - x0) * (i as f64 / (steps - 1) as f64);
            cv.begin_path();
            cv.arc(tx, cy + 7.0, 1.15, 0.0, TAU);
            cv.fill();
        }
    }

    // Right unfilled crayon track (light brown)
    if x1 - hx > 1.0 {
        draw_crayon_segment(
            cv,
            hx,
            cy,
            x1,
            cy,
            4.8,
            4.6,
            0.22,
            0.28,
            Rgba::from_hex(0xD6BEA2),
            Rgba::from_hex(0xE2CEB6),
            seed ^ 0x2299,
        );
    }
    // Left filled crayon track (dark rich brown)
    if hx - x0 > 1.0 {
        draw_crayon_segment(
            cv,
            x0,
            cy,
            hx,
            cy,
            5.2,
            5.0,
            0.16,
            0.20,
            Rgba::from_hex(0x5C3B22),
            Rgba::from_hex(0x744D2F),
            seed ^ 0x7711,
        );
    }

    // Circular handle: subtle shadow + crisp white outline + light gray fill
    let r_out = if dragging || hovered { 8.4 } else { 7.8 };
    let r_in = r_out - 2.1;
    cv.begin_path();
    cv.arc(hx, cy + 1.3, r_out + 0.5, 0.0, TAU);
    cv.set_fill_style(Rgba::rgba(35, 25, 18, 0.22));
    cv.fill();

    cv.begin_path();
    cv.arc(hx, cy, r_out, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xFFFFFF));
    cv.fill();

    cv.begin_path();
    cv.arc(hx, cy, r_in, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(if dragging {
        0xBCC1CA
    } else if hovered {
        0xC8CDD6
    } else {
        0xD5D8DF
    }));
    cv.fill();

    // Subtle soft highlight inside the light-gray handle
    cv.begin_path();
    cv.arc(hx - 1.5, cy - 1.6, r_in * 0.36, 0.0, TAU);
    cv.set_fill_style(Rgba::rgba(255, 255, 255, 0.52));
    cv.fill();
}

/// Draws cute Gaetteok (ivory-cream floppy-eared puppy with soft gray collar) centered at `(cx, cy)`.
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
        cv.set_fill_style(Rgba::from_hex(0xE8DDD0));
        cv.fill();
        cv.restore();
    }
    cv.begin_path();
    cv.ellipse(0.0, 0.0, 21.0, 17.5, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xE8DDD0));
    cv.fill();

    // Floppy ivory-cream puppy ears
    for &(ex, ey, rx, ry, rot) in &[
        (-19.5_f64, 1.0_f64, 9.0_f64, 11.8_f64, 0.42_f64),
        (19.5_f64, 1.0_f64, 9.0_f64, 11.8_f64, -0.42_f64),
    ] {
        cv.save();
        cv.translate(ex, ey);
        cv.rotate(rot);
        cv.begin_path();
        cv.ellipse(0.0, 0.0, rx, ry, 0.0, TAU);
        cv.set_fill_style(Rgba::from_hex(0xF6EDE7));
        cv.fill();
        cv.restore();
    }

    // Main mochi head (`#FDF7F4`)
    cv.begin_path();
    cv.ellipse(0.0, 0.0, 18.2, 14.8, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xFDF7F4));
    cv.fill();

    // Soft light-gray collar hint
    cv.begin_path();
    cv.move_to(-8.0, 14.0);
    cv.line_to(8.0, 14.0);
    cv.set_stroke_style(Rgba::from_hex(0xB4B8C0));
    cv.set_line_width(3.4);
    cv.stroke();

    // Wide-set dot eyes + flat bar mouth (`—`)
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

/// Draws cute Doknyang (charcoal cat with broad triangular rounded cat ears, viewer-left gently bent tip,
/// red collar & tiny gold bell!) centered at `(cx, cy)` — updated to match the 3D model's wide cat ears!
fn draw_doknyang_face(cv: &mut Canvas2d, cx: f64, cy: f64, tilt_rad: f64, blink_y: f64) {
    cv.save();
    cv.translate(cx, cy);
    cv.rotate(-tilt_rad);
    cv.set_round_caps_joins();

    // Broad triangular cat-ear silhouette matching Doknyang's actual 3D model (wide upright right ear + distinct outward-folded left ear tip!)
    let draw_ear_paths = |c: &mut Canvas2d| {
        // Right ear (viewer right): broad upright rounded cat ear
        c.begin_path();
        c.move_to(3.6, -10.5);
        c.quadratic_curve_to(8.0, -25.2, 12.6, -24.8);
        c.quadratic_curve_to(17.8, -24.2, 17.8, -5.0);
        c.close_path();

        // Left ear (viewer left): matching wide cat ear with distinct outward-bent top flap!
        c.move_to(-3.6, -10.5);
        c.quadratic_curve_to(-7.4, -22.2, -13.2, -22.0);
        c.quadratic_curve_to(-22.2, -21.8, -22.6, -17.6);
        c.quadratic_curve_to(-22.8, -13.6, -16.2, -13.4);
        c.quadratic_curve_to(-17.8, -9.6, -17.8, -5.0);
        c.close_path();
    };

    // Sticker outline halo behind ears + head
    cv.set_fill_style(Rgba::from_hex(0xE8DDD0));
    cv.set_stroke_style(Rgba::from_hex(0xE8DDD0));
    cv.set_line_width(5.6);
    draw_ear_paths(cv);
    cv.fill();
    cv.stroke();
    cv.begin_path();
    cv.ellipse(0.0, 1.5, 21.0, 17.6, 0.0, TAU);
    cv.fill();

    // Charcoal broad cat ears & plump round head
    cv.set_fill_style(Rgba::from_hex(0x212329));
    draw_ear_paths(cv);
    cv.fill();
    cv.begin_path();
    cv.ellipse(0.0, 1.5, 18.4, 15.0, 0.0, TAU);
    cv.fill();

    // Soft dark recessed inner ear hollows + subtle fold crease on viewer-left bent tip
    cv.set_fill_style(Rgba::from_hex(0x13151A));
    cv.begin_path();
    cv.move_to(7.8, -11.8);
    cv.quadratic_curve_to(10.8, -20.0, 12.6, -19.6);
    cv.quadratic_curve_to(14.5, -19.2, 14.2, -9.8);
    cv.close_path();
    cv.fill();

    cv.begin_path();
    cv.move_to(-7.8, -11.8);
    cv.quadratic_curve_to(-10.2, -16.8, -13.6, -15.6);
    cv.quadratic_curve_to(-14.6, -13.0, -13.8, -10.0);
    cv.close_path();
    cv.fill();

    cv.set_stroke_style(Rgba::from_hex(0x6C748A));
    cv.set_line_width(1.1);
    cv.begin_path();
    cv.move_to(-9.5, -17.0);
    cv.quadratic_curve_to(-13.8, -17.4, -17.6, -15.8);
    cv.stroke();

    // Crimson red collar hint + small gleaming gold bell
    cv.begin_path();
    cv.move_to(-8.0, 15.6);
    cv.line_to(8.0, 15.6);
    cv.set_stroke_style(Rgba::from_hex(0xC62626));
    cv.set_line_width(3.4);
    cv.stroke();

    cv.begin_path();
    cv.arc(0.0, 18.0, 2.6, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xF2BE2C));
    cv.fill();
    cv.set_stroke_style(Rgba::from_hex(0x9E6710));
    cv.set_line_width(0.8);
    cv.stroke();
    cv.begin_path();
    cv.arc(-0.7, 17.2, 0.75, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0xFFF6C8));
    cv.fill();
    cv.begin_path();
    cv.arc(0.0, 18.9, 0.55, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(0x4E2E06));
    cv.fill();

    // Glossy dark eyes with subtle rim & specular shine
    for ex in [-8.2_f64, 8.2_f64] {
        cv.begin_path();
        cv.ellipse(ex, 2.2, 3.1, (3.1 * blink_y).max(0.5), 0.0, TAU);
        cv.set_fill_style(Rgba::from_hex(0x0E0F13));
        cv.fill();
        cv.set_stroke_style(Rgba::from_hex(0x5E6578));
        cv.set_line_width(0.95);
        cv.stroke();
        if blink_y > 0.35 {
            cv.begin_path();
            cv.arc(ex - 1.0, 1.1, 0.95, 0.0, TAU);
            cv.set_fill_style(Rgba::rgba(255, 255, 255, 0.80));
            cv.fill();
        }
    }
    // Signature `:3` cat mouth
    cv.set_stroke_style(Rgba::from_hex(0x8A92A6));
    cv.set_line_width(1.35);
    cv.begin_path();
    cv.arc(-2.0, 5.8, 2.0, 0.1 * PI, 0.9 * PI);
    cv.stroke();
    cv.begin_path();
    cv.arc(2.0, 5.8, 2.0, 0.1 * PI, 0.9 * PI);
    cv.stroke();

    cv.restore();
}

fn duo_face_anim(t: f64) -> (f64, f64) {
    let tilt = (t * 1.45).sin() * 0.07;
    let cyc = t % 3.4;
    let blink_y = if cyc > 3.18 {
        let u = ((cyc - 3.18) / 0.22).clamp(0.0, 1.0);
        let shut = (u * PI).sin();
        (1.0 - shut * 0.88).max(0.12)
    } else {
        1.0
    };
    (tilt, blink_y)
}

struct FontBundle {
    title: HFONT,
    tab: HFONT,
    tab_active: HFONT,
    sec_hdr: HFONT,
    tbl_hdr: HFONT,
    body: HFONT,
    body_bold: HFONT,
    small: HFONT,
    link: HFONT,
    link_hover: HFONT,
    button: HFONT,
    char_name: HFONT,
    char_name_muted: HFONT,
    char_name_lg: HFONT,
}

impl FontBundle {
    fn create(dpi_scale: f64) -> Self {
        let face = wide_null("Malgun Gothic");
        let make = |px_logical: f64, weight: i32, underline: u32| -> HFONT {
            let h = -((px_logical * dpi_scale).round().max(10.0) as i32);
            // SAFETY: Valid null-terminated font name passed to Win32 `CreateFontW`.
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
            title: make(20.0, FW_BOLD as i32, 0),
            tab: make(14.0, FW_SEMIBOLD as i32, 0),
            tab_active: make(14.0, FW_BOLD as i32, 0),
            sec_hdr: make(13.5, FW_BOLD as i32, 0),
            tbl_hdr: make(12.5, FW_BOLD as i32, 0),
            body: make(13.0, FW_NORMAL as i32, 0),
            body_bold: make(13.0, FW_BOLD as i32, 0),
            small: make(11.5, FW_NORMAL as i32, 0),
            link: make(13.5, FW_SEMIBOLD as i32, 0),
            link_hover: make(13.5, FW_SEMIBOLD as i32, 1),
            button: make(12.5, FW_SEMIBOLD as i32, 0),
            char_name: make(16.0, FW_BOLD as i32, 0),
            char_name_muted: make(16.0, FW_NORMAL as i32, 0),
            char_name_lg: make(18.0, FW_BOLD as i32, 0),
        }
    }

    fn destroy(&mut self) {
        // SAFETY: Frees owned GDI `HFONT` handles once.
        unsafe {
            for f in [
                &mut self.title,
                &mut self.tab,
                &mut self.tab_active,
                &mut self.sec_hdr,
                &mut self.tbl_hdr,
                &mut self.body,
                &mut self.body_bold,
                &mut self.small,
                &mut self.link,
                &mut self.link_hover,
                &mut self.button,
                &mut self.char_name,
                &mut self.char_name_muted,
                &mut self.char_name_lg,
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
        // SAFETY: Restores previous bitmap before freeing GDI objects.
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HitId {
    None,
    CloseIcon,
    Tab(usize),
    CharSelect(usize),
    CharEnable(usize),
    CharAcc(usize, u8),   // Doknyang: 0=None,1=Santa,2=Eyeball,3=Teeth; Gaetteok: 0=None,1=Santa,2=Sprout,3=Eyeball
    CharWings(usize, u8), // 0=None, 1=White, 2=Black
    CharBell(usize, u8),  // 0=None, 1=Silver, 2=Gold, 3=Necktie (Doknyang only)
    CharOutline(usize, u8), // 0=White, 1=Black, 2=Theme, 3=None
    CharSizeSlider(usize),
    ToyCard(usize),
    ToyAddAll,
    ToyRemoveAll,
    ToySummonCenter,
    VolumeSlider,
    TypingFadeCheck,
    HoverFadeCheck,
    PauseHotkeyBox,
    PauseBadgeBtn,
    OpenEditorBtn,
    OpenFolderBtn,
    ExitBtn,
    CancelBtn,
    ConfirmBtn,
    InfoLink(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SliderDrag {
    None,
    CharSize(usize),
    Volume,
}

#[derive(Clone, Copy)]
struct SliderBarGeom {
    x0_px: f64,
    x1_px: f64,
}

impl Default for SliderBarGeom {
    fn default() -> Self {
        Self {
            x0_px: 0.0,
            x1_px: 1.0,
        }
    }
}

struct HitLayout {
    card_rect: RECT,
    items: Vec<(RECT, HitId)>,
    char_size_sliders: [SliderBarGeom; 4],
    volume_slider: SliderBarGeom,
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
            items: Vec::new(),
            char_size_sliders: [SliderBarGeom::default(); 4],
            volume_slider: SliderBarGeom::default(),
        }
    }
}

impl HitLayout {
    fn push(&mut self, rect: RECT, id: HitId) {
        self.items.push((rect, id));
    }

    fn hit_test(&self, x: i32, y: i32) -> HitId {
        for &(r, id) in self.items.iter().rev() {
            if pt_in_rect(r, x, y) {
                return id;
            }
        }
        HitId::None
    }
}

/// Draw crisp centered or left-aligned GDI text helper.
unsafe fn draw_text_gdi(
    dc: HDC,
    font: HFONT,
    rgb_hex: u32,
    text: &str,
    x: i32,
    y: i32,
    align_center: bool,
) -> SIZE {
    SelectObject(dc, font as _);
    SetTextColor(dc, colorref(rgb_hex));
    let w = wide_raw(text);
    let mut sz = SIZE { cx: 0, cy: 0 };
    let _ = GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
    let tx = if align_center {
        x - sz.cx / 2
    } else {
        x
    };
    let _ = TextOutW(dc, tx, y, w.as_ptr(), w.len() as i32);
    sz
}

fn compute_static_key(
    snap: &SettingsSnapshot,
    tab: SettingsTab,
    dpi_scale: f64,
    hover: HitId,
    preview_slot: usize,
    slider_drag: SliderDrag,
    capturing_hotkey: bool,
    theme_hex: u32,
) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |v: u64| {
        h ^= v;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    mix(tab as u64);
    for sc in &snap.slots {
        mix(sc.enabled as u64);
        mix(sc.accessory as u64);
        mix(sc.bell_style as u64);
        mix(sc.wings as u64);
        mix(sc.outline_style as u64);
        mix((sc.scale * 1000.0).round() as u64);
    }
    mix(snap.active_toys.mask as u64);
    mix(snap.volume_pct as u64);
    mix(snap.transparent_while_typing as u64);
    mix(snap.fade_on_cursor_hover as u64);
    mix(snap.pause_hotkey.modifiers as u64);
    mix(snap.pause_hotkey.vk as u64);
    mix(snap.paused as u64);
    mix(preview_slot as u64);
    mix(capturing_hotkey as u64);
    mix((dpi_scale * 1000.0).round() as u64);
    mix(theme_hex as u64);
    let hover_code: u64 = match hover {
        HitId::None => 0,
        HitId::CloseIcon => 1,
        HitId::Tab(i) => 10 + i as u64,
        HitId::CharSelect(i) => 20 + i as u64,
        HitId::CharEnable(i) => 30 + i as u64,
        HitId::CharAcc(r, a) => 40 + (r as u64) * 8 + a as u64,
        HitId::CharBell(r, b) => 200 + (r as u64) * 8 + b as u64,
        HitId::CharWings(r, w) => 240 + (r as u64) * 4 + w as u64,
        HitId::CharOutline(r, o) => 90 + (r as u64) * 8 + o as u64,
        HitId::CharSizeSlider(r) => 130 + r as u64,
        HitId::ToyCard(i) => 140 + i as u64,
        HitId::ToyAddAll => 160,
        HitId::ToyRemoveAll => 161,
        HitId::ToySummonCenter => 162,
        HitId::VolumeSlider => 163,
        HitId::TypingFadeCheck => 164,
        HitId::HoverFadeCheck => 165,
        HitId::PauseHotkeyBox => 166,
        HitId::PauseBadgeBtn => 167,
        HitId::OpenEditorBtn => 168,
        HitId::OpenFolderBtn => 169,
        HitId::ExitBtn => 170,
        HitId::CancelBtn => 171,
        HitId::ConfirmBtn => 172,
        HitId::InfoLink(i) => 180 + i as u64,
    };
    mix(hover_code);
    let drag_code: u64 = match slider_drag {
        SliderDrag::None => 0,
        SliderDrag::CharSize(r) => 10 + r as u64,
        SliderDrag::Volume => 20,
    };
    mix(drag_code);
    h
}

/// Copies premultiplied BGRA sub-rect `[px0..px0+pw, py0..py0+ph]` from `src_bgra` (stride `full_w * 4`)
/// into `anim_canvas.pixmap` (premultiplied RGBA) so animated overlays start from the pristine cached UI backdrop.
fn seed_anim_canvas_from_static(
    anim_canvas: &mut Canvas2d,
    src_bgra: &[u8],
    full_w: usize,
    px0: usize,
    py0: usize,
    pw: usize,
    ph: usize,
) {
    anim_canvas.clear();
    anim_canvas.ensure_size(pw as u32, ph as u32);
    let dst = anim_canvas.pixmap.data_mut();
    for ly in 0..ph {
        let s_row = ((py0 + ly) * full_w + px0) * 4;
        let d_row = ly * pw * 4;
        for lx in 0..pw {
            let si = s_row + lx * 4;
            let di = d_row + lx * 4;
            dst[di] = src_bgra[si + 2]; // R
            dst[di + 1] = src_bgra[si + 1]; // G
            dst[di + 2] = src_bgra[si]; // B
            dst[di + 3] = src_bgra[si + 3]; // A
        }
    }
}

/// Blits `anim_canvas.pixmap` (premultiplied RGBA) directly into DIB memory `dst_bgra` (premultiplied BGRA)
/// at `[px0..px0+pw, py0..py0+ph]` without touching any pixels outside the animated sub-rect.
fn blit_anim_canvas_into_dib(
    anim_canvas: &Canvas2d,
    dst_bgra: &mut [u8],
    full_w: usize,
    px0: usize,
    py0: usize,
    pw: usize,
    ph: usize,
) {
    let src = anim_canvas.pixmap.data();
    for ly in 0..ph {
        let s_row = ly * pw * 4;
        let d_row = ((py0 + ly) * full_w + px0) * 4;
        for lx in 0..pw {
            let si = s_row + lx * 4;
            let di = d_row + lx * 4;
            dst_bgra[di] = src[si + 2]; // B
            dst_bgra[di + 1] = src[si + 1]; // G
            dst_bgra[di + 2] = src[si]; // R
            dst_bgra[di + 3] = src[si + 3]; // A
        }
    }
}

/// Shared sub-rect layout constants so static backdrop rendering and animated sub-rect overlays match to the sub-pixel.
const CONTENT_X0: f64 = PAD_L + 22.0;
const CONTENT_W: f64 = CARD_W - 44.0; // 604.0
const HEADER_DIV_Y: f64 = PAD_T + 54.0;
const CONTENT_Y0: f64 = HEADER_DIV_Y + 16.0;
const CHAR_LEFT_W: f64 = 216.0;
const CHAR_COL_GAP: f64 = 14.0;
const CHAR_STAGE_X: f64 = CONTENT_X0 + CHAR_LEFT_W + CHAR_COL_GAP + 16.0;
const CHAR_STAGE_Y: f64 = CONTENT_Y0 + 14.0;
const CHAR_STAGE_W: f64 = 128.0;
const CHAR_STAGE_H: f64 = 120.0;
const TOY_CARD_GAP: f64 = 12.0;
const TOY_CARD_W: f64 = (CONTENT_W - TOY_CARD_GAP * 2.0) / 3.0;
const TOY_CARD_H: f64 = 112.0;
const TOY_GRID_Y0: f64 = CONTENT_Y0 + 26.0;
const CREDIT_CARD_Y: f64 = CONTENT_Y0 + 6.0;
const CREDIT_FACE_Y: f64 = CREDIT_CARD_Y + 86.0;

fn render_settings_static_into_dib(
    dib: &mut DibBuffer,
    fonts: &FontBundle,
    snap: &SettingsSnapshot,
    tab: SettingsTab,
    dpi_scale: f64,
    hover: HitId,
    preview_slot: usize,
    slider_drag: SliderDrag,
    capturing_hotkey: bool,
) -> HitLayout {
    let s = dpi_scale;
    let w_px = (WIN_LOGICAL_W * s).round().max(64.0) as u32;
    let h_px = (WIN_LOGICAL_H * s).round().max(64.0) as u32;
    dib.resize(w_px, h_px);

    let mut layout = HitLayout::default();
    layout.card_rect = to_px_rect(PAD_L, PAD_T, CARD_W, CARD_H, s);

    // Deferred text draws (painted cleanly after `tiny-skia` vector pass + `copy_premultiplied_bgra_into`)
    struct TextCmd {
        text: String,
        x_log: f64,
        y_log: f64,
        rgb: u32,
        font_kind: u8, // 0=title,1=tab,2=tab_act,3=sec_hdr,4=tbl_hdr,5=body,6=body_bold,7=small,8=btn,9=char_name,10=char_name_muted,11=char_name_lg
        center: bool,
    }
    let mut texts: Vec<TextCmd> = Vec::with_capacity(64);
    let mut add_txt = |text: &str, x_log: f64, y_log: f64, rgb: u32, font_kind: u8, center: bool| {
        texts.push(TextCmd {
            text: text.to_string(),
            x_log,
            y_log,
            rgb,
            font_kind,
            center,
        });
    };

    let cv = &mut dib.canvas;
    cv.clear();
    cv.save();
    cv.scale(s, s);

    // 1) Multi-layered soft drop shadow (matching warm cream card aesthetic)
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

    // 2) Crisp white sticker halo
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

    // 3) Warm cream card (`#FFFBF2`)
    rounded_rect_path(cv, PAD_L, PAD_T, CARD_W, CARD_H, 22.0);
    cv.set_fill_style(Rgba::from_hex(0xFFFBF2));
    cv.fill();
    cv.set_stroke_style(Rgba::from_hex(0xE7D9C6));
    cv.set_line_width(1.2);
    cv.stroke();

    // Content horizontal margins
    let cx0 = PAD_L + 22.0;
    let cw = CARD_W - 44.0; // 604.0

    // 4) Top Slim Underline Tab Bar (Proposal A): 4 equal-width left-aligned tabs + right circular `×`
    let div_y = PAD_T + 54.0;
    cv.begin_path();
    cv.move_to(cx0, div_y);
    cv.line_to(cx0 + cw, div_y);
    cv.set_stroke_style(Rgba::from_hex(0xEADDC9));
    cv.set_line_width(1.1);
    cv.stroke();

    let tab_y = PAD_T + 14.0;
    let tab_w = 104.0;
    let tab_h = 34.0;
    let tab_gap = 6.0;
    for (idx, t_item) in SettingsTab::ALL.iter().enumerate() {
        let tx = cx0 + idx as f64 * (tab_w + tab_gap);
        let active = *t_item == tab;
        let is_hov = hover == HitId::Tab(idx);

        if is_hov && !active {
            rounded_rect_path(cv, tx + 4.0, tab_y + 2.0, tab_w - 8.0, tab_h - 4.0, 9.0);
            cv.set_fill_style(Rgba::from_hex(0xF5EDE0));
            cv.fill();
        }
        if active {
            rounded_rect_path(cv, tx + 10.0, div_y - 2.6, tab_w - 20.0, 2.8, 1.4);
            cv.set_fill_style(Rgba::from_hex(0x5C3B22));
            cv.fill();
        }

        add_txt(
            t_item.label(),
            tx + tab_w * 0.5,
            tab_y + 8.5,
            if active || is_hov { 0x5C3B22 } else { 0x968473 },
            if active { 2 } else { 1 },
            true,
        );
        layout.push(to_px_rect(tx, tab_y, tab_w, tab_h + 6.0, s), HitId::Tab(idx));
    }

    // Far-right circular close (`×`) button
    let xbtn_r = 13.5;
    let xbtn_cx = cx0 + cw - xbtn_r;
    let xbtn_cy = tab_y + tab_h * 0.5;
    cv.begin_path();
    cv.arc(xbtn_cx, xbtn_cy, xbtn_r, 0.0, TAU);
    cv.set_fill_style(Rgba::from_hex(if hover == HitId::CloseIcon {
        0xE8DAC6
    } else {
        0xF5EDE0
    }));
    cv.fill();
    cv.set_round_caps_joins();
    cv.set_stroke_style(Rgba::from_hex(0x5C3B22));
    cv.set_line_width(1.8);
    cv.begin_path();
    cv.move_to(xbtn_cx - 4.0, xbtn_cy - 4.0);
    cv.line_to(xbtn_cx + 4.0, xbtn_cy + 4.0);
    cv.move_to(xbtn_cx + 4.0, xbtn_cy - 4.0);
    cv.line_to(xbtn_cx - 4.0, xbtn_cy + 4.0);
    cv.stroke();
    layout.push(
        to_px_rect(
            xbtn_cx - xbtn_r - 2.0,
            xbtn_cy - xbtn_r - 2.0,
            (xbtn_r + 2.0) * 2.0,
            (xbtn_r + 2.0) * 2.0,
            s,
        ),
        HitId::CloseIcon,
    );

    let cy0 = div_y + 16.0;
    let panel_h = 384.0;

    match tab {
        SettingsTab::Character => {
            // Proposal A (Modified): Master-Detail 2-Column Split
            let left_w = 216.0;
            let col_gap = 14.0;
            let rx0 = cx0 + left_w + col_gap;
            let right_w = cw - left_w - col_gap; // 374.0
            let p_slot = preview_slot.min(3);

            // A) Left Column Card (`#F5EDE0`): Clean 4-row character selector with larger Korean names
            rounded_rect_path(cv, cx0, cy0, left_w, panel_h, 14.0);
            cv.set_fill_style(Rgba::from_hex(0xF5EDE0));
            cv.fill();

            add_txt("Characters", cx0 + 16.0, cy0 + 16.0, 0x846E5A, 4, false);

            let row_x = cx0 + 10.0;
            let row_w = left_w - 20.0; // 196.0
            let row_h = 68.0;
            let row_gap = 10.0;
            let row_y0 = cy0 + 48.0;

            for (row_idx, &ch) in CharacterId::ALL.iter().enumerate() {
                let ry = row_y0 + row_idx as f64 * (row_h + row_gap);
                let scfg = snap.slots[row_idx];
                let selected = row_idx == p_slot;
                let row_hov = hover == HitId::CharSelect(row_idx);

                if selected {
                    rounded_rect_path(cv, row_x, ry, row_w, row_h, 11.0);
                    cv.set_fill_style(Rgba::from_hex(0xFFFBF2));
                    cv.fill();
                    cv.set_stroke_style(Rgba::from_hex(0x5C3B22));
                    cv.set_line_width(1.6);
                    cv.stroke();
                } else if row_hov {
                    rounded_rect_path(cv, row_x, ry, row_w, row_h, 11.0);
                    cv.set_fill_style(Rgba::from_hex(0xFAF3E8));
                    cv.fill();
                    cv.set_stroke_style(Rgba::from_hex(0xE2D4C0));
                    cv.set_line_width(1.0);
                    cv.stroke();
                }

                // Register full-row selection BEFORE checkbox so checkbox hit wins on `.rev()` hit_test
                layout.push(to_px_rect(row_x, ry, row_w, row_h, s), HitId::CharSelect(row_idx));

                let cb_sz = 17.0;
                let en_x = row_x + 14.0;
                let en_y = ry + (row_h - cb_sz) * 0.5;
                draw_crayon_checkbox(
                    cv,
                    en_x,
                    en_y,
                    cb_sz,
                    scfg.enabled,
                    hover == HitId::CharEnable(row_idx),
                    100 + row_idx as u32 * 19,
                );
                layout.push(
                    to_px_rect(en_x - 6.0, en_y - 7.0, cb_sz + 12.0, cb_sz + 14.0, s),
                    HitId::CharEnable(row_idx),
                );

                // Larger crisp Korean character name (no subtitle underneath!)
                add_txt(
                    ch.korean_name(),
                    en_x + cb_sz + 13.0,
                    ry + (row_h - 19.0) * 0.5,
                    if scfg.enabled { 0x2E1F14 } else { 0x968473 },
                    if scfg.enabled { 9 } else { 10 },
                    false,
                );
            }

            // B) Right Column Card (`#F5EDE0`): Focused Single-Character Editor
            rounded_rect_path(cv, rx0, cy0, right_w, panel_h, 14.0);
            cv.set_fill_style(Rgba::from_hex(0xF5EDE0));
            cv.fill();

            let p_ch = CharacterId::ALL[p_slot];
            let p_cfg = snap.slots[p_slot];

            // Live 3/4 walking preview stage backdrop (`#2A3140` rounded square — character painted in fast anim overlay)
            let st_x = CHAR_STAGE_X;
            let st_y = CHAR_STAGE_Y;
            let st_w = CHAR_STAGE_W;
            let st_h = CHAR_STAGE_H;
            rounded_rect_path(cv, st_x, st_y, st_w, st_h, 12.0);
            cv.set_fill_style(Rgba::from_hex(0x2A3140));
            cv.fill();

            // Right of preview stage: Character Name + Active/Hidden pill (centered vertically)
            let info_x = st_x + st_w + 18.0;
            add_txt(p_ch.korean_name(), info_x, st_y + 32.0, 0x2E1F14, 11, false);

            let pill_x = info_x;
            let pill_y = st_y + 66.0;
            let pill_w = 64.0;
            let pill_h = 22.0;
            rounded_rect_path(cv, pill_x, pill_y, pill_w, pill_h, 11.0);
            cv.set_fill_style(Rgba::from_hex(if p_cfg.enabled {
                0x5C3B22
            } else {
                0xDFD2C0
            }));
            cv.fill();
            add_txt(
                if p_cfg.enabled { "Active" } else { "Hidden" },
                pill_x + pill_w * 0.5,
                pill_y + 4.0,
                if p_cfg.enabled { 0xFFFBF2 } else { 0x6D5A49 },
                7,
                true,
            );

            // Subtle divider inside right editor card
            let rdiv_y = cy0 + 148.0;
            cv.begin_path();
            cv.move_to(rx0 + 16.0, rdiv_y);
            cv.line_to(rx0 + right_w - 16.0, rdiv_y);
            cv.set_stroke_style(Rgba::from_hex(0xE6D8C4));
            cv.set_line_width(1.0);
            cv.stroke();

            let lbl_x = rx0 + 16.0;
            let ctrl_x = rx0 + 84.0;

            // Row 1: Accessory chips (Doknyang: `None/Santa/Eyeball/Teeth`, Gaetteok: `None/Santa/Sprout/Eyeball`)
            let acc_y = cy0 + 162.0;
            let chip_h = 28.0;
            add_txt("Accessory", lbl_x, acc_y + 6.5, 0x5C3B22, 4, false);

            let acc_chips: [(u8, &str, Accessory, f64); 4] = if p_ch == CharacterId::Doknyang {
                [
                    (0, "None", Accessory::None, 54.0),
                    (1, "Santa", Accessory::SantaHat, 60.0),
                    (2, "Eyeball", Accessory::Eyeball, 72.0),
                    (3, "Teeth", Accessory::Teeth, 62.0),
                ]
            } else {
                [
                    (0, "None", Accessory::None, 54.0),
                    (1, "Santa", Accessory::SantaHat, 60.0),
                    (2, "Sprout", Accessory::LeafSprout, 66.0),
                    (3, "Eyeball", Accessory::Eyeball, 72.0),
                ]
            };
            let cur_acc = p_cfg.accessory.sanitize_for(p_ch);
            let mut ax = ctrl_x;
            for (aid, lbl, acc_val, cw_chip) in acc_chips {
                let on = cur_acc == acc_val;
                let is_hov = hover == HitId::CharAcc(p_slot, aid);
                rounded_rect_path(cv, ax, acc_y, cw_chip, chip_h, 14.0);
                cv.set_fill_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xFAF2E6
                } else {
                    0xFFFBF2
                }));
                cv.fill();
                cv.set_stroke_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xBFA589
                } else {
                    0xE2D4C0
                }));
                cv.set_line_width(1.0);
                cv.stroke();

                add_txt(
                    lbl,
                    ax + cw_chip * 0.5,
                    acc_y + 6.5,
                    if on { 0xFFFBF2 } else { 0x4E3B2B },
                    8,
                    true,
                );
                layout.push(
                    to_px_rect(ax, acc_y, cw_chip, chip_h, s),
                    HitId::CharAcc(p_slot, aid),
                );
                ax += cw_chip + 6.0;
            }

            // Row 2: Wings chips (`None` / `White` / `Black` — devil wings!)
            let wing_y = cy0 + 200.0;
            add_txt("Wings", lbl_x, wing_y + 6.5, 0x5C3B22, 4, false);

            let wing_chips: [(u8, &str, WingStyle, f64); 3] = [
                (0, "None", WingStyle::None, 54.0),
                (1, "White", WingStyle::White, 62.0),
                (2, "Black", WingStyle::Black, 62.0),
            ];
            let mut wx = ctrl_x;
            for (wid, lbl, w_val, cw_chip) in wing_chips {
                let on = p_cfg.wings == w_val;
                let is_hov = hover == HitId::CharWings(p_slot, wid);
                rounded_rect_path(cv, wx, wing_y, cw_chip, chip_h, 14.0);
                cv.set_fill_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xFAF2E6
                } else {
                    0xFFFBF2
                }));
                cv.fill();
                cv.set_stroke_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xBFA589
                } else {
                    0xE2D4C0
                }));
                cv.set_line_width(1.0);
                cv.stroke();

                add_txt(
                    lbl,
                    wx + cw_chip * 0.5,
                    wing_y + 6.5,
                    if on { 0xFFFBF2 } else { 0x4E3B2B },
                    8,
                    true,
                );
                layout.push(
                    to_px_rect(wx, wing_y, cw_chip, chip_h, s),
                    HitId::CharWings(p_slot, wid),
                );
                wx += cw_chip + 6.0;
            }

            // Row 3: Collar Bell chips (`None` / `Silver` / `Gold` + `Necktie` for Doknyang only!)
            let bell_y = cy0 + 238.0;
            add_txt("Bell", lbl_x, bell_y + 6.5, 0x5C3B22, 4, false);

            let bell_chips: &[(u8, &str, BellStyle, f64)] = if p_ch == CharacterId::Doknyang {
                &[
                    (0, "None", BellStyle::None, 54.0),
                    (1, "Silver", BellStyle::Silver, 62.0),
                    (2, "Gold", BellStyle::Gold, 56.0),
                    (3, "Necktie", BellStyle::Necktie, 74.0),
                ]
            } else {
                &[
                    (0, "None", BellStyle::None, 54.0),
                    (1, "Silver", BellStyle::Silver, 62.0),
                    (2, "Gold", BellStyle::Gold, 56.0),
                ]
            };
            let cur_bell = p_cfg.bell_style.sanitize_for(p_ch);
            let mut bx = ctrl_x;
            for &(bid, lbl, b_val, cw_chip) in bell_chips {
                let on = cur_bell == b_val;
                let is_hov = hover == HitId::CharBell(p_slot, bid);
                rounded_rect_path(cv, bx, bell_y, cw_chip, chip_h, 14.0);
                cv.set_fill_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xFAF2E6
                } else {
                    0xFFFBF2
                }));
                cv.fill();
                cv.set_stroke_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xBFA589
                } else {
                    0xE2D4C0
                }));
                cv.set_line_width(1.0);
                cv.stroke();

                add_txt(
                    lbl,
                    bx + cw_chip * 0.5,
                    bell_y + 6.5,
                    if on { 0xFFFBF2 } else { 0x4E3B2B },
                    8,
                    true,
                );
                layout.push(
                    to_px_rect(bx, bell_y, cw_chip, chip_h, s),
                    HitId::CharBell(p_slot, bid),
                );
                bx += cw_chip + 6.0;
            }

            // Row 4: Outline swatch chips (`White` / `Black` / `Theme` / `None`)
            let out_y = cy0 + 276.0;
            add_txt("Outline", lbl_x, out_y + 6.5, 0x5C3B22, 4, false);

            let theme_hex = OutlineStyle::WindowTheme.resolve_hex().unwrap_or(0x8FA7C7);
            let out_chips: [(u8, &str, OutlineStyle, f64); 4] = [
                (0, "White", OutlineStyle::White, 66.0),
                (1, "Black", OutlineStyle::Black, 63.0),
                (2, "Theme", OutlineStyle::WindowTheme, 69.0),
                (3, "None", OutlineStyle::Hidden, 61.0),
            ];
            let mut ox = ctrl_x;
            for (oid, lbl, st_val, cw_chip) in out_chips {
                let on = p_cfg.outline_style == st_val;
                let is_hov = hover == HitId::CharOutline(p_slot, oid);
                rounded_rect_path(cv, ox, out_y, cw_chip, chip_h, 14.0);
                cv.set_fill_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xFAF2E6
                } else {
                    0xFFFBF2
                }));
                cv.fill();
                cv.set_stroke_style(Rgba::from_hex(if on {
                    0x5C3B22
                } else if is_hov {
                    0xBFA589
                } else {
                    0xE2D4C0
                }));
                cv.set_line_width(1.0);
                cv.stroke();

                // Swatch dot on the left inside the chip
                let dot_x = ox + 12.5;
                let dot_y = out_y + chip_h * 0.5;
                let dot_r = 4.4;
                match st_val {
                    OutlineStyle::White => {
                        cv.begin_path();
                        cv.arc(dot_x, dot_y, dot_r, 0.0, TAU);
                        cv.set_fill_style(Rgba::from_hex(0xF6F6F3));
                        cv.fill();
                        cv.set_stroke_style(Rgba::from_hex(if on { 0xD7C5B2 } else { 0xC9BCA8 }));
                        cv.set_line_width(1.0);
                        cv.stroke();
                    }
                    OutlineStyle::Black => {
                        cv.begin_path();
                        cv.arc(dot_x, dot_y, dot_r, 0.0, TAU);
                        cv.set_fill_style(Rgba::from_hex(0x191919));
                        cv.fill();
                        if on {
                            cv.set_stroke_style(Rgba::rgba(255, 251, 242, 0.65));
                            cv.set_line_width(1.0);
                            cv.stroke();
                        }
                    }
                    OutlineStyle::WindowTheme => {
                        cv.begin_path();
                        cv.arc(dot_x, dot_y, dot_r, 0.0, TAU);
                        cv.set_fill_style(Rgba::from_hex(theme_hex));
                        cv.fill();
                        cv.set_stroke_style(Rgba::rgba(
                            if on { 255 } else { 110 },
                            if on { 251 } else { 95 },
                            if on { 242 } else { 80 },
                            0.55,
                        ));
                        cv.set_line_width(1.0);
                        cv.stroke();
                    }
                    OutlineStyle::Hidden => {
                        cv.begin_path();
                        cv.arc(dot_x, dot_y, dot_r, 0.0, TAU);
                        cv.set_fill_style(Rgba::from_hex(if on { 0x725036 } else { 0xFFFBF2 }));
                        cv.fill();
                        cv.set_stroke_style(Rgba::from_hex(if on { 0xE6D5C3 } else { 0xB8A896 }));
                        cv.set_line_width(1.0);
                        cv.stroke();
                        cv.begin_path();
                        cv.move_to(dot_x - 2.9, dot_y + 2.9);
                        cv.line_to(dot_x + 2.9, dot_y - 2.9);
                        cv.set_stroke_style(Rgba::from_hex(if on { 0xF5E7D6 } else { 0x9B8874 }));
                        cv.set_line_width(1.1);
                        cv.stroke();
                    }
                }

                add_txt(
                    lbl,
                    ox + 19.0 + (cw_chip - 22.0) * 0.5,
                    out_y + 6.5,
                    if on { 0xFFFBF2 } else { 0x4E3B2B },
                    8,
                    true,
                );
                layout.push(
                    to_px_rect(ox, out_y, cw_chip, chip_h, s),
                    HitId::CharOutline(p_slot, oid),
                );
                ox += cw_chip + 5.0;
            }

            // Row 5: Size colored-pencil slider (`60%..160%`, 20% steps = 6 positions) + `%` readout
            let sl_cy = cy0 + 340.0;
            add_txt("Size", lbl_x, sl_cy - 7.5, 0x5C3B22, 4, false);

            let sl_x0 = ctrl_x + 4.0;
            let sl_x1 = rx0 + right_w - 60.0;
            let frac = ((p_cfg.scale - 0.60) / 1.00).clamp(0.0, 1.0);
            draw_crayon_slider(
                cv,
                sl_x0,
                sl_x1,
                sl_cy,
                frac,
                6,
                hover == HitId::CharSizeSlider(p_slot),
                slider_drag == SliderDrag::CharSize(p_slot),
                700 + p_slot as u32 * 29,
            );
            let pct_str = format!("{}%", (p_cfg.scale * 100.0).round() as i32);
            add_txt(&pct_str, sl_x1 + 14.0, sl_cy - 7.5, 0x3E2B1C, 6, false);

            let sl_rect = to_px_rect(
                sl_x0 - 10.0,
                sl_cy - 15.0,
                (sl_x1 - sl_x0) + 20.0,
                30.0,
                s,
            );
            layout.char_size_sliders[p_slot] = SliderBarGeom {
                x0_px: sl_x0 * s,
                x1_px: sl_x1 * s,
            };
            layout.push(sl_rect, HitId::CharSizeSlider(p_slot));
        }

        SettingsTab::Toy => {
            // Proposal A 2×3 Grid (3D `YarnBall::draw()` icons composited via sub-rect overlay!)
            let card_gap = TOY_CARD_GAP;
            let tcard_w = TOY_CARD_W;
            let tcard_h = TOY_CARD_H;
            let grid_y0 = TOY_GRID_Y0;

            for (i, &kind) in ToyKind::ALL.iter().enumerate() {
                let col = (i % 3) as f64;
                let row = (i / 3) as f64;
                let tx = cx0 + col * (tcard_w + card_gap);
                let ty = grid_y0 + row * (tcard_h + card_gap);
                let active = snap.active_toys.contains(kind);
                let is_hov = hover == HitId::ToyCard(i);

                rounded_rect_path(cv, tx, ty, tcard_w, tcard_h, 13.0);
                cv.set_fill_style(Rgba::from_hex(if active {
                    if is_hov { 0xEFE4D3 } else { 0xF5EDE0 }
                } else if is_hov {
                    0xFAF4E9
                } else {
                    0xFFFBF2
                }));
                cv.fill();
                cv.set_stroke_style(Rgba::from_hex(if active {
                    0x5C3B22
                } else if is_hov {
                    0xD5C2AA
                } else {
                    0xE7DAC7
                }));
                cv.set_line_width(if active { 1.4 } else { 1.0 });
                cv.stroke();

                // English Toy Name + subtle Active/Off status
                let text_x = tx + 69.0;
                add_txt(
                    kind.label(),
                    text_x,
                    ty + 30.0,
                    if active { 0x362518 } else { 0x6F6052 },
                    6,
                    false,
                );
                add_txt(
                    if active { "Active" } else { "Off" },
                    text_x,
                    ty + 52.0,
                    if active { 0x5C3B22 } else { 0x9B8976 },
                    7,
                    false,
                );

                // Colored-pencil checkbox on the right of the card
                let cb_sz = 16.0;
                draw_crayon_checkbox(
                    cv,
                    tx + tcard_w - cb_sz - 14.0,
                    ty + (tcard_h - cb_sz) * 0.5,
                    cb_sz,
                    active,
                    is_hov,
                    900 + i as u32 * 23,
                );

                layout.push(to_px_rect(tx, ty, tcard_w, tcard_h, s), HitId::ToyCard(i));
            }

            // 3 Toy Action Buttons: Add All / Remove All / Summon All to Center
            let btn_y = grid_y0 + tcard_h * 2.0 + card_gap + 34.0;
            let btn_h = 36.0;
            let btn_specs: [(f64, &str, HitId, u32, u32, Option<u32>, u32); 3] = [
                (118.0, "Add All", HitId::ToyAddAll, 0x5C3B22, 0x70492B, None, 0xFFFBF2),
                (
                    126.0,
                    "Remove All",
                    HitId::ToyRemoveAll,
                    0xF5EDE0,
                    0xEAE0CE,
                    Some(0xDFCDB7),
                    0x5C3B22,
                ),
                (
                    204.0,
                    "Summon All to Center",
                    HitId::ToySummonCenter,
                    0x3B2717,
                    0x4F3622,
                    None,
                    0xFFFBF2,
                ),
            ];
            let btn_gap = 12.0;
            let total_bw = btn_specs.iter().map(|b| b.0).sum::<f64>() + btn_gap * 2.0;
            let mut bx = cx0 + (cw - total_bw) * 0.5;
            for (bw, lbl, hid, bg_norm, bg_hov, border_opt, txt_rgb) in btn_specs {
                let is_hov = hover == hid;
                rounded_rect_path(cv, bx, btn_y + 1.4, bw, btn_h, 18.0);
                cv.set_fill_style(Rgba::rgba(35, 28, 22, 0.11));
                cv.fill();
                rounded_rect_path(cv, bx, btn_y, bw, btn_h, 18.0);
                cv.set_fill_style(Rgba::from_hex(if is_hov { bg_hov } else { bg_norm }));
                cv.fill();
                if let Some(bc) = border_opt {
                    cv.set_stroke_style(Rgba::from_hex(bc));
                    cv.set_line_width(1.0);
                    cv.stroke();
                }
                add_txt(lbl, bx + bw * 0.5, btn_y + 10.0, txt_rgb, 8, true);
                layout.push(to_px_rect(bx, btn_y, bw, btn_h, s), hid);
                bx += bw + btn_gap;
            }
        }

        SettingsTab::Settings => {
            // Card 1: General Settings (`#F5EDE0`, clean Proposal A layout)
            let sec1_y = cy0 + 16.0;
            let sec1_h = 246.0;
            rounded_rect_path(cv, cx0, sec1_y, cw, sec1_h, 14.0);
            cv.set_fill_style(Rgba::from_hex(0xF5EDE0));
            cv.fill();

            let pad_x = cx0 + 20.0;
            let right_edge = cx0 + cw - 20.0;

            // Row 1: Volume (25% step colored-pencil slider + `%` readout)
            let r1_y = sec1_y + 32.0;
            add_txt("Volume", pad_x, r1_y - 7.5, 0x3E2B1C, 6, false);
            let vs_x0 = cx0 + 272.0;
            let vs_x1 = right_edge - 48.0;
            let v_frac = (snap.volume_pct as f64 / 100.0).clamp(0.0, 1.0);
            draw_crayon_slider(
                cv,
                vs_x0,
                vs_x1,
                r1_y,
                v_frac,
                5,
                hover == HitId::VolumeSlider,
                slider_drag == SliderDrag::Volume,
                1201,
            );
            let v_txt = format!("{}%", snap.volume_pct);
            add_txt(&v_txt, vs_x1 + 14.0, r1_y - 7.5, 0x5C3B22, 6, false);
            let vs_rect = to_px_rect(
                vs_x0 - 12.0,
                r1_y - 16.0,
                (vs_x1 - vs_x0) + 24.0,
                32.0,
                s,
            );
            layout.volume_slider = SliderBarGeom {
                x0_px: vs_x0 * s,
                x1_px: vs_x1 * s,
            };
            layout.push(vs_rect, HitId::VolumeSlider);

            // Subtle divider 1
            cv.begin_path();
            cv.move_to(pad_x, sec1_y + 58.0);
            cv.line_to(right_edge, sec1_y + 58.0);
            cv.set_stroke_style(Rgba::from_hex(0xE6D8C4));
            cv.set_line_width(1.0);
            cv.stroke();

            // Row 2: Fade While Typing (clean full-row toggle, checkbox right-aligned)
            let tf_sz = 17.0;
            let cb_rx = right_edge - tf_sz - 2.0;
            let r2_y = sec1_y + 70.0;
            if hover == HitId::TypingFadeCheck {
                rounded_rect_path(cv, cx0 + 10.0, r2_y - 5.0, cw - 20.0, 44.0, 9.0);
                cv.set_fill_style(Rgba::from_hex(0xEFE5D5));
                cv.fill();
            }
            add_txt("Fade While Typing", pad_x, r2_y, 0x3E2B1C, 6, false);
            add_txt(
                "Softly fade characters while typing",
                pad_x,
                r2_y + 18.0,
                0x857260,
                7,
                false,
            );
            draw_crayon_checkbox(
                cv,
                cb_rx,
                r2_y + 8.5,
                tf_sz,
                snap.transparent_while_typing,
                hover == HitId::TypingFadeCheck,
                1307,
            );
            layout.push(
                to_px_rect(cx0 + 10.0, r2_y - 5.0, cw - 20.0, 44.0, s),
                HitId::TypingFadeCheck,
            );

            // Row 3: Fade On Cursor Hover
            let r3_y = sec1_y + 118.0;
            if hover == HitId::HoverFadeCheck {
                rounded_rect_path(cv, cx0 + 10.0, r3_y - 5.0, cw - 20.0, 44.0, 9.0);
                cv.set_fill_style(Rgba::from_hex(0xEFE5D5));
                cv.fill();
            }
            add_txt("Fade On Cursor", pad_x, r3_y, 0x3E2B1C, 6, false);
            add_txt(
                "Softly fade a character when cursor overlaps it",
                pad_x,
                r3_y + 18.0,
                0x857260,
                7,
                false,
            );
            draw_crayon_checkbox(
                cv,
                cb_rx,
                r3_y + 8.5,
                tf_sz,
                snap.fade_on_cursor_hover,
                hover == HitId::HoverFadeCheck,
                1361,
            );
            layout.push(
                to_px_rect(cx0 + 10.0, r3_y - 5.0, cw - 20.0, 44.0, s),
                HitId::HoverFadeCheck,
            );

            // Subtle divider 2
            cv.begin_path();
            cv.move_to(pad_x, sec1_y + 168.0);
            cv.line_to(right_edge, sec1_y + 168.0);
            cv.set_stroke_style(Rgba::from_hex(0xE6D8C4));
            cv.set_line_width(1.0);
            cv.stroke();

            // Row 4: Pause Shortcut + Running/Paused pill toggle
            let r4_cy = sec1_y + 198.0;
            add_txt("Pause Shortcut", pad_x, r4_cy - 7.5, 0x3E2B1C, 6, false);

            let pb_w = 84.0;
            let hk_h = 30.0;
            let hk_y = r4_cy - hk_h * 0.5;
            let pb_x = right_edge - pb_w;
            let hk_w = if capturing_hotkey { 216.0 } else { 180.0 };
            let hk_x = pb_x - 10.0 - hk_w;

            rounded_rect_path(cv, hk_x, hk_y, hk_w, hk_h, 9.0);
            cv.set_fill_style(Rgba::from_hex(if capturing_hotkey {
                0xFFF2DC
            } else if hover == HitId::PauseHotkeyBox {
                0xFAF2E6
            } else {
                0xFFFBF2
            }));
            cv.fill();
            cv.set_stroke_style(Rgba::from_hex(if capturing_hotkey {
                0x9A5E28
            } else {
                0xDFD1BE
            }));
            cv.set_line_width(if capturing_hotkey { 1.6 } else { 1.1 });
            cv.stroke();

            let hk_text = if capturing_hotkey {
                "Press shortcut... (Esc to cancel)".to_string()
            } else {
                snap.pause_hotkey.display_label()
            };
            add_txt(
                &hk_text,
                hk_x + hk_w * 0.5,
                hk_y + 7.5,
                if capturing_hotkey { 0x8F4D16 } else { 0x5C3B22 },
                if capturing_hotkey { 7 } else { 6 },
                true,
            );
            layout.push(to_px_rect(hk_x, hk_y, hk_w, hk_h, s), HitId::PauseHotkeyBox);

            rounded_rect_path(cv, pb_x, hk_y, pb_w, hk_h, 9.0);
            cv.set_fill_style(Rgba::from_hex(if snap.paused {
                if hover == HitId::PauseBadgeBtn { 0xB84E3E } else { 0xA64133 }
            } else if hover == HitId::PauseBadgeBtn {
                0xDFD1BE
            } else {
                0xEAE0D0
            }));
            cv.fill();
            add_txt(
                if snap.paused { "Paused" } else { "Running" },
                pb_x + pb_w * 0.5,
                hk_y + 7.5,
                if snap.paused { 0xFFFBF2 } else { 0x6D5643 },
                8,
                true,
            );
            layout.push(to_px_rect(pb_x, hk_y, pb_w, hk_h, s), HitId::PauseBadgeBtn);

            // Card 2: Customization single horizontal bar (`#F5EDE0`)
            let sec2_y = sec1_y + sec1_h + 18.0;
            let sec2_h = 82.0;
            rounded_rect_path(cv, cx0, sec2_y, cw, sec2_h, 14.0);
            cv.set_fill_style(Rgba::from_hex(0xF5EDE0));
            cv.fill();

            add_txt("Customization", pad_x, sec2_y + 33.0, 0x3E2B1C, 6, false);

            let cbtn_h = 34.0;
            let cbtn_y = sec2_y + (sec2_h - cbtn_h) * 0.5;
            let folder_w = 148.0;
            let ed_w = 148.0;
            let folder_x = right_edge - folder_w;
            let ed_x = folder_x - 10.0 - ed_w;

            // Animation Editor (primary accent pill)
            let ed_hov = hover == HitId::OpenEditorBtn;
            rounded_rect_path(cv, ed_x, cbtn_y + 1.2, ed_w, cbtn_h, 17.0);
            cv.set_fill_style(Rgba::rgba(35, 28, 22, 0.10));
            cv.fill();
            rounded_rect_path(cv, ed_x, cbtn_y, ed_w, cbtn_h, 17.0);
            cv.set_fill_style(Rgba::from_hex(if ed_hov { 0x70492B } else { 0x5C3B22 }));
            cv.fill();
            add_txt("Animation Editor", ed_x + ed_w * 0.5, cbtn_y + 9.0, 0xFFFBF2, 8, true);
            layout.push(
                to_px_rect(ed_x, cbtn_y, ed_w, cbtn_h, s),
                HitId::OpenEditorBtn,
            );

            // Open Data Folder (cream outlined pill)
            let f_hov = hover == HitId::OpenFolderBtn;
            rounded_rect_path(cv, folder_x, cbtn_y, folder_w, cbtn_h, 17.0);
            cv.set_fill_style(Rgba::from_hex(if f_hov { 0xFAF2E6 } else { 0xFFFBF2 }));
            cv.fill();
            cv.set_stroke_style(Rgba::from_hex(if f_hov { 0xBFA589 } else { 0xD8C7B2 }));
            cv.set_line_width(1.0);
            cv.stroke();
            add_txt(
                "Open Data Folder",
                folder_x + folder_w * 0.5,
                cbtn_y + 9.0,
                0x5C3B22,
                8,
                true,
            );
            layout.push(
                to_px_rect(folder_x, cbtn_y, folder_w, cbtn_h, s),
                HitId::OpenFolderBtn,
            );
        }

        SettingsTab::Info => {
            // Credit tab: warm `#F5EDE0` card (animated duo character faces composited in fast sub-rect overlay)
            let card_y = CREDIT_CARD_Y;
            let card_h = 372.0;
            rounded_rect_path(cv, cx0, card_y, cw, card_h, 14.0);
            cv.set_fill_style(Rgba::from_hex(0xF5EDE0));
            cv.fill();

            let mid_x = cx0 + cw * 0.5;
            add_txt("CakeCursor", mid_x, card_y + 126.0, 0x2B241E, 0, true);
        }
    }

    // Persistent Minimal Footer Bar across ALL tabs:
    // Bottom-Left: `Exit Program` | Bottom-Right: `Cancel` + `OK`
    let foot_div_y = PAD_T + CARD_H - 56.0;
    cv.begin_path();
    cv.move_to(cx0, foot_div_y);
    cv.line_to(cx0 + cw, foot_div_y);
    cv.set_stroke_style(Rgba::from_hex(0xEADDC9));
    cv.set_line_width(1.1);
    cv.stroke();

    let fbtn_y = foot_div_y + 12.0;
    let fbtn_h = 32.0;

    // Bottom-left: Exit Program
    let ex_w = 122.0;
    let ex_x = cx0;
    let ex_hov = hover == HitId::ExitBtn;
    rounded_rect_path(cv, ex_x, fbtn_y + 1.3, ex_w, fbtn_h, 16.0);
    cv.set_fill_style(Rgba::rgba(35, 28, 22, 0.12));
    cv.fill();
    rounded_rect_path(cv, ex_x, fbtn_y, ex_w, fbtn_h, 16.0);
    cv.set_fill_style(Rgba::from_hex(if ex_hov { 0x463528 } else { 0x2F231A }));
    cv.fill();
    add_txt("Exit Program", ex_x + ex_w * 0.5, fbtn_y + 8.0, 0xFFFBF2, 8, true);
    layout.push(to_px_rect(ex_x, fbtn_y, ex_w, fbtn_h, s), HitId::ExitBtn);

    // Bottom-right: Cancel + OK
    let ok_w = 84.0;
    let can_w = 88.0;
    let ok_x = cx0 + cw - ok_w;
    let can_x = ok_x - 10.0 - can_w;

    let can_hov = hover == HitId::CancelBtn;
    rounded_rect_path(cv, can_x, fbtn_y, can_w, fbtn_h, 16.0);
    cv.set_fill_style(Rgba::from_hex(if can_hov { 0xEAE0CE } else { 0xF5EDE0 }));
    cv.fill();
    add_txt("Cancel", can_x + can_w * 0.5, fbtn_y + 8.0, 0x5C3B22, 8, true);
    layout.push(to_px_rect(can_x, fbtn_y, can_w, fbtn_h, s), HitId::CancelBtn);

    let ok_hov = hover == HitId::ConfirmBtn;
    rounded_rect_path(cv, ok_x, fbtn_y + 1.3, ok_w, fbtn_h, 16.0);
    cv.set_fill_style(Rgba::rgba(35, 28, 22, 0.12));
    cv.fill();
    rounded_rect_path(cv, ok_x, fbtn_y, ok_w, fbtn_h, 16.0);
    cv.set_fill_style(Rgba::from_hex(if ok_hov { 0x70492B } else { 0x5C3B22 }));
    cv.fill();
    add_txt("OK", ok_x + ok_w * 0.5, fbtn_y + 8.0, 0xFFFBF2, 8, true);
    layout.push(to_px_rect(ok_x, fbtn_y, ok_w, fbtn_h, s), HitId::ConfirmBtn);

    cv.restore();

    let px_count = (w_px * h_px) as usize;
    let src_rgba = dib.canvas.pixmap.data();
    for i in 0..px_count {
        dib.alpha_mask[i] = src_rgba[i * 4 + 3];
    }

    if dib.bits.is_null() || dib.mem_dc.is_null() {
        return layout;
    }

    // SAFETY: Copies premultiplied BGRA pixels to DIB, paints crisp GDI text, flushes, and restores alpha.
    unsafe {
        let dst = std::slice::from_raw_parts_mut(dib.bits, px_count * 4);
        dib.canvas.copy_premultiplied_bgra_into(dst);

        let dc = dib.mem_dc;
        SetBkMode(dc, TRANSPARENT as i32);
        let old_font = SelectObject(dc, fonts.body as _);

        for tc in &texts {
            let fnt = match tc.font_kind {
                0 => fonts.title,
                1 => fonts.tab,
                2 => fonts.tab_active,
                3 => fonts.sec_hdr,
                4 => fonts.tbl_hdr,
                5 => fonts.body,
                6 => fonts.body_bold,
                7 => fonts.small,
                8 => fonts.button,
                9 => fonts.char_name,
                10 => fonts.char_name_muted,
                11 => fonts.char_name_lg,
                _ => fonts.button,
            };
            let _ = draw_text_gdi(
                dc,
                fnt,
                tc.rgb,
                &tc.text,
                (tc.x_log * s).round() as i32,
                (tc.y_log * s).round() as i32,
                tc.center,
            );
        }

        // Credit tab multi-segment clickable hyperlinks
        if tab == SettingsTab::Info {
            let center_x = (cx0 + cw * 0.5) * s;
            let base_y = (cy0 + 176.0) * s;
            let line_step = 26.0 * s;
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
                            if hover == HitId::InfoLink(idx) {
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
                            let hovered = hover == HitId::InfoLink(idx);
                            SelectObject(
                                dc,
                                if hovered {
                                    fonts.link_hover
                                } else {
                                    fonts.link
                                } as _,
                            );
                            SetTextColor(
                                dc,
                                colorref(if hovered { 0x1D507A } else { 0x2A6898 }),
                            );
                            layout.push(
                                RECT {
                                    left: cur_x - 3,
                                    top: cur_y - 2,
                                    right: cur_x + s_sz.cx + 3,
                                    bottom: cur_y + max_h + 2,
                                },
                                HitId::InfoLink(idx),
                            );
                        }
                    }
                    let _ = TextOutW(dc, cur_x, cur_y, w.as_ptr(), w.len() as i32);
                    cur_x += s_sz.cx;
                }
            }
        }

        SelectObject(dc, old_font);
        let _ = GdiFlush();

        for i in 0..px_count {
            dst[i * 4 + 3] = dib.alpha_mask[i];
        }
    }

    layout
}

/// Paints ONLY the small animated sub-region(s) for the current tab directly into `dib.bits`,
/// starting from the cached `static_bgra` backdrop. Avoids re-rendering shadows, crayon widgets,
/// GDI text, and untouched pixels on 30 FPS animation ticks!
#[allow(clippy::too_many_arguments)]
fn render_settings_anim_overlay(
    dib: &mut DibBuffer,
    static_bgra: &[u8],
    anim_canvas: &mut Canvas2d,
    rig: &mut BipedRig,
    clips: &BuddyClips,
    toy_balls: &mut [YarnBall; 6],
    snap: &SettingsSnapshot,
    tab: SettingsTab,
    dpi_scale: f64,
    elapsed_sec: f64,
    hover: HitId,
    preview_slot: usize,
    force_all: bool,
) {
    if dib.bits.is_null() || dib.w == 0 || dib.h == 0 {
        return;
    }
    let full_w = dib.w as usize;
    let full_h = dib.h as usize;
    let byte_len = full_w * full_h * 4;
    if static_bgra.len() != byte_len {
        return;
    }
    let s = dpi_scale;
    // SAFETY: `dib.bits` holds `full_w * full_h * 4` BGRA bytes owned by `dib`.
    let dst_bgra = unsafe { std::slice::from_raw_parts_mut(dib.bits, byte_len) };

    match tab {
        SettingsTab::Character => {
            let p_slot = preview_slot.min(3);
            let p_ch = CharacterId::ALL[p_slot];
            let p_cfg = snap.slots[p_slot];

            let px0 = (CHAR_STAGE_X * s).floor().max(0.0) as usize;
            let py0 = (CHAR_STAGE_Y * s).floor().max(0.0) as usize;
            let px1 = (((CHAR_STAGE_X + CHAR_STAGE_W) * s).ceil() as usize).min(full_w);
            let py1 = (((CHAR_STAGE_Y + CHAR_STAGE_H) * s).ceil() as usize).min(full_h);
            if px1 <= px0 || py1 <= py0 {
                return;
            }
            let pw = px1 - px0;
            let ph = py1 - py0;

            seed_anim_canvas_from_static(anim_canvas, static_bgra, full_w, px0, py0, pw, ph);

            let walk_u = (elapsed_sec * 1.45).rem_euclid(1.0);
            let walk_pose = clips.pose(ClipId::Walk, walk_u, -0.46);
            let vis_scale = (0.72 + (p_cfg.scale - 0.60) * 0.40).clamp(0.68, 1.16);
            let sway = [
                (elapsed_sec * 4.5).sin() * 2.2,
                0.0,
                (elapsed_sec * 4.5).cos() * 1.4,
            ];

            anim_canvas.save();
            anim_canvas.translate(-(px0 as f64), -(py0 as f64));
            anim_canvas.scale(s, s);
            rounded_rect_path(
                anim_canvas,
                CHAR_STAGE_X,
                CHAR_STAGE_Y,
                CHAR_STAGE_W,
                CHAR_STAGE_H,
                12.0,
            );
            anim_canvas.clip();
            rig.draw(
                anim_canvas,
                &walk_pose,
                DrawOpts {
                    x: CHAR_STAGE_X + CHAR_STAGE_W * 0.50,
                    y: CHAR_STAGE_Y + CHAR_STAGE_H * 0.80,
                    scale: vis_scale,
                    character: p_ch,
                    wings: p_cfg.wings,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: false,
                    view: None,
                    accessory: p_cfg.accessory,
                    hat_sway: sway,
                    outline_style: p_cfg.outline_style,
                    bell_style: p_cfg.bell_style.sanitize_for(p_ch),
                },
            );
            anim_canvas.restore();

            blit_anim_canvas_into_dib(anim_canvas, dst_bgra, full_w, px0, py0, pw, ph);
        }

        SettingsTab::Toy => {
            for (i, &kind) in ToyKind::ALL.iter().enumerate() {
                let active = snap.active_toys.contains(kind);
                let is_hov = hover == HitId::ToyCard(i);
                if !force_all && !active && !is_hov {
                    continue;
                }
                let col = (i % 3) as f64;
                let row = (i / 3) as f64;
                let tx = CONTENT_X0 + col * (TOY_CARD_W + TOY_CARD_GAP);
                let ty = TOY_GRID_Y0 + row * (TOY_CARD_H + TOY_CARD_GAP);

                let sub_x = tx + 6.0;
                let sub_y = ty + 8.0;
                let sub_w = 62.0;
                let sub_h = TOY_CARD_H - 16.0;
                let px0 = (sub_x * s).floor().max(0.0) as usize;
                let py0 = (sub_y * s).floor().max(0.0) as usize;
                let px1 = (((sub_x + sub_w) * s).ceil() as usize).min(full_w);
                let py1 = (((sub_y + sub_h) * s).ceil() as usize).min(full_h);
                if px1 <= px0 || py1 <= py0 {
                    continue;
                }
                let pw = px1 - px0;
                let ph = py1 - py0;

                seed_anim_canvas_from_static(anim_canvas, static_bgra, full_w, px0, py0, pw, ph);

                let ball = &mut toy_balls[i];
                ball.r = 21.0;
                ball.x = tx + 37.0;
                ball.y = 0.0;
                ball.z = (ty + TOY_CARD_H * 0.5 + ball.r - 1.0) / cake_cursor::rig::se();
                ball.set_sticker_color(Some(Rgba::from_hex(0xFFFFFF)));
                let ang = if is_hov {
                    elapsed_sec * 1.4 + i as f64 * 0.7
                } else if active {
                    elapsed_sec * 0.35 + i as f64 * 0.7
                } else {
                    0.32 + i as f64 * 0.55
                };
                ball.set_rot_y(ang * 0.5);

                anim_canvas.save();
                anim_canvas.translate(-(px0 as f64), -(py0 as f64));
                anim_canvas.scale(s, s);
                ball.draw(anim_canvas, 0.0, 0.0);
                anim_canvas.restore();

                blit_anim_canvas_into_dib(anim_canvas, dst_bgra, full_w, px0, py0, pw, ph);
            }
        }

        SettingsTab::Info => {
            let mid_x = CONTENT_X0 + CONTENT_W * 0.5;
            let sub_x = mid_x - 78.0;
            let sub_y = CREDIT_FACE_Y - 36.0;
            let sub_w = 156.0;
            let sub_h = 66.0;
            let px0 = (sub_x * s).floor().max(0.0) as usize;
            let py0 = (sub_y * s).floor().max(0.0) as usize;
            let px1 = (((sub_x + sub_w) * s).ceil() as usize).min(full_w);
            let py1 = (((sub_y + sub_h) * s).ceil() as usize).min(full_h);
            if px1 <= px0 || py1 <= py0 {
                return;
            }
            let pw = px1 - px0;
            let ph = py1 - py0;

            seed_anim_canvas_from_static(anim_canvas, static_bgra, full_w, px0, py0, pw, ph);

            let (tilt_rad, blink_y) = duo_face_anim(elapsed_sec);
            anim_canvas.save();
            anim_canvas.translate(-(px0 as f64), -(py0 as f64));
            anim_canvas.scale(s, s);
            draw_gaetteok_face(anim_canvas, mid_x - 36.0, CREDIT_FACE_Y, tilt_rad, blink_y);
            draw_doknyang_face(anim_canvas, mid_x + 36.0, CREDIT_FACE_Y, tilt_rad, blink_y);
            anim_canvas.restore();

            blit_anim_canvas_into_dib(anim_canvas, dst_bgra, full_w, px0, py0, pw, ph);
        }

        SettingsTab::Settings => {}
    }
}

struct SettingsWindowState {
    hwnd: HWND,
    owner_hwnd: HWND,
    dib: DibBuffer,
    static_bgra: Vec<u8>,
    static_key: u64,
    static_valid: bool,
    anim_canvas: Canvas2d,
    anim_tick_count: u32,
    fonts: FontBundle,
    rig: BipedRig,
    clips: BuddyClips,
    toy_balls: [YarnBall; 6],
    dpi_scale: f64,
    visible: bool,
    opened_at: Instant,
    tab: SettingsTab,
    snap: SettingsSnapshot,
    opened_snap: SettingsSnapshot,
    hover: HitId,
    preview_slot: usize,
    slider_drag: SliderDrag,
    capturing_hotkey: bool,
    layout: HitLayout,
    dragging_win: bool,
    drag_offset_x: i32,
    drag_offset_y: i32,
    win_x: i32,
    win_y: i32,
}

impl SettingsWindowState {
    fn first_enabled_slot(&self) -> usize {
        self.snap
            .slots
            .iter()
            .position(|s| s.enabled)
            .unwrap_or(2)
    }

    fn needs_anim_tick(&self) -> bool {
        match self.tab {
            SettingsTab::Character | SettingsTab::Info => true,
            SettingsTab::Toy => {
                !self.snap.active_toys.is_empty() || matches!(self.hover, HitId::ToyCard(_))
            }
            SettingsTab::Settings => false,
        }
    }

    fn emit(&self, act: SettingsAction) {
        PENDING_ACTIONS.with(|q| {
            if let Ok(mut v) = q.try_borrow_mut() {
                v.push(act);
            }
        });
        if !self.owner_hwnd.is_null() {
            // SAFETY: Posts custom app notification to owner message window.
            unsafe {
                let _ = PostMessageW(self.owner_hwnd, WM_APP_SETTINGS_ACTION, 0, 0);
            }
        }
    }

    fn update_dpi_from_window(&mut self) {
        // SAFETY: Queries DPI for valid HWND on Windows 10+.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) };
        let scale = if (72..=480).contains(&dpi) {
            dpi as f64 / 96.0
        } else {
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
        let theme_hex = OutlineStyle::WindowTheme.resolve_hex().unwrap_or(0);
        let key = compute_static_key(
            &self.snap,
            self.tab,
            self.dpi_scale,
            self.hover,
            self.preview_slot,
            self.slider_drag,
            self.capturing_hotkey,
            theme_hex,
        );
        let expected_bytes = (self.dib.w as usize) * (self.dib.h as usize) * 4;
        let static_dirty = !self.static_valid
            || self.static_key != key
            || self.static_bgra.len() != expected_bytes;

        if static_dirty {
            self.layout = render_settings_static_into_dib(
                &mut self.dib,
                &self.fonts,
                &self.snap,
                self.tab,
                self.dpi_scale,
                self.hover,
                self.preview_slot,
                self.slider_drag,
                self.capturing_hotkey,
            );
            let byte_len = (self.dib.w as usize) * (self.dib.h as usize) * 4;
            if !self.dib.bits.is_null() && byte_len > 0 {
                self.static_bgra.resize(byte_len, 0);
                // SAFETY: `self.dib.bits` holds `byte_len` premultiplied BGRA bytes.
                unsafe {
                    let src = std::slice::from_raw_parts(self.dib.bits, byte_len);
                    self.static_bgra.copy_from_slice(src);
                }
                self.static_key = key;
                self.static_valid = true;
            }
        }

        render_settings_anim_overlay(
            &mut self.dib,
            &self.static_bgra,
            &mut self.anim_canvas,
            &mut self.rig,
            &self.clips,
            &mut self.toy_balls,
            &self.snap,
            self.tab,
            self.dpi_scale,
            elapsed,
            self.hover,
            self.preview_slot,
            static_dirty,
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
        // SAFETY: Updates layered popup window from premultiplied BGRA DIB.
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
        if self.dragging_win || self.slider_drag != SliderDrag::None {
            self.dragging_win = false;
            self.slider_drag = SliderDrag::None;
            // SAFETY: Releases mouse capture owned by `self.hwnd`.
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.capturing_hotkey = false;
        self.visible = false;
        self.hover = HitId::None;
        self.static_valid = false;
        self.static_bgra.clear();
        self.static_bgra.shrink_to_fit();
        // SAFETY: Stops animation timer and hides popup cleanly.
        unsafe {
            let _ = KillTimer(self.hwnd, SETTINGS_TIMER_ID);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
    }

    fn show_centered(&mut self, snap: SettingsSnapshot, tab_opt: Option<SettingsTab>) {
        if !self.visible {
            self.opened_snap = snap;
        }
        self.snap = snap;
        if let Some(t) = tab_opt {
            self.tab = t;
        }
        self.preview_slot = self.first_enabled_slot();
        self.capturing_hotkey = false;
        self.slider_drag = SliderDrag::None;
        self.update_dpi_from_window();

        let w_px = (WIN_LOGICAL_W * self.dpi_scale).round() as i32;
        let h_px = (WIN_LOGICAL_H * self.dpi_scale).round() as i32;
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Centers popup inside the monitor work area containing the cursor.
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
                self.win_x = 180;
                self.win_y = 140;
            }
        }
        self.opened_at = Instant::now();
        self.hover = HitId::None;
        self.visible = true;
        self.present();
        // SAFETY: Displays popup as a normal (non-always-on-top) foreground window and starts 30 FPS preview timer.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                null_mut(),
                self.win_x,
                self.win_y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
            let _ = SetTimer(self.hwnd, SETTINGS_TIMER_ID, SETTINGS_TIMER_MS, None);
        }
    }

    fn apply_slider_at_x(&mut self, drag: SliderDrag, lx: i32) {
        match drag {
            SliderDrag::CharSize(row) => {
                let g = self.layout.char_size_sliders[row];
                let span = (g.x1_px - g.x0_px).max(1.0);
                let frac = ((lx as f64 - g.x0_px) / span).clamp(0.0, 1.0);
                let raw = 0.60 + frac * 1.00;
                let snapped = CharacterSlotConfig::snap_scale(raw);
                if (self.snap.slots[row].scale - snapped).abs() > 1e-4 {
                    self.snap.slots[row].scale = snapped;
                    self.emit(SettingsAction::SetCharacterScale(row, snapped));
                }
            }
            SliderDrag::Volume => {
                let g = self.layout.volume_slider;
                let span = (g.x1_px - g.x0_px).max(1.0);
                let frac = ((lx as f64 - g.x0_px) / span).clamp(0.0, 1.0);
                let step = (frac * 4.0).round().clamp(0.0, 4.0) as u32;
                let pct = step * 25;
                if self.snap.volume_pct != pct {
                    self.snap.volume_pct = pct;
                    self.emit(SettingsAction::SetVolumePct(pct));
                }
            }
            SliderDrag::None => {}
        }
    }

    fn refresh_hover_from_cursor(&mut self) -> bool {
        if !self.visible || self.dragging_win || self.slider_drag != SliderDrag::None {
            return false;
        }
        let mut pt = POINT { x: 0, y: 0 };
        let ok = unsafe { GetCursorPos(&mut pt) != 0 && ScreenToClient(self.hwnd, &mut pt) != 0 };
        if !ok {
            return false;
        }
        let prev = self.hover;
        if pt.x >= 0 && pt.y >= 0 && pt.x < self.dib.w as i32 && pt.y < self.dib.h as i32 {
            self.hover = self.layout.hit_test(pt.x, pt.y);
        } else {
            self.hover = HitId::None;
        }
        self.hover != prev
    }
}

thread_local! {
    static SETTINGS_WIN: RefCell<Option<SettingsWindowState>> = const { RefCell::new(None) };
    static SETTINGS_CLASS_REG: RefCell<bool> = const { RefCell::new(false) };
    static PENDING_ACTIONS: RefCell<Vec<SettingsAction>> = const { RefCell::new(Vec::new()) };
}

pub fn take_pending_actions() -> Vec<SettingsAction> {
    PENDING_ACTIONS.with(|q| {
        if let Ok(mut v) = q.try_borrow_mut() {
            std::mem::take(&mut *v)
        } else {
            Vec::new()
        }
    })
}

#[allow(dead_code)]
pub fn is_visible() -> bool {
    SETTINGS_WIN.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().map(|s| s.visible))
            .unwrap_or(false)
    })
}

#[allow(dead_code)]
pub fn window_hwnd() -> HWND {
    SETTINGS_WIN.with(|cell| {
        cell.try_borrow()
            .ok()
            .and_then(|g| g.as_ref().filter(|s| s.visible).map(|s| s.hwnd))
            .unwrap_or(null_mut())
    })
}

pub fn sync_snapshot(snap: SettingsSnapshot) {
    SETTINGS_WIN.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.snap = snap;
                if st.visible {
                    st.present();
                }
            }
        }
    });
}

fn is_modifier_vk(vk: u32) -> bool {
    matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam == SETTINGS_TIMER_ID {
                SETTINGS_WIN.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            if st.visible {
                                st.anim_tick_count = st.anim_tick_count.wrapping_add(1);
                                let hover_changed = st.refresh_hover_from_cursor();
                                let toy_idle_skip = st.tab == SettingsTab::Toy
                                    && !matches!(st.hover, HitId::ToyCard(_))
                                    && (st.anim_tick_count & 1) != 0;
                                if hover_changed || (st.needs_anim_tick() && !toy_idle_skip) {
                                    st.present();
                                }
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
            SETTINGS_WIN.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging_win {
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
                        } else if st.slider_drag != SliderDrag::None {
                            st.apply_slider_at_x(st.slider_drag, lx);
                            st.present();
                        } else {
                            let next = st.layout.hit_test(lx, ly);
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
            let want_hand = SETTINGS_WIN.with(|cell| {
                cell.try_borrow()
                    .ok()
                    .and_then(|g| g.as_ref().map(|st| st.hover != HitId::None))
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
            SETTINGS_WIN.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        let hit = st.layout.hit_test(lx, ly);
                        if st.capturing_hotkey && hit != HitId::PauseHotkeyBox {
                            st.capturing_hotkey = false;
                        }
                        match hit {
                            HitId::CloseIcon | HitId::CancelBtn => {
                                let rev = st.opened_snap;
                                st.snap = rev;
                                st.emit(SettingsAction::RevertSnapshot(rev));
                                st.hide();
                            }
                            HitId::ConfirmBtn => {
                                st.opened_snap = st.snap;
                                st.emit(SettingsAction::CommitSettings);
                                st.hide();
                            }
                            HitId::Tab(idx) => {
                                if let Some(&t) = SettingsTab::ALL.get(idx) {
                                    st.tab = t;
                                    if t == SettingsTab::Character {
                                        st.preview_slot = st.first_enabled_slot();
                                    }
                                    st.present();
                                }
                            }
                            HitId::CharSelect(row) => {
                                if row != st.preview_slot {
                                    st.preview_slot = row;
                                    st.present();
                                }
                            }
                            HitId::CharEnable(row) => {
                                let enabled_cnt = st.snap.slots.iter().filter(|s| s.enabled).count();
                                if !st.snap.slots[row].enabled || enabled_cnt > 1 {
                                    st.snap.slots[row].enabled = !st.snap.slots[row].enabled;
                                    st.preview_slot = row;
                                    st.emit(SettingsAction::ToggleCharacterEnabled(row));
                                    st.present();
                                } else if row != st.preview_slot {
                                    st.preview_slot = row;
                                    st.present();
                                }
                            }
                            HitId::CharWings(row, wid) => {
                                st.preview_slot = row;
                                let next = match wid {
                                    0 => WingStyle::None,
                                    1 => WingStyle::White,
                                    _ => WingStyle::Black,
                                };
                                if st.snap.slots[row].wings != next {
                                    st.snap.slots[row].wings = next;
                                    st.emit(SettingsAction::SetCharacterWings(row, next));
                                }
                                st.present();
                            }
                            HitId::CharAcc(row, aid) => {
                                st.preview_slot = row;
                                let ch = CharacterId::ALL[row];
                                let next = if ch == CharacterId::Doknyang {
                                    match aid {
                                        0 => Accessory::None,
                                        1 => Accessory::SantaHat,
                                        2 => Accessory::Eyeball,
                                        _ => Accessory::Teeth,
                                    }
                                } else {
                                    match aid {
                                        0 => Accessory::None,
                                        1 => Accessory::SantaHat,
                                        2 => Accessory::LeafSprout,
                                        _ => Accessory::Eyeball,
                                    }
                                }
                                .sanitize_for(ch);
                                if st.snap.slots[row].accessory != next {
                                    st.snap.slots[row].accessory = next;
                                    st.emit(SettingsAction::SetCharacterAccessory(row, next));
                                }
                                st.present();
                            }
                            HitId::CharBell(row, bid) => {
                                st.preview_slot = row;
                                let ch = CharacterId::ALL[row];
                                let next = match bid {
                                    0 => BellStyle::None,
                                    1 => BellStyle::Silver,
                                    2 => BellStyle::Gold,
                                    _ => BellStyle::Necktie,
                                }
                                .sanitize_for(ch);
                                if st.snap.slots[row].bell_style != next {
                                    st.snap.slots[row].bell_style = next;
                                    st.emit(SettingsAction::SetCharacterBell(row, next));
                                }
                                st.present();
                            }
                            HitId::CharOutline(row, oid) => {
                                st.preview_slot = row;
                                let next = match oid {
                                    0 => OutlineStyle::White,
                                    1 => OutlineStyle::Black,
                                    2 => OutlineStyle::WindowTheme,
                                    _ => OutlineStyle::Hidden,
                                };
                                st.snap.slots[row].outline_style = next;
                                st.emit(SettingsAction::SetCharacterOutline(row, next));
                                st.present();
                            }
                            HitId::CharSizeSlider(row) => {
                                st.preview_slot = row;
                                st.slider_drag = SliderDrag::CharSize(row);
                                let _ = SetCapture(st.hwnd);
                                st.apply_slider_at_x(SliderDrag::CharSize(row), lx);
                                st.present();
                            }
                            HitId::ToyCard(i) => {
                                if let Some(&kind) = ToyKind::ALL.get(i) {
                                    st.snap.active_toys.toggle(kind);
                                    st.emit(SettingsAction::ToggleToy(kind));
                                    st.present();
                                }
                            }
                            HitId::ToyAddAll => {
                                for k in ToyKind::ALL {
                                    st.snap.active_toys.set(k, true);
                                }
                                st.emit(SettingsAction::AddAllToys);
                                st.present();
                            }
                            HitId::ToyRemoveAll => {
                                st.snap.active_toys.clear();
                                st.emit(SettingsAction::RemoveAllToys);
                                st.present();
                            }
                            HitId::ToySummonCenter => {
                                if st.snap.active_toys.is_empty() {
                                    st.snap.active_toys.set(ToyKind::Yarn, true);
                                }
                                st.emit(SettingsAction::SummonAllToysCenter);
                                st.present();
                            }
                            HitId::VolumeSlider => {
                                st.slider_drag = SliderDrag::Volume;
                                let _ = SetCapture(st.hwnd);
                                st.apply_slider_at_x(SliderDrag::Volume, lx);
                                st.present();
                            }
                            HitId::TypingFadeCheck => {
                                st.snap.transparent_while_typing = !st.snap.transparent_while_typing;
                                st.emit(SettingsAction::ToggleTypingFade);
                                st.present();
                            }
                            HitId::HoverFadeCheck => {
                                st.snap.fade_on_cursor_hover = !st.snap.fade_on_cursor_hover;
                                st.emit(SettingsAction::ToggleHoverFade);
                                st.present();
                            }
                            HitId::PauseHotkeyBox => {
                                st.capturing_hotkey = !st.capturing_hotkey;
                                st.present();
                            }
                            HitId::PauseBadgeBtn => {
                                st.snap.paused = !st.snap.paused;
                                st.emit(SettingsAction::TogglePauseNow);
                                st.present();
                            }
                            HitId::OpenEditorBtn => {
                                st.emit(SettingsAction::OpenEditor);
                            }
                            HitId::OpenFolderBtn => {
                                st.emit(SettingsAction::OpenLocalFolder);
                            }
                            HitId::ExitBtn => {
                                st.emit(SettingsAction::ExitProgram);
                            }
                            HitId::InfoLink(idx) => {
                                clicked_url = LINK_URLS.get(idx).copied();
                            }
                            HitId::None => {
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
                                        st.dragging_win = true;
                                        let _ = SetCapture(st.hwnd);
                                    }
                                }
                                st.present();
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
            SETTINGS_WIN.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.dragging_win || st.slider_drag != SliderDrag::None {
                            st.dragging_win = false;
                            st.slider_drag = SliderDrag::None;
                            let _ = ReleaseCapture();
                            st.present();
                        }
                    }
                }
            });
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = (wparam & 0xFFFF) as u32;
            let mut handled = false;
            SETTINGS_WIN.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        if st.capturing_hotkey {
                            if vk as usize == VK_ESCAPE_CODE {
                                st.capturing_hotkey = false;
                                st.present();
                                handled = true;
                            } else if !is_modifier_vk(vk) {
                                let mut mods = 0u32;
                                if (GetKeyState(0x11) as u16 & 0x8000) != 0 {
                                    mods |= HK_MOD_CONTROL;
                                }
                                if (GetKeyState(0x12) as u16 & 0x8000) != 0 {
                                    mods |= HK_MOD_ALT;
                                }
                                if (GetKeyState(0x10) as u16 & 0x8000) != 0 {
                                    mods |= HK_MOD_SHIFT;
                                }
                                // Require at least one modifier or function key (`F1..F12` / `Pause`) so normal typing isn't stolen!
                                let is_fn = (0x70..=0x7B).contains(&vk) || vk == 0x13;
                                if mods != 0 || is_fn {
                                    let hk = PauseHotkey { modifiers: mods, vk };
                                    st.snap.pause_hotkey = hk;
                                    st.capturing_hotkey = false;
                                    st.emit(SettingsAction::SetPauseHotkey(hk));
                                    st.present();
                                }
                                handled = true;
                            }
                        } else if vk as usize == VK_ESCAPE_CODE {
                            let rev = st.opened_snap;
                            st.snap = rev;
                            st.emit(SettingsAction::RevertSnapshot(rev));
                            st.hide();
                            handled = true;
                        }
                    }
                }
            });
            if handled {
                0
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_CLOSE => {
            SETTINGS_WIN.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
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

pub fn open_settings_window(
    owner_hwnd: HWND,
    snap: SettingsSnapshot,
    tab: Option<SettingsTab>,
) {
    let exists = SETTINGS_WIN.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.owner_hwnd = owner_hwnd;
                st.show_centered(snap, tab);
                return true;
            }
        }
        false
    });
    if exists {
        return;
    }

    let cls_name = wide_null("CakeCursorSettingsWnd");
    let title = wide_null("CakeCursor Settings");

    // SAFETY: Registers popup window class once and creates layered topmost settings popup on UI thread.
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(null());
        SETTINGS_CLASS_REG.with(|reg| {
            let mut r = reg.borrow_mut();
            if !*r {
                let wc = WNDCLASSW {
                    style: CS_HREDRAW | CS_VREDRAW,
                    lpfnWndProc: Some(settings_wnd_proc),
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
            WS_EX_LAYERED | WS_EX_TOOLWINDOW,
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

    let mut clips = BuddyClips::new();
    clips.apply_custom_pack(&CustomAnimPack::load_default_location());
    let toy_balls = ToyKind::ALL.map(YarnBall::new_with_kind);
    let mut st = SettingsWindowState {
        hwnd,
        owner_hwnd,
        dib: DibBuffer::new(WIN_LOGICAL_W as u32, WIN_LOGICAL_H as u32),
        static_bgra: Vec::new(),
        static_key: 0,
        static_valid: false,
        anim_canvas: Canvas2d::new(192, 192),
        anim_tick_count: 0,
        fonts: FontBundle::create(1.0),
        rig: BipedRig::new(),
        clips,
        toy_balls,
        dpi_scale: 1.0,
        visible: false,
        opened_at: Instant::now(),
        tab: tab.unwrap_or(SettingsTab::Character),
        snap,
        opened_snap: snap,
        hover: HitId::None,
        preview_slot: 0,
        slider_drag: SliderDrag::None,
        capturing_hotkey: false,
        layout: HitLayout::default(),
        dragging_win: false,
        drag_offset_x: 0,
        drag_offset_y: 0,
        win_x: 180,
        win_y: 140,
    };
    st.show_centered(snap, tab);

    SETTINGS_WIN.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            *g = Some(st);
        }
    });
}

pub fn apply_custom_pack(pack: &CustomAnimPack) {
    SETTINGS_WIN.with(|cell| {
        if let Ok(mut g) = cell.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                st.clips.apply_custom_pack(pack);
            }
        }
    });
}

pub fn destroy_settings_window() {
    let hwnd_opt = SETTINGS_WIN.with(|cell| {
        let Ok(mut g) = cell.try_borrow_mut() else {
            return None;
        };
        g.take().map(|mut st| {
            st.hide();
            st.hwnd
        })
    });
    if let Some(hwnd) = hwnd_opt {
        // SAFETY: Called cleanly outside `SETTINGS_WIN` borrow during shutdown.
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
}

/// Renders all 4 Settings Popup tabs (`Characters`, `Toys`, `Settings`, `Credit`) into a 2×2 high-DPI audit PNG!
#[cfg(feature = "dev-audit")]
pub fn verify_and_render_all_tabs(preview_out: Option<&str>) -> Result<(), String> {
    let dpi_scale = 1.25;
    let fonts = FontBundle::create(dpi_scale);
    let mut rig = BipedRig::new();
    let mut clips = BuddyClips::new();
    clips.apply_custom_pack(&CustomAnimPack::embedded_default());
    let mut toy_balls = ToyKind::ALL.map(YarnBall::new_with_kind);
    let w_px = (WIN_LOGICAL_W * dpi_scale).round() as u32;
    let h_px = (WIN_LOGICAL_H * dpi_scale).round() as u32;
    let mut dib = DibBuffer::new(w_px, h_px);
    let mut static_bgra = vec![0u8; (w_px * h_px * 4) as usize];
    let mut anim_canvas = Canvas2d::new(192, 192);

    let mut active_toys = ToySet::empty();
    active_toys.set(ToyKind::Yarn, true);
    active_toys.set(ToyKind::SoccerBall, true);
    let snap = SettingsSnapshot {
        slots: [
            CharacterSlotConfig {
                enabled: true,
                accessory: Accessory::Teeth,
                bell_style: BellStyle::Gold,
                wings: WingStyle::Black,
                outline_style: OutlineStyle::White,
                scale: 1.20,
            },
            CharacterSlotConfig {
                enabled: true,
                accessory: Accessory::SantaHat,
                bell_style: BellStyle::Silver,
                wings: WingStyle::None,
                outline_style: OutlineStyle::Black,
                scale: 1.00,
            },
            CharacterSlotConfig {
                enabled: true,
                accessory: Accessory::LeafSprout,
                bell_style: BellStyle::Gold,
                wings: WingStyle::None,
                outline_style: OutlineStyle::WindowTheme,
                scale: 0.80,
            },
            CharacterSlotConfig {
                enabled: true,
                accessory: Accessory::None,
                bell_style: BellStyle::None,
                wings: WingStyle::None,
                outline_style: OutlineStyle::White,
                scale: 1.00,
            },
        ],
        active_toys,
        volume_pct: 50,
        transparent_while_typing: true,
        fade_on_cursor_hover: true,
        pause_hotkey: PauseHotkey::default(),
        paused: false,
    };

    let mut sheet = preview_out.map(|_| Canvas2d::new(w_px * 2, h_px * 2));
    if let Some(sh) = sheet.as_mut() {
        sh.begin_path();
        sh.move_to(0.0, 0.0);
        sh.line_to((w_px * 2) as f64, 0.0);
        sh.line_to((w_px * 2) as f64, (h_px * 2) as f64);
        sh.line_to(0.0, (h_px * 2) as f64);
        sh.close_path();
        sh.set_fill_style(Rgba::from_hex(0x1D2330));
        sh.fill();
    }

    for (idx, &tab) in SettingsTab::ALL.iter().enumerate() {
        let layout = render_settings_static_into_dib(
            &mut dib,
            &fonts,
            &snap,
            tab,
            dpi_scale,
            HitId::None,
            3,
            SliderDrag::None,
            false,
        );
        // SAFETY: `dib.bits` holds `w_px * h_px * 4` premultiplied BGRA bytes.
        unsafe {
            let src = std::slice::from_raw_parts(dib.bits, static_bgra.len());
            static_bgra.copy_from_slice(src);
        }
        render_settings_anim_overlay(
            &mut dib,
            &static_bgra,
            &mut anim_canvas,
            &mut rig,
            &clips,
            &mut toy_balls,
            &snap,
            tab,
            dpi_scale,
            0.35,
            HitId::None,
            3,
            true,
        );
        if layout.items.len() < 5 {
            return Err(format!("Settings tab {:?} produced too few hit rects", tab));
        }
        if let Some(sh) = sheet.as_mut() {
            let ox = (idx % 2) as u32 * w_px;
            let oy = (idx / 2) as u32 * h_px;
            let sw = (w_px * 2) as usize;
            // SAFETY: `dib.bits` holds `w_px * h_px * 4` premultiplied BGRA bytes.
            let src_bgra = unsafe { std::slice::from_raw_parts(dib.bits, (w_px * h_px * 4) as usize) };
            let dst_rgba = sh.pixmap.data_mut();
            for y in 0..h_px as usize {
                for x in 0..w_px as usize {
                    let si = (y * w_px as usize + x) * 4;
                    let di = ((oy as usize + y) * sw + (ox as usize + x)) * 4;
                    let sb = src_bgra[si] as u32;
                    let sg = src_bgra[si + 1] as u32;
                    let sr = src_bgra[si + 2] as u32;
                    let sa = src_bgra[si + 3] as u32;
                    let inv = 255 - sa;
                    dst_rgba[di] = ((sr + (dst_rgba[di] as u32 * inv + 127) / 255).min(255)) as u8;
                    dst_rgba[di + 1] =
                        ((sg + (dst_rgba[di + 1] as u32 * inv + 127) / 255).min(255)) as u8;
                    dst_rgba[di + 2] =
                        ((sb + (dst_rgba[di + 2] as u32 * inv + 127) / 255).min(255)) as u8;
                    dst_rgba[di + 3] = 255;
                }
            }
        }
    }

    if let (Some(path), Some(sh)) = (preview_out, sheet) {
        sh.pixmap
            .save_png(path)
            .map_err(|e| format!("Failed to save Settings 4-tab preview PNG: {e}"))?;
    }
    Ok(())
}
