#![cfg_attr(not(test), windows_subsystem = "windows")]

mod audio;
mod cursor_guard;
mod settings_window;

use cake_cursor::{anim_store, canvas, character, clips, controller, rig, yarn};
#[cfg(feature = "dev-audit")]
use cake_cursor::pose;

use std::cell::RefCell;
use std::collections::VecDeque;
use std::f64::consts::{FRAC_PI_4, PI, TAU};
use std::fs;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

use windows_sys::core::GUID;
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, GetLastError, HWND, LPARAM, LRESULT,
    POINT, RECT, SIZE, WPARAM,
};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateBitmap,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetMonitorInfoW, HBITMAP, HDC, HMONITOR, MONITORINFO, ReleaseDC,
    SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RID_INPUT,
    RIDEV_INPUTSINK, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::Shell::{
    NIF_GUID, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    ShellExecuteW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_HREDRAW, CS_VREDRAW, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW,
    GetCursorPos, GetMessageW, GetSystemMetrics, HICON, HWND_TOPMOST, ICONINFO, IDC_ARROW,
    KillTimer, LoadCursorW, MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    RI_MOUSE_HWHEEL, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP,
    RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN,
    RI_MOUSE_WHEEL, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_INPUT,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_QUERYENDSESSION, WM_RBUTTONUP,
    WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

#[repr(C)]
struct LastInputInfo {
    cb_size: u32,
    dw_time: u32,
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateMutexW(
        lp_mutex_attributes: *const std::ffi::c_void,
        b_initial_owner: i32,
        lp_name: *const u16,
    ) -> *mut std::ffi::c_void;
    fn GetTickCount() -> u32;
}

#[link(name = "user32")]
extern "system" {
    fn GetLastInputInfo(plii: *mut LastInputInfo) -> i32;
    fn RegisterHotKey(hwnd: HWND, id: i32, fs_modifiers: u32, vk: u32) -> i32;
    fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
}

fn query_last_input_time() -> u32 {
    let mut lii = LastInputInfo {
        cb_size: size_of::<LastInputInfo>() as u32,
        dw_time: 0,
    };
    // SAFETY: `lii` has `cb_size` properly initialized to `sizeof(LASTINPUTINFO)`.
    if unsafe { GetLastInputInfo(&mut lii) } != 0 {
        lii.dw_time
    } else {
        // SAFETY: `GetTickCount` is a pure read-only OS uptime query.
        unsafe { GetTickCount() }
    }
}

#[inline]
fn get_tick_count() -> u32 {
    // SAFETY: `GetTickCount` is a pure read-only OS uptime query.
    unsafe { GetTickCount() }
}

use anim_store::{AnimStoreWatcher, CustomAnimPack};
use audio::{SoundEngine, SystemVolumeWatcher};
use canvas::{Canvas2d, Rgba};
use character::{
    Accessory, BellStyle, CharacterId, CharacterSlotConfig, OutlineStyle, PauseHotkey, ToyKind,
    ToySet, WingStyle,
};
use clips::{ALL_CLIPS, ClipId};
use controller::{
    ActionSide, BODY_CENTER_Y_OFFSET, BuddyController, BuddyEvent, BuddyFrame, FormationDrive,
};
use cursor_guard::is_system_busy_cursor;
use rig::{BallOccluder, BipedRig, DrawOpts};
use settings_window::{SettingsAction, SettingsSnapshot, SettingsTab, WM_APP_SETTINGS_ACTION};
use yarn::{
    MonitorLayout, MonitorRect, ToyHitZone, ToyStepEvent, YarnBall, resolve_toy_collisions,
};

const WM_TRAYICON: u32 = 0x8000 + 42;
const WM_APP_OPEN_SETTINGS: u32 = 0x8000 + 43;
const WM_APP_SECOND_INSTANCE: u32 = 0x8000 + 44;
const WM_APP_LIVE_TRIGGER: u32 = 0x8000 + 45;
const WM_APP_OPEN_TRAY_MENU: u32 = 0x8000 + 46;
const WM_HOTKEY: u32 = 0x0312;
const HOTKEY_PAUSE_ID: i32 = 1;
const TRAY_CMD_SETTINGS: usize = 1001;
const TRAY_CMD_EXIT: usize = 1002;

const TIMER_FRAME_ID: usize = 1;
const FRAME_INTERVAL_MS: u32 = 16; // ~60 FPS
const CHAR_SLOTS: usize = 4; // 0=Doknyang, 1=GaetteokBlueBell, 2=Gaetteok, 3=GaetteokChubby
const TOY_SLOTS: usize = 6;
const HOLE_SLOTS: usize = 2;

const TYPING_FADE_HOLD_SEC: f64 = 1.25;
const TYPING_TRANSLUCENT_ALPHA: f64 = 0.34;

struct MonitorEnumCtx {
    virt_x: i32,
    virt_y: i32,
    out: Vec<MonitorRect>,
}

unsafe extern "system" fn enum_monitor_cb(
    hmon: HMONITOR,
    _hdc: HDC,
    _rc: *mut RECT,
    lparam: LPARAM,
) -> i32 {
    if lparam == 0 {
        return 1;
    }
    let ctx = &mut *(lparam as *mut MonitorEnumCtx);
    let mut mi: MONITORINFO = zeroed();
    mi.cbSize = size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(hmon, &mut mi) != 0 {
        let r = mi.rcMonitor;
        if r.right > r.left && r.bottom > r.top {
            ctx.out.push(MonitorRect {
                left: (r.left - ctx.virt_x) as f64,
                top: (r.top - ctx.virt_y) as f64,
                right: (r.right - ctx.virt_x) as f64,
                bottom: (r.bottom - ctx.virt_y) as f64,
            });
        }
    }
    1
}

fn enumerate_monitor_rects(virt_x: i32, virt_y: i32, virt_w: i32, virt_h: i32) -> Vec<MonitorRect> {
    let mut ctx = MonitorEnumCtx {
        virt_x,
        virt_y,
        out: Vec::new(),
    };
    // SAFETY: `EnumDisplayMonitors` synchronously invokes `enum_monitor_cb` on this thread.
    unsafe {
        let _ = EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(enum_monitor_cb),
            &mut ctx as *mut MonitorEnumCtx as LPARAM,
        );
    }
    if ctx.out.is_empty() {
        ctx.out.push(MonitorRect {
            left: 0.0,
            top: 0.0,
            right: virt_w.max(320) as f64,
            bottom: virt_h.max(240) as f64,
        });
    }
    ctx.out
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn compute_exe_tray_guid() -> GUID {
    let exe = std::env::current_exe()
        .ok()
        .map(|p| p.to_string_lossy().to_lowercase())
        .unwrap_or_else(|| "cakecursor.exe".to_string());
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    for &b in exe.as_bytes() {
        h1 ^= b as u64;
        h1 = h1.wrapping_mul(0x100000001b3);
        h2 = h2.wrapping_mul(0x100000001b3);
        h2 ^= b as u64;
    }
    let b1 = h1.to_le_bytes();
    let b2 = h2.to_le_bytes();
    GUID {
        data1: u32::from_le_bytes([b1[0], b1[1], b1[2], b1[3]]),
        data2: u16::from_le_bytes([b1[4], b1[5]]),
        data3: (u16::from_le_bytes([b1[6], b1[7]]) & 0x0FFF) | 0x4000,
        data4: [
            (b2[0] & 0x3F) | 0x80,
            b2[1],
            b2[2],
            b2[3],
            b2[4],
            b2[5],
            b2[6],
            b2[7],
        ],
    }
}

fn shell_open_path(target: &str) {
    let op = wide_null("open");
    let file = wide_null(target);
    // SAFETY: Invokes standard Windows Shell open handler for local executable or folder path.
    unsafe {
        let _ = ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            file.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

#[derive(Clone, Copy, Debug)]
struct AppConfig {
    /// Per-character configs indexed by `CharacterId::slot_index()`:
    /// `[0] = 독냥이`, `[1] = 개떡이 (파란줄)`, `[2] = 개떡이 (회색줄)`, `[3] = 개떡이 (뚱뚱)`.
    slots: [CharacterSlotConfig; CHAR_SLOTS],
    transparent_while_typing: bool,
    fade_on_cursor_hover: bool,
    sound_enabled: bool,
    sound_volume: f32,
    active_toys: ToySet,
    pause_hotkey: PauseHotkey,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut active_toys = ToySet::empty();
        active_toys.set(ToyKind::Yarn, true);
        active_toys.set(ToyKind::StarCandy, true);
        let slots = CharacterId::ALL.map(CharacterSlotConfig::default_for);
        Self {
            slots,
            transparent_while_typing: false,
            fade_on_cursor_hover: true,
            sound_enabled: true,
            sound_volume: 0.25,
            active_toys,
            pause_hotkey: PauseHotkey::default(),
        }
    }
}

impl AppConfig {
    fn dir() -> Option<PathBuf> {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return Some(PathBuf::from(local).join("CakeCursor"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return Some(PathBuf::from(profile).join("CakeCursor"));
        }
        None
    }

    fn path() -> Option<PathBuf> {
        Some(Self::dir()?.join("config.ini"))
    }

    fn active_slots(&self) -> Vec<usize> {
        let mut out = Vec::with_capacity(CHAR_SLOTS);
        for i in 0..CHAR_SLOTS {
            if self.slots[i].enabled {
                out.push(i);
            }
        }
        if out.is_empty() {
            out.push(CharacterId::Gaetteok.slot_index());
        }
        out
    }

    fn primary_slot(&self) -> usize {
        for i in 0..CHAR_SLOTS {
            if self.slots[i].enabled {
                return i;
            }
        }
        CharacterId::Gaetteok.slot_index()
    }

    fn max_active_scale(&self) -> f64 {
        let mut m = 0.60_f64;
        for s in &self.slots {
            if s.enabled {
                m = m.max(s.scale);
            }
        }
        m
    }

    fn volume_pct(&self) -> u32 {
        if !self.sound_enabled || self.sound_volume <= 0.01 {
            0
        } else {
            (((self.sound_volume * 100.0 / 25.0).round() as u32) * 25).clamp(25, 100)
        }
    }

    fn to_settings_snapshot(&self, paused: bool) -> SettingsSnapshot {
        SettingsSnapshot {
            slots: self.slots,
            active_toys: self.active_toys,
            volume_pct: self.volume_pct(),
            transparent_while_typing: self.transparent_while_typing,
            fade_on_cursor_hover: self.fade_on_cursor_hover,
            pause_hotkey: self.pause_hotkey,
            paused,
        }
    }

    fn parse_from_str(text: &str) -> Self {
        let mut cfg = Self::default();
        let mut version: u32 = 1;
        let mut has_v2_slot_keys = false;

        // Legacy v1 fields for smooth migration
        let mut v1_char = CharacterId::Gaetteok;
        let mut v1_wings = WingStyle::None;
        let mut v1_acc = Accessory::None;
        let mut v1_out = OutlineStyle::White;
        let mut v1_scale = 1.00;

        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let k = k.trim();
            let v = v.trim();
            match k {
                "config_version" => {
                    if let Ok(ver) = v.parse::<u32>() {
                        version = ver;
                    }
                }
                "transparent_while_typing" => {
                    cfg.transparent_while_typing = v != "0" && v != "false"
                }
                "fade_on_cursor_hover" => {
                    cfg.fade_on_cursor_hover = v != "0" && v != "false"
                }
                "sound_enabled" => cfg.sound_enabled = v != "0" && v != "false",
                "sound_volume" => {
                    if let Ok(vol) = v.parse::<f32>() {
                        cfg.sound_volume = vol.clamp(0.0, 1.5);
                    }
                }
                "active_toys" => cfg.active_toys = ToySet::from_config_str(v),
                "pause_hotkey" => {
                    if let Some(hk) = PauseHotkey::from_config_str(v) {
                        cfg.pause_hotkey = hk;
                    }
                }
                // v1 legacy keys
                "character" => {
                    if let Some(c) = CharacterId::from_key(v) {
                        v1_char = c;
                    }
                }
                "wings" => v1_wings = WingStyle::from_key(v),
                "accessory" => v1_acc = Accessory::from_key(v),
                "outline_style" => v1_out = OutlineStyle::from_key(v),
                "user_scale" => {
                    if let Ok(s) = v.parse::<f64>() {
                        v1_scale = CharacterSlotConfig::snap_scale(s);
                    }
                }
                // v2 per-character slot keys
                _ if k.starts_with("char") => {
                    let rest = &k[4..];
                    if let Some((idx_s, field)) = rest.split_once('_') {
                        if let Ok(idx) = idx_s.parse::<usize>() {
                            if idx < CHAR_SLOTS {
                                has_v2_slot_keys = true;
                                match field {
                                    "enabled" => cfg.slots[idx].enabled = v == "1" || v == "true",
                                    "accessory" => {
                                        cfg.slots[idx].accessory = Accessory::from_key(v)
                                            .sanitize_for(CharacterId::ALL[idx])
                                    }
                                    "bell" => {
                                        if let Some(b) = BellStyle::from_key(v) {
                                            cfg.slots[idx].bell_style =
                                                b.sanitize_for(CharacterId::ALL[idx]);
                                        }
                                    }
                                    "wings" => cfg.slots[idx].wings = WingStyle::from_key(v),
                                    "outline" => {
                                        cfg.slots[idx].outline_style = OutlineStyle::from_key(v)
                                    }
                                    "scale" => {
                                        if let Ok(s) = v.parse::<f64>() {
                                            cfg.slots[idx].scale = CharacterSlotConfig::snap_scale(s);
                                        }
                                    }
                                    _ => {}
                                }
                            }
                        }
                    }
                }
                _ => {}
            }
        }

        if version < 2 && !has_v2_slot_keys {
            for s in &mut cfg.slots {
                s.enabled = false;
            }
            let si = v1_char.slot_index();
            cfg.slots[si] = CharacterSlotConfig {
                enabled: true,
                accessory: v1_acc.sanitize_for(v1_char),
                bell_style: BellStyle::default_for(v1_char),
                wings: v1_wings,
                outline_style: v1_out,
                scale: v1_scale,
            };
        }

        if !cfg.slots.iter().any(|s| s.enabled) {
            cfg.slots[CharacterId::Gaetteok.slot_index()].enabled = true;
        }
        cfg
    }

    fn load_and_sync() -> Self {
        let cfg = if let Some(p) = Self::path() {
            if let Ok(text) = fs::read_to_string(&p) {
                Self::parse_from_str(&text)
            } else {
                Self::default()
            }
        } else {
            Self::default()
        };
        cfg.save();
        cfg
    }

    fn save(&self) {
        let Some(dir) = Self::dir() else {
            return;
        };
        let _ = fs::create_dir_all(&dir);
        let final_path = dir.join("config.ini");
        let tmp_path = dir.join("config.ini.tmp");
        let mut body = format!(
            "config_version=2\ntransparent_while_typing={}\nfade_on_cursor_hover={}\nsound_enabled={}\nsound_volume={:.2}\nactive_toys={}\npause_hotkey={}\n",
            if self.transparent_while_typing { 1 } else { 0 },
            if self.fade_on_cursor_hover { 1 } else { 0 },
            if self.sound_enabled { 1 } else { 0 },
            self.sound_volume,
            self.active_toys.to_config_str(),
            self.pause_hotkey.to_config_str(),
        );
        for (i, s) in self.slots.iter().enumerate() {
            let ch = CharacterId::ALL[i];
            body.push_str(&format!(
                "char{i}_enabled={}\nchar{i}_accessory={}\nchar{i}_bell={}\nchar{i}_wings={}\nchar{i}_outline={}\nchar{i}_scale={:.2}\n",
                if s.enabled { 1 } else { 0 },
                s.accessory.sanitize_for(ch).as_key(),
                s.bell_style.sanitize_for(ch).as_key(),
                s.wings.as_key(),
                s.outline_style.as_key(),
                s.scale,
            ));
        }
        if fs::write(&tmp_path, &body).is_ok() {
            if fs::rename(&tmp_path, &final_path).is_err() {
                let _ = fs::write(&final_path, &body);
                let _ = fs::remove_file(&tmp_path);
            }
        } else {
            let _ = fs::write(&final_path, &body);
        }
    }
}

/// Canonical pairwise clearance between two characters so both moving trains and resting Idle/lying
/// formations maintain identical non-overlapping spacing (`104 px` at 100% scale, giving generous
/// clearance even when two adjacent characters lie down horizontally at the same time!).
#[inline]
fn pair_spacing(scale_a: f64, scale_b: f64) -> f64 {
    84.0 * (scale_a + scale_b) * 0.5 + 20.0
}

#[inline]
fn wrap_angle(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

fn monitor_for_point(monitors: &[MonitorRect], x: f64, y: f64) -> MonitorRect {
    if let Some(&m) = monitors.iter().find(|m| m.contains(x, y)) {
        return m;
    }
    monitors
        .iter()
        .copied()
        .min_by(|a, b| {
            let da = (x - x.clamp(a.left, a.right)).hypot(y - y.clamp(a.top, a.bottom));
            let db = (x - x.clamp(b.left, b.right)).hypot(y - y.clamp(b.top, b.bottom));
            da.partial_cmp(&db).unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(MonitorRect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        })
}

/// Projects a body-center screen point `(bx, by)` onto the union of all attached monitors:
/// - Inside ANY monitor (including seamlessly across shared seams between adjacent monitors!) -> unchanged (`dist = 0`).
/// - Outside all monitors (outer borders or L-shaped dead void) -> closest point on the nearest monitor boundary!
fn project_body_center_to_monitors(monitors: &[MonitorRect], bx: f64, by: f64) -> (f64, f64, f64) {
    if monitors.is_empty() {
        return (bx, by, 0.0);
    }
    for m in monitors {
        if m.contains(bx, by) {
            return (bx, by, 0.0);
        }
    }
    let mut best_x = bx;
    let mut best_y = by;
    let mut best_d = f64::INFINITY;
    for m in monitors {
        let cx = bx.clamp(m.left, m.right);
        let cy = by.clamp(m.top, m.bottom);
        let d = (bx - cx).hypot(by - cy);
        if d < best_d {
            best_d = d;
            best_x = cx;
            best_y = cy;
        }
    }
    (best_x, best_y, best_d)
}

/// Clamps a character's ground anchor `(ax, ay)` so its **body center** `(ax, ay - BODY_CENTER_Y_OFFSET * scale)`
/// never leaves the multi-monitor union — allowing half of the character to peek naturally over outer
/// screen edges AND allowing characters to cross/straddle shared borders between adjacent monitors!
fn clamp_anchor_to_monitors(monitors: &[MonitorRect], ax: f64, ay: f64, scale: f64) -> (f64, f64) {
    let by_off = BODY_CENTER_Y_OFFSET * scale;
    let (px, py, d) = project_body_center_to_monitors(monitors, ax, ay - by_off);
    if d <= 1e-6 {
        (ax, ay)
    } else {
        (px, py + by_off)
    }
}

/// Computes a rigid in-bounds stopped formation (pair for 2 chars, equilateral triangle of exact
/// side `S` for 3 chars) around `cursor` on the multi-monitor union `monitors`:
/// - Every character's **body center** stays strictly inside `∪ monitors` (half-body can straddle outer edges!).
/// - Across shared borders between adjacent monitors, the formation seamlessly straddles the seam with ZERO wall!
/// - Near outer screen edges & corners, rigid translation + angle selection preserves exact spacing `S`!
fn compute_stopped_formation(
    cursor: (f64, f64),
    monitors: &[MonitorRect],
    active_scales: &[f64],
    preferred_angle: f64,
) -> Vec<(f64, f64)> {
    let n = active_scales.len();
    if n == 0 {
        return Vec::new();
    }
    let (cx, cy) = cursor;
    let se = rig::se();
    if n == 1 {
        let d = 41.8 * active_scales[0];
        let x = cx + d * preferred_angle.cos();
        let y = cy + d * preferred_angle.sin() * se;
        return vec![clamp_anchor_to_monitors(monitors, x, y, active_scales[0])];
    }

    let mut s_side = pair_spacing(active_scales[0], active_scales[1]);
    if n == 3 {
        s_side = s_side
            .max(pair_spacing(active_scales[0], active_scales[2]))
            .max(pair_spacing(active_scales[1], active_scales[2]));
    } else if n >= 4 {
        // Only measure actual adjacent edges `(0,1), (0,2), (1,2), (1,3), (2,3)` — never the
        // non-adjacent diagonal `(0,3)` which inflated spacing when `p0` and `p3` are larger than flanks!
        for &(i, j) in &[(0, 1), (0, 2), (1, 2), (1, 3), (2, 3)] {
            s_side = s_side.max(pair_spacing(active_scales[i], active_scales[j]));
        }
    }
    let d_lead_rig = 41.8_f64;
    let d_lead_px = d_lead_rig * active_scales[0];
    let tri_h = s_side * 0.866_025_403_784_438_6;

    let mut best_cost = f64::INFINITY;
    let mut best_pts: Vec<(f64, f64)> = Vec::with_capacity(n);

    const STEPS: usize = 24;
    for k in 0..STEPS {
        let theta = wrap_angle(preferred_angle + (k as f64) * (TAU / STEPS as f64));
        let (uy, ux) = theta.sin_cos();
        let vx = -uy;
        let vy = ux;

        let mut pts = Vec::with_capacity(n);
        // Leader sits at exact 3D ground-plane `D_REACH = 41.8` projection (matching single-char HERO = -45°:
        // Δx = +29.6px, Δy = -11.1px at 100% scale) so clicking from Idle punches strictly in-place!
        let p0 = (cx + d_lead_px * ux, cy + d_lead_px * uy * se);
        pts.push(p0);
        if n == 2 {
            let a1 = theta + 0.35;
            pts.push((p0.0 + s_side * a1.cos(), p0.1 + s_side * a1.sin()));
        } else {
            pts.push((
                p0.0 + tri_h * ux - 0.5 * s_side * vx,
                p0.1 + tri_h * uy - 0.5 * s_side * vy,
            ));
            pts.push((
                p0.0 + tri_h * ux + 0.5 * s_side * vx,
                p0.1 + tri_h * uy + 0.5 * s_side * vy,
            ));
            if n >= 4 {
                // Compact 4-char stopped kite: pulls the 4th character (`뚱떡이`) snugly inward
                // between the two mid-flanks (~40..51px closer than a 2.0*tri_h diamond!) with clean
                // zero-overlap clearance at both uniform 1.00 and mixed scales.
                const FOURTH_DEPTH_MULT: f64 = 1.56;
                pts.push((
                    p0.0 + (FOURTH_DEPTH_MULT * tri_h) * ux,
                    p0.1 + (FOURTH_DEPTH_MULT * tri_h) * uy,
                ));
            }
        }

        // Rigidly translate the whole formation ONLY as needed so every character's body center
        // lies inside the union of all monitors (preserves EXACT side length `S` everywhere!).
        let mut total_tx = 0.0_f64;
        let mut total_ty = 0.0_f64;
        for _ in 0..4 {
            let mut pos_x = 0.0_f64;
            let mut neg_x = 0.0_f64;
            let mut pos_y = 0.0_f64;
            let mut neg_y = 0.0_f64;
            for (i, &(px, py)) in pts.iter().enumerate() {
                let by = py - BODY_CENTER_Y_OFFSET * active_scales[i];
                let (qx, qy, d) = project_body_center_to_monitors(monitors, px, by);
                if d > 1e-6 {
                    let ox = qx - px;
                    let oy = qy - by;
                    if ox > 0.0 {
                        pos_x = pos_x.max(ox);
                    } else {
                        neg_x = neg_x.min(ox);
                    }
                    if oy > 0.0 {
                        pos_y = pos_y.max(oy);
                    } else {
                        neg_y = neg_y.min(oy);
                    }
                }
            }
            let sx = pos_x + neg_x;
            let sy = pos_y + neg_y;
            if sx.abs() < 1e-6 && sy.abs() < 1e-6 {
                break;
            }
            total_tx += sx;
            total_ty += sy;
            for p in &mut pts {
                p.0 += sx;
                p.1 += sy;
            }
        }

        let mut oob_pen = 0.0;
        for (i, &(px, py)) in pts.iter().enumerate() {
            let by = py - BODY_CENTER_Y_OFFSET * active_scales[i];
            let (_, _, d) = project_body_center_to_monitors(monitors, px, by);
            if d > 0.1 {
                oob_pen += 5000.0 + d * 100.0;
            }
        }

        let shift_mag = total_tx.hypot(total_ty);
        let rig_dist = |px: f64, py: f64, sc: f64| -> f64 {
            ((px - cx) / sc).hypot((py - cy) / (sc * se))
        };
        let d0_rig = rig_dist(pts[0].0, pts[0].1, active_scales[0]);
        let lead_err = (d0_rig - d_lead_rig).abs();
        let mut overlap_pen = 0.0;
        let mut order_pen = 0.0;
        for (i, &(px, py)) in pts.iter().enumerate() {
            let di_rig = rig_dist(px, py, active_scales[i]);
            let min_cur_rig = 34.0;
            if di_rig < min_cur_rig {
                overlap_pen += (min_cur_rig - di_rig) * 8.0;
            }
            if i > 0 && d0_rig > di_rig + 1.0 {
                order_pen += 350.0 + (d0_rig - di_rig) * 4.0;
            }
        }
        let ang_pen = wrap_angle(theta - preferred_angle).abs() * 16.0;
        let cost = oob_pen + shift_mag * 3.0 + lead_err * 1.4 + overlap_pen + order_pen + ang_pen;

        if cost < best_cost {
            best_cost = cost;
            best_pts = pts;
        }
    }

    best_pts
}

/// Smooth continuous separation on the multi-monitor union with ZERO discrete 180° flips:
/// keeps the character's body center inside `∪ monitors` (seam-crossing allowed!) and smoothly
/// clears all `anchors` (`(ax, ay, min_dist)`).
fn separate_in_bounds_smooth(
    raw: (f64, f64),
    monitors: &[MonitorRect],
    scale: f64,
    anchors: &[(f64, f64, f64)],
) -> (f64, f64) {
    let (mut x, mut y) = clamp_anchor_to_monitors(monitors, raw.0, raw.1, scale);
    let mon = monitor_for_point(monitors, x, y);
    let (cx, cy) = mon.center();

    for _ in 0..4 {
        for &(ax, ay, min_d) in anchors {
            let mut dx = x - ax;
            let mut dy = y - ay;
            let d = dx.hypot(dy);
            if d < min_d {
                if d < 1e-3 {
                    let ix = cx - ax;
                    let iy = cy - ay;
                    let il = ix.hypot(iy).max(1e-3);
                    dx = ix / il;
                    dy = iy / il;
                } else {
                    dx /= d;
                    dy /= d;
                }
                let need = min_d - d;
                (x, y) = clamp_anchor_to_monitors(monitors, x + dx * need, y + dy * need, scale);
                let post_d = (x - ax).hypot(y - ay);
                if post_d < min_d * 0.96 {
                    let ix = cx - ax;
                    let iy = cy - ay;
                    let il = ix.hypot(iy).max(1e-3);
                    let slide = (min_d - post_d) * 0.65;
                    (x, y) = clamp_anchor_to_monitors(
                        monitors,
                        x + ix / il * slide,
                        y + iy / il * slide,
                        scale,
                    );
                }
            }
        }
    }
    (x, y)
}

/// Kinematic Tractor-Trailer Leash Chain + Continuous Formation Blend (`stop_blend ∈ [0, 1]`):
/// - Stepped sequentially (`Leader -> Follower A -> Follower B`) on the EXACT same tick so
///   followers read the JUST-STEPPED position of the character ahead with ZERO frame lag!
/// - Follower speed caps reference a single clean source of truth: **Leader's sliding 1.0-second
///   peak speed** (`leader_peak_1s`, with a tiny 25ms OS polling-jitter guard):
///   - Follower A (rank 1): `98%` of Leader's 1.0s peak speed
///   - Follower B (rank 2): `96%` of Leader's 1.0s peak speed
/// - Eliminates accordion lag on Follower B, prevents premature speed collapse when Leader stops
///   after a fast flick, and self-cleans automatically once 1.0s passes!
struct FormationManager {
    leash_dir: [(f64, f64); CHAR_SLOTS],
    smooth_target: [Option<(f64, f64)>; CHAR_SLOTS],
    in_triangle: bool,
    stop_blend: f64,
    stop_elapsed: f64,
    cursor_anchor: Option<(f64, f64)>,
    cursor_moving_now: bool,
    triangle_anchor: Option<(f64, f64)>,
    triangle_targets: Vec<(f64, f64)>,
    last_active_sig: u8,
    last_scales: [f64; CHAR_SLOTS],
    /// Monotonic simulation clock (seconds) + sliding 1.0s window of Leader's speed.
    sim_time: f64,
    leader_speed_smooth: f64,
    leader_speed_hist: VecDeque<(f64, f64)>,
}

impl FormationManager {
    fn new() -> Self {
        Self {
            leash_dir: [(0.707, -0.707); CHAR_SLOTS],
            smooth_target: [None; CHAR_SLOTS],
            in_triangle: false,
            stop_blend: 0.0,
            stop_elapsed: 0.0,
            cursor_anchor: None,
            cursor_moving_now: true,
            triangle_anchor: None,
            triangle_targets: Vec::new(),
            last_active_sig: 0,
            last_scales: [1.0; CHAR_SLOTS],
            sim_time: 0.0,
            leader_speed_smooth: 0.0,
            leader_speed_hist: VecDeque::with_capacity(80),
        }
    }

    fn reset(&mut self) {
        self.smooth_target = [None; CHAR_SLOTS];
        self.in_triangle = false;
        self.stop_blend = 0.0;
        self.stop_elapsed = 0.0;
        self.cursor_anchor = None;
        self.cursor_moving_now = true;
        self.triangle_anchor = None;
        self.triangle_targets.clear();
        self.leader_speed_smooth = 0.0;
        self.leader_speed_hist.clear();
    }

    fn exit_triangle(&mut self) {
        self.in_triangle = false;
        self.stop_elapsed = 0.0;
        self.triangle_anchor = None;
    }

    /// Fixed top-speed ratio relative to Leader's 1.0s peak speed:
    /// - Rank 1 = `98%`, Rank 2 = `96%`, Rank 3 = `94%`.
    /// - `뚱떡이` (`GaetteokChubby`) is ALWAYS capped at `94%` even when fewer than 4 characters are active!
    #[inline]
    fn follower_speed_ratio(rank: usize, ch: CharacterId) -> f64 {
        let by_rank = match rank {
            1 => 0.98,
            2 => 0.96,
            3 => 0.94,
            _ => (1.0 - 0.02 * rank as f64).max(0.85),
        };
        if ch == CharacterId::GaetteokChubby {
            by_rank.min(0.94)
        } else {
            by_rank
        }
    }

    /// Progressive acceleration inertia (`accel_tau`) and Hooke's-law elastic spring (`follow_tau`)
    /// time constants (`seconds`) for rear followers during mouse motion:
    /// - Produces an unmistakable, juicy progressive rubber-band stretch (`후열 A < 후열 B < 뚱떡이`)
    ///   whenever the mouse accelerates or sweeps briskly (`+65 / +95 / +133 px` at `1000 px/s`!),
    /// - Gently tapers at extreme flick speeds (`> 2500 px/s`) so the train never tears across the screen,
    /// - Immediately releases on `post_stop_chase` (`follow_tau = 0`) so followers zip back together cleanly!
    #[inline]
    fn follower_elastic_taus(rank: usize, ch: CharacterId, peak_px: f64) -> (f64, f64) {
        let (acc_base, fol_base): (f64, f64) = match rank {
            1 => (0.048, 0.085),
            2 => (0.085, 0.125),
            3 => (0.135, 0.175),
            _ => (0.150, 0.195),
        };
        let (acc_b, fol_b) = if ch == CharacterId::GaetteokChubby {
            (acc_base.max(0.135), fol_base.max(0.175))
        } else {
            (acc_base, fol_base)
        };
        let taper = 1.0 / (1.0 + peak_px / 3200.0);
        (acc_b * taper, fol_b * taper)
    }

    /// Records Leader's just-stepped instantaneous desktop speed into the sliding 1.0-second peak
    /// window: fast attack (`0.006s`) on acceleration so Rank 1 is never artificially starved on a
    /// sudden mouse flick, while keeping `0.025s` smoothing on decay.
    fn record_leader_speed(&mut self, dt: f64, raw_speed: f64) {
        self.sim_time += dt;
        let tau = if raw_speed > self.leader_speed_smooth {
            0.006
        } else {
            0.025
        };
        self.leader_speed_smooth +=
            (raw_speed - self.leader_speed_smooth) * (1.0 - (-dt / tau).exp());
        self.leader_speed_hist
            .push_back((self.sim_time, self.leader_speed_smooth));
        let cutoff = self.sim_time - 1.0;
        while let Some(&(t, _)) = self.leader_speed_hist.front() {
            if t < cutoff {
                self.leader_speed_hist.pop_front();
            } else {
                break;
            }
        }
    }

    /// Highest Leader speed recorded within the past `1.0` second.
    #[inline]
    fn leader_peak_1s(&self) -> f64 {
        self.leader_speed_hist
            .iter()
            .map(|&(_, v)| v)
            .fold(0.0_f64, f64::max)
    }

    /// Phase 1 (before stepping Leader): configures monitors/multi-mode, detects cursor motion vs
    /// stillness using an anchor (so slow drags never falsely tick `stop_elapsed`), updates
    /// `in_triangle` / `stop_blend`, and configures Leader's drive.
    fn prepare_leader(
        &mut self,
        dt: f64,
        active: &[usize],
        cfg: &AppConfig,
        buddies: &mut [BuddyController; CHAR_SLOTS],
        monitors: &[MonitorRect],
        cursor: (f64, f64),
    ) {
        let active_sig = active.iter().fold(0u8, |acc, &i| acc | (1u8 << i));
        let scales_changed =
            (0..CHAR_SLOTS).any(|i| (self.last_scales[i] - cfg.slots[i].scale).abs() > 1e-4);
        if active_sig != self.last_active_sig || scales_changed {
            self.last_active_sig = active_sig;
            for i in 0..CHAR_SLOTS {
                self.last_scales[i] = cfg.slots[i].scale;
            }
            self.reset();
        }

        let is_multi = active.len() >= 2;
        for (rank, &slot) in active.iter().enumerate() {
            buddies[slot].set_multi_mode(is_multi);
            buddies[slot].set_is_leader(rank == 0);
            buddies[slot].set_shake_detect(rank == 0);
            buddies[slot].set_monitors(monitors);
        }

        if active.len() <= 1 {
            if let Some(&slot) = active.first() {
                buddies[slot].set_formation_drive(None);
            }
            self.reset();
            return;
        }

        let leader_slot = active[0];

        // Anchor-based mouse stillness check: Leader Busy is determined SOLELY by whether the
        // mouse cursor is moving (`> 2.5px` from anchor). Clicking, scrolling the wheel, or
        // rim-kicking while the mouse is stationary leaves `in_triangle` intact so rear followers
        // remain completely undisturbed in their Idle animations!
        let cursor_moved = match self.cursor_anchor {
            None => {
                self.cursor_anchor = Some(cursor);
                true
            }
            Some((ax, ay)) => {
                if (cursor.0 - ax).hypot(cursor.1 - ay) > 2.5 {
                    self.cursor_anchor = Some(cursor);
                    true
                } else {
                    false
                }
            }
        };
        let leader_dragging =
            buddies[leader_slot].is_dragging() || buddies[leader_slot].is_wheel_dragging();
        if leader_dragging {
            self.in_triangle = false;
            self.triangle_anchor = None;
            self.stop_blend = 0.0;
            self.stop_elapsed = 0.0;
        }
        let leader_busy = cursor_moved || leader_dragging;
        self.cursor_moving_now = leader_busy;

        if self.cursor_moving_now {
            self.stop_elapsed = 0.0;
            if let Some((ax, ay)) = self.triangle_anchor {
                if (cursor.0 - ax).hypot(cursor.1 - ay) > 10.0 {
                    self.in_triangle = false;
                    self.triangle_anchor = None;
                }
            }
            self.stop_blend = (self.stop_blend - dt / 0.20).max(0.0);
        } else {
            // Match single-character behavior: if a nearby toy ball is waiting to be kicked (or is
            // actively being kicked) before entering the Idle triangle, hold off `in_triangle` so the
            // character stands, faces the ball, and kicks it away FIRST, then walks to the Idle spot!
            // Keeping `stop_elapsed` capped at `0.15s` preserves rear followers' post-stop chase while
            // deferring the `0.45s` triangle transition until the kick finishes cleanly.
            let pre_idle_toy_busy = !self.in_triangle
                && (buddies[leader_slot].has_nearby_toy()
                    || buddies[leader_slot].is_toy_kicking()
                    || active[1..].iter().any(|&slot| {
                        buddies[slot].is_toy_kicking()
                            || (buddies[slot].has_nearby_toy() && buddies[slot].is_idle_standing())
                    }));
            if pre_idle_toy_busy {
                self.stop_elapsed = (self.stop_elapsed + dt).min(0.15);
            } else {
                self.stop_elapsed += dt;
            }
            if !self.in_triangle
                && !pre_idle_toy_busy
                && self.stop_elapsed >= 0.45
                && !leader_dragging
            {
                let active_scales: Vec<f64> = active.iter().map(|&s| cfg.slots[s].scale).collect();
                let mut pts = compute_stopped_formation(cursor, monitors, &active_scales, -FRAC_PI_4);
                if pts.len() == 3 && active.len() == 3 {
                    let c1 = buddies[active[1]].pos_screen();
                    let c2 = buddies[active[2]].pos_screen();
                    let d_keep = (c1.0 - pts[1].0).hypot(c1.1 - pts[1].1)
                        + (c2.0 - pts[2].0).hypot(c2.1 - pts[2].1);
                    let d_swap = (c1.0 - pts[2].0).hypot(c1.1 - pts[2].1)
                        + (c2.0 - pts[1].0).hypot(c2.1 - pts[1].1);
                    if d_swap + 4.0 < d_keep {
                        pts.swap(1, 2);
                    }
                } else if pts.len() == 4 && active.len() == 4 {
                    let c = [
                        buddies[active[1]].pos_screen(),
                        buddies[active[2]].pos_screen(),
                        buddies[active[3]].pos_screen(),
                    ];
                    const PERMS: [[usize; 3]; 6] = [
                        [1, 2, 3],
                        [1, 3, 2],
                        [2, 1, 3],
                        [2, 3, 1],
                        [3, 1, 2],
                        [3, 2, 1],
                    ];
                    let mut best_p = [1, 2, 3];
                    let mut best_d = f64::INFINITY;
                    for (pi, &perm) in PERMS.iter().enumerate() {
                        let d = (c[0].0 - pts[perm[0]].0).hypot(c[0].1 - pts[perm[0]].1)
                            + (c[1].0 - pts[perm[1]].0).hypot(c[1].1 - pts[perm[1]].1)
                            + (c[2].0 - pts[perm[2]].0).hypot(c[2].1 - pts[perm[2]].1)
                            + if pi == 0 { 0.0 } else { 4.0 };
                        if d < best_d {
                            best_d = d;
                            best_p = perm;
                        }
                    }
                    let orig = [pts[1], pts[2], pts[3]];
                    pts[1] = orig[best_p[0] - 1];
                    pts[2] = orig[best_p[1] - 1];
                    pts[3] = orig[best_p[2] - 1];
                }
                self.triangle_targets = pts;
                self.triangle_anchor = Some(cursor);
                self.in_triangle = true;
            }
            if self.in_triangle {
                self.stop_blend = (self.stop_blend + dt / 0.45).min(1.0);
            } else {
                self.stop_blend = (self.stop_blend - dt / 0.20).max(0.0);
            }
        }

        const WALK_LEAD: f64 = 175.0;
        let sb = self.stop_blend * self.stop_blend * (3.0 - 2.0 * self.stop_blend);
        if self.in_triangle && self.triangle_targets.len() == active.len() && sb > 0.001 {
            let lead_sc = cfg.slots[leader_slot].scale.max(0.4);
            buddies[leader_slot].set_formation_drive(Some(FormationDrive {
                x_px: self.triangle_targets[0].0,
                y_px: self.triangle_targets[0].1,
                max_speed: WALK_LEAD / lead_sc,
                accel: 520.0 / lead_sc,
                accel_tau: 0.0,
                follow_tau: 0.0,
                slow_radius: 28.0 / lead_sc,
                walk_only: true,
            }));
        } else {
            buddies[leader_slot].set_formation_drive(None);
        }
    }

    /// Phase 2 (called AFTER `active[rank - 1]` has ALREADY stepped on this exact tick!):
    /// Computes follower `rank`'s tractor-trailer leash target from the ahead character's live
    /// position and caps its **scale-invariant ground pixel speed** at `ratio * leader_peak_1s`
    /// (`98% / 96% / 94%`, with `뚱떡이` ALWAYS `94%`), regardless of per-character `Size` scales!
    fn prepare_follower(
        &mut self,
        rank: usize,
        dt: f64,
        active: &[usize],
        cfg: &AppConfig,
        buddies: &mut [BuddyController; CHAR_SLOTS],
        monitors: &[MonitorRect],
    ) {
        if rank == 0 || rank >= active.len() {
            return;
        }
        if rank == 1 {
            let lead_slot = active[0];
            // Normalize Leader speed to scale-invariant desktop ground px/s (`raw_rig_speed * scale`)
            let lead_raw_px = buddies[lead_slot].raw_speed() * cfg.slots[lead_slot].scale;
            self.record_leader_speed(dt, lead_raw_px);
        }

        let parent_slot = active[rank - 1];
        let slot = active[rank];
        let sc = cfg.slots[slot].scale;
        let parent_pos = buddies[parent_slot].pos_screen();
        let cur_pos = buddies[slot].pos_screen();

        // Update smooth kinematic leash vector (`parent -> follower`):
        // - Normal trailing (`d >= s_pair * 0.92`): crisp `0.035s` (zero straight-line flick lag!)
        // - Close U-turn pass-by (`d < s_pair * 0.92`): smoothly softens up to `0.20s` so the leash
        //   sweeps softly around instead of whipping 180° when Leader cuts back across Follower!
        let s_pair = pair_spacing(cfg.slots[parent_slot].scale, sc);
        let vx = cur_pos.0 - parent_pos.0;
        let vy = cur_pos.1 - parent_pos.1;
        let d = vx.hypot(vy);
        let close_k = 1.0 - ((d - s_pair * 0.40) / (s_pair * 0.52)).clamp(0.0, 1.0);
        if d > 8.0 {
            let ux = vx / d;
            let uy = vy / d;
            let tau_leash = 0.035 + 0.165 * close_k * close_k;
            let k = 1.0 - (-dt / tau_leash).exp();
            let nx = self.leash_dir[rank].0 + (ux - self.leash_dir[rank].0) * k;
            let ny = self.leash_dir[rank].1 + (uy - self.leash_dir[rank].1) * k;
            let nl = nx.hypot(ny);
            if nl > 1e-4 {
                self.leash_dir[rank] = (nx / nl, ny / nl);
            }
        }

        let raw = (
            parent_pos.0 + self.leash_dir[rank].0 * s_pair,
            parent_pos.1 + self.leash_dir[rank].1 * s_pair,
        );
        let mut anchors: Vec<(f64, f64, f64)> = Vec::with_capacity(rank);
        for prev in 0..rank {
            let prev_slot = active[prev];
            let p_live = buddies[prev_slot].pos_screen();
            let min_s = pair_spacing(cfg.slots[prev_slot].scale, sc);
            anchors.push((p_live.0, p_live.1, min_s));
        }
        let c_raw = separate_in_bounds_smooth(raw, monitors, sc, &anchors);
        // Proximity-only U-turn target damper: zero lag when trailing normally (`close_k == 0`),
        // smoothly damped (`tau` up to `0.085s`) ONLY when Leader cuts inside `s_pair` on a U-turn!
        let c_pt = match self.smooth_target[rank] {
            Some((sx, sy)) if close_k > 0.01 => {
                let tau_t = 0.085 * close_k;
                let kt = 1.0 - (-dt / tau_t).exp();
                let nx = sx + (c_raw.0 - sx) * kt;
                let ny = sy + (c_raw.1 - sy) * kt;
                let clamped = clamp_anchor_to_monitors(monitors, nx, ny, sc);
                self.smooth_target[rank] = Some(clamped);
                clamped
            }
            _ => {
                self.smooth_target[rank] = Some(c_raw);
                c_raw
            }
        };

        let sb = self.stop_blend * self.stop_blend * (3.0 - 2.0 * self.stop_blend);
        let has_tri = self.triangle_targets.len() == active.len() && sb > 0.001;
        let (tx, ty) = if has_tri {
            let t_pt = self.triangle_targets[rank];
            clamp_anchor_to_monitors(
                monitors,
                c_pt.0 + (t_pt.0 - c_pt.0) * sb,
                c_pt.1 + (t_pt.1 - c_pt.1) * sb,
                sc,
            )
        } else {
            c_pt
        };

        // 3 distinct scale-invariant speed regimes for Rear Followers (`ratio`: A = 98%, B = 96%, 뚱떡이 = 94%):
        // Computed in desktop ground px/s, then converted into follower `slot`'s local rig-units/s (`/ sc`)
        // so a 60%-scale character and a 140%-scale character move at their EXACT desktop speed ratios!
        // 1) Moving (`stop_elapsed < 0.06s`): `walk_only = false`, `max_px = max(leader_peak_1s * ratio, walk_cap_px)`
        // 2) Post-stop chase (`stop_elapsed >= 0.06s`, before diamond walk settle):
        //    `walk_only = false`, `max_px = 320.0 * ratio` (`313.6` / `307.2` / `300.8` px/s, lively Run/Fly catch-up!)
        // 3) Stopped formation walk settle (`in_triangle && stop_elapsed >= 0.50s && dist_final <= 125 * sc`):
        //    `walk_only = true`, `max_px = 175.0 * ratio` (`171.5` / `168.0` / `164.5` px/s)
        let ch = CharacterId::ALL[slot];
        let ratio = Self::follower_speed_ratio(rank, ch);
        let peak_px = self.leader_peak_1s();
        let cap_px = (peak_px * ratio).max(80.0);
        let (accel_tau, follow_tau) = Self::follower_elastic_taus(rank, ch, peak_px);

        const WALK_LEAD: f64 = 175.0;
        const POST_STOP_CHASE_BASE: f64 = 320.0;
        let walk_cap_px = WALK_LEAD * ratio;
        let chase_cap_px = POST_STOP_CHASE_BASE * ratio;
        let inv_sc = 1.0 / sc.max(0.4);
        let dist_final = if has_tri {
            let t_pt = self.triangle_targets[rank];
            (t_pt.0 - cur_pos.0).hypot(t_pt.1 - cur_pos.1)
        } else {
            f64::INFINITY
        };
        let walk_now =
            has_tri && self.in_triangle && self.stop_elapsed >= 0.50 && dist_final <= 125.0 * sc;
        let post_stop_chase = !self.cursor_moving_now && self.stop_elapsed >= 0.06;

        let drive = if walk_now {
            FormationDrive {
                x_px: tx,
                y_px: ty,
                max_speed: walk_cap_px * inv_sc,
                accel: 520.0 * inv_sc,
                accel_tau: 0.0,
                follow_tau: 0.0,
                slow_radius: 28.0 * inv_sc,
                walk_only: true,
            }
        } else if post_stop_chase {
            FormationDrive {
                x_px: tx,
                y_px: ty,
                max_speed: chase_cap_px * inv_sc,
                accel: 0.0,
                accel_tau: 0.024,
                follow_tau: 0.0,
                slow_radius: 12.0 * inv_sc,
                walk_only: false,
            }
        } else {
            FormationDrive {
                x_px: tx,
                y_px: ty,
                max_speed: cap_px.max(walk_cap_px) * inv_sc,
                accel: 0.0,
                accel_tau,
                follow_tau,
                slow_radius: 12.0 * inv_sc,
                walk_only: false,
            }
        };
        buddies[slot].set_formation_drive(Some(drive));
    }

    /// Convenience sequential stepper used by `--smoke-test` and `--multi-audit`: runs the EXACT
    /// same `prepare_leader -> step Leader -> prepare_follower -> step Follower` pipeline as `App::tick`.
    #[cfg(feature = "dev-audit")]
    fn step_all(
        &mut self,
        dt: f64,
        t_ms: f64,
        active: &[usize],
        cfg: &AppConfig,
        buddies: &mut [BuddyController; CHAR_SLOTS],
        monitors: &[MonitorRect],
        cursor: (f64, f64),
    ) -> [Option<BuddyFrame>; CHAR_SLOTS] {
        let mut frames = [None; CHAR_SLOTS];
        if active.is_empty() {
            return frames;
        }
        self.prepare_leader(dt, active, cfg, buddies, monitors, cursor);
        let leader = active[0];
        frames[leader] = Some(buddies[leader].step(dt, t_ms));
        for rank in 1..active.len() {
            self.prepare_follower(rank, dt, active, cfg, buddies, monitors);
            let slot = active[rank];
            frames[slot] = Some(buddies[slot].step(dt, t_ms));
        }
        frames
    }
}

struct LayeredSurface {
    hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: *mut std::ffi::c_void,
    bits: *mut u8,
    w: u32,
    h: u32,
    visible: bool,
    has_rendered: bool,
    last_win_x: i32,
    last_win_y: i32,
    last_alpha: u8,
    canvas: Canvas2d,
}

impl LayeredSurface {
    fn new_lazy(hwnd: HWND) -> Self {
        Self {
            hwnd,
            mem_dc: null_mut(),
            dib: null_mut(),
            old_bmp: null_mut(),
            bits: null_mut(),
            w: 0,
            h: 0,
            visible: false,
            has_rendered: false,
            last_win_x: i32::MIN,
            last_win_y: i32::MIN,
            last_alpha: 255,
            canvas: Canvas2d::new(1, 1),
        }
    }

    /// Resizes the GDI DIB & Canvas2d using 32px bucket sizing so moving/rolling objects whose
    /// bounding box fluctuates by a few pixels do NOT destroy & recreate GDI DIBs every frame!
    fn resize_dib(&mut self, min_w: u32, min_h: u32) {
        let req_w = min_w.max(16);
        let req_h = min_h.max(16);
        let bucket_w = (req_w + 31) & !31;
        let bucket_h = (req_h + 31) & !31;
        if !self.dib.is_null()
            && self.w >= req_w
            && self.h >= req_h
            && self.w <= bucket_w + 64
            && self.h <= bucket_h + 64
        {
            return;
        }
        let w = bucket_w;
        let h = bucket_h;
        self.free_dib();
        self.has_rendered = false;
        self.canvas.ensure_size(w, h);
        // SAFETY: Allocates top-down 32-bit BGRA DIB section selected into private memory DC.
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
                let old = SelectObject(mem_dc, dib as _);
                self.mem_dc = mem_dc;
                self.dib = dib;
                self.old_bmp = old;
                self.bits = bits as *mut u8;
                self.w = w;
                self.h = h;
            }
        }
    }

    fn free_dib(&mut self) {
        // SAFETY: Restores original bitmap before freeing DIB & DC.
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
            self.w = 0;
            self.h = 0;
        }
    }

    fn hide(&mut self) {
        if self.visible {
            // SAFETY: Valid window handle owned by this thread.
            unsafe {
                ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.has_rendered = false;
    }

    fn present(&mut self, screen_x: i32, screen_y: i32) {
        self.present_with_alpha(screen_x, screen_y, 255);
    }

    fn present_with_alpha(&mut self, screen_x: i32, screen_y: i32, constant_alpha: u8) {
        if self.bits.is_null() || self.mem_dc.is_null() {
            return;
        }
        let byte_len = (self.w as usize) * (self.h as usize) * 4;
        // SAFETY: `self.bits` points to `w * h * 4` bytes owned by `self.dib`.
        unsafe {
            let dst = std::slice::from_raw_parts_mut(self.bits, byte_len);
            self.canvas.copy_premultiplied_bgra_into(dst);

            if !self.visible {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
            let pt_dst = POINT {
                x: screen_x,
                y: screen_y,
            };
            let sz = SIZE {
                cx: self.w as i32,
                cy: self.h as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: constant_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let screen_dc = GetDC(null_mut());
            let _ = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                &pt_dst,
                &sz,
                self.mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(null_mut(), screen_dc);
        }
        self.has_rendered = true;
        self.last_win_x = screen_x;
        self.last_win_y = screen_y;
        self.last_alpha = constant_alpha;
    }

    /// Presents the ALREADY-RENDERED DIB without re-rasterizing or copying BGRA pixels.
    /// Completely skips `UpdateLayeredWindow` if position & alpha are also unchanged!
    fn present_cached(&mut self, screen_x: i32, screen_y: i32, constant_alpha: u8) {
        if !self.has_rendered || self.mem_dc.is_null() {
            return;
        }
        if self.visible
            && self.last_win_x == screen_x
            && self.last_win_y == screen_y
            && self.last_alpha == constant_alpha
        {
            return;
        }
        // SAFETY: Reuses existing premultiplied BGRA DIB in `self.mem_dc`.
        unsafe {
            if !self.visible {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                self.visible = true;
            }
            let pt_dst = POINT {
                x: screen_x,
                y: screen_y,
            };
            let sz = SIZE {
                cx: self.w as i32,
                cy: self.h as i32,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: constant_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let screen_dc = GetDC(null_mut());
            let _ = UpdateLayeredWindow(
                self.hwnd,
                screen_dc,
                &pt_dst,
                &sz,
                self.mem_dc,
                &pt_src,
                0,
                &blend,
                ULW_ALPHA,
            );
            ReleaseDC(null_mut(), screen_dc);
        }
        self.last_win_x = screen_x;
        self.last_win_y = screen_y;
        self.last_alpha = constant_alpha;
    }
}

/// Per-state BipedRig rasterization cadence:
/// - `Run`, `Fly`: 30 FPS (while window translation & alpha still run smoothly at 60 FPS!)
/// - `Sleep`: 20 FPS
/// - `Idle` & all other interactive animations: 60 FPS (unchanged frames auto-skipped!)
#[inline]
fn buddy_target_render_interval(state: &str) -> f64 {
    match state {
        "sleep" => 1.0 / 20.0,
        "run" | "fly" => 1.0 / 30.0,
        _ => 0.0,
    }
}

/// Computes `(cfg_occ_hash, full_vis_hash)` for a character frame:
/// - `cfg_occ_hash`: character skin/accessory/wings/outline/scale/box + active `under_buddy` ball occluders
/// - `full_vis_hash`: `cfg_occ_hash` + sub-pixel draw offset + `hat_sway` + all quantized `Pose` channels
fn compute_buddy_visual_hashes(
    frame: &BuddyFrame,
    draw_x: f64,
    draw_y: f64,
    surf_w: u32,
    surf_h: u32,
    ch: CharacterId,
    scfg: CharacterSlotConfig,
    toys: &[YarnBall],
) -> (u64, u64) {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mix_u = |h: &mut u64, v: u64| {
        *h ^= v;
        *h = h.wrapping_mul(0x0000_0100_0000_01b3);
    };
    let q = |v: f64, k: f64| -> u64 { (v * k).round() as i64 as u64 };

    mix_u(&mut h, ch as u64);
    mix_u(&mut h, scfg.wings as u64);
    mix_u(&mut h, scfg.accessory as u64);
    mix_u(&mut h, scfg.bell_style.sanitize_for(ch) as u64);
    mix_u(&mut h, scfg.outline_style as u64);
    mix_u(&mut h, scfg.outline_style.resolve_hex().unwrap_or(0) as u64);
    mix_u(&mut h, q(frame.scale, 1000.0));
    mix_u(&mut h, surf_w as u64);
    mix_u(&mut h, surf_h as u64);
    let se_v = rig::se();
    for toy in toys.iter().take(TOY_SLOTS) {
        if toy.under_buddy && toy.fall_hole.is_none() {
            let r_eff = toy.r * toy.draw_scale.clamp(0.04, 1.0);
            mix_u(&mut h, 1);
            mix_u(&mut h, q((toy.x - frame.x) / frame.scale, 8.0));
            mix_u(&mut h, q((toy.y + r_eff) / frame.scale, 8.0));
            mix_u(&mut h, q((toy.z * se_v - frame.y) / (frame.scale * se_v), 8.0));
            mix_u(&mut h, q(r_eff / frame.scale, 16.0));
        }
    }
    let cfg_occ_hash = h;

    mix_u(&mut h, q(draw_x, 12.0));
    mix_u(&mut h, q(draw_y, 12.0));
    for &sw in &frame.hat_sway {
        mix_u(&mut h, q(sw, 25.0));
    }
    let p = &frame.pose;
    for v in [
        p.root.x, p.root.y, p.root.z, p.root.pivot_y,
        p.pelvis.x, p.pelvis.y, p.pelvis.z,
        p.chest.x, p.chest.y, p.chest.z,
        p.head.x, p.head.y, p.head.z,
        p.arm_l.x, p.arm_l.y, p.arm_l.z,
        p.arm_r.x, p.arm_r.y, p.arm_r.z,
        p.leg_l.x, p.leg_l.y, p.leg_l.z,
        p.leg_r.x, p.leg_r.y, p.leg_r.z,
    ] {
        mix_u(&mut h, q(v, 25.0));
    }
    for v in [
        p.root.yaw, p.root.pitch, p.root.roll, p.root.squash,
        p.pelvis.roll, p.chest.roll,
        p.head.yaw, p.head.pitch, p.head.roll,
        p.ear_l.pitch, p.ear_l.splay, p.ear_r.pitch, p.ear_r.splay,
        p.arm_l.curl, p.arm_r.curl, p.leg_l.curl, p.leg_r.curl,
        p.tail.lift, p.tail.side, p.tail.curl_up, p.tail.curl_side, p.tail.wave, p.tail.phase, p.tail.ground,
        p.wings.flap, p.wings.spread, p.wings.pitch,
        p.eyes.open, p.eyes.look_x, p.eyes.look_y, p.eyes.happy, p.eyes.dizzy, p.eyes.squint, p.eyes.phase,
        p.mouth.open, p.mouth.grin,
        p.spinner.alpha, p.spinner.phase,
        p.shadow.alpha, p.shadow.scale,
        p.fx.zzz, p.fx.hearts, p.fx.stars, p.fx.impact_l, p.fx.impact_r,
        p.fx.purr, p.fx.meow, p.fx.loud, p.fx.boil, p.fx.dust, p.fx.yawn, p.fx.phase,
    ] {
        mix_u(&mut h, q(v, 250.0));
    }
    (cfg_occ_hash, h)
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        self.free_dib();
    }
}

#[derive(Clone, Copy)]
struct DragTrack {
    down_x: f64,
    down_y: f64,
    down_at: Instant,
    toy_slot: Option<usize>,
    active_grip: bool,
}

#[derive(Clone, Copy)]
struct MidDragTrack {
    down_x: f64,
    down_y: f64,
    last_x: f64,
    last_y: f64,
    rolling: bool,
}

struct AppState {
    msg_hwnd: HWND,
    buddy_surfaces: [LayeredSurface; CHAR_SLOTS],
    toy_surfaces: [LayeredSurface; TOY_SLOTS],
    hole_surfaces: [LayeredSurface; HOLE_SLOTS],
    tray_icon: HICON,
    tray_guid: GUID,
    tray_uses_guid: bool,
    tray_added: bool,
    hotkey_registered: bool,
    cfg: AppConfig,
    paused: bool,
    in_tray_menu: bool,

    virt_x: i32,
    virt_y: i32,
    virt_w: i32,
    virt_h: i32,
    monitor_layout: MonitorLayout,

    rig: BipedRig,
    buddies: [BuddyController; CHAR_SLOTS],
    formation: FormationManager,
    toys: Vec<YarnBall>,
    sound: SoundEngine,
    vol_watcher: SystemVolumeWatcher,
    anim_watcher: AnimStoreWatcher,

    start_instant: Instant,
    last_tick: Instant,
    last_aux_poll: Instant,
    last_theme_poll: Instant,
    last_theme_hex: u32,
    last_topmost_refresh: Instant,
    last_input_dw_time: u32,
    last_mouse_tick: u32,
    last_mouse_pt: (i32, i32),
    last_typing_at: Option<Instant>,
    typing_alpha: f64,
    hover_alpha: [f64; CHAR_SLOTS],
    drag: Option<DragTrack>,
    mid_drag: Option<MidDragTrack>,
    last_toy_click_ms: f64,
    last_z_order: Vec<isize>,
    staggered_meows: Vec<(Instant, usize, f64)>,
    buddy_render_accum: [f64; CHAR_SLOTS],
    buddy_vis_hash: [u64; CHAR_SLOTS],
    buddy_cfg_hash: [u64; CHAR_SLOTS],
    toy_vis_hash: [u64; TOY_SLOTS],
}

thread_local! {
    static APP: RefCell<Option<AppState>> = const { RefCell::new(None) };
}

fn build_tray_hicon(rig: &mut BipedRig, ch: CharacterId, outline_style: OutlineStyle) -> HICON {
    let sz = 32u32;
    let cv = rig::render_avatar_canvas(rig, ch, outline_style, sz);
    // SAFETY: Creates 32x32 BGRA DIB + zero AND mask for `CreateIconIndirect`, freeing temporary bitmaps.
    unsafe {
        let screen_dc = GetDC(null_mut());
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: sz as i32,
            biHeight: -(sz as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: sz * sz * 4,
            biXPelsPerMeter: 0,
            biYPelsPerMeter: 0,
            biClrUsed: 0,
            biClrImportant: 0,
        };
        let mut bits: *mut std::ffi::c_void = null_mut();
        let hbm_color =
            CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let zero_mask = [0u8; 128];
        let hbm_mask = CreateBitmap(sz as i32, sz as i32, 1, 1, zero_mask.as_ptr() as *const _);
        ReleaseDC(null_mut(), screen_dc);
        if hbm_color.is_null() || hbm_mask.is_null() || bits.is_null() {
            if !hbm_color.is_null() {
                DeleteObject(hbm_color as _);
            }
            if !hbm_mask.is_null() {
                DeleteObject(hbm_mask as _);
            }
            return null_mut();
        }
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (sz * sz * 4) as usize);
        cv.copy_premultiplied_bgra_into(dst);
        let ii = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hicon = CreateIconIndirect(&ii);
        DeleteObject(hbm_color as _);
        DeleteObject(hbm_mask as _);
        hicon
    }
}

impl AppState {
    fn register_pause_hotkey(&mut self) {
        if self.hotkey_registered {
            // SAFETY: Unregisters our previously registered Pause hotkey ID on `msg_hwnd`.
            unsafe {
                let _ = UnregisterHotKey(self.msg_hwnd, HOTKEY_PAUSE_ID);
            }
            self.hotkey_registered = false;
        }
        let hk = self.cfg.pause_hotkey;
        // SAFETY: Registers standard hook-free Win32 global hotkey on `msg_hwnd`.
        let ok = unsafe { RegisterHotKey(self.msg_hwnd, HOTKEY_PAUSE_ID, hk.modifiers, hk.vk) };
        self.hotkey_registered = ok != 0;
    }

    fn unregister_pause_hotkey(&mut self) {
        if self.hotkey_registered {
            // SAFETY: Cleans up global hotkey before exit.
            unsafe {
                let _ = UnregisterHotKey(self.msg_hwnd, HOTKEY_PAUSE_ID);
            }
            self.hotkey_registered = false;
        }
    }

    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        if self.paused {
            if let Some(md) = self.mid_drag.take() {
                if md.rolling {
                    let leader = self.cfg.primary_slot();
                    self.buddies[leader].on_middle_up();
                }
            }
            self.drag = None;
            for b in &mut self.buddies {
                b.drop_grip();
            }
            self.sound.hush();
            for s in &mut self.buddy_surfaces {
                s.hide();
            }
            for s in &mut self.toy_surfaces {
                s.hide();
            }
            for s in &mut self.hole_surfaces {
                s.hide();
            }
        }
        settings_window::sync_snapshot(self.cfg.to_settings_snapshot(self.paused));
    }

    fn enqueue_staggered_meows(&mut self, loud: f64) {
        let active = self.cfg.active_slots();
        let now = Instant::now();
        self.staggered_meows.clear();
        for (rank, &slot) in active.iter().enumerate() {
            let delay_ms = (rank as u64) * 140;
            self.staggered_meows
                .push((now + Duration::from_millis(delay_ms), slot, loud));
        }
    }

    fn toy_sticker_color(&self) -> Option<Rgba> {
        let p = self.cfg.primary_slot();
        self.cfg.slots[p].outline_style.resolve_hex().map(Rgba::from_hex)
    }

    fn refresh_windows_theme_outline(&mut self) {
        let new_hex = character::refresh_window_theme_bg_hex();
        if new_hex != self.last_theme_hex {
            self.last_theme_hex = new_hex;
            let any_theme = self
                .cfg
                .slots
                .iter()
                .any(|s| s.enabled && s.outline_style == OutlineStyle::WindowTheme);
            if any_theme {
                let sc = self.toy_sticker_color();
                for toy in &mut self.toys {
                    toy.set_sticker_color(sc);
                }
                self.update_tray_icon();
            }
        }
    }

    fn refresh_virtual_bounds(&mut self, reset_toys: bool) {
        // SAFETY: Queries virtual desktop bounds across all attached monitors.
        unsafe {
            self.virt_x = GetSystemMetrics(SM_XVIRTUALSCREEN);
            self.virt_y = GetSystemMetrics(SM_YVIRTUALSCREEN);
            self.virt_w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(320);
            self.virt_h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(240);
        }
        let toy_scale = self.cfg.max_active_scale();
        let mons = enumerate_monitor_rects(self.virt_x, self.virt_y, self.virt_w, self.virt_h);
        self.monitor_layout = MonitorLayout::from_monitors(mons, 17.0 * toy_scale);
        for b in &mut self.buddies {
            b.set_bounds(self.virt_w as f64, self.virt_h as f64);
        }
        for toy in &mut self.toys {
            toy.set_bounds(
                0.0,
                self.virt_w as f64,
                0.0,
                self.virt_h as f64,
                toy_scale,
                reset_toys,
            );
        }
        self.formation.reset();
    }

    fn sync_toys_from_config(&mut self) {
        let sc = self.toy_sticker_color();
        let toy_scale = self.cfg.max_active_scale();
        let mut new_toys = Vec::new();
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Reads current cursor position to spawn newly checked toy nearby.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let mon = monitor_for_point(
            &self.monitor_layout.monitors,
            (pt.x - self.virt_x) as f64,
            (pt.y - self.virt_y) as f64,
        );
        let (mcx, mcy) = mon.center();

        for kind in ToyKind::ALL {
            if !self.cfg.active_toys.contains(kind) {
                continue;
            }
            if let Some(pos) = self.toys.iter().position(|t| t.kind == kind) {
                let mut existing = self.toys.remove(pos);
                existing.set_sticker_color(sc);
                new_toys.push(existing);
            } else {
                let mut b = YarnBall::new_with_kind(kind);
                b.set_sticker_color(sc);
                b.set_bounds(
                    0.0,
                    self.virt_w as f64,
                    0.0,
                    self.virt_h as f64,
                    toy_scale,
                    true,
                );
                let idx = new_toys.len() as f64;
                let rx = (mcx + (idx - 2.0) * 52.0).clamp(mon.left + 48.0, mon.right - 48.0);
                let ry = (mcy + 36.0).clamp(mon.top + 48.0, mon.bottom - 48.0);
                b.summon_to(rx, ry);
                new_toys.push(b);
            }
        }
        self.toys = new_toys;
        for i in self.toys.len()..TOY_SLOTS {
            self.toy_surfaces[i].hide();
        }
    }

    fn summon_all_toys_center(&mut self) {
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Reads cursor to pick active monitor center.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let mon = monitor_for_point(
            &self.monitor_layout.monitors,
            (pt.x - self.virt_x) as f64,
            (pt.y - self.virt_y) as f64,
        );
        let (cx, cy) = mon.center();
        let n = self.toys.len();
        if n == 1 {
            self.toys[0].summon_to(cx, cy);
        } else {
            let rad = 64.0 + (n as f64) * 6.0;
            for (i, toy) in self.toys.iter_mut().enumerate() {
                let ang = (i as f64 / n.max(1) as f64) * TAU;
                toy.summon_to(cx + ang.cos() * rad, cy + ang.sin() * (rad * 0.72));
            }
        }
    }

    fn add_all_toys(&mut self) {
        for kind in ToyKind::ALL {
            self.cfg.active_toys.set(kind, true);
        }
        self.cfg.save();
        self.sync_toys_from_config();
    }

    fn clear_all_toys(&mut self) {
        self.cfg.active_toys.clear();
        self.cfg.save();
        self.toys.clear();
        if self.drag.as_ref().and_then(|d| d.toy_slot).is_some() {
            self.drag = None;
        }
        for b in &mut self.buddies {
            b.drop_grip();
            b.set_nearby_toy(None);
        }
        for s in &mut self.toy_surfaces {
            s.hide();
        }
        for s in &mut self.hole_surfaces {
            s.hide();
        }
    }

    fn tray_tooltip(&self) -> String {
        let active = self.cfg.active_slots();
        let names: Vec<&str> = active
            .iter()
            .map(|&i| CharacterId::ALL[i].korean_name())
            .collect();
        format!("CakeCursor - {}", names.join(", "))
    }

    fn init_tray_icon(&mut self) {
        let p = self.cfg.primary_slot();
        let new_icon = build_tray_hicon(
            &mut self.rig,
            CharacterId::ALL[p],
            self.cfg.slots[p].outline_style,
        );
        if !new_icon.is_null() {
            self.tray_icon = new_icon;
        }
        let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.msg_hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_GUID;
        nid.uCallbackMessage = WM_TRAYICON;
        nid.hIcon = self.tray_icon;
        nid.guidItem = self.tray_guid;
        let tip = self.tray_tooltip();
        for (dst, ch) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
            *dst = ch;
        }
        // SAFETY: Registers tray icon with stable GUID; falls back to uID if GUID collides.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                self.tray_uses_guid = true;
                self.tray_added = true;
            } else {
                nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
                if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                    self.tray_uses_guid = false;
                    self.tray_added = true;
                }
            }
        }
    }

    fn update_tray_icon(&mut self) {
        let p = self.cfg.primary_slot();
        let new_icon = build_tray_hicon(
            &mut self.rig,
            CharacterId::ALL[p],
            self.cfg.slots[p].outline_style,
        );
        if new_icon.is_null() {
            return;
        }
        let old = self.tray_icon;
        self.tray_icon = new_icon;
        if self.tray_added {
            let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.msg_hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_ICON | NIF_TIP | if self.tray_uses_guid { NIF_GUID } else { 0 };
            nid.hIcon = self.tray_icon;
            nid.guidItem = self.tray_guid;
            let tip = self.tray_tooltip();
            for (dst, ch) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
                *dst = ch;
            }
            // SAFETY: Updates registered tray icon bitmap & tooltip.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            }
        }
        if !old.is_null() {
            // SAFETY: Frees previous owned `HICON`.
            unsafe {
                let _ = DestroyIcon(old);
            }
        }
    }

    fn remove_tray_icon(&mut self) {
        if self.tray_added {
            let mut nid: NOTIFYICONDATAW = unsafe { zeroed() };
            nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = self.msg_hwnd;
            nid.uID = 1;
            nid.uFlags = if self.tray_uses_guid { NIF_GUID } else { 0 };
            nid.guidItem = self.tray_guid;
            // SAFETY: Removes our tray icon cleanly before exit.
            unsafe {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.tray_added = false;
        }
        if !self.tray_icon.is_null() {
            // SAFETY: Frees owned tray `HICON`.
            unsafe {
                let _ = DestroyIcon(self.tray_icon);
            }
            self.tray_icon = null_mut();
        }
    }

    fn show_tray_context_menu(&mut self) {
        if self.in_tray_menu {
            return;
        }
        self.in_tray_menu = true;
        // SAFETY: Builds minimal 2-item right-click tray menu (`Settings`, `Exit Program`) and destroys it cleanly.
        let cmd = unsafe {
            let menu = CreatePopupMenu();
            if menu.is_null() {
                self.in_tray_menu = false;
                return;
            }
            let w_set = wide_null("Settings");
            let w_exit = wide_null("Exit Program");
            let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_SETTINGS, w_set.as_ptr());
            let _ = AppendMenuW(menu, MF_STRING, TRAY_CMD_EXIT, w_exit.as_ptr());
            let mut pt = POINT { x: 0, y: 0 };
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.msg_hwnd);
            let selected = TrackPopupMenu(
                menu,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.msg_hwnd,
                null(),
            );
            let _ = PostMessageW(self.msg_hwnd, WM_NULL, 0, 0);
            let _ = DestroyMenu(menu);
            selected as usize
        };
        self.in_tray_menu = false;
        match cmd {
            TRAY_CMD_SETTINGS => self.open_settings_popup(None),
            TRAY_CMD_EXIT => unsafe {
                let _ = PostMessageW(self.msg_hwnd, WM_CLOSE, 0, 0);
            },
            _ => {}
        }
    }

    fn apply_reverted_snapshot(&mut self, snap: SettingsSnapshot) {
        let prev_enabled: [bool; CHAR_SLOTS] = std::array::from_fn(|i| self.cfg.slots[i].enabled);
        let prev_hk = self.cfg.pause_hotkey;
        self.cfg.slots = snap.slots;
        if !self.cfg.slots.iter().any(|s| s.enabled) {
            self.cfg.slots[CharacterId::Gaetteok.slot_index()].enabled = true;
        }
        self.cfg.active_toys = snap.active_toys;
        if snap.volume_pct == 0 {
            self.cfg.sound_enabled = false;
            self.cfg.sound_volume = 0.0;
        } else {
            self.cfg.sound_enabled = true;
            self.cfg.sound_volume = (snap.volume_pct.min(100) as f32) / 100.0;
        }
        self.cfg.transparent_while_typing = snap.transparent_while_typing;
        self.cfg.fade_on_cursor_hover = snap.fade_on_cursor_hover;
        self.cfg.pause_hotkey = snap.pause_hotkey;
        self.cfg.save();

        for i in 0..CHAR_SLOTS {
            self.buddies[i].set_wings(self.cfg.slots[i].wings.is_enabled());
            self.buddies[i].set_scale(self.cfg.slots[i].scale);
            if !self.cfg.slots[i].enabled {
                self.buddy_surfaces[i].hide();
                self.buddies[i].drop_grip();
                self.buddies[i].set_nearby_toy(None);
            } else if !prev_enabled[i] {
                let mut pt = POINT { x: 0, y: 0 };
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let cx = (pt.x - self.virt_x) as f64;
                let cy = (pt.y - self.virt_y) as f64;
                let active = self.cfg.active_slots();
                let scales: Vec<f64> = active.iter().map(|&k| self.cfg.slots[k].scale).collect();
                let spots = compute_stopped_formation(
                    (cx, cy),
                    &self.monitor_layout.monitors,
                    &scales,
                    -FRAC_PI_4,
                );
                if let Some(rank) = active.iter().position(|&k| k == i) {
                    if let Some(&(sx, sy)) = spots.get(rank) {
                        self.buddies[i].snap_to_pos(sx, sy, cx, cy);
                    }
                }
            }
        }
        self.formation.reset();
        self.sound.set_enabled(self.cfg.sound_enabled);
        self.sound.set_volume(self.cfg.sound_volume);
        if !self.cfg.transparent_while_typing {
            self.typing_alpha = 1.0;
        }
        if !self.cfg.fade_on_cursor_hover {
            self.hover_alpha = [1.0; CHAR_SLOTS];
        }
        if prev_hk != self.cfg.pause_hotkey {
            self.register_pause_hotkey();
        }
        if self.paused != snap.paused {
            self.toggle_pause();
        }
        let toy_scale = self.cfg.max_active_scale();
        self.monitor_layout.update_radii(17.0 * toy_scale);
        self.sync_toys_from_config();
        let sc = self.toy_sticker_color();
        for toy in &mut self.toys {
            toy.set_sticker_color(sc);
            toy.set_bounds(0.0, self.virt_w as f64, 0.0, self.virt_h as f64, toy_scale, false);
        }
        self.update_tray_icon();
    }

    fn open_settings_popup(&self, tab: Option<SettingsTab>) {
        settings_window::open_settings_window(
            self.msg_hwnd,
            self.cfg.to_settings_snapshot(self.paused),
            tab,
        );
    }

    fn process_settings_actions(&mut self) {
        let actions = settings_window::take_pending_actions();
        for act in actions {
            match act {
                SettingsAction::ToggleCharacterEnabled(slot) => {
                    if slot >= CHAR_SLOTS {
                        continue;
                    }
                    let enabled_count = self.cfg.slots.iter().filter(|s| s.enabled).count();
                    if self.cfg.slots[slot].enabled && enabled_count <= 1 {
                        continue;
                    }
                    let now_on = !self.cfg.slots[slot].enabled;
                    self.cfg.slots[slot].enabled = now_on;
                    self.cfg.save();

                    if !now_on {
                        self.buddy_surfaces[slot].hide();
                        self.buddies[slot].drop_grip();
                        self.buddies[slot].set_nearby_toy(None);
                    } else {
                        // Snap newly enabled character cleanly to its in-bounds formation spot!
                        let mut pt = POINT { x: 0, y: 0 };
                        // SAFETY: Reads cursor coordinates for clean spawn placement.
                        unsafe {
                            let _ = GetCursorPos(&mut pt);
                        }
                        let cx = (pt.x - self.virt_x) as f64;
                        let cy = (pt.y - self.virt_y) as f64;
                        let active = self.cfg.active_slots();
                        let scales: Vec<f64> = active.iter().map(|&i| self.cfg.slots[i].scale).collect();
                        let spots = compute_stopped_formation(
                            (cx, cy),
                            &self.monitor_layout.monitors,
                            &scales,
                            -FRAC_PI_4,
                        );
                        if let Some(rank) = active.iter().position(|&i| i == slot) {
                            if let Some(&(sx, sy)) = spots.get(rank) {
                                self.buddies[slot].snap_to_pos(sx, sy, cx, cy);
                            }
                        }
                    }
                    self.formation.reset();
                    let toy_scale = self.cfg.max_active_scale();
                    self.monitor_layout.update_radii(17.0 * toy_scale);
                    for toy in &mut self.toys {
                        toy.set_bounds(
                            0.0,
                            self.virt_w as f64,
                            0.0,
                            self.virt_h as f64,
                            toy_scale,
                            false,
                        );
                    }
                    self.update_tray_icon();
                }
                SettingsAction::SetCharacterAccessory(slot, acc) => {
                    if slot < CHAR_SLOTS {
                        let ch = CharacterId::ALL[slot];
                        self.cfg.slots[slot].accessory = acc.sanitize_for(ch);
                        self.cfg.save();
                    }
                }
                SettingsAction::SetCharacterBell(slot, bell) => {
                    if slot < CHAR_SLOTS {
                        let ch = CharacterId::ALL[slot];
                        self.cfg.slots[slot].bell_style = bell.sanitize_for(ch);
                        self.cfg.save();
                    }
                }
                SettingsAction::SetCharacterWings(slot, ws) => {
                    if slot < CHAR_SLOTS {
                        self.cfg.slots[slot].wings = ws;
                        self.cfg.save();
                        self.buddies[slot].set_wings(ws.is_enabled());
                    }
                }
                SettingsAction::SetCharacterOutline(slot, st) => {
                    if slot < CHAR_SLOTS {
                        self.cfg.slots[slot].outline_style = st;
                        self.cfg.save();
                        let sc = self.toy_sticker_color();
                        for toy in &mut self.toys {
                            toy.set_sticker_color(sc);
                        }
                        self.update_tray_icon();
                    }
                }
                SettingsAction::SetCharacterScale(slot, raw_scale) => {
                    if slot < CHAR_SLOTS {
                        let snapped = CharacterSlotConfig::snap_scale(raw_scale);
                        self.cfg.slots[slot].scale = snapped;
                        self.cfg.save();
                        self.buddies[slot].set_scale(snapped);
                        self.formation.reset();
                        let toy_scale = self.cfg.max_active_scale();
                        self.monitor_layout.update_radii(17.0 * toy_scale);
                        for toy in &mut self.toys {
                            toy.set_bounds(
                                0.0,
                                self.virt_w as f64,
                                0.0,
                                self.virt_h as f64,
                                toy_scale,
                                false,
                            );
                        }
                    }
                }
                SettingsAction::ToggleToy(kind) => {
                    self.cfg.active_toys.toggle(kind);
                    self.cfg.save();
                    self.sync_toys_from_config();
                }
                SettingsAction::AddAllToys => self.add_all_toys(),
                SettingsAction::RemoveAllToys => self.clear_all_toys(),
                SettingsAction::SummonAllToysCenter => self.summon_all_toys_center(),
                SettingsAction::SetVolumePct(pct) => {
                    let snapped = ((pct / 25) * 25).min(100);
                    if snapped == 0 {
                        self.cfg.sound_enabled = false;
                        self.cfg.sound_volume = 0.0;
                        self.cfg.save();
                        self.sound.set_enabled(false);
                        self.sound.set_volume(0.0);
                    } else {
                        self.cfg.sound_enabled = true;
                        self.cfg.sound_volume = snapped as f32 / 100.0;
                        self.cfg.save();
                        self.sound.set_enabled(true);
                        self.sound.set_volume(self.cfg.sound_volume);
                        self.enqueue_staggered_meows(1.0);
                    }
                }
                SettingsAction::ToggleTypingFade => {
                    self.cfg.transparent_while_typing = !self.cfg.transparent_while_typing;
                    self.cfg.save();
                    if !self.cfg.transparent_while_typing {
                        self.typing_alpha = 1.0;
                    }
                }
                SettingsAction::ToggleHoverFade => {
                    self.cfg.fade_on_cursor_hover = !self.cfg.fade_on_cursor_hover;
                    self.cfg.save();
                    if !self.cfg.fade_on_cursor_hover {
                        self.hover_alpha = [1.0; CHAR_SLOTS];
                    }
                }
                SettingsAction::SetPauseHotkey(hk) => {
                    self.cfg.pause_hotkey = hk;
                    self.cfg.save();
                    self.register_pause_hotkey();
                }
                SettingsAction::TogglePauseNow => {
                    self.toggle_pause();
                }
                SettingsAction::OpenEditor => {
                    if let Ok(exe) = std::env::current_exe() {
                        let editor = exe.with_file_name("CakeEditor.exe");
                        if editor.exists() {
                            if let Some(s) = editor.to_str() {
                                shell_open_path(s);
                            }
                        }
                    }
                }
                SettingsAction::OpenLocalFolder => {
                    if let Some(dir) = AppConfig::dir() {
                        let _ = fs::create_dir_all(&dir);
                        if let Some(s) = dir.to_str() {
                            shell_open_path(s);
                        }
                    }
                }
                SettingsAction::CommitSettings => {
                    self.cfg.save();
                }
                SettingsAction::RevertSnapshot(snap) => {
                    self.apply_reverted_snapshot(snap);
                }
                SettingsAction::ExitProgram => {
                    // SAFETY: Posts clean close message to message loop.
                    unsafe {
                        let _ = PostMessageW(self.msg_hwnd, WM_CLOSE, 0, 0);
                    }
                }
            }
        }
        settings_window::sync_snapshot(self.cfg.to_settings_snapshot(self.paused));
    }

    fn hit_test_toys(&self, lx: f64, ly: f64) -> Option<(usize, ToyHitZone)> {
        let mut hit_rim: Option<usize> = None;
        for (i, toy) in self.toys.iter().enumerate() {
            match toy.hit_zone(lx, ly) {
                ToyHitZone::Center => return Some((i, ToyHitZone::Center)),
                ToyHitZone::Rim => {
                    if hit_rim.is_none() {
                        hit_rim = Some(i);
                    }
                }
                ToyHitZone::Miss => {}
            }
        }
        hit_rim.map(|i| (i, ToyHitZone::Rim))
    }

    fn on_toy_window_mouse(&mut self, msg: u32) {
        if self.paused || self.toys.is_empty() {
            return;
        }
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Reads current global cursor coordinates.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        self.last_mouse_tick = get_tick_count();
        self.last_mouse_pt = (pt.x, pt.y);
        let lx = (pt.x - self.virt_x) as f64;
        let ly = (pt.y - self.virt_y) as f64;
        let now_ms = self.start_instant.elapsed().as_secs_f64() * 1000.0;
        let active = self.cfg.active_slots();
        let leader = active[0];
        let leader_scale = self.cfg.slots[leader].scale;
        for &slot in &active {
            self.buddies[slot].on_pointer(lx, ly, now_ms);
        }

        // Exact CatCursor 50ms debounce prevents double kicks between WM_LBUTTONDOWN and Raw Input!
        if msg == WM_LBUTTONDOWN && (now_ms - self.last_toy_click_ms) > 50.0 {
            if let Some((slot, zone)) = self.hit_test_toys(lx, ly) {
                self.last_toy_click_ms = now_ms;
                match zone {
                    ToyHitZone::Rim => {
                        let _ = self.toys[slot].kick_from_rim_click(
                            lx,
                            ly,
                            self.buddies[leader].yaw(),
                            leader_scale,
                        );
                        self.buddies[leader].on_rim_kick();
                        self.sound.on_toy_bump(0.82);
                        self.drag = None;
                    }
                    ToyHitZone::Center => {
                        let r = self.toys[slot].r;
                        let ok = self.buddies[leader].grab(
                            r * 1.80 / leader_scale,
                            r * rig::ce(),
                            f64::INFINITY,
                        );
                        self.drag = Some(DragTrack {
                            down_x: lx,
                            down_y: ly,
                            down_at: Instant::now(),
                            toy_slot: Some(slot),
                            active_grip: ok,
                        });
                    }
                    ToyHitZone::Miss => {}
                }
            }
        } else if msg == WM_LBUTTONUP {
            if let Some(d) = self.drag.take() {
                if d.active_grip {
                    for &slot in &active {
                        self.buddies[slot].drop_grip();
                    }
                    if let Some(slot) = d.toy_slot {
                        if let Some(toy) = self.toys.get_mut(slot) {
                            let v = toy.vx.hypot(toy.vz);
                            let k = if v < 60.0 { 0.0 } else { (1100.0 / v).min(1.0) };
                            toy.vx *= k;
                            toy.vz *= k;
                        }
                    }
                }
            }
        }
    }

    fn on_raw_input(&mut self, hraw: HRAWINPUT) {
        if self.paused {
            return;
        }
        let hdr_sz = size_of::<RAWINPUTHEADER>() as u32;
        let mut sz = 0u32;
        // SAFETY: Two-step exact `GetRawInputData` query matching CatCursor (handles extended mouse/HID packets).
        let _ = unsafe { GetRawInputData(hraw, RID_INPUT, null_mut(), &mut sz, hdr_sz) };
        if sz == 0 || (sz as usize) > size_of::<RAWINPUT>() + 64 {
            return;
        }
        let mut buf = [0u64; 16];
        let mut read_sz = sz;
        // SAFETY: `buf` is 128 bytes >= `size_of::<RAWINPUT>() + 64`, 8-byte aligned for `RAWINPUT`.
        let got = unsafe {
            GetRawInputData(
                hraw,
                RID_INPUT,
                buf.as_mut_ptr() as *mut _,
                &mut read_sz,
                hdr_sz,
            )
        };
        if got == u32::MAX || got == 0 {
            return;
        }
        // SAFETY: `GetRawInputData` succeeded and filled a valid `RAWINPUT` header + payload in `buf`.
        let raw = unsafe { &*(buf.as_ptr() as *const RAWINPUT) };

        if raw.header.dwType != RIM_TYPEMOUSE {
            return;
        }

        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Reads current screen cursor position.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        self.last_mouse_tick = get_tick_count();
        self.last_mouse_pt = (pt.x, pt.y);
        let lx = (pt.x - self.virt_x) as f64;
        let ly = (pt.y - self.virt_y) as f64;
        let now_ms = self.start_instant.elapsed().as_secs_f64() * 1000.0;

        // SAFETY: `raw.header.dwType == RIM_TYPEMOUSE` guarantees `raw.data.mouse` union arm is active.
        let (btn_flags, btn_data) = unsafe {
            let m = raw.data.mouse;
            (
                m.Anonymous.Anonymous.usButtonFlags as u32,
                m.Anonymous.Anonymous.usButtonData as i16,
            )
        };

        let active = self.cfg.active_slots();
        let leader = active[0];
        let leader_scale = self.cfg.slots[leader].scale;
        for &slot in &active {
            self.buddies[slot].on_pointer(lx, ly, now_ms);
        }

        // Left button DOWN -> Leader ONLY handles toy rim-kick / toy grab / Left Punch!
        if (btn_flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0 {
            if let Some((ti, zone)) = self.hit_test_toys(lx, ly) {
                if (now_ms - self.last_toy_click_ms) > 50.0 {
                    self.last_toy_click_ms = now_ms;
                    match zone {
                        ToyHitZone::Rim => {
                            let _ = self.toys[ti].kick_from_rim_click(
                                lx,
                                ly,
                                self.buddies[leader].yaw(),
                                leader_scale,
                            );
                            self.buddies[leader].on_rim_kick();
                            self.sound.on_toy_bump(0.82);
                            self.drag = None;
                        }
                        ToyHitZone::Center => {
                            let r = self.toys[ti].r;
                            let ok = self.buddies[leader].grab(
                                r * 1.80 / leader_scale,
                                r * rig::ce(),
                                f64::INFINITY,
                            );
                            self.drag = Some(DragTrack {
                                down_x: lx,
                                down_y: ly,
                                down_at: Instant::now(),
                                toy_slot: Some(ti),
                                active_grip: ok,
                            });
                        }
                        ToyHitZone::Miss => {}
                    }
                }
            } else {
                self.drag = Some(DragTrack {
                    down_x: lx,
                    down_y: ly,
                    down_at: Instant::now(),
                    toy_slot: None,
                    active_grip: false,
                });
                self.buddies[leader].on_click(ActionSide::Left);
            }
        }

        // Desktop drag start threshold (held >= 220ms AND moved > 16.0px) -> Leader ONLY in multi-char mode!
        if let Some(d) = self.drag.as_mut() {
            if !d.active_grip && d.toy_slot.is_none() {
                let dist = (lx - d.down_x).hypot(ly - d.down_y);
                if d.down_at.elapsed().as_millis() >= 220 && dist > 16.0 {
                    if self.buddies[leader].grab(2.0, 0.0, f64::INFINITY) {
                        d.active_grip = true;
                    }
                }
            }
        }

        if (btn_flags & RI_MOUSE_LEFT_BUTTON_UP) != 0 {
            if let Some(d) = self.drag.take() {
                if d.active_grip {
                    for &slot in &active {
                        self.buddies[slot].drop_grip();
                    }
                    if let Some(slot) = d.toy_slot {
                        if let Some(toy) = self.toys.get_mut(slot) {
                            let v = toy.vx.hypot(toy.vz);
                            let k = if v < 60.0 { 0.0 } else { (1100.0 / v).min(1.0) };
                            toy.vx *= k;
                            toy.vz *= k;
                        }
                    }
                }
            }
        }

        // Right click punch -> Leader ONLY (strictly in-place when settled in triangle)!
        if (btn_flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0 {
            self.buddies[leader].on_click(ActionSide::Right);
        }

        // Middle click / drag roll -> Leader ONLY!
        if (btn_flags & RI_MOUSE_MIDDLE_BUTTON_DOWN) != 0 {
            self.mid_drag = Some(MidDragTrack {
                down_x: lx,
                down_y: ly,
                last_x: lx,
                last_y: ly,
                rolling: false,
            });
        }
        if let Some(md) = self.mid_drag.as_mut() {
            let moved_from_down = (lx - md.down_x).hypot(ly - md.down_y);
            let step_dx = lx - md.last_x;
            let step_dy = ly - md.last_y;
            if !md.rolling && moved_from_down > 8.0 {
                md.rolling = true;
                self.formation.exit_triangle();
                self.buddies[leader].set_formation_drive(None);
                self.buddies[leader].on_middle_drag(lx - md.down_x, ly - md.down_y, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            } else if md.rolling && (step_dx.abs() > 1e-4 || step_dy.abs() > 1e-4) {
                self.buddies[leader].on_middle_drag(step_dx, step_dy, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            }
        }
        if (btn_flags & RI_MOUSE_MIDDLE_BUTTON_UP) != 0 {
            if let Some(md) = self.mid_drag.take() {
                if md.rolling {
                    self.buddies[leader].on_middle_up();
                } else {
                    self.buddies[leader].on_click(ActionSide::Both);
                }
            }
        }
        // Mouse wheel -> Leader ONLY, rotating & rolling STRICTLY IN-PLACE (do NOT exit triangle)!
        if self.mid_drag.is_none() && (btn_flags & RI_MOUSE_WHEEL) != 0 && btn_data != 0 {
            let dy = -(btn_data as f64) * (100.0 / 120.0);
            self.buddies[leader].on_wheel(0.0, dy, now_ms);
        }
        if self.mid_drag.is_none() && (btn_flags & RI_MOUSE_HWHEEL) != 0 && btn_data != 0 {
            let dx = (btn_data as f64) * (100.0 / 120.0);
            self.buddies[leader].on_wheel(dx, 0.0, now_ms);
        }
    }

    fn tick(&mut self) {
        if self.paused {
            return;
        }
        let now = Instant::now();
        let dt = now.duration_since(self.last_tick).as_secs_f64().clamp(0.004, 0.05);
        self.last_tick = now;
        let now_ms = now.duration_since(self.start_instant).as_secs_f64() * 1000.0;

        let active = self.cfg.active_slots();
        let leader = active[0];

        // Poll cursor position even between raw mouse moves
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Reads current global cursor coordinates.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        if (pt.x, pt.y) != self.last_mouse_pt {
            self.last_mouse_pt = (pt.x, pt.y);
            self.last_mouse_tick = get_tick_count();
        }
        // Hook-free typing activity detection via official `GetLastInputInfo`:
        let lii_time = query_last_input_time();
        if lii_time != self.last_input_dw_time {
            self.last_input_dw_time = lii_time;
            let since_mouse = lii_time.wrapping_sub(self.last_mouse_tick);
            if since_mouse > 25 && since_mouse < 0x8000_0000 {
                self.last_typing_at = Some(now);
            }
        }
        let lx = (pt.x - self.virt_x) as f64;
        let ly = (pt.y - self.virt_y) as f64;
        for &slot in &active {
            self.buddies[slot].on_pointer(lx, ly, now_ms);
        }

        // Fire due staggered volume-change meows (each active character chirps with its own voice & bubble!)
        let mut remaining_meows = Vec::new();
        for (due, slot, loud) in self.staggered_meows.drain(..) {
            if now >= due {
                if slot < CHAR_SLOTS && self.cfg.slots[slot].enabled {
                    self.buddies[slot].trigger_meow(loud);
                }
            } else {
                remaining_meows.push((due, slot, loud));
            }
        }
        self.staggered_meows = remaining_meows;

        // Promote held left-button into DragPush (Leader ONLY) or ToyPush (Leader ONLY)
        let mut held_toy_idx: Option<usize> = None;
        if let Some(d) = self.drag.as_mut() {
            let dist = (lx - d.down_x).hypot(ly - d.down_y);
            if let Some(ti) = d.toy_slot {
                if ti < self.toys.len() {
                    held_toy_idx = Some(ti);
                    let se_v = rig::se();
                    let ce_v = rig::ce();
                    let ground_y = ly + self.toys[ti].r * ce_v;
                    self.toys[ti].carry(lx, ground_y / se_v, dt);
                    self.buddies[leader].set_toy_push_target(Some((self.toys[ti].x, ground_y)));
                }
            } else if !d.active_grip && d.down_at.elapsed().as_millis() >= 220 && dist > 16.0 {
                if self.buddies[leader].grab(2.0, 0.0, f64::INFINITY) {
                    d.active_grip = true;
                }
            }
        }
        for &slot in &active {
            if held_toy_idx.is_none() || slot != leader {
                self.buddies[slot].set_toy_push_target(None);
            }
        }

        // Poll held middle button drag -> directional Roll (Leader ONLY)
        if let Some(md) = self.mid_drag.as_mut() {
            let moved_from_down = (lx - md.down_x).hypot(ly - md.down_y);
            let step_dx = lx - md.last_x;
            let step_dy = ly - md.last_y;
            if !md.rolling && moved_from_down > 8.0 {
                md.rolling = true;
                self.formation.exit_triangle();
                self.buddies[leader].set_formation_drive(None);
                self.buddies[leader].on_middle_drag(lx - md.down_x, ly - md.down_y, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            } else if md.rolling && (step_dx.abs() > 1e-4 || step_dy.abs() > 1e-4) {
                self.buddies[leader].on_middle_drag(step_dx, step_dy, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            }
        }

        // Smooth typing semi-transparency fade
        let target_alpha = if self.cfg.transparent_while_typing {
            let typing_recent = self
                .last_typing_at
                .map(|t| t.elapsed().as_secs_f64() < TYPING_FADE_HOLD_SEC)
                .unwrap_or(false);
            if typing_recent {
                TYPING_TRANSLUCENT_ALPHA
            } else {
                1.0
            }
        } else {
            1.0
        };
        let fade_tau = if target_alpha < self.typing_alpha {
            0.08
        } else {
            0.16
        };
        self.typing_alpha += (target_alpha - self.typing_alpha) * (1.0 - (-dt / fade_tau).exp());

        // Auxiliary poll intervals: 90ms (busy cursor, WASAPI volume, JSON hot-reload) & 2000ms (theme)
        if now.duration_since(self.last_aux_poll).as_millis() >= 90 {
            self.last_aux_poll = now;
            let busy = is_system_busy_cursor();
            for &slot in &active {
                self.buddies[slot].set_loading(busy);
            }
            if let Some(loud) = self.vol_watcher.poll_change() {
                self.enqueue_staggered_meows(loud);
            }
            if let Some(pack) = self.anim_watcher.poll() {
                for b in &mut self.buddies {
                    b.apply_custom_pack(&pack);
                }
                settings_window::apply_custom_pack(&pack);
            }
        }
        let any_theme = self
            .cfg
            .slots
            .iter()
            .any(|s| s.enabled && s.outline_style == OutlineStyle::WindowTheme);
        if any_theme && now.duration_since(self.last_theme_poll).as_millis() >= 2000 {
            self.last_theme_poll = now;
            self.refresh_windows_theme_outline();
        }

        // Detect nearest resting toy per active character BEFORE `prepare_leader` so
        // `FormationManager` sees live `has_nearby_toy()` on the exact same tick and holds off
        // entering the Idle triangle until nearby ball(s) are kicked away first!
        for &slot in &active {
            let (bx, by) = self.buddies[slot].pos_screen();
            let bscale = self.buddies[slot].scale();
            let mut nearest_idle_toy: Option<(usize, f64, f64)> = None;
            let mut nearest_d = f64::INFINITY;
            for (i, toy) in self.toys.iter().enumerate() {
                if held_toy_idx == Some(i) || toy.fall_hole.is_some() {
                    continue;
                }
                let (tx, ty) = toy.center();
                let d = (tx - bx).hypot(ty - by);
                let trigger_dist = toy.r + 20.0 + 26.0 * bscale;
                if d <= trigger_dist && d < nearest_d {
                    nearest_d = d;
                    nearest_idle_toy = Some((i, tx, ty));
                }
            }
            self.buddies[slot].set_nearby_toy(nearest_idle_toy);
        }

        // Phase 1: Configure multi-monitor bounds & Leader drive BEFORE stepping Leader!
        self.formation.prepare_leader(
            dt,
            &active,
            &self.cfg,
            &mut self.buddies,
            &self.monitor_layout.monitors,
            (lx, ly),
        );

        // Step Leader FIRST so followers immediately read Leader's JUST-STEPPED position & raw_speed()
        // on this exact tick, AND any Shake Gently / Shake Hardly broadcasts cleanly on the same tick!
        // During Shake Gently, rear followers ALWAYS play `ButtWiggle`!
        let mut frames: [Option<BuddyFrame>; CHAR_SLOTS] = [None; CHAR_SLOTS];
        let leader_frame = self.buddies[leader].step(dt, now_ms);
        frames[leader] = Some(leader_frame);
        if let Some((shake_clip, shake_len_px, shake_anchor)) =
            self.buddies[leader].poll_started_shake()
        {
            let follower_clip = if matches!(
                shake_clip,
                ClipId::GentleSpin | ClipId::ButtWiggle | ClipId::BellyFlutter
            ) {
                ClipId::ButtWiggle
            } else {
                shake_clip
            };
            for &slot in &active[1..] {
                self.buddies[slot].trigger_sync_shake(follower_clip, shake_len_px, shake_anchor);
            }
        }
        // Phase 2: Sequential zero-lag follower updates (`R1 -> R2`), each reading the JUST-STEPPED
        // position and instantaneous speed of the character immediately ahead!
        for rank in 1..active.len() {
            self.formation.prepare_follower(
                rank,
                dt,
                &active,
                &self.cfg,
                &mut self.buddies,
                &self.monitor_layout.monitors,
            );
            let slot = active[rank];
            frames[slot] = Some(self.buddies[slot].step(dt, now_ms));
        }

        // Process emitted audio/gameplay events across all active slots without triple-clipping SFX!
        let mut any_stretching = false;
        let mut any_scratching = false;
        let mut purring_char: Option<CharacterId> = None;

        for (rank, &slot) in active.iter().enumerate() {
            let is_leader = rank == 0;
            let ch = CharacterId::ALL[slot];
            let frame = frames[slot].unwrap();
            if frame.state == "idleStretch" {
                any_stretching = true;
            }
            if frame.state == "idleScratch" {
                any_scratching = true;
            }
            if purring_char.is_none()
                && matches!(frame.state, "gentleSpin" | "buttWiggle" | "bellyFlutter")
            {
                purring_char = Some(ch);
            }
            let events: Vec<BuddyEvent> = self.buddies[slot].events.drain(..).collect();
            for ev in events {
                match ev {
                    BuddyEvent::StateChanged { state, prev } => {
                        if is_leader {
                            self.sound.on_state_change(state, prev);
                        }
                    }
                    BuddyEvent::Hit { side, x, y } => {
                        self.sound.on_punch_hit(side);
                        for toy in &mut self.toys {
                            toy.on_punch_hit(side, x, y, frame.scale, frame.pose.root.yaw);
                        }
                    }
                    BuddyEvent::Meow { loud } => self.sound.on_meow_slot(slot, loud, ch),
                    BuddyEvent::StretchYawn => self.sound.on_stretch_yawn_slot(slot, ch),
                    BuddyEvent::ScratchSqueak => self.sound.on_scratch_squeak(),
                    BuddyEvent::ToyKick {
                        toy_idx,
                        dir_x,
                        dir_z,
                    } => {
                        if let Some(toy) = self.toys.get_mut(toy_idx) {
                            let power = 260.0 + 70.0 * frame.scale;
                            toy.push(dir_x * power, dir_z * power, 72.0);
                            self.sound.on_toy_bump(0.55);
                        }
                    }
                }
            }
        }
        self.sound
            .sync_active_voice_gates(any_stretching, any_scratching, purring_char);

        // Step toys + pairwise collisions + multi-monitor corner holes (using Leader for drag/bump)
        for (i, toy) in self.toys.iter_mut().enumerate() {
            let held = held_toy_idx == Some(i);
            if !held {
                toy.bump(&leader_frame, dt);
            } else {
                toy.clear_buddy_vel();
            }
            toy.under_buddy = held
                || (toy.under_buddy && leader_frame.grip.is_some())
                || (toy.under_buddy
                    && (toy.x - leader_frame.x).hypot(toy.z - leader_frame.y / rig::se())
                        < 30.0 * leader_frame.scale + toy.r);
            match toy.step_with_layout(dt, held, &mut self.monitor_layout) {
                ToyStepEvent::FellIntoHole => self.sound.on_toy_drop(),
                ToyStepEvent::Respawned => self.sound.on_toy_bump(0.5),
                ToyStepEvent::None => {}
            }
        }
        let max_imp = resolve_toy_collisions(&mut self.toys, held_toy_idx);
        if max_imp > 75.0 {
            self.sound.on_toy_bump(((max_imp - 60.0) / 500.0) as f32);
        }
        self.monitor_layout.step_holes(dt);

        // Present open corner holes
        let mut hole_slot = 0usize;
        for hole in &self.monitor_layout.corners {
            if hole.open < 0.02 || hole_slot >= HOLE_SLOTS {
                continue;
            }
            let bb = hole.bounding_box();
            let x0 = bb[0].floor() as i32;
            let y0 = bb[1].floor() as i32;
            let w = ((bb[2] - bb[0]).ceil() as u32).clamp(32, 320);
            let h = ((bb[3] - bb[1]).ceil() as u32).clamp(32, 320);
            let surf = &mut self.hole_surfaces[hole_slot];
            surf.resize_dib(w, h);
            surf.canvas.clear();
            hole.draw(&mut surf.canvas, x0 as f64, y0 as f64);
            surf.present(self.virt_x + x0, self.virt_y + y0);
            hole_slot += 1;
        }
        for i in hole_slot..HOLE_SLOTS {
            self.hole_surfaces[i].hide();
        }

        // Present desktop toys (with dirty-state skip & 32px bucketed DIBs!)
        let toy_count = self.toys.len().min(TOY_SLOTS);
        for (i, toy) in self.toys.iter().enumerate().take(TOY_SLOTS) {
            let bb = toy.bounding_box();
            let x0 = bb[0].floor() as i32;
            let y0 = bb[1].floor() as i32;
            let w = ((bb[2] - bb[0]).ceil() as u32).clamp(32, 420);
            let h = ((bb[3] - bb[1]).ceil() as u32).clamp(32, 420);
            let surf = &mut self.toy_surfaces[i];
            surf.resize_dib(w, h);
            let th = toy.visual_hash(x0, y0)
                ^ ((surf.w as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15))
                ^ ((surf.h as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9));
            let win_x = self.virt_x + x0;
            let win_y = self.virt_y + y0;
            if surf.has_rendered && self.toy_vis_hash[i] == th {
                surf.present_cached(win_x, win_y, 255);
            } else {
                surf.canvas.clear();
                toy.draw(&mut surf.canvas, x0 as f64, y0 as f64);
                surf.present(win_x, win_y);
                self.toy_vis_hash[i] = th;
            }
        }
        for i in toy_count..TOY_SLOTS {
            self.toy_surfaces[i].hide();
            self.toy_vis_hash[i] = 0;
        }

        // Render & present all active bipedal characters with per-state FPS cadence
        // (`Run`/`Fly`: 30 FPS, `Idle`: 60 FPS, `Sleep`: 20 FPS, unchanged: skip!)
        let se_v = rig::se();
        for slot in 0..CHAR_SLOTS {
            let Some(frame) = frames[slot] else {
                self.buddy_surfaces[slot].hide();
                self.buddy_render_accum[slot] = 0.0;
                continue;
            };
            let scfg = self.cfg.slots[slot];
            let ch = CharacterId::ALL[slot];

            let pad = (145.0 * frame.scale).ceil() as i32;
            let box_w = (pad * 2).clamp(160, 560) as u32;
            let box_h = ((pad as f64 * 2.25).ceil() as i32).clamp(180, 640) as u32;
            let surf = &mut self.buddy_surfaces[slot];
            surf.resize_dib(box_w, box_h);
            let actual_w = surf.w;
            let actual_h = surf.h;
            let anchor_x = (actual_w as f64) * 0.5;
            let anchor_y = (actual_h as f64) * 0.62;
            let off_x = (frame.x - anchor_x).round();
            let off_y = (frame.y - anchor_y).round();
            let win_x = self.virt_x + off_x as i32;
            let win_y = self.virt_y + off_y as i32;
            let draw_x = frame.x - off_x;
            let draw_y = frame.y - off_y;

            self.buddy_render_accum[slot] += dt;
            let target_dt = buddy_target_render_interval(frame.state);
            let (cfg_h, vis_h) = compute_buddy_visual_hashes(
                &frame,
                draw_x,
                draw_y,
                actual_w,
                actual_h,
                ch,
                scfg,
                &self.toys,
            );
            let must_redraw = !surf.has_rendered
                || cfg_h != self.buddy_cfg_hash[slot]
                || (vis_h != self.buddy_vis_hash[slot]
                    && (target_dt <= 0.0 || self.buddy_render_accum[slot] >= target_dt - 0.002));

            if must_redraw {
                let draw_opts = DrawOpts {
                    x: draw_x,
                    y: draw_y,
                    scale: frame.scale,
                    character: ch,
                    wings: scfg.wings,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: scfg.accessory,
                    hat_sway: frame.hat_sway,
                    outline_style: scfg.outline_style,
                    bell_style: scfg.bell_style,
                };
                surf.canvas.clear();
                let sk = self.rig.draw(&mut surf.canvas, &frame.pose, draw_opts);

                // Per-pixel 3D Z-buffer occlusion against held/under-buddy ball(s)
                let outline_pad = if scfg.outline_style.resolve_hex().is_some() {
                    3.4 / frame.scale
                } else {
                    0.0
                };
                for toy in self.toys.iter().take(TOY_SLOTS) {
                    if toy.under_buddy && toy.fall_hole.is_none() {
                        let r_eff = toy.r * toy.draw_scale.clamp(0.04, 1.0);
                        let occ = BallOccluder {
                            center_rig: [
                                (toy.x - frame.x) / frame.scale,
                                (toy.y + r_eff) / frame.scale,
                                (toy.z * se_v - frame.y) / (frame.scale * se_v),
                            ],
                            r_rig: r_eff / frame.scale,
                            outline_rig: outline_pad,
                        };
                        self.rig
                            .occlude_by_ball(&mut surf.canvas, &sk, draw_opts, occ);
                    }
                }
                self.buddy_render_accum[slot] = 0.0;
                self.buddy_vis_hash[slot] = vis_h;
                self.buddy_cfg_hash[slot] = cfg_h;
            }

            // Pixel-accurate cursor-overlap fade (reads latest cached pixmap even on skipped rig frames!)
            // Exempt Shake Gently (`gentleSpin` / `buttWiggle` / `bellyFlutter`), Shake Hardly (`spinFall`),
            // Wheel scroll (`roll` / `wheel.pending`), and Middle-Button Drag (`mid_drag` / `wheel.drag`)
            // so characters stay 100% opaque when cursor crosses over them during those interactions!
            let hover_fade_exempt = matches!(
                frame.state,
                "gentleSpin" | "buttWiggle" | "bellyFlutter" | "spinFall" | "roll"
            ) || self.buddies[slot].is_wheel_or_roll_active()
                || self.buddies[leader].is_wheel_or_roll_active()
                || self.mid_drag.is_some();
            let mut cursor_overlaps = false;
            if self.cfg.fade_on_cursor_hover && !hover_fade_exempt {
                let cpx = (lx - off_x).round() as i32;
                let cpy = (ly - off_y).round() as i32;
                let cw_i = actual_w as i32;
                let ch_i = actual_h as i32;
                if cpx >= -4 && cpx < cw_i + 4 && cpy >= -4 && cpy < ch_i + 4 {
                    let px_data = surf.canvas.pixmap.data();
                    for &(dx, dy) in &[(0, 0), (-4, 0), (4, 0), (0, -4), (0, 4)] {
                        let sx = cpx + dx;
                        let sy = cpy + dy;
                        if sx >= 0 && sx < cw_i && sy >= 0 && sy < ch_i {
                            let idx = ((sy as usize) * (actual_w as usize) + (sx as usize)) * 4;
                            if px_data[idx + 3] > 20 {
                                cursor_overlaps = true;
                                break;
                            }
                        }
                    }
                }
            }
            let target_h = if cursor_overlaps {
                TYPING_TRANSLUCENT_ALPHA
            } else {
                1.0
            };
            let h_tau = if hover_fade_exempt {
                0.05
            } else if target_h < self.hover_alpha[slot] {
                0.08
            } else {
                0.14
            };
            self.hover_alpha[slot] +=
                (target_h - self.hover_alpha[slot]) * (1.0 - (-dt / h_tau).exp());
            let char_alpha_u8 = (self.typing_alpha.min(self.hover_alpha[slot]) * 255.0)
                .round()
                .clamp(48.0, 255.0) as u8;
            if must_redraw {
                surf.present_with_alpha(win_x, win_y, char_alpha_u8);
            } else {
                surf.present_cached(win_x, win_y, char_alpha_u8);
            }
        }

        // Dynamic 3D ground-depth Z-ordering across all active characters, toys, and corner holes!
        // Uses stack buffers (zero per-frame heap allocation!).
        let mut depth_layers: [(f64, HWND); CHAR_SLOTS + TOY_SLOTS] =
            [(0.0, null_mut()); CHAR_SLOTS + TOY_SLOTS];
        let mut depth_len = 0usize;
        for &slot in &active {
            if let Some(fr) = frames[slot] {
                depth_layers[depth_len] = (fr.y, self.buddy_surfaces[slot].hwnd);
                depth_len += 1;
            }
        }
        for (i, toy) in self.toys.iter().enumerate().take(TOY_SLOTS) {
            if self.toy_surfaces[i].visible {
                let z_key = if toy.under_buddy {
                    leader_frame.y - 1000.0 + toy.z * se_v * 0.001
                } else {
                    toy.z * se_v
                };
                depth_layers[depth_len] = (z_key, self.toy_surfaces[i].hwnd);
                depth_len += 1;
            }
        }
        depth_layers[..depth_len]
            .sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        let mut desired_order: [HWND; CHAR_SLOTS + TOY_SLOTS + HOLE_SLOTS] =
            [null_mut(); CHAR_SLOTS + TOY_SLOTS + HOLE_SLOTS];
        let mut desired_len = 0usize;
        for &(_, hw) in &depth_layers[..depth_len] {
            desired_order[desired_len] = hw;
            desired_len += 1;
        }
        for i in 0..hole_slot {
            if self.hole_surfaces[i].visible {
                desired_order[desired_len] = self.hole_surfaces[i].hwnd;
                desired_len += 1;
            }
        }
        let desired_order = &desired_order[..desired_len];

        let order_changed = self.last_z_order.len() != desired_order.len()
            || self
                .last_z_order
                .iter()
                .zip(desired_order.iter())
                .any(|(&prev, &cur)| prev != cur as isize);
        let periodic_refresh = now.duration_since(self.last_topmost_refresh).as_secs_f64() >= 1.5;
        if order_changed || periodic_refresh {
            self.last_z_order.clear();
            self.last_z_order
                .extend(desired_order.iter().map(|&h| h as isize));
            self.last_topmost_refresh = now;
            // SAFETY: Chains valid layered overlay windows back-to-front under `HWND_TOPMOST` without activating them.
            unsafe {
                let mut prev_hwnd = HWND_TOPMOST;
                for &hw in desired_order {
                    let _ = SetWindowPos(
                        hw,
                        prev_hwnd,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                    );
                    prev_hwnd = hw;
                }
            }
        }
    }
}

fn create_overlay_window(cls: *const u16, hinst: *mut std::ffi::c_void) -> HWND {
    // SAFETY: Creates non-activating click-through topmost layered window.
    unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls,
            null(),
            WS_POPUP,
            0,
            0,
            64,
            64,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    }
}

/// Exact CatCursor toy overlay window: omits `WS_EX_TRANSPARENT` so opaque toy pixels absorb clicks
/// (never clicking windows underneath!), while alpha==0 pixels remain click-through automatically!
fn create_toy_window(cls: *const u16, hinst: *mut std::ffi::c_void) -> HWND {
    // SAFETY: Creates non-activating topmost layered window without `WS_EX_TRANSPARENT`.
    unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls,
            null(),
            WS_POPUP,
            0,
            0,
            160,
            160,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        )
    }
}

unsafe extern "system" fn toy_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_MOUSEMOVE => {
            APP.with(|cell| {
                if let Ok(mut guard) = cell.try_borrow_mut() {
                    if let Some(app) = guard.as_mut() {
                        app.on_toy_window_mouse(msg);
                    }
                }
            });
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn register_raw_input(hwnd: HWND) {
    let devices = [
        // Mouse Raw Input only (pointer, click, scroll, middle drag) — zero keyboard hooks!
        RAWINPUTDEVICE {
            usUsagePage: 0x01,
            usUsage: 0x02,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
    ];
    // SAFETY: Valid `RAWINPUTDEVICE` descriptor for mouse input targeting `hwnd`.
    unsafe {
        let _ = RegisterRawInputDevices(
            devices.as_ptr(),
            devices.len() as u32,
            size_of::<RAWINPUTDEVICE>() as u32,
        );
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam == TIMER_FRAME_ID {
                APP.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(app) = g.as_mut() {
                            app.tick();
                        }
                    }
                });
            }
            0
        }
        WM_INPUT => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.on_raw_input(lparam as HRAWINPUT);
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TRAYICON => {
            let ev = (lparam & 0xFFFF) as u32;
            if ev == WM_LBUTTONUP {
                let _ = PostMessageW(hwnd, WM_APP_OPEN_SETTINGS, 0, 0);
            } else if ev == WM_RBUTTONUP {
                let _ = PostMessageW(hwnd, WM_APP_OPEN_TRAY_MENU, 0, 0);
            }
            0
        }
        WM_APP_OPEN_TRAY_MENU => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.show_tray_context_menu();
                    }
                }
            });
            0
        }
        WM_APP_OPEN_SETTINGS => {
            APP.with(|cell| {
                if let Ok(g) = cell.try_borrow() {
                    if let Some(app) = g.as_ref() {
                        app.open_settings_popup(None);
                    }
                }
            });
            0
        }
        WM_APP_SETTINGS_ACTION => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.process_settings_actions();
                    }
                }
            });
            0
        }
        WM_HOTKEY => {
            if wparam as i32 == HOTKEY_PAUSE_ID {
                APP.with(|cell| {
                    if let Ok(mut g) = cell.try_borrow_mut() {
                        if let Some(app) = g.as_mut() {
                            app.toggle_pause();
                        }
                    }
                });
            }
            0
        }
        WM_APP_SECOND_INSTANCE => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.enqueue_staggered_meows(1.0);
                        app.open_settings_popup(None);
                    }
                }
            });
            0
        }
        WM_APP_LIVE_TRIGGER => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        let pack = CustomAnimPack::load_default_location();
                        for b in &mut app.buddies {
                            b.apply_custom_pack(&pack);
                        }
                        settings_window::apply_custom_pack(&pack);
                        if let Some(&clip) = ALL_CLIPS.get(wparam) {
                            app.paused = false;
                            let active = app.cfg.active_slots();
                            for &slot in &active {
                                app.buddies[slot].trigger_demo(clip);
                            }
                            settings_window::sync_snapshot(
                                app.cfg.to_settings_snapshot(app.paused),
                            );
                        }
                    }
                }
            });
            0
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.refresh_virtual_bounds(false);
                    }
                }
            });
            0
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.refresh_windows_theme_outline();
                    }
                }
            });
            0
        }
        WM_QUERYENDSESSION => 1,
        WM_CLOSE => {
            let _ = KillTimer(hwnd, TIMER_FRAME_ID);
            settings_window::destroy_settings_window();
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(mut app) = g.take() {
                        app.unregister_pause_hotkey();
                        app.sound.hush();
                        app.remove_tray_icon();
                        for s in &app.buddy_surfaces {
                            let _ = DestroyWindow(s.hwnd);
                        }
                        for s in &app.toy_surfaces {
                            let _ = DestroyWindow(s.hwnd);
                        }
                        for s in &app.hole_surfaces {
                            let _ = DestroyWindow(s.hwnd);
                        }
                    }
                }
            });
            let _ = DestroyWindow(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        WM_LBUTTONDOWN => 0,
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(feature = "dev-audit")]
fn run_doknyang_audit_sheet(out_path: &str) -> Result<(), String> {
    let mut rig = BipedRig::new();
    let mut ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    ctrl.apply_custom_pack(&CustomAnimPack::embedded_default());
    let cols = 6u32;
    let rows = 4u32;
    let cell_w = 240u32;
    let cell_h = 240u32;
    let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);

    for r in 0..rows {
        for c in 0..cols {
            let x = (c * cell_w) as f64;
            let y = (r * cell_h) as f64;
            let bg = if (r + c) % 2 == 0 { 0x262C3B } else { 0x30374A };
            sheet.begin_path();
            sheet.move_to(x, y);
            sheet.line_to(x + cell_w as f64, y);
            sheet.line_to(x + cell_w as f64, y + cell_h as f64);
            sheet.line_to(x, y + cell_h as f64);
            sheet.close_path();
            sheet.set_fill_style(Rgba::from_hex(bg));
            sheet.fill();
        }
    }

    let draw_cell = |sheet: &mut Canvas2d,
                     rig: &mut BipedRig,
                     col: u32,
                     row: u32,
                     wings: bool,
                     acc: Accessory,
                     pose: &pose::Pose,
                     scale: f64,
                     dy: f64| {
        let cx = (col * cell_w) as f64 + cell_w as f64 * 0.5;
        let cy = (row * cell_h) as f64 + cell_h as f64 * 0.68 + dy;
        rig.draw(
            sheet,
            pose,
            DrawOpts {
                x: cx,
                y: cy,
                scale,
                character: CharacterId::Doknyang,
                wings: if wings { WingStyle::White } else { WingStyle::None },
                shadow: true,
                outline: true,
                rim: true,
                fx: true,
                view: None,
                accessory: acc,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
                bell_style: CharacterId::Doknyang.profile().collar_bell,
            },
        );
    };

    // Row 0: 3D Folded Ear bare turnaround (Front 0°, 30°, 60°, Right-Side 90°, Left-Side 270°, Back 180°)
    let bare_angles = [0.0, PI / 6.0, PI / 3.0, PI * 0.5, -PI * 0.5, PI];
    for (c, &yaw) in bare_angles.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        draw_cell(&mut sheet, &mut rig, c as u32, 0, false, Accessory::None, &p, 1.56, 16.0);
    }

    // Row 1: Same turnaround + oblique WITH Santa Hat (verifying 3D folded ear <-> SantaHat clipping!)
    let hat_angles = [0.0, PI / 3.0, PI * 0.5, 2.0 * PI / 3.0, -PI * 0.5, PI];
    for (c, &yaw) in hat_angles.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        draw_cell(&mut sheet, &mut rig, c as u32, 1, false, Accessory::SantaHat, &p, 1.52, 16.0);
    }

    // Row 2 & Row 3: 12 extreme motion poses testing Ears+SantaHat AND Tail+Collar clipping!
    let poses: [(ClipId, f64, f64, bool); 12] = [
        (ClipId::ButtWiggle, 0.14, 2.35, false),   // Back-oblique tail high over collar & hat
        (ClipId::ButtWiggle, 0.14, PI, false),     // Straight back tail high over collar & hat
        (ClipId::Run, 0.25, -PI * 0.5, false),     // Side run (foreground ear vs hat!)
        (ClipId::Run, 0.25, PI, false),            // Running away (tail + collar + hat!)
        (ClipId::Fly, 0.25, PI * 0.85, true),      // Flying back-oblique (wings + tail + collar + hat)
        (ClipId::DragPush, 0.25, -PI * 0.45, false),
        (ClipId::ToyPush, 0.25, -0.35, true),
        (ClipId::IdleStretch, 0.42, -0.25, false), // Raised arms right next to ears & hat!
        (ClipId::IdleScratch, 0.32, -0.30, false), // Hand scratching ear right next to hat!
        (ClipId::SpinFall, 0.84, -0.20, false),    // Hands on head (doridori) next to ears & hat!
        (ClipId::IdleProneKick, 0.25, PI * 0.88, false), // Prone from behind (tail + collar + hat!)
        (ClipId::Sleep, 0.35, -0.45, true),        // Prone sleeping (ears + hat + tail + wings!)
    ];
    for (idx, &(clip, u, yaw, wings)) in poses.iter().enumerate() {
        let p = ctrl.clips.pose(clip, u, yaw);
        draw_cell(
            &mut sheet,
            &mut rig,
            (idx % 6) as u32,
            2 + (idx / 6) as u32,
            wings,
            Accessory::SantaHat,
            &p,
            1.36,
            14.0,
        );
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Doknyang audit PNG: {e}"))
}

/// Renders an 8-row x 6-col frame-by-frame visual quality audit sheet covering all 7 Idle/Stretch/Scratch
/// clips (both Gaetteok & Doknyang, with & without Wings) + DragPush start-frame & Wheel UP/DOWN Roll!
#[cfg(feature = "dev-audit")]
fn run_idle_audit_sheet(out_path: &str) -> Result<(), String> {
    let mut rig = BipedRig::new();
    let mut ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    ctrl.apply_custom_pack(&CustomAnimPack::embedded_default());
    let cols = 6u32;
    let rows = 10u32;
    let cell_w = 220u32;
    let cell_h = 220u32;
    let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);

    for r in 0..rows {
        for c in 0..cols {
            let x = (c * cell_w) as f64;
            let y = (r * cell_h) as f64;
            let bg = if (r + c) % 2 == 0 { 0x262C3B } else { 0x30374A };
            sheet.begin_path();
            sheet.move_to(x, y);
            sheet.line_to(x + cell_w as f64, y);
            sheet.line_to(x + cell_w as f64, y + cell_h as f64);
            sheet.line_to(x, y + cell_h as f64);
            sheet.close_path();
            sheet.set_fill_style(Rgba::from_hex(bg));
            sheet.fill();
        }
    }

    let draw_cell = |sheet: &mut Canvas2d,
                     rig: &mut BipedRig,
                     col: u32,
                     row: u32,
                     ch: CharacterId,
                     wings: bool,
                     pose: &pose::Pose,
                     scale: f64| {
        let cx = (col * cell_w) as f64 + cell_w as f64 * 0.5;
        let cy = (row * cell_h) as f64 + cell_h as f64 * 0.68;
        rig.draw(
            sheet,
            pose,
            DrawOpts {
                x: cx,
                y: cy,
                scale,
                character: ch,
                wings: if wings { WingStyle::White } else { WingStyle::None },
                shadow: true,
                outline: true,
                rim: true,
                fx: true,
                view: None,
                accessory: Accessory::None,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
                bell_style: ch.profile().collar_bell,
            },
        );
    };

    // Rows 0..6: All 7 Idle/Stretch/Scratch clips sampled across 6 key timestamps (HERO -45 deg view!)
    let idle_rows: [(ClipId, CharacterId, bool, [f64; 6]); 7] = [
        (ClipId::Idle, CharacterId::Gaetteok, false, [0.00, 0.20, 0.26, 0.44, 0.78, 0.96]),
        (ClipId::IdleSitTilt, CharacterId::Gaetteok, false, [0.00, 0.20, 0.32, 0.55, 0.68, 0.86]),
        (ClipId::IdleHugKnees, CharacterId::Doknyang, true, [0.00, 0.14, 0.36, 0.59, 0.71, 0.84]),
        (ClipId::LieSide, CharacterId::Gaetteok, true, [0.00, 0.285, 0.566, 0.616, 0.754, 0.887]),
        (ClipId::IdleProneKick, CharacterId::Doknyang, true, [0.00, 0.14, 0.34, 0.56, 0.68, 0.84]),
        (ClipId::IdleStretch, CharacterId::Gaetteok, true, [0.00, 0.12, 0.28, 0.48, 0.78, 0.96]),
        (ClipId::IdleScratch, CharacterId::Doknyang, false, [0.00, 0.16, 0.32, 0.50, 0.75, 0.88]),
    ];
    for (r, &(clip, ch, w, ts)) in idle_rows.iter().enumerate() {
        let yaw_v = if clip == ClipId::LieSide { -0.44 } else { clips::HERO };
        for (c, &u) in ts.iter().enumerate() {
            let p = ctrl.clips.pose(clip, u, yaw_v);
            draw_cell(&mut sheet, &mut rig, c as u32, r as u32, ch, w, &p, 1.32);
        }
    }

    // Row 7: DragPush t=0.0, 0.25, 0.50 (verifying forward facing!) + Wheel DOWN Roll (yaw=0) + Wheel UP Roll (yaw=PI) + LieSide Doknyang
    let row7: [(CharacterId, bool, ClipId, f64, f64); 6] = [
        (CharacterId::Gaetteok, false, ClipId::DragPush, 0.00, -PI * 0.45),
        (CharacterId::Gaetteok, false, ClipId::DragPush, 0.25, -PI * 0.45),
        (CharacterId::Doknyang, true, ClipId::DragPush, 0.00, -PI * 0.45),
        (CharacterId::Gaetteok, false, ClipId::Roll, 0.22, 0.0),
        (CharacterId::Gaetteok, false, ClipId::Roll, 0.22, PI),
        (CharacterId::Doknyang, false, ClipId::LieSide, 0.12, -0.44),
    ];
    for (c, &(ch, w, clip, u, yaw)) in row7.iter().enumerate() {
        let p = ctrl.clips.pose(clip, u, yaw);
        draw_cell(&mut sheet, &mut rig, c as u32, 7, ch, w, &p, 1.32);
    }

    // Row 8: New IdleSitNod double-nod sequence on Gaetteok (quiet sit -> blink -> pre -> nod1 -> up -> nod2)
    let nod_ts: [f64; 6] = [0.00, 0.26, 0.375, 0.422, 0.468, 0.515];
    for (c, &u) in nod_ts.iter().enumerate() {
        let p = ctrl.clips.pose(ClipId::IdleSitNod, u, clips::HERO);
        draw_cell(&mut sheet, &mut rig, c as u32, 8, CharacterId::Gaetteok, false, &p, 1.32);
    }

    // Row 9: IdleSitNod on Doknyang (nod1 & nod2) + SpinFall collapsed poses (leg_l.z=-1.5, leg_r.z=-3.5) on both characters!
    let row9: [(CharacterId, bool, ClipId, f64, f64); 6] = [
        (CharacterId::Doknyang, false, ClipId::IdleSitNod, 0.422, clips::HERO),
        (CharacterId::Doknyang, true, ClipId::IdleSitNod, 0.515, clips::HERO),
        (CharacterId::Gaetteok, false, ClipId::SpinFall, 0.35, clips::HERO),
        (CharacterId::Gaetteok, false, ClipId::SpinFall, 0.45, clips::HERO),
        (CharacterId::Doknyang, false, ClipId::SpinFall, 0.54, clips::HERO),
        (CharacterId::Doknyang, true, ClipId::SpinFall, 0.63, clips::HERO),
    ];
    for (c, &(ch, w, clip, u, yaw)) in row9.iter().enumerate() {
        let p = ctrl.clips.pose(clip, u, yaw);
        draw_cell(&mut sheet, &mut rig, c as u32, 9, ch, w, &p, 1.32);
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Idle audit PNG: {e}"))
}

/// Renders a 4x2 live-controller composite audit of Gaetteok & Doknyang dragging a Soccer Ball
/// in 4 directions (Right, Left, Down toward user, Up away from user) to verify both hands rest ON TOP of the ball!
#[cfg(feature = "dev-audit")]
fn run_toydrag_audit_sheet(out_path: &str) -> Result<(), String> {
    let cols = 4u32;
    let rows = 2u32;
    let cell_w = 280u32;
    let cell_h = 280u32;
    let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);
    let mut rig = BipedRig::new();
    let scale = 1.35;
    let se_v = rig::se();
    let ce_v = rig::ce();
    let dirs: [(f64, f64); 4] = [
        (6.0, 0.0),   // Right
        (-6.0, 0.0),  // Left
        (0.0, 4.5),   // Down (toward user!)
        (0.0, -4.5),  // Up (away from user)
    ];

    for (r_idx, &(ch, wings)) in [(CharacterId::Gaetteok, false), (CharacterId::Doknyang, true)]
        .iter()
        .enumerate()
    {
        for (c_idx, &(dx, dy)) in dirs.iter().enumerate() {
            let x0 = (c_idx as u32 * cell_w) as f64;
            let y0 = (r_idx as u32 * cell_h) as f64;
            let bg = if (r_idx + c_idx) % 2 == 0 { 0x262C3B } else { 0x30374A };
            sheet.begin_path();
            sheet.move_to(x0, y0);
            sheet.line_to(x0 + cell_w as f64, y0);
            sheet.line_to(x0 + cell_w as f64, y0 + cell_h as f64);
            sheet.line_to(x0, y0 + cell_h as f64);
            sheet.close_path();
            sheet.set_fill_style(Rgba::from_hex(bg));
            sheet.fill();

            let mut ctrl = BuddyController::new(1920.0, 1080.0, scale);
            ctrl.set_wings(wings);
            let mut ball = YarnBall::new_with_kind(ToyKind::SoccerBall);
            ball.set_bounds(0.0, 1920.0, 0.0, 1080.0, scale, true);
            ball.set_sticker_color(Some(Rgba::from_hex(0xF6F6F3)));
            ball.summon_to(500.0, 540.0);
            ball.y = 0.0;
            ctrl.snap_to(500.0, 540.0);
            let _ = ctrl.step(0.016, 100.0);
            let _ = ctrl.grab(ball.r * 1.80 / scale, ball.r * ce_v, f64::INFINITY);
            let mut frame = ctrl.step(0.016, 116.0);
            for i in 1..=28 {
                let t_ms = 116.0 + i as f64 * 16.0;
                let lx = 500.0 + i as f64 * dx;
                let ly = 540.0 + i as f64 * dy;
                let ground_y = ly + ball.r * ce_v;
                ball.carry(lx, ground_y / se_v, 0.016);
                ctrl.on_pointer(lx, ly, t_ms);
                ctrl.set_toy_push_target(Some((ball.x, ground_y)));
                frame = ctrl.step(0.016, t_ms);
            }
            // Center the midpoint of buddy + ball in the cell
            let mid_x = (frame.x + ball.x) * 0.5;
            let mid_y = (frame.y + ball.z * se_v) * 0.5;
            let cell_orig_x = mid_x - cell_w as f64 * 0.5;
            let cell_orig_y = mid_y - cell_h as f64 * 0.62;

            // Render ball FIRST (toy_surface), then buddy into separate layer + 3D ball Z-occlusion, then alpha-composite!
            ball.draw(&mut sheet, cell_orig_x - x0, cell_orig_y - y0);
            let mut buddy_cv = Canvas2d::new(cell_w, cell_h);
            let d_opts = DrawOpts {
                x: frame.x - cell_orig_x,
                y: frame.y - cell_orig_y,
                scale: frame.scale,
                character: ch,
                wings: if wings { WingStyle::White } else { WingStyle::None },
                shadow: true,
                outline: true,
                rim: true,
                fx: true,
                view: None,
                accessory: Accessory::None,
                hat_sway: frame.hat_sway,
                outline_style: OutlineStyle::White,
                bell_style: ch.profile().collar_bell,
            };
            let sk = rig.draw(&mut buddy_cv, &frame.pose, d_opts);
            let occ = BallOccluder {
                center_rig: [
                    (ball.x - frame.x) / frame.scale,
                    (ball.y + ball.r) / frame.scale,
                    (ball.z * se_v - frame.y) / (frame.scale * se_v),
                ],
                r_rig: ball.r / frame.scale,
                outline_rig: 3.4 / frame.scale,
            };
            rig.occlude_by_ball(&mut buddy_cv, &sk, d_opts, occ);

            // Exact SrcOver premultiplied composite of buddy_surface over toy_surface!
            let sw = sheet.pixmap.width() as usize;
            let src = buddy_cv.pixmap.data();
            let dst = sheet.pixmap.data_mut();
            for py in 0..cell_h as usize {
                for px in 0..cell_w as usize {
                    let si = (py * cell_w as usize + px) * 4;
                    let sa = src[si + 3] as f32 / 255.0;
                    if sa <= 0.0 {
                        continue;
                    }
                    let di = ((y0 as usize + py) * sw + (x0 as usize + px)) * 4;
                    let inv = 1.0 - sa;
                    dst[di] = (src[si] as f32 + dst[di] as f32 * inv).min(255.0) as u8;
                    dst[di + 1] = (src[si + 1] as f32 + dst[di + 1] as f32 * inv).min(255.0) as u8;
                    dst[di + 2] = (src[si + 2] as f32 + dst[di + 2] as f32 * inv).min(255.0) as u8;
                    dst[di + 3] = (src[si + 3] as f32 + dst[di + 3] as f32 * inv).min(255.0) as u8;
                }
            }
        }
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save ToyDrag audit PNG: {e}"))
}

/// High-zoom multi-angle Santa Hat diagnostic sheet across both White & dark WindowTheme outlines!
#[cfg(feature = "dev-audit")]
fn run_hat_audit_sheet(out_path: &str) -> Result<(), String> {
    let cols = 6u32;
    let rows = 5u32;
    let cell_w = 240u32;
    let cell_h = 240u32;
    let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);
    let mut rig = BipedRig::new();
    let mut ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    ctrl.apply_custom_pack(&CustomAnimPack::embedded_default());

    let draw_cell = |sheet: &mut Canvas2d,
                     rig: &mut BipedRig,
                     col: u32,
                     row: u32,
                     ch: CharacterId,
                     wings: bool,
                     pose: &pose::Pose,
                     outline_style: OutlineStyle,
                     sway: [f64; 3],
                     scale_v: f64,
                     cy_frac: f64| {
        let x0 = (col * cell_w) as f64;
        let y0 = (row * cell_h) as f64;
        let bg = if row < 2 || row == 4 {
            if (row + col) % 2 == 0 { 0x262C3B } else { 0x30374A }
        } else {
            if (row + col) % 2 == 0 { 0xD8DEE8 } else { 0xC8D0DC }
        };
        sheet.begin_path();
        sheet.move_to(x0, y0);
        sheet.line_to(x0 + cell_w as f64, y0);
        sheet.line_to(x0 + cell_w as f64, y0 + cell_h as f64);
        sheet.line_to(x0, y0 + cell_h as f64);
        sheet.close_path();
        sheet.set_fill_style(Rgba::from_hex(bg));
        sheet.fill();

        rig.draw(
            sheet,
            pose,
            DrawOpts {
                x: x0 + cell_w as f64 * 0.5,
                y: y0 + cell_h as f64 * cy_frac,
                scale: scale_v,
                character: ch,
                wings: if wings { WingStyle::White } else { WingStyle::None },
                shadow: false,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: sway,
                outline_style,
                bell_style: ch.profile().collar_bell,
            },
        );
    };

    let configs: [(CharacterId, bool, OutlineStyle); 4] = [
        (CharacterId::Gaetteok, false, OutlineStyle::White),
        (CharacterId::Doknyang, true, OutlineStyle::White),
        (CharacterId::Gaetteok, false, OutlineStyle::WindowTheme),
        (CharacterId::Doknyang, true, OutlineStyle::WindowTheme),
    ];

    for (r, &(ch, wings, ostyle)) in configs.iter().enumerate() {
        let poses: [(pose::Pose, [f64; 3]); 6] = [
            ({ let mut p = pose::rest(); p.root.yaw = 0.0; p }, [0.0, 0.0, 0.0]),
            ({ let mut p = pose::rest(); p.root.yaw = -0.85; p }, [0.0, 0.0, 0.0]),
            ({ let mut p = pose::rest(); p.root.yaw = -1.10; p }, [0.0, 0.0, 0.0]),
            ({ let mut p = pose::rest(); p.root.yaw = -1.35; p }, [0.0, 0.0, 0.0]),
            ({ let mut p = pose::rest(); p.root.yaw = 2.05; p }, [0.0, 0.0, 0.0]),
            (ctrl.clips.pose(ClipId::Run, 0.25, PI * 0.88), [-3.0, 0.0, -4.0]),
        ];
        for (c, (p, sw)) in poses.iter().enumerate() {
            draw_cell(&mut sheet, &mut rig, c as u32, r as u32, ch, wings, p, ostyle, *sw, 2.25, 0.86);
        }
    }

    // Row 4: Horizontal/Supine/Prone Santa Hat stress test (`LieSide` White & Dark WindowTheme outlines, `BellyFlutter`, `Sleep`)!
    let row4_hat: [(CharacterId, bool, ClipId, f64, f64, OutlineStyle); 6] = [
        (CharacterId::Gaetteok, false, ClipId::LieSide, 0.14, -0.46, OutlineStyle::White),
        (CharacterId::Gaetteok, false, ClipId::LieSide, 0.14, -0.46, OutlineStyle::WindowTheme),
        (CharacterId::Doknyang, false, ClipId::LieSide, 0.14, -0.46, OutlineStyle::White),
        (CharacterId::Doknyang, false, ClipId::LieSide, 0.14, -0.46, OutlineStyle::WindowTheme),
        (CharacterId::Gaetteok, false, ClipId::BellyFlutter, 0.44, 0.0, OutlineStyle::White),
        (CharacterId::Doknyang, false, ClipId::Sleep, 0.35, -0.45, OutlineStyle::White),
    ];
    for (c, &(ch, w, clip, u, yaw, ostyle)) in row4_hat.iter().enumerate() {
        let p = ctrl.clips.pose(clip, u, yaw);
        let x0 = (c as u32 * cell_w) as f64;
        let y0 = (4 * cell_h) as f64;
        let bg = if ostyle == OutlineStyle::WindowTheme { 0xEAECEF } else { 0x262C3B };
        sheet.begin_path();
        sheet.move_to(x0, y0);
        sheet.line_to(x0 + cell_w as f64, y0);
        sheet.line_to(x0 + cell_w as f64, y0 + cell_h as f64);
        sheet.line_to(x0, y0 + cell_h as f64);
        sheet.close_path();
        sheet.set_fill_style(Rgba::from_hex(bg));
        sheet.fill();
        rig.draw(
            &mut sheet,
            &p,
            DrawOpts {
                x: x0 + cell_w as f64 * 0.5,
                y: y0 + cell_h as f64 * 0.64,
                scale: 1.95,
                character: ch,
                wings: if w { WingStyle::White } else { WingStyle::None },
                shadow: false,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: [0.0; 3],
                outline_style: ostyle,
                bell_style: ch.profile().collar_bell,
            },
        );
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Santa Hat audit PNG: {e}"))
}

/// High-zoom 6x6 Eyeball & Sprout 360-degree turnaround + extreme body/outline occlusion audit!
#[cfg(feature = "dev-audit")]
fn run_acc_audit_sheet(out_path: &str) -> Result<(), String> {
    let cols = 6u32;
    let rows = 6u32;
    let cell_w = 240u32;
    let cell_h = 240u32;
    let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);
    let mut rig = BipedRig::new();
    let mut ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    ctrl.apply_custom_pack(&CustomAnimPack::embedded_default());

    for r in 0..rows {
        for c in 0..cols {
            let x = (c * cell_w) as f64;
            let y = (r * cell_h) as f64;
            let bg = if (r + c) % 2 == 0 { 0x262C3B } else { 0x31394D };
            sheet.begin_path();
            sheet.move_to(x, y);
            sheet.line_to(x + cell_w as f64, y);
            sheet.line_to(x + cell_w as f64, y + cell_h as f64);
            sheet.line_to(x, y + cell_h as f64);
            sheet.close_path();
            sheet.set_fill_style(Rgba::from_hex(bg));
            sheet.fill();
        }
    }

    let draw_cell = |sheet: &mut Canvas2d,
                     rig: &mut BipedRig,
                     col: u32,
                     row: u32,
                     ch: CharacterId,
                     wings: bool,
                     acc: Accessory,
                     pose: &pose::Pose,
                     scale: f64,
                     dy: f64| {
        let cx = (col * cell_w) as f64 + cell_w as f64 * 0.5;
        let cy = (row * cell_h) as f64 + cell_h as f64 * 0.70 + dy;
        rig.draw(
            sheet,
            pose,
            DrawOpts {
                x: cx,
                y: cy,
                scale,
                character: ch,
                wings: if wings { WingStyle::White } else { WingStyle::None },
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: acc,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
                bell_style: ch.profile().collar_bell,
            },
        );
    };

    let angles = [0.0, PI / 6.0, PI / 3.0, PI * 0.5, -PI * 0.5, PI];
    // Row 0: Gaetteok Blue + Eyeball 360 turnaround
    for (c, &yaw) in angles.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        draw_cell(&mut sheet, &mut rig, c as u32, 0, CharacterId::GaetteokBlueBell, false, Accessory::Eyeball, &p, 1.56, 12.0);
    }
    // Row 1: Doknyang + Eyeball 360 turnaround
    for (c, &yaw) in angles.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        draw_cell(&mut sheet, &mut rig, c as u32, 1, CharacterId::Doknyang, false, Accessory::Eyeball, &p, 1.56, 12.0);
    }
    // Row 2: Gaetteok Gray + Sprout 360 turnaround
    for (c, &yaw) in angles.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        draw_cell(&mut sheet, &mut rig, c as u32, 2, CharacterId::Gaetteok, false, Accessory::LeafSprout, &p, 1.56, 12.0);
    }
    // Row 3: Doknyang + Sprout 360 turnaround
    for (c, &yaw) in angles.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        draw_cell(&mut sheet, &mut rig, c as u32, 3, CharacterId::Doknyang, false, Accessory::LeafSprout, &p, 1.56, 12.0);
    }

    // Row 4: Extreme clipping stress poses with Eyeball
    let eye_stress: [(CharacterId, bool, ClipId, f64, f64); 6] = [
        (CharacterId::Gaetteok, false, ClipId::Roll, 0.35, -0.45),
        (CharacterId::Doknyang, false, ClipId::Roll, 0.55, 0.25),
        (CharacterId::Doknyang, false, ClipId::ButtWiggle, 0.14, PI),
        (CharacterId::Doknyang, false, ClipId::IdleScratch, 0.32, -0.30),
        (CharacterId::Gaetteok, false, ClipId::LieSide, 0.30, -0.44),
        (CharacterId::Doknyang, true, ClipId::IdleProneKick, 0.25, PI * 0.88),
    ];
    for (c, &(ch, w, clip, u, yaw)) in eye_stress.iter().enumerate() {
        let p = ctrl.clips.pose(clip, u, yaw);
        draw_cell(&mut sheet, &mut rig, c as u32, 4, ch, w, Accessory::Eyeball, &p, 1.38, 12.0);
    }

    // Row 5: Extreme clipping stress poses with Sprout
    let sprout_stress: [(CharacterId, bool, ClipId, f64, f64); 6] = [
        (CharacterId::Gaetteok, false, ClipId::Roll, 0.35, -0.45),
        (CharacterId::Doknyang, false, ClipId::Roll, 0.55, 0.25),
        (CharacterId::Doknyang, false, ClipId::ButtWiggle, 0.14, PI),
        (CharacterId::Doknyang, false, ClipId::IdleScratch, 0.32, -0.30),
        (CharacterId::Gaetteok, false, ClipId::LieSide, 0.30, -0.44),
        (CharacterId::Doknyang, true, ClipId::IdleProneKick, 0.25, PI * 0.88),
    ];
    for (c, &(ch, w, clip, u, yaw)) in sprout_stress.iter().enumerate() {
        let p = ctrl.clips.pose(clip, u, yaw);
        draw_cell(&mut sheet, &mut rig, c as u32, 5, ch, w, Accessory::LeafSprout, &p, 1.38, 12.0);
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Accessory audit PNG: {e}"))
}

/// High-zoom 6x4 Wing 3D Thickness & `&*%$♡!` Speech-Bubble audit across Gaetteok & Doknyang!
#[cfg(feature = "dev-audit")]
fn run_wings_audit_sheet(out_path: &str) -> Result<(), String> {
    let cols = 6u32;
    let rows = 4u32;
    let cell_w = 240u32;
    let cell_h = 240u32;
    let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);
    let mut rig = BipedRig::new();
    let mut ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    ctrl.apply_custom_pack(&CustomAnimPack::embedded_default());

    let draw_cell = |sheet: &mut Canvas2d,
                     rig: &mut BipedRig,
                     col: u32,
                     row: u32,
                     ch: CharacterId,
                     pose: &pose::Pose| {
        let x0 = (col * cell_w) as f64;
        let y0 = (row * cell_h) as f64;
        let bg = if (row + col) % 2 == 0 { 0x262C3B } else { 0x30374A };
        sheet.begin_path();
        sheet.move_to(x0, y0);
        sheet.line_to(x0 + cell_w as f64, y0);
        sheet.line_to(x0 + cell_w as f64, y0 + cell_h as f64);
        sheet.line_to(x0, y0 + cell_h as f64);
        sheet.close_path();
        sheet.set_fill_style(Rgba::from_hex(bg));
        sheet.fill();

        rig.draw(
            sheet,
            pose,
            DrawOpts {
                x: x0 + cell_w as f64 * 0.5,
                y: y0 + cell_h as f64 * 0.78,
                scale: 1.85,
                character: ch,
                wings: WingStyle::White,
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
                bell_style: ch.profile().collar_bell,
            },
        );
    };

    let angles = [0.0, -0.78, -1.10, -PI * 0.5, -2.35, PI];
    for (c, &yaw) in angles.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        draw_cell(&mut sheet, &mut rig, c as u32, 0, CharacterId::Gaetteok, &p);
        draw_cell(&mut sheet, &mut rig, c as u32, 1, CharacterId::Doknyang, &p);
    }

    let row2: [(CharacterId, ClipId, f64, f64); 6] = [
        (CharacterId::Gaetteok, ClipId::Fly, 0.25, -PI * 0.48),
        (CharacterId::Doknyang, ClipId::Fly, 0.25, -0.65),
        (CharacterId::Gaetteok, ClipId::Walk, 0.25, -1.10),
        (CharacterId::Doknyang, ClipId::IdleHugKnees, 0.24, -0.85),
        (CharacterId::Gaetteok, ClipId::LieSide, 0.25, 0.0),
        (CharacterId::Doknyang, ClipId::BellyFlutter, 0.44, 0.0),
    ];
    for (c, &(ch, clip, u, yaw)) in row2.iter().enumerate() {
        let p = ctrl.clips.pose(clip, u, yaw);
        draw_cell(&mut sheet, &mut rig, c as u32, 2, ch, &p);
    }

    // Row 3: `&*%$♡!` uniform speech-bubble check (cols 0..2) + ultra-zoom 90° side & back wing volume check (cols 3..5)
    let row3_specs: [(CharacterId, bool, OutlineStyle, u32, f64, f64, bool); 6] = [
        (CharacterId::Gaetteok, true, OutlineStyle::White, 0x262C3B, 0.0, 1.55, true),
        (CharacterId::Doknyang, true, OutlineStyle::White, 0x30374A, 0.0, 1.55, true),
        (CharacterId::Gaetteok, false, OutlineStyle::WindowTheme, 0xE6EBF2, -0.25, 1.55, true),
        (CharacterId::Gaetteok, true, OutlineStyle::White, 0x30374A, -PI * 0.5, 2.30, false),
        (CharacterId::Doknyang, true, OutlineStyle::White, 0x262C3B, -PI * 0.5, 2.30, false),
        (CharacterId::Doknyang, true, OutlineStyle::White, 0x30374A, PI, 2.30, false),
    ];
    for (c, &(ch, w, ostyle, bg, yaw, sc, is_bubble)) in row3_specs.iter().enumerate() {
        let x0 = (c as u32 * cell_w) as f64;
        let y0 = (3 * cell_h) as f64;
        sheet.begin_path();
        sheet.move_to(x0, y0);
        sheet.line_to(x0 + cell_w as f64, y0);
        sheet.line_to(x0 + cell_w as f64, y0 + cell_h as f64);
        sheet.line_to(x0, y0 + cell_h as f64);
        sheet.close_path();
        sheet.set_fill_style(Rgba::from_hex(bg));
        sheet.fill();

        let p = if is_bubble {
            ctrl.clips.pose(ClipId::Meow, 0.45, yaw)
        } else {
            let mut pr = pose::rest();
            pr.root.yaw = yaw;
            pr
        };
        rig.draw(
            &mut sheet,
            &p,
            DrawOpts {
                x: x0 + cell_w as f64 * 0.5,
                y: y0 + cell_h as f64 * (if is_bubble { 0.80 } else { 0.78 }),
                scale: sc,
                character: ch,
                wings: if w { WingStyle::White } else { WingStyle::None },
                shadow: true,
                outline: true,
                rim: true,
                fx: is_bubble,
                view: None,
                accessory: Accessory::None,
                hat_sway: [0.0; 3],
                outline_style: ostyle,
                bell_style: ch.profile().collar_bell,
            },
        );
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Wings audit PNG: {e}"))
}

/// High-clarity 4x3 cursor-proximity & Loading-spinner audit sheet:
/// Rows 0..1 render `IdleSitTilt`, `LieSide`, `LieSide+SantaHat`, and `IdleProneKick` at the EXACT live
/// `D_REACH = 41.8` upper-right rest position with a classic Windows cursor at `(ptr_x, ptr_y)`;
/// Row 2 renders independent forehead Loading spinner over `Sleep`, `Sleep+SantaHat`, `Run`, and `Loading`!
#[cfg(feature = "dev-audit")]
fn run_cursor_audit_sheet(out_path: &str) -> Result<(), String> {
    let cols = 4u32;
    let rows = 3u32;
    let cell_w = 280u32;
    let cell_h = 260u32;
    let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);
    let mut rig = BipedRig::new();
    let mut ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    ctrl.apply_custom_pack(&CustomAnimPack::embedded_default());
    let scale = 1.16;
    let rest_yaw = -0.90_f64; // Typical Stroll upper-right rest yaw in [-1.35, -0.50]

    let draw_cursor_arrow = |c: &mut Canvas2d, px: f64, py: f64| {
        // Classic crisp Windows cursor arrow anchored at tip `(px, py)`
        let pts: [(f64, f64); 7] = [
            (0.0, 0.0),
            (0.0, 19.0),
            (4.5, 14.8),
            (7.8, 21.5),
            (10.6, 20.1),
            (7.3, 13.5),
            (13.5, 13.5),
        ];
        c.begin_path();
        c.move_to(px + pts[0].0, py + pts[0].1);
        for &(dx, dy) in &pts[1..] {
            c.line_to(px + dx, py + dy);
        }
        c.close_path();
        c.set_fill_style(Rgba::from_hex(0xFFFFFF));
        c.fill();
        c.set_stroke_style(Rgba::from_hex(0x111111));
        c.set_line_width(1.5);
        c.stroke();
        // Tiny red hotspot marker right at the tip `(px, py)`
        c.begin_path();
        c.arc(px, py, 2.2, 0.0, std::f64::consts::TAU);
        c.set_fill_style(Rgba::from_hex(0xFF3B3B));
        c.fill();
    };

    for (r_idx, &ch) in [CharacterId::Gaetteok, CharacterId::Doknyang].iter().enumerate() {
        let cases: [(ClipId, f64, f64, Accessory); 4] = [
            (ClipId::IdleSitTilt, 0.15, rest_yaw, Accessory::None),
            (ClipId::LieSide, 0.14, -0.46, Accessory::None),
            (ClipId::LieSide, 0.14, -0.46, Accessory::SantaHat),
            (ClipId::IdleProneKick, 0.25, rest_yaw, Accessory::None),
        ];
        for (c_idx, &(clip, u, yaw_v, acc)) in cases.iter().enumerate() {
            let x0 = (c_idx as u32 * cell_w) as f64;
            let y0 = (r_idx as u32 * cell_h) as f64;
            let bg = if (r_idx + c_idx) % 2 == 0 { 0x262C3B } else { 0x30374A };
            sheet.begin_path();
            sheet.move_to(x0, y0);
            sheet.line_to(x0 + cell_w as f64, y0);
            sheet.line_to(x0 + cell_w as f64, y0 + cell_h as f64);
            sheet.line_to(x0, y0 + cell_h as f64);
            sheet.close_path();
            sheet.set_fill_style(Rgba::from_hex(bg));
            sheet.fill();

            // Place cursor at lower-left-center of cell, and buddy at its EXACT live 방안 2 walked-to spot!
            let ptr_x = x0 + cell_w as f64 * 0.30;
            let ptr_y = y0 + cell_h as f64 * 0.72;
            let mut spot_ctrl = BuddyController::new(1920.0, 1080.0, scale);
            spot_ctrl.snap_to(500.0, 500.0);
            let (sx_w, sy_w, syaw_w) = spot_ctrl.debug_spot_for_idle(clip);
            let buddy_x = ptr_x + (sx_w - 500.0);
            let buddy_y = ptr_y + (sy_w - 500.0);
            let draw_yaw = if matches!(clip, ClipId::LieSide) { syaw_w } else { yaw_v };

            let p = ctrl.clips.pose(clip, u, draw_yaw);
            rig.draw(
                &mut sheet,
                &p,
                DrawOpts {
                    x: buddy_x,
                    y: buddy_y,
                    scale,
                    character: ch,
                    wings: WingStyle::None,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: acc,
                    hat_sway: [0.0; 3],
                    outline_style: OutlineStyle::White,
                    bell_style: ch.profile().collar_bell,
                },
            );
            draw_cursor_arrow(&mut sheet, ptr_x, ptr_y);
        }
    }

    // Row 2: Live 4-direction desktop DragPush audit (Down toward user, Right, Left, Up)
    //        using embedded custom animations + SantaHat to verify natural chibi arm proportions!
    let drag_dirs: [(f64, f64, CharacterId, OutlineStyle); 4] = [
        (0.0, 8.0, CharacterId::Gaetteok, OutlineStyle::WindowTheme), // Straight DOWN (user screenshot angle!)
        (8.0, 0.0, CharacterId::Gaetteok, OutlineStyle::White),
        (-8.0, 0.0, CharacterId::Doknyang, OutlineStyle::White),
        (0.0, -8.0, CharacterId::Doknyang, OutlineStyle::White),
    ];
    for (c_idx, &(dx, dy, ch, ostyle)) in drag_dirs.iter().enumerate() {
        let x0 = (c_idx as u32 * cell_w) as f64;
        let y0 = (2 * cell_h) as f64;
        let bg = if c_idx == 0 { 0x161920 } else if c_idx % 2 == 0 { 0x262C3B } else { 0x30374A };
        sheet.begin_path();
        sheet.move_to(x0, y0);
        sheet.line_to(x0 + cell_w as f64, y0);
        sheet.line_to(x0 + cell_w as f64, y0 + cell_h as f64);
        sheet.line_to(x0, y0 + cell_h as f64);
        sheet.close_path();
        sheet.set_fill_style(Rgba::from_hex(bg));
        sheet.fill();

        let mut dctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        dctrl.apply_custom_pack(&CustomAnimPack::embedded_default());
        dctrl.snap_to(500.0, 500.0);
        let _ = dctrl.step(0.016, 100.0);
        let _ = dctrl.grab(2.0, 0.0, f64::INFINITY);
        let mut fr = dctrl.step(0.016, 116.0);
        for i in 1..=28 {
            let t_ms = 116.0 + i as f64 * 16.0;
            dctrl.on_pointer(500.0 + i as f64 * dx, 500.0 + i as f64 * dy, t_ms);
            fr = dctrl.step(0.016, t_ms);
        }
        rig.draw(
            &mut sheet,
            &fr.pose,
            DrawOpts {
                x: x0 + cell_w as f64 * 0.5,
                y: y0 + cell_h as f64 * 0.68,
                scale: 1.70,
                character: ch,
                wings: if c_idx == 2 || c_idx == 3 { WingStyle::White } else { WingStyle::None },
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: [0.0; 3],
                outline_style: ostyle,
                bell_style: ch.profile().collar_bell,
            },
        );
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Cursor audit PNG: {e}"))
}

/// Comprehensive self-test & 6x6 high-resolution visual showcase renderer!
#[cfg(feature = "dev-audit")]
fn run_smoke_test(preview_out: Option<&str>, info_preview_out: Option<&str>) -> Result<(), String> {
    let mut rig = BipedRig::new();
    let mut ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    ctrl.snap_to(960.0, 540.0);

    // 1. Verify native WAV decoder (12 embedded copyright-free WAVs; Roll & Rest/Sleep silent) & non-repeating meow1~4 rotation
    let mut sound = SoundEngine::new(false, 0.8);
    if sound.decoded_clip_count() != 12 {
        return Err(format!(
            "Expected 12 embedded WAV sounds, decoded {}",
            sound.decoded_clip_count()
        ));
    }
    let mut prev_m = None;
    let mut seen_m = [false; 4];
    for _ in 0..120 {
        let cur = sound.pick_next_meow_id();
        if prev_m == Some(cur) {
            return Err(format!("meow1~4 repeated immediately back-to-back: {:?}", cur));
        }
        prev_m = Some(cur);
        seen_m[cur as usize] = true;
    }
    if seen_m.iter().any(|&s| !s) {
        return Err(format!("meow1~4 rotation missed a clip: {:?}", seen_m));
    }
    for ch in CharacterId::ALL {
        let bw = ch.bubble_words();
        if bw != ("&*%$♡!", "&*%$♡!") {
            return Err(format!("Unexpected bubble words for {:?}: {:?}", ch, bw));
        }
    }
    ctrl.trigger_meow(1.0);
    let _ = ctrl.step(0.016, 16.0);
    if !ctrl
        .events
        .iter()
        .any(|ev| matches!(ev, BuddyEvent::Meow { loud } if *loud > 0.5))
    {
        return Err("trigger_meow() event was lost across step()!".into());
    }
    let mut saw_meow_grin = false;
    for i in 2..=35 {
        let mf = ctrl.step(0.016, i as f64 * 16.0);
        if mf.pose.fx.meow > 0.8 && mf.pose.mouth.grin > 0.7 {
            saw_meow_grin = true;
            break;
        }
    }
    if !saw_meow_grin {
        return Err("Expected smiling :D mouth (`mouth.grin`) alongside `&*%$♡!` speech bubble".into());
    }
    // Verify IdleScratch emits ScratchSqueak right at 0.75s (plays 2.25s -> 3.00s)
    let mut sctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    sctrl.trigger_demo(ClipId::IdleScratch);
    let mut scratch_t_ms: Option<f64> = None;
    for i in 1..=90 {
        let _ = sctrl.step(0.016, 1000.0 + i as f64 * 16.0);
        if sctrl
            .events
            .iter()
            .any(|ev| matches!(ev, BuddyEvent::ScratchSqueak))
        {
            scratch_t_ms = Some(i as f64 * 16.0);
            break;
        }
    }
    match scratch_t_ms {
        Some(ms) if (ms - 750.0).abs() <= 35.0 => {}
        other => {
            return Err(format!(
                "Expected ScratchSqueak right at ~750ms of IdleScratch, got {:?}",
                other
            ));
        }
    }

    // 2. Verify all 27 clips evaluate cleanly & render non-empty pixels on both characters
    for ch in CharacterId::ALL {
        for &clip in &ALL_CLIPS {
            let p = ctrl.clips.pose(clip, 0.45, 0.0);
            let mut cv = Canvas2d::new(160, 160);
            cv.clear();
            rig.draw(
                &mut cv,
                &p,
                DrawOpts {
                    x: 80.0,
                    y: 110.0,
                    scale: 0.9,
                    character: ch,
                    wings: if clip == ClipId::Fly { WingStyle::White } else { WingStyle::None },
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: Accessory::SantaHat,
                    hat_sway: [0.0; 3],
                    outline_style: OutlineStyle::White,
                    bell_style: ch.profile().collar_bell,
                },
            );
            let non_zero = cv.pixmap.data().chunks_exact(4).filter(|px| px[3] > 10).count();
            if non_zero < 120 {
                return Err(format!(
                    "Clip {} on {:?} rendered too few pixels ({})",
                    clip.name(),
                    ch,
                    non_zero
                ));
            }
        }
    }

    // 3. Verify unlimited-speed catchup (3750 px/s sweep!) & Wings OFF -> Run (with dust) vs Wings ON -> Fly (zero dust)
    ctrl.set_wings(false);
    ctrl.snap_to(200.0, 540.0);
    let mut saw_run = false;
    let mut last_f = ctrl.step(0.016, 100.0);
    for i in 1..=22 {
        let px = 200.0 + i as f64 * 60.0; // 60px / 16ms = 3750 px/s!
        let t_ms = 100.0 + i as f64 * 16.0;
        ctrl.on_pointer(px, 540.0, t_ms);
        last_f = ctrl.step(0.016, t_ms);
        if last_f.state == "run" && last_f.pose.fx.dust > 0.5 {
            saw_run = true;
        }
    }
    if !saw_run {
        return Err("Expected Run + dust when Wings OFF at high speed".into());
    }
    let final_px = 200.0 + 22.0 * 60.0;
    if (final_px - last_f.x).abs() > 110.0 {
        return Err(format!(
            "Unlimited speed tracking lagged behind 3750px/s sweep (ptr={:.1}, buddy={:.1})",
            final_px, last_f.x
        ));
    }

    ctrl.set_wings(true);
    ctrl.snap_to(200.0, 540.0);
    let mut saw_fly = false;
    for i in 1..=22 {
        let px = 200.0 + i as f64 * 60.0;
        let t_ms = 1000.0 + i as f64 * 16.0;
        ctrl.on_pointer(px, 540.0, t_ms);
        let f = ctrl.step(0.016, t_ms);
        if f.state == "fly" && f.pose.fx.dust < 0.05 {
            saw_fly = true;
        }
    }
    if !saw_fly {
        return Err("Expected Fly (zero dust) when Wings ON at high speed".into());
    }

    // 4. Verify CatCursor-identical pre-Idle Stroll sidestepping orbit (at D_REACH = 41.8) + Idle variety
    //    AND verify high-polling-rate (1000Hz, 1.2px/event) mouse movement tracks rightward cleanly!
    ctrl.set_wings(false);
    ctrl.snap_to(500.0, 540.0);
    let mut hp_f = ctrl.step(0.016, 1500.0);
    for step_i in 1..=25 {
        let base_t = 1500.0 + step_i as f64 * 16.0;
        for sub in 0..16 {
            let px = 500.0 + ((step_i - 1) * 16 + sub + 1) as f64 * 1.2; // 1.2px per 1ms packet!
            ctrl.on_pointer(px, 540.0, base_t + sub as f64);
        }
        hp_f = ctrl.step(0.016, base_t + 16.0);
    }
    if hp_f.pose.root.yaw < 1.1 {
        return Err(format!(
            "High-polling-rate rightward movement failed to face right (+pi/2), yaw={:.2}",
            hp_f.pose.root.yaw
        ));
    }

    // Now stop at the cursor after moving right (facing +pi/2): after FACE_AFTER (0.5s),
    // buddy must sidestep-orbit (`Stroll`) along the D_REACH (41.8) circle to upper-right
    // (`yaw in [-1.35, -0.50]`) while taking bipedal steps (`place_feet`) and then enter Idle variety!
    let stop_x = hp_f.hotspot.0;
    let stop_y = hp_f.hotspot.1;
    let se = rig::ELEVATION.sin();
    let mut saw_stroll_step = false;
    let mut saw_idle_variety = false;
    let mut rest_f = hp_f;
    for i in 1..300 {
        rest_f = ctrl.step(0.016, 2000.0 + i as f64 * 16.0);
        if rest_f.state == "idle" && (rest_f.pose.leg_l.y > 0.8 || rest_f.pose.leg_r.y > 0.8) {
            saw_stroll_step = true;
        }
        if matches!(
            rest_f.state,
            "idleSitTilt" | "idleSitNod" | "idleHugKnees" | "lieSide" | "idleProneKick"
        ) {
            saw_idle_variety = true;
            break;
        }
    }
    if !saw_stroll_step {
        return Err("Expected CatCursor-style Stroll sidestepping (bipedal foot lift) before Idle variety".into());
    }
    if !saw_idle_variety {
        return Err(format!(
            "Expected Idle variety after CatCursor Stroll orbit (last state={}, yaw={:.2})",
            rest_f.state, rest_f.pose.root.yaw
        ));
    }
    let rig_dx = (stop_x - rest_f.x) / rest_f.scale;
    let rig_dz = (stop_y - rest_f.y) / (rest_f.scale * se);
    let rig_dist = rig_dx.hypot(rig_dz);
    let is_walked_lying = matches!(rest_f.state, "lieSide" | "idleProneKick");
    if is_walked_lying {
        if rig_dist < 52.0 || rig_dist > 95.0 {
            return Err(format!(
                "Expected walked-to lying spot standoff in [52, 95] rig units, got {:.2}",
                rig_dist
            ));
        }
    } else if (rig_dist - 41.8).abs() > 2.5 {
        return Err(format!(
            "Expected CatCursor D_REACH (41.8 rig units) standoff before Idle, got {:.2}",
            rig_dist
        ));
    }
    if rest_f.pose.root.yaw < -1.40 || rest_f.pose.root.yaw > -0.42 {
        return Err(format!(
            "Expected CatCursor rest_yaw in [-1.35, -0.45], got {:.2}",
            rest_f.pose.root.yaw
        ));
    }
    if rest_f.x <= stop_x || rest_f.y >= stop_y {
        return Err(format!(
            "Expected upper-right D_REACH rest position relative to ({:.1},{:.1}), got ({:.1},{:.1})",
            stop_x, stop_y, rest_f.x, rest_f.y
        ));
    }

    // 4b. Verify layered Punch + Locomotion blending (clicking + immediate movement must NEVER freeze tracking!)
    ctrl.set_wings(false);
    ctrl.snap_to(300.0, 540.0);
    let _ = ctrl.step(0.016, 6000.0);
    ctrl.on_click(ActionSide::Left);
    let mut saw_punch_hit_moving = false;
    let mut saw_moving_gait_with_punch = false;
    let mut punch_move_f = ctrl.step(0.016, 6016.0);
    for i in 1..=20 {
        let px = 300.0 + i as f64 * 38.0; // Immediate fast rightward movement right after click!
        let t_ms = 6016.0 + i as f64 * 16.0;
        ctrl.on_pointer(px, 540.0, t_ms);
        punch_move_f = ctrl.step(0.016, t_ms);
        if ctrl
            .events
            .iter()
            .any(|ev| matches!(ev, BuddyEvent::Hit { side: ActionSide::Left, .. }))
        {
            saw_punch_hit_moving = true;
        }
        if matches!(punch_move_f.state, "walk" | "run") && punch_move_f.pose.arm_l.z > 20.0 {
            saw_moving_gait_with_punch = true;
        }
    }
    if !saw_punch_hit_moving {
        return Err("Expected Punch Hit event while moving immediately after click".into());
    }
    if !saw_moving_gait_with_punch {
        return Err("Expected stretched punch arm blended over active Walk/Run gait".into());
    }
    let expected_px = 300.0 + 20.0 * 38.0;
    if (expected_px - punch_move_f.x).abs() > 110.0 {
        return Err(format!(
            "Punch froze movement right after click (ptr={:.1}, buddy={:.1})",
            expected_px, punch_move_f.x
        ));
    }

    // 4c. Verify Wheel Roll facing rules:
    //     - Vertical wheel (UP/DOWN) ALWAYS turns to face user (`yaw ≈ 0.0`) BEFORE rolling, then rolls!
    //     - Horizontal wheel (LEFT/RIGHT) ALWAYS turns to face right (`yaw ≈ +PI/2`) BEFORE rolling, then rolls!
    let mut wheel_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    wheel_ctrl.snap_to(960.0, 540.0); // starts at HERO = -45 deg
    let _ = wheel_ctrl.step(0.016, 100.0);
    // Scroll DOWN (dy = +100 -> face user 0.0 first, then forward roll +1.0)
    wheel_ctrl.on_wheel(0.0, 100.0, 116.0);
    let mut saw_down_turn_first = false;
    let mut saw_down_fwd = false;
    let mut landed_down = false;
    for i in 1..=120 {
        let f = wheel_ctrl.step(0.016, 116.0 + i as f64 * 16.0);
        if !saw_down_fwd && f.state != "roll" {
            saw_down_turn_first = true;
        }
        if f.state == "roll" {
            if wheel_ctrl.yaw().abs() > 0.16 {
                return Err(format!(
                    "Vertical wheel DOWN rolled before facing user: yaw={:.2}",
                    wheel_ctrl.yaw()
                ));
            }
            if f.pose.root.pitch > 0.12 && f.pose.root.pitch < PI {
                saw_down_fwd = true;
            }
        }
        if saw_down_fwd && f.state == "idle" {
            landed_down = true;
            break;
        }
    }
    if !saw_down_turn_first || !saw_down_fwd || !landed_down {
        return Err(format!(
            "Vertical wheel DOWN failed turn-then-roll (turned={saw_down_turn_first}, fwd={saw_down_fwd}, landed={landed_down})"
        ));
    }
    // Scroll UP (dy = -100 -> face user 0.0, then reverse roll -1.0)
    wheel_ctrl.on_wheel(0.0, -100.0, 2500.0);
    let mut saw_up_rev = false;
    let mut landed_up = false;
    for i in 1..=120 {
        let f = wheel_ctrl.step(0.016, 2500.0 + i as f64 * 16.0);
        if f.state == "roll" {
            if wheel_ctrl.yaw().abs() > 0.16 {
                return Err(format!(
                    "Vertical wheel UP rolled away from user: yaw={:.2}",
                    wheel_ctrl.yaw()
                ));
            }
            if f.pose.root.pitch < -0.12 || f.pose.root.pitch > PI {
                saw_up_rev = true;
            }
        }
        if saw_up_rev && f.state == "idle" {
            landed_up = true;
            break;
        }
    }
    if !saw_up_rev || !landed_up {
        return Err(format!(
            "Vertical wheel UP failed reverse roll/landing (rev={saw_up_rev}, landed={landed_up})"
        ));
    }
    // Horizontal wheel RIGHT (dx = +100 -> turn to face right +PI/2 first, then forward roll!)
    let mut hwheel_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    hwheel_ctrl.snap_to(960.0, 540.0); // starts at HERO = -45 deg
    let _ = hwheel_ctrl.step(0.016, 100.0);
    hwheel_ctrl.on_wheel(100.0, 0.0, 116.0);
    let mut saw_h_turn_first = false;
    let mut saw_h_fwd = false;
    let mut landed_h = false;
    for i in 1..=120 {
        let f = hwheel_ctrl.step(0.016, 116.0 + i as f64 * 16.0);
        if !saw_h_fwd && f.state != "roll" {
            saw_h_turn_first = true;
        }
        if f.state == "roll" {
            if wrap_angle(hwheel_ctrl.yaw() - PI * 0.5).abs() > 0.16 {
                return Err(format!(
                    "Horizontal wheel RIGHT rolled before facing right: yaw={:.2}",
                    hwheel_ctrl.yaw()
                ));
            }
            if f.pose.root.pitch > 0.12 && f.pose.root.pitch < PI {
                saw_h_fwd = true;
            }
        }
        if saw_h_fwd && f.state == "idle" {
            landed_h = true;
            break;
        }
    }
    if !saw_h_turn_first || !saw_h_fwd || !landed_h {
        return Err(format!(
            "Horizontal wheel RIGHT failed turn-then-roll (turned={saw_h_turn_first}, fwd={saw_h_fwd}, landed={landed_h})"
        ));
    }
    // Horizontal wheel LEFT (dx = -100 -> stays facing right +PI/2, reverse roll!)
    hwheel_ctrl.on_wheel(-100.0, 0.0, 2500.0);
    let mut saw_hl_rev = false;
    let mut landed_hl = false;
    for i in 1..=120 {
        let f = hwheel_ctrl.step(0.016, 2500.0 + i as f64 * 16.0);
        if f.state == "roll" {
            if wrap_angle(hwheel_ctrl.yaw() - PI * 0.5).abs() > 0.16 {
                return Err(format!(
                    "Horizontal wheel LEFT rolled away from right: yaw={:.2}",
                    hwheel_ctrl.yaw()
                ));
            }
            if f.pose.root.pitch < -0.12 || f.pose.root.pitch > PI {
                saw_hl_rev = true;
            }
        }
        if saw_hl_rev && f.state == "idle" {
            landed_hl = true;
            break;
        }
    }
    if !saw_hl_rev || !landed_hl {
        return Err(format!(
            "Horizontal wheel LEFT failed reverse roll/landing (rev={saw_hl_rev}, landed={landed_hl})"
        ));
    }

    // 4d. Verify CatCursor Dash `waiting` click queue + exact click-point hand target lock + GripState drag!
    let mut dash_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    dash_ctrl.snap_to(200.0, 540.0);
    let _ = dash_ctrl.step(0.016, 100.0);
    // Jump > 150px after > 70ms gap -> starts Dash, then click while dashing -> queued in `waiting`!
    dash_ctrl.on_pointer(800.0, 540.0, 300.0);
    dash_ctrl.on_click(ActionSide::Left);
    let mut saw_waiting_hit = false;
    for i in 1..=60 {
        let f = dash_ctrl.step(0.016, 300.0 + i as f64 * 16.0);
        if dash_ctrl
            .events
            .iter()
            .any(|ev| matches!(ev, BuddyEvent::Hit { side: ActionSide::Left, .. }))
        {
            if (800.0 - f.x).abs() < 120.0 {
                saw_waiting_hit = true;
                break;
            }
        }
    }
    if !saw_waiting_hit {
        return Err("Expected Dash `waiting` click queue to strike upon arrival at (800, 540)".into());
    }

    // Verify CatCursor GripState layered drag (`grab` -> smooth ramp into `dragPush` over live `Walk`, then `drop_grip`!)
    let mut grip_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    grip_ctrl.snap_to(500.0, 540.0);
    let _ = grip_ctrl.step(0.016, 100.0);
    if !grip_ctrl.grab(2.0, 0.0, f64::INFINITY) {
        return Err("Expected grab() to succeed".into());
    }
    let mut saw_grip_push = false;
    for i in 1..=25 {
        let t_ms = 100.0 + i as f64 * 16.0;
        grip_ctrl.on_pointer(500.0 + i as f64 * 8.0, 540.0, t_ms);
        let f = grip_ctrl.step(0.016, t_ms);
        if f.state == "dragPush" && f.grip.map(|g| g.g > 0.5).unwrap_or(false) {
            saw_grip_push = true;
        }
    }
    grip_ctrl.drop_grip();
    for i in 1..=35 {
        let _ = grip_ctrl.step(0.016, 600.0 + i as f64 * 16.0);
    }
    if !saw_grip_push || grip_ctrl.is_dragging() {
        return Err("Expected GripState to blend into dragPush and release cleanly on drop_grip()".into());
    }

    // 4e. Verify DragPush start keyframe faces forward (yaw == 0) & all extended Idle loops close cleanly!
    let dp0 = ctrl.clips.pose(ClipId::DragPush, 0.0, 0.0);
    let dp1 = ctrl.clips.pose(ClipId::DragPush, 1.0, 0.0);
    if dp0.root.yaw.abs() > 1e-4 || dp1.root.yaw.abs() > 1e-4 {
        return Err(format!(
            "DragPush start/end yaw must be 0.0, got ({:.3}, {:.3})",
            dp0.root.yaw, dp1.root.yaw
        ));
    }
    for &ic in &[
        ClipId::Idle,
        ClipId::IdleSitTilt,
        ClipId::IdleSitNod,
        ClipId::IdleHugKnees,
        ClipId::LieSide,
        ClipId::IdleProneKick,
    ] {
        if ic.meta().duration < 6.0 {
            return Err(format!("Expected extended Idle duration >= 6.0s for {:?}", ic));
        }
        let a = ctrl.clips.pose(ic, 0.0, 0.0);
        let b = ctrl.clips.pose(ic, 1.0, 0.0);
        if (a.head.roll - b.head.roll).abs() > 0.02 || (a.root.pitch - b.root.pitch).abs() > 0.02 {
            return Err(format!("Idle loop seam mismatch in {:?}", ic));
        }
    }

    // 4f. Verify Idle ToyKick near ball emits BuddyEvent::ToyKick and returns to Idle when ball rolls away!
    let mut kick_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    kick_ctrl.snap_to(500.0, 540.0);
    let (kbx, kby) = kick_ctrl.pos_screen();
    kick_ctrl.set_nearby_toy(Some((0, kbx + 42.0, kby + 8.0)));
    let mut saw_kick_state = false;
    let mut saw_kick_event = false;
    for i in 1..=120 {
        let f = kick_ctrl.step(0.016, i as f64 * 16.0);
        if f.state == "toyKick" {
            saw_kick_state = true;
        }
        if kick_ctrl
            .events
            .iter()
            .any(|ev| matches!(ev, BuddyEvent::ToyKick { toy_idx: 0, .. }))
        {
            saw_kick_event = true;
            kick_ctrl.set_nearby_toy(None);
            break;
        }
    }
    let mut returned_idle = false;
    for i in 121..=200 {
        let f = kick_ctrl.step(0.016, i as f64 * 16.0);
        if f.state == "idle" {
            returned_idle = true;
            break;
        }
    }
    if !saw_kick_state || !saw_kick_event || !returned_idle {
        return Err(format!(
            "ToyKick verification failed (state={}, event={}, returned={})",
            saw_kick_state, saw_kick_event, returned_idle
        ));
    }

    // 4h. Verify SoccerBall toy renders clean non-empty pixels & Punch clips have zero starburst impact FX!
    let mut soccer = YarnBall::new_with_kind(ToyKind::SoccerBall);
    soccer.set_bounds(0.0, 1920.0, 0.0, 1080.0, 1.16, true);
    soccer.set_sticker_color(Some(Rgba::from_hex(0xF6F6F3)));
    soccer.summon_to(960.0, 540.0);
    soccer.y = 0.0;
    let mut sc_cv = Canvas2d::new(120, 120);
    soccer.draw(&mut sc_cv, 900.0, 480.0);
    let soccer_px = sc_cv.pixmap.data().chunks_exact(4).filter(|p| p[3] > 20).count();
    if soccer_px < 400 {
        return Err(format!("SoccerBall rendered too few opaque pixels ({soccer_px})"));
    }
    for pc in [ClipId::PunchLeft, ClipId::PunchRight, ClipId::PunchBoth] {
        let hp = ctrl.clips.pose(pc, clips::HIT_TIME, 0.0);
        if hp.fx.impact_l > 1e-4 || hp.fx.impact_r > 1e-4 {
            return Err(format!("Punch clip {:?} still has non-zero impact starburst FX", pc));
        }
    }

    // 4i. Verify Shake Gently minimum average speed rejects slow accidental micro-jiggle (~25 px/s)
    //     while accepting deliberate gentle horizontal petting (~250 px/s) & BellyFlutter turns toward user!
    {
        let mut slow_sg = BuddyController::new(1920.0, 1080.0, 1.16);
        slow_sg.snap_to(960.0, 540.0);
        let _ = slow_sg.step(0.016, 100.0);
        let mut t_slow = 120.0;
        for k in 0..8 {
            let dir = if k % 2 == 0 { 1.0 } else { -1.0 };
            for s in 1..=12 {
                let u = s as f64 / 12.0;
                // 12px over 480ms = 25 px/s (< soft_speed_min 65 px/s!) -> MUST NOT trigger Shake Gently
                let px = 960.0 + dir * (-6.0 + 12.0 * u);
                t_slow += 40.0;
                slow_sg.on_pointer(px, 540.0, t_slow);
                let fr = slow_sg.step(0.040, t_slow);
                if matches!(fr.state, "gentleSpin" | "buttWiggle" | "bellyFlutter") {
                    return Err(format!(
                        "Slow 25px/s micro-jiggle falsely triggered Shake Gently ({})",
                        fr.state
                    ));
                }
            }
        }
    }
    let mut sg_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    sg_ctrl.snap_to(960.0, 540.0);
    let _ = sg_ctrl.step(0.016, 100.0);
    // Feed narrow gentle horizontal wiggle strokes (~250 px/s > soft_speed_min 65 px/s)
    let mut t_sg = 120.0;
    let mut saw_gentle = false;
    for k in 0..8 {
        let dir = if k % 2 == 0 { 1.0 } else { -1.0 };
        for s in 1..=6 {
            let u = s as f64 / 6.0;
            let px = 960.0 + dir * (-18.0 + 36.0 * u);
            t_sg += 24.0;
            sg_ctrl.on_pointer(px, 540.0, t_sg);
            let fr = sg_ctrl.step(0.024, t_sg);
            if matches!(fr.state, "gentleSpin" | "buttWiggle" | "bellyFlutter") {
                saw_gentle = true;
            }
        }
    }
    if !saw_gentle {
        return Err("Deliberate gentle horizontal petting (~250 px/s) failed to trigger Shake Gently".into());
    }
    // Check BellyFlutter turns smoothly to face user (`yaw ≈ 0.0`)
    let mut bf_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    bf_ctrl.snap_to(960.0, 540.0);
    bf_ctrl.trigger_demo(ClipId::BellyFlutter);
    for i in 1..=45 {
        let _ = bf_ctrl.step(0.016, i as f64 * 16.0);
    }
    if bf_ctrl.yaw().abs() > 0.15 {
        return Err(format!("BellyFlutter failed to turn toward user (yaw={:.3})", bf_ctrl.yaw()));
    }

    // 4j. Verify ToyPush ball drag places BOTH hands cleanly ON TOP of the ball crown (world hand.y >= 26.0)!
    let mut td_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    td_ctrl.snap_to(500.0, 540.0);
    let _ = td_ctrl.step(0.016, 100.0);
    let td_r = 17.0 * 1.16;
    if !td_ctrl.grab(td_r * 1.80 / 1.16, td_r * rig::ce(), f64::INFINITY) {
        return Err("Expected ToyPush grab() to succeed".into());
    }
    let mut td_frame = td_ctrl.step(0.016, 116.0);
    for i in 1..=25 {
        let t_ms = 116.0 + i as f64 * 16.0;
        let bx = 500.0 + i as f64 * 6.0;
        let by = 540.0;
        let ground_y = by + td_r * rig::ce();
        td_ctrl.on_pointer(bx, by, t_ms);
        td_ctrl.set_toy_push_target(Some((bx, ground_y)));
        td_frame = td_ctrl.step(0.016, t_ms);
    }
    let td_sk = rig::solve(&td_frame.pose, CharacterId::Gaetteok, [0.0; 3]);
    if td_frame.state != "toyPush"
        || td_sk.arm_l.hand.y < 24.0
        || td_sk.arm_r.hand.y < 24.0
        || td_sk.arm_l.stretch > 2.15
        || td_sk.arm_r.stretch > 2.15
    {
        return Err(format!(
            "ToyPush hands/stretch out of compact range (state={}, arm_l.y={:.1}, arm_r.y={:.1}, stretch=({:.2},{:.2}))",
            td_frame.state, td_sk.arm_l.hand.y, td_sk.arm_r.hand.y, td_sk.arm_l.stretch, td_sk.arm_r.stretch
        ));
    }

    // Also verify downward drag 3D ball Z-buffer occlusion hides torso behind ball center while keeping hands opaque!
    let mut dn_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    dn_ctrl.snap_to(500.0, 500.0);
    let _ = dn_ctrl.step(0.016, 100.0);
    let _ = dn_ctrl.grab(td_r * 1.80 / 1.16, td_r * rig::ce(), f64::INFINITY);
    let mut dn_frame = dn_ctrl.step(0.016, 116.0);
    let dn_bx = 500.0;
    let mut dn_by = 500.0;
    for i in 1..=28 {
        let t_ms = 116.0 + i as f64 * 16.0;
        dn_by = 500.0 + i as f64 * 4.5;
        let ground_y = dn_by + td_r * rig::ce();
        dn_ctrl.on_pointer(dn_bx, dn_by, t_ms);
        dn_ctrl.set_toy_push_target(Some((dn_bx, ground_y)));
        dn_frame = dn_ctrl.step(0.016, t_ms);
    }
    let mut dn_cv = Canvas2d::new(260, 260);
    let dn_opts = DrawOpts {
        x: 130.0,
        y: 150.0,
        scale: dn_frame.scale,
        character: CharacterId::Gaetteok,
        wings: WingStyle::None,
        shadow: true,
        outline: true,
        rim: true,
        fx: false,
        view: None,
        accessory: Accessory::None,
        hat_sway: [0.0; 3],
        outline_style: OutlineStyle::White,
        bell_style: BellStyle::None,
    };
    let dn_sk = rig.draw(&mut dn_cv, &dn_frame.pose, dn_opts);
    let se_t = rig::se();
    let ce_t = rig::ce();
    let ground_y = dn_by + td_r * ce_t;
    let dn_occ = BallOccluder {
        center_rig: [
            (dn_bx - dn_frame.x) / dn_frame.scale,
            td_r / dn_frame.scale,
            (ground_y - dn_frame.y) / (dn_frame.scale * se_t),
        ],
        r_rig: td_r / dn_frame.scale,
        outline_rig: 3.4 / dn_frame.scale,
    };
    rig.occlude_by_ball(&mut dn_cv, &dn_sk, dn_opts, dn_occ);
    // Ball visual center pixel in dn_cv must be cleanly cleared (alpha == 0) so buddy's torso NEVER clips through ball!
    let bc_x = (130.0 + (dn_bx - dn_frame.x)).round() as usize;
    let bc_y = (150.0 + (dn_by - dn_frame.y)).round() as usize;
    let bc_alpha = dn_cv.pixmap.data()[(bc_y * 260 + bc_x) * 4 + 3];
    if bc_alpha != 0 {
        return Err(format!(
            "Downward ball drag torso clipped through ball center (alpha={bc_alpha}, expected 0)"
        ));
    }
    // Hand pixel resting on top of ball must remain opaque (alpha > 200)!
    let hp = rig::project(dn_sk.arm_l.hand);
    let hx = (130.0 + hp.x * dn_frame.scale).round() as usize;
    let hy = (150.0 + hp.y * dn_frame.scale).round() as usize;
    let hand_alpha = dn_cv.pixmap.data()[(hy * 260 + hx) * 4 + 3];
    if hand_alpha < 200 {
        return Err(format!(
            "Downward ball drag hand was accidentally occluded by ball (alpha={hand_alpha})"
        ));
    }

    // 4k. Verify Gaetteok #FDF7F4, 10-bone Ear L/R handles, RimKick fast kick & direction,
    //     default expressions on Run/Fly/Punch/ProneKick, zero Motion Lines on Shake Gently, and 2-spin SpinFall!
    if CharacterId::Gaetteok.profile().fur_hex != 0xFDF7F4 {
        return Err("Expected Gaetteok color #FDF7F4".into());
    }
    let bh_g = rig::project_bone_handles(&pose::rest(), CharacterId::Gaetteok, 260.0, 260.0, 2.0);
    let bh_d = rig::project_bone_handles(&pose::rest(), CharacterId::Doknyang, 260.0, 260.0, 2.0);
    if bh_g.len() != 10 || bh_d.len() != 10 {
        return Err(format!("Expected 10 bone handles (with Ear L/R), got {}, {}", bh_g.len(), bh_d.len()));
    }
    let g_ear = bh_g.iter().find(|b| b.id == "ear_l").ok_or("Missing Gaetteok ear_l handle")?;
    let d_ear = bh_d.iter().find(|b| b.id == "ear_l").ok_or("Missing Doknyang ear_l handle")?;
    if (g_ear.sy - d_ear.sy).abs() < 20.0 {
        return Err("Expected distinct character-specific ear bone handle positions".into());
    }
    for &c_neutral in &[
        ClipId::Run,
        ClipId::Fly,
        ClipId::PunchLeft,
        ClipId::PunchRight,
        ClipId::PunchBoth,
        ClipId::IdleProneKick,
    ] {
        let p_mid = ctrl.clips.pose(c_neutral, 0.38, 0.0);
        if p_mid.mouth.grin > 1e-4 || p_mid.eyes.happy > 1e-4 || p_mid.eyes.squint > 1e-4 {
            return Err(format!("Expected neutral default expression on {:?}", c_neutral));
        }
    }
    for &c_sg in &[ClipId::GentleSpin, ClipId::ButtWiggle, ClipId::BellyFlutter] {
        for k in 0..=10 {
            let p_sg = ctrl.clips.pose(c_sg, k as f64 * 0.1, 0.0);
            if p_sg.fx.purr > 1e-4 {
                return Err(format!("Expected zero Motion Lines (fx.purr) on {:?}", c_sg));
            }
        }
    }
    let sf_end = ctrl.clips.pose(ClipId::SpinFall, 1.0, 0.0);
    if (sf_end.root.yaw - 2.0 * std::f64::consts::TAU).abs() > 0.05 {
        return Err(format!("Expected 2-spin SpinFall (2*TAU), got yaw={:.3}", sf_end.root.yaw));
    }
    if ClipId::RimKick.meta().duration >= ClipId::ToyKick.meta().duration {
        return Err("Expected RimKick to be faster than Idle ToyKick".into());
    }
    let mut rk_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    rk_ctrl.snap_to(500.0, 540.0);
    rk_ctrl.on_rim_kick();
    let rk_f = rk_ctrl.step(0.016, 100.0);
    if rk_f.state != "rimKick" {
        return Err(format!("Expected on_rim_kick() to enter rimKick, got {}", rk_f.state));
    }
    let mut rk_ball = YarnBall::new_with_kind(ToyKind::SoccerBall);
    rk_ball.set_bounds(0.0, 1920.0, 0.0, 1080.0, 1.16, true);
    rk_ball.summon_to(600.0, 540.0);
    rk_ball.y = 0.0;
    let test_yaw = 0.65_f64;
    let _ = rk_ball.kick_from_rim_click(600.0, 515.0, test_yaw, 1.16);
    let spd = rk_ball.vx.hypot(rk_ball.vz).max(1e-6);
    let align = (rk_ball.vx / spd) * test_yaw.sin() + (rk_ball.vz / spd) * test_yaw.cos();
    if align < 0.99 || spd < 900.0 {
        return Err(format!("Expected RimKick ball to launch in character facing dir (align={align:.3}, spd={spd:.1})"));
    }

    // 4l. Verify continuous Middle-Click + Drag Roll (exact CatCursor parity!):
    //     - Stays in "roll" continuously across direction changes (+X -> -X -> +Y) & slow drags
    //     - Never interrupted by a pending Shake (`fired`), Punch, or accidental wheel notch
    //     - Advances multiple full 360-deg somersaults and lands cleanly upright on `on_middle_up()`!
    {
        let mut rctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        let mut rx = 640.0;
        let mut ry = 480.0;
        let mut rt = 100.0;
        rctrl.snap_to(rx, ry);
        // Trigger a Punch right before starting middle-drag to verify middle-drag takes over cleanly
        rctrl.on_click(ActionSide::Left);
        let _ = rctrl.step(0.016, rt);
        let mut roll_frames = 0usize;
        let mut pitch_wraps = 0usize;
        let mut prev_pitch = 0.0_f64;
        for i in 0..90 {
            rt += 16.0;
            let (dx, dy) = if i < 35 {
                (8.0, 0.0)
            } else if i < 70 {
                (-8.0, 0.0)
            } else {
                (0.0, 2.5) // slow downward drag (~156 px/s) must still keep rolling smoothly!
            };
            rx += dx;
            ry += dy;
            rctrl.on_pointer(rx, ry, rt);
            rctrl.on_middle_drag(dx, dy, rt);
            if i == 20 {
                // Accidental scroll wheel micro-notch during middle-drag must be ignored
                rctrl.on_wheel(0.0, -100.0, rt);
            }
            let fr = rctrl.step(0.016, rt);
            if fr.state == "roll" {
                roll_frames += 1;
                let p = fr.pose.root.pitch.rem_euclid(std::f64::consts::TAU);
                if prev_pitch > 4.8 && p < 1.5 {
                    pitch_wraps += 1;
                }
                prev_pitch = p;
            }
            if i == 34 && rctrl.yaw() < 1.1 {
                return Err(format!("Middle-drag right failed to steer yaw right: {:.2}", rctrl.yaw()));
            }
            if i == 69 && rctrl.yaw() > -1.1 {
                return Err(format!("Middle-drag left failed to steer yaw left: {:.2}", rctrl.yaw()));
            }
        }
        if roll_frames < 88 || pitch_wraps < 2 {
            return Err(format!(
                "Middle-drag Roll did not keep rolling continuously (roll_frames={roll_frames}/90, wraps={pitch_wraps})"
            ));
        }
        rctrl.on_middle_up();
        let mut landed_idle = false;
        for _ in 0..90 {
            rt += 16.0;
            let fr = rctrl.step(0.016, rt);
            if fr.state == "idle" {
                landed_idle = true;
                break;
            }
        }
        if !landed_idle {
            return Err("Middle-drag Roll failed to land cleanly in idle after release".into());
        }
    }

    // 4m. Verify full CatCursor-parity Loading system + Sleep spinner-only exception:
    //     1) Independent forehead spinner fades in/out smoothly even while running (`Walk`/`Run`) without forcing seated pose
    //     2) Stationary entry after > 0.22s enters seated `"loading"` pose
    //     3) Moving cursor during seated `"loading"` smoothly exits into locomotion while keeping spinner active
    //     4) Loading ending while stationary in `"loading"` transitions directly into `"idleSitTilt"`
    //     5) During `Sleep`, `set_loading(true)` NEVER wakes buddy — stays asleep & shows spinner only!
    //     6) During `Idle` variations (`IdleSitTilt`/`LieSide`/`IdleProneKick`), `set_loading(true)` rouses into seated `"loading"`!
    {
        // (1) Independent spinner fade-in while moving & fade-out when loading ends
        let mut lctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        lctrl.snap_to(300.0, 540.0);
        let mut lt = 100.0;
        let _ = lctrl.step(0.016, lt);
        lctrl.set_loading(true);
        let mut saw_run_with_spinner = false;
        let mut saw_gradual_fade_in = false;
        for i in 1..=25 {
            lt += 16.0;
            lctrl.on_pointer(300.0 + i as f64 * 24.0, 540.0, lt);
            let fr = lctrl.step(0.016, lt);
            if i == 1 && fr.pose.spinner.alpha > 0.05 && fr.pose.spinner.alpha < 0.65 {
                saw_gradual_fade_in = true;
            }
            if fr.state == "loading" {
                return Err("Moving cursor during Loading must NOT snap into seated loading pose".into());
            }
            if matches!(fr.state, "walk" | "run") && fr.pose.spinner.alpha > 0.90 {
                saw_run_with_spinner = true;
            }
        }
        if !saw_gradual_fade_in || !saw_run_with_spinner {
            return Err(format!(
                "Loading moving-spinner verification failed (fade_in={saw_gradual_fade_in}, run_spinner={saw_run_with_spinner})"
            ));
        }
        // (2) Stop cursor while loading -> Stroll + enter seated `"loading"` after > 0.22s
        let mut entered_seated_loading = false;
        for _ in 0..120 {
            lt += 16.0;
            let fr = lctrl.step(0.016, lt);
            if fr.state == "loading" && fr.pose.spinner.alpha > 0.95 {
                entered_seated_loading = true;
                break;
            }
        }
        if !entered_seated_loading {
            return Err("Stationary Loading failed to enter seated `loading` pose".into());
        }
        // (3) Move cursor during seated `"loading"` -> exits into locomotion while keeping spinner > 0.85!
        let cur_x = 300.0 + 25.0 * 24.0;
        let mut exited_loading_moving = false;
        for i in 1..=18 {
            lt += 16.0;
            lctrl.on_pointer(cur_x + i as f64 * 16.0, 540.0, lt);
            let fr = lctrl.step(0.016, lt);
            if matches!(fr.state, "walk" | "run") && fr.pose.spinner.alpha > 0.85 {
                exited_loading_moving = true;
            }
        }
        if !exited_loading_moving {
            return Err("Moving cursor during seated Loading failed to exit into locomotion with active spinner".into());
        }
        // (4) Re-enter seated `"loading"` when stopped, then end loading -> must transition to `"idleSitTilt"` & fade spinner out!
        let mut reentered = false;
        for _ in 0..120 {
            lt += 16.0;
            let fr = lctrl.step(0.016, lt);
            if fr.state == "loading" {
                reentered = true;
                break;
            }
        }
        if !reentered {
            return Err("Failed to re-enter seated loading after stopping again".into());
        }
        lctrl.set_loading(false);
        let mut returned_idle_var = false;
        let mut spinner_faded_out = false;
        for _ in 0..120 {
            lt += 16.0;
            let fr = lctrl.step(0.016, lt);
            if matches!(
                fr.state,
                "idleSitTilt"
                    | "idleHugKnees"
                    | "idleSitNod"
                    | "lieSide"
                    | "snowAngel"
                    | "idleProneKick"
            ) {
                returned_idle_var = true;
            }
            if fr.pose.spinner.alpha < 0.02 {
                spinner_faded_out = true;
            }
        }
        if !returned_idle_var || !spinner_faded_out {
            return Err(format!(
                "Loading end return failed (idle_var={returned_idle_var}, fade_out={spinner_faded_out})"
            ));
        }

        // (5) Sleep + Loading -> MUST stay asleep (`"sleep"`) and show forehead spinner only!
        let mut sctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        sctrl.snap_to(960.0, 540.0);
        let mut st = 100.0;
        sctrl.trigger_demo(ClipId::Sleep);
        let _ = sctrl.step(0.016, st);
        sctrl.set_loading(true);
        let mut sleep_with_spinner = false;
        for _ in 0..35 {
            st += 16.0;
            let fr = sctrl.step(0.016, st);
            if fr.state != "sleep" {
                return Err(format!(
                    "Loading during Sleep must NOT wake character (got state='{}')",
                    fr.state
                ));
            }
            if fr.pose.spinner.alpha > 0.90 {
                sleep_with_spinner = true;
            }
        }
        if !sleep_with_spinner {
            return Err("Loading during Sleep failed to show independent forehead spinner".into());
        }
        sctrl.set_loading(false);
        for _ in 0..35 {
            st += 16.0;
            let fr = sctrl.step(0.016, st);
            if fr.state != "sleep" {
                return Err(format!("Ending Loading during Sleep unexpectedly woke buddy ('{}')", fr.state));
            }
        }

        // (6) Idle variation (`idleSitTilt`/`lieSide`/etc.) + Loading -> rouses & enters seated `"loading"`!
        let mut ictrl = BuddyController::new(1920.0, 1080.0, 1.16);
        ictrl.snap_to(960.0, 540.0);
        let mut it = 100.0;
        let mut in_idle_var = false;
        for _ in 0..220 {
            it += 16.0;
            let fr = ictrl.step(0.016, it);
            if matches!(
                fr.state,
                "idleSitTilt" | "idleSitNod" | "idleHugKnees" | "lieSide" | "idleProneKick"
            ) {
                in_idle_var = true;
                break;
            }
        }
        if !in_idle_var {
            return Err("Failed to reach Idle variation before testing Idle->Loading rouse".into());
        }
        ictrl.set_loading(true);
        let mut roused_to_loading = false;
        for _ in 0..90 {
            it += 16.0;
            let fr = ictrl.step(0.016, it);
            if fr.state == "loading" && fr.pose.spinner.alpha > 0.90 {
                roused_to_loading = true;
                break;
            }
        }
        if !roused_to_loading {
            return Err("Loading during Idle variation failed to rouse into seated `loading` pose".into());
        }
    }

    // 4n. Verify embedded custom animations (`default_custom_anim.json`) & natural DragPush arm stretch!
    {
        let emb = CustomAnimPack::embedded_default();
        if (emb.branch_rules.idle_switch_min - 16.0).abs() > 1e-4
            || (emb.branch_rules.idle_switch_max - 30.0).abs() > 1e-4
            || (emb.branch_rules.stretch_chance - 0.08).abs() > 1e-4
            || (emb.branch_rules.scratch_chance - 0.08).abs() > 1e-4
        {
            return Err(format!(
                "Embedded branch rules mismatch: switch=({:.1},{:.1}), st={:.2}, sc={:.2}",
                emb.branch_rules.idle_switch_min,
                emb.branch_rules.idle_switch_max,
                emb.branch_rules.stretch_chance,
                emb.branch_rules.scratch_chance
            ));
        }
        if emb.clips.len() < 16 {
            return Err(format!(
                "Expected >= 16 embedded custom clips baked into binary, got {}",
                emb.clips.len()
            ));
        }
        for req_id in [
            ClipId::Idle,
            ClipId::IdleHugKnees,
            ClipId::IdleStretch,
            ClipId::IdleScratch,
            ClipId::LieSide,
            ClipId::IdleProneKick,
            ClipId::IdleSitTilt,
            ClipId::IdleSitNod,
            ClipId::RimKick,
            ClipId::Meow,
            ClipId::DragPush,
            ClipId::ToyPush,
            ClipId::Roll,
            ClipId::ToyKick,
            ClipId::Sleep,
            ClipId::SpinFall,
        ] {
            if !emb.clips.iter().any(|c| c.id == req_id) {
                return Err(format!("Missing embedded custom clip {:?}", req_id));
            }
        }
        // Desktop DragPush downward drag must keep steady chibi arms compact, NEVER flip torso basis,
        // and keep the tail cleanly behind & curling upward off the raised butt (never kinked under body)!
        let mut dctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        dctrl.apply_custom_pack(&emb);
        dctrl.snap_to(500.0, 400.0);
        let _ = dctrl.step(0.016, 100.0);
        let _ = dctrl.grab(2.0, 0.0, f64::INFINITY);
        let mut steady_max_stretch = 0.0_f64;
        for i in 1..=35 {
            let t_ms = 100.0 + i as f64 * 16.0;
            dctrl.on_pointer(500.0, 400.0 + i as f64 * 8.0, t_ms);
            let fr = dctrl.step(0.016, t_ms);
            if i >= 15 {
                let sk = rig::solve(&fr.pose, CharacterId::Gaetteok, [0.0; 3]);
                steady_max_stretch = steady_max_stretch.max(sk.arm_l.stretch).max(sk.arm_r.stretch);
                if fr.pose.eyes.squint < 0.2 {
                    return Err("Expected DragPush squint expression during steady drag".into());
                }
            }
        }
        if steady_max_stretch > 2.20 {
            return Err(format!(
                "Desktop DragPush over-stretched arms (steady_max_stretch={steady_max_stretch:.2}, expected <= 2.20)"
            ));
        }
        // Check DragPush 3D skeleton invariants at yaw = 0 (Gaetteok & Doknyang):
        // non-flipped lateral axis (`torso_axes.x.x > 0.9`), non-crossed shoulders/hips, and tail behind & upward!
        let dp_pose = dctrl.clips.pose(ClipId::DragPush, 0.25, 0.0);
        for ch in CharacterId::ALL {
            let sk = rig::solve(&dp_pose, ch, [0.0; 3]);
            if sk.torso_axes.x.x < 0.9 {
                return Err(format!("DragPush torso lateral axis flipped on {:?} (x={:.2})", ch, sk.torso_axes.x.x));
            }
            if sk.arm_l.shoulder.x <= 0.0 || sk.arm_r.shoulder.x >= 0.0 {
                return Err(format!("DragPush shoulders crossed on {:?}", ch));
            }
            if sk.leg_l.hip.x <= 0.0 || sk.leg_r.hip.x >= 0.0 {
                return Err(format!("DragPush hips crossed on {:?}", ch));
            }
            if sk.tail[0].z >= sk.pelvis.z || sk.tail[10].z >= sk.pelvis.z || sk.tail[10].y <= sk.pelvis.y {
                return Err(format!(
                    "DragPush tail kinked/inverted on {:?} (pelvis={:?}, base={:?}, tip={:?})",
                    ch, sk.pelvis, sk.tail[0], sk.tail[10]
                ));
            }
        }
        // Meanwhile PunchLeft at HIT_TIME must still keep bold rubber-hose stretch (> 2.8)
        let punch_sk = rig::solve(&ctrl.clips.pose(ClipId::PunchLeft, clips::HIT_TIME, 0.0), CharacterId::Gaetteok, [0.0; 3]);
        if punch_sk.arm_l.stretch < 2.8 {
            return Err(format!(
                "PunchLeft lost expected rubber-hose stretch (stretch={:.2})",
                punch_sk.arm_l.stretch
            ));
        }
        // Verify Roll clip loops seamlessly 0 -> 2*PI both procedurally and when exported/evaluated as Seq!
        let roll_clip = ctrl.clips.export_builtin_clip(ClipId::Roll);
        if !roll_clip.looped {
            return Err("Roll clip must have looped=true".into());
        }
        let end_pitch = roll_clip.keyframes.last().map(|k| k.pose.root.pitch).unwrap_or(0.0);
        if (end_pitch - std::f64::consts::TAU).abs() > 0.05 {
            return Err(format!("Roll final keyframe must complete 360 deg (TAU), got {end_pitch:.3}"));
        }
        let mut prev_roll_p = -1.0_f64;
        for step in 0..20 {
            let u = step as f64 / 20.0;
            let rp = clips::BuddyClips::eval_custom_clip(&roll_clip, u);
            if rp.root.pitch < prev_roll_p - 0.01 {
                return Err(format!(
                    "Roll Seq spun backwards across loop at u={u:.2} ({:.3} < {:.3})",
                    rp.root.pitch, prev_roll_p
                ));
            }
            prev_roll_p = rp.root.pitch;
        }
        let r0 = clips::BuddyClips::eval_custom_clip(&roll_clip, 0.0);
        let r_near1 = clips::BuddyClips::eval_custom_clip(&roll_clip, 0.999);
        if (r0.root.y - r_near1.root.y).abs() > 0.3 {
            return Err(format!("Roll loop height seam mismatch ({:.2} vs {:.2})", r0.root.y, r_near1.root.y));
        }

        // 4o. Verify 방안 2 (Walk-to-LieSpot -> in-place centered LieSide / IdleProneKick -> Stand & Walk back):
        //     - Embedded `lieSide` & `idleProneKick` are centered in-place (`root.x == 0, root.z == 0, pivot_y < 26`)
        //     - Entering `LieSide` walks on foot (`walk` gait!) to the cleared upper-right spot, then lies down in-place
        //     - Switching from `LieSide` -> `IdleSitTilt` stands up in-place, walks back (`walk` gait!) to D_REACH, then sits!
        for c_id in [ClipId::LieSide, ClipId::IdleProneKick] {
            let p_c = dctrl.clips.pose(c_id, 0.0, 0.0);
            if p_c.root.x.abs() > 0.1 || p_c.root.z.abs() > 0.1 || p_c.root.pivot_y > 26.0 {
                return Err(format!(
                    "Expected in-place centered {:?} root, got ({:.2},{:.2},{:.2}) pv={:.2}",
                    c_id, p_c.root.x, p_c.root.y, p_c.root.z, p_c.root.pivot_y
                ));
            }
        }
        let mut wctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        let mut wpack = CustomAnimPack::embedded_default();
        wpack.branch_rules.idle_sit_after = 0.6;
        wpack.branch_rules.idle_switch_min = 2.0;
        wpack.branch_rules.idle_switch_max = 2.5;
        wpack.branch_rules.stretch_chance = 0.0;
        wpack.branch_rules.scratch_chance = 0.0;
        // Force 100% LieSide first!
        wpack.branch_rules.idle_weights = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
        wctrl.apply_custom_pack(&wpack);
        wctrl.snap_to(700.0, 540.0);
        let mut wt = 100.0;
        let mut saw_walk_to_lie = false;
        let mut entered_lieside = false;
        let mut lie_frame = wctrl.step(0.016, wt);
        for _ in 0..240 {
            wt += 16.0;
            lie_frame = wctrl.step(0.016, wt);
            if lie_frame.state == "walk" {
                saw_walk_to_lie = true;
            }
            if lie_frame.state == "lieSide" {
                entered_lieside = true;
                break;
            }
        }
        if !saw_walk_to_lie || !entered_lieside {
            return Err(format!(
                "방안 2 Idle->LieSide walk-then-lie failed (walked={saw_walk_to_lie}, entered={entered_lieside}, last={})",
                lie_frame.state
            ));
        }
        let lie_d = ((700.0 - lie_frame.x) / lie_frame.scale)
            .hypot((540.0 - lie_frame.y) / (lie_frame.scale * rig::se()));
        if lie_d < 55.0 || (lie_frame.pose.root.yaw - (-0.46)).abs() > 0.12 {
            return Err(format!(
                "LieSide walked spot/yaw mismatch (dist={lie_d:.1}, yaw={:.2})",
                lie_frame.pose.root.yaw
            ));
        }
        // Now force transition to IdleSitTilt -> must stand up in-place, WALK back to D_REACH, then sit!
        wpack.branch_rules.idle_weights = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        wctrl.apply_custom_pack(&wpack);
        let mut saw_walk_back = false;
        let mut entered_sit = false;
        let mut sit_frame = lie_frame;
        for _ in 0..420 {
            wt += 16.0;
            sit_frame = wctrl.step(0.016, wt);
            if sit_frame.state == "walk" {
                saw_walk_back = true;
            }
            if sit_frame.state == "idleSitTilt" {
                entered_sit = true;
                break;
            }
        }
        let sit_d = ((700.0 - sit_frame.x) / sit_frame.scale)
            .hypot((540.0 - sit_frame.y) / (sit_frame.scale * rig::se()));
        if !saw_walk_back || !entered_sit || (sit_d - 41.8).abs() > 4.0 {
            return Err(format!(
                "방안 2 LieSide->IdleSitTilt stand-and-walk-back failed (walked_back={saw_walk_back}, sit={entered_sit}, dist={sit_d:.1})"
            ));
        }

        // 4p. Verify 5th Idle branch (`IdleSitNod` sitting double-nod) & `SpinFall` collapsed leg Z (-8 each -> -1.5 / -3.5)!
        let nod0 = ctrl.clips.pose(ClipId::IdleSitNod, 0.0, 0.0);
        let nod1 = ctrl.clips.pose(ClipId::IdleSitNod, 0.422, 0.0);
        let nod_mid = ctrl.clips.pose(ClipId::IdleSitNod, 0.468, 0.0);
        let nod2 = ctrl.clips.pose(ClipId::IdleSitNod, 0.515, 0.0);
        let nod_end = ctrl.clips.pose(ClipId::IdleSitNod, 1.0, 0.0);
        if (nod0.head.pitch - nod_end.head.pitch).abs() > 1e-4
            || nod1.head.pitch < 16.0 * pose::DEG
            || nod_mid.head.pitch > 0.0
            || nod2.head.pitch < 18.0 * pose::DEG
        {
            return Err(format!(
                "IdleSitNod double-nod curve mismatch (t0={:.2}°, n1={:.2}°, mid={:.2}°, n2={:.2}°, end={:.2}°)",
                nod0.head.pitch / pose::DEG,
                nod1.head.pitch / pose::DEG,
                nod_mid.head.pitch / pose::DEG,
                nod2.head.pitch / pose::DEG,
                nod_end.head.pitch / pose::DEG,
            ));
        }
        let mut nctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        let mut npack = CustomAnimPack::embedded_default();
        npack.branch_rules.idle_sit_after = 0.6;
        npack.branch_rules.stretch_chance = 0.0;
        npack.branch_rules.scratch_chance = 0.0;
        npack.branch_rules.idle_weights = [0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        nctrl.apply_custom_pack(&npack);
        nctrl.snap_to(700.0, 540.0);
        let mut entered_nod = false;
        for i in 1..=200 {
            let fr = nctrl.step(0.016, 100.0 + i as f64 * 16.0);
            if fr.state == "idleSitNod" {
                entered_nod = true;
                break;
            }
        }
        if !entered_nod {
            return Err("IdleSitNod branch was not entered when weight[4]=1.0".into());
        }
        for &ft in &[0.35_f64, 0.45, 0.54, 0.63] {
            let sf = ctrl.clips.pose(ClipId::SpinFall, ft, 0.0);
            if (sf.leg_l.z - (-1.5)).abs() > 0.05 || (sf.leg_r.z - (-3.5)).abs() > 0.05 {
                return Err(format!(
                    "SpinFall collapsed leg Z mismatch at t={ft:.2}: leg_l.z={:.2} (exp -1.5), leg_r.z={:.2} (exp -3.5)",
                    sf.leg_l.z, sf.leg_r.z
                ));
            }
        }
        // Verify LieSide 10.9s loop with inserted 3.5s side-glance at 6.17s -> 9.67s (embedded pack + builtin!)
        let ls_emb = dctrl.clips.clip_duration(ClipId::LieSide);
        let ls_0 = dctrl.clips.pose(ClipId::LieSide, 0.0, 0.0);
        let ls_gl = dctrl.clips.pose(ClipId::LieSide, 7.55 / 10.9, 0.0);
        let ls_end = dctrl.clips.pose(ClipId::LieSide, 1.0, 0.0);
        if (ls_emb - 10.9).abs() > 0.05
            || (ls_0.head.yaw - ls_end.head.yaw).abs() > 1e-4
            || ls_gl.head.yaw.abs() < 5.0 * pose::DEG
        {
            return Err(format!(
                "Embedded LieSide 10.9s side-glance mismatch (dur={ls_emb:.2}s, gl=({:.1}°,{:.1}°))",
                ls_gl.head.yaw / pose::DEG,
                ls_gl.head.pitch / pose::DEG,
            ));
        }

        // 4q. Verify LieDown & Wake are removed and Sleep uses eyes-closed LieSide pose + smooth wake!
        if ClipId::from_name("lieDown").is_some() || ClipId::from_name("wake").is_some() {
            return Err("LieDown and Wake clips must be removed".into());
        }
        let sl0 = ctrl.clips.pose(ClipId::Sleep, 0.0, 0.0);
        let sl_mid = ctrl.clips.pose(ClipId::Sleep, 0.5, 0.0);
        let sl1 = ctrl.clips.pose(ClipId::Sleep, 1.0, 0.0);
        if (sl0.root.roll - 70.0 * pose::DEG).abs() > 1e-3
            || (sl0.root.pitch - (-45.0 * pose::DEG)).abs() > 1e-3
            || (sl0.root.pivot_y - 22.65).abs() > 0.1
            || sl0.eyes.open > 1e-4
            || sl_mid.eyes.open > 1e-4
            || sl_mid.fx.zzz < 0.9
            || (sl0.chest.y - sl1.chest.y).abs() > 1e-4
        {
            return Err(format!(
                "Sleep must match eyes-closed LieSide pose (roll={:.1}°, pitch={:.1}°, open={:.2}, zzz={:.2})",
                sl0.root.roll / pose::DEG,
                sl0.root.pitch / pose::DEG,
                sl0.eyes.open,
                sl_mid.fx.zzz
            ));
        }
        let mut rctrl = BuddyController::new(1920.0, 1080.0, 1.16);
        let mut rpack = CustomAnimPack::embedded_default();
        rpack.branch_rules.idle_sit_after = 0.6;
        rpack.branch_rules.rest_after = 5.0;
        rpack.branch_rules.rest_chance_min = 0.90;
        rpack.branch_rules.rest_chance_max = 0.90;
        rpack.branch_rules.stretch_chance = 0.0;
        rpack.branch_rules.scratch_chance = 0.0;
        rpack.branch_rules.idle_weights = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
        rctrl.apply_custom_pack(&rpack);
        rctrl.snap_to(700.0, 540.0);
        let mut rt_ms = 100.0;
        let mut entered_sleep = false;
        for _ in 0..700 {
            rt_ms += 16.0;
            let fr = rctrl.step(0.016, rt_ms);
            if fr.state == "sleep" {
                entered_sleep = true;
                break;
            }
        }
        if !entered_sleep {
            // Try directly triggering sleep if RNG hit the 10% non-rest slice
            rctrl.trigger_demo(ClipId::Sleep);
            let fr = rctrl.step(0.016, rt_ms + 16.0);
            if fr.state != "sleep" {
                return Err("Failed to enter side-lying Sleep state".into());
            }
        }
        // Moving pointer wakes smoothly directly into active Idle/locomotion (no Wake clip!)
        rctrl.on_pointer(720.0, 540.0, rt_ms + 32.0);
        let wake_f = rctrl.step(0.016, rt_ms + 48.0);
        if wake_f.state == "sleep" || wake_f.state == "wake" {
            return Err(format!("Expected smooth wake out of Sleep without Wake clip, got '{}'", wake_f.state));
        }

        // 4r. Verify first-run Default Settings (`AppConfig::default()`) & v1 -> v2 migration:
        //     All 4 characters enabled:
        //     - 독냥이: None + Silver Bell + White Wings, White, 160%
        //     - 개떡이 (파란줄): SantaHat + Silver Bell, Black, 120%
        //     - 개떡이 (회색줄): LeafSprout + Silver Bell, Black, 100%
        //     - 뚱떡이: None + No Bell + Built-in crooked glasses, Black, 120%
        //     Volume 25% (On), Toys: Yarn + StarCandy, Typing Fade OFF, Hover Fade ON, Pause Hotkey Ctrl+Alt+P!
        let dcfg = AppConfig::default();
        if dcfg.active_slots() != vec![0, 1, 2, 3]
            || dcfg.slots[0].accessory != Accessory::None
            || dcfg.slots[0].bell_style != BellStyle::Silver
            || dcfg.slots[0].wings != WingStyle::White
            || dcfg.slots[0].outline_style != OutlineStyle::White
            || (dcfg.slots[0].scale - 1.60).abs() > 1e-6
            || dcfg.slots[1].accessory != Accessory::SantaHat
            || dcfg.slots[1].bell_style != BellStyle::Silver
            || dcfg.slots[1].wings != WingStyle::None
            || dcfg.slots[1].outline_style != OutlineStyle::Black
            || (dcfg.slots[1].scale - 1.20).abs() > 1e-6
            || dcfg.slots[2].accessory != Accessory::LeafSprout
            || dcfg.slots[2].bell_style != BellStyle::Silver
            || dcfg.slots[2].wings != WingStyle::None
            || dcfg.slots[2].outline_style != OutlineStyle::Black
            || (dcfg.slots[2].scale - 1.00).abs() > 1e-6
            || dcfg.slots[3].accessory != Accessory::None
            || dcfg.slots[3].bell_style != BellStyle::None
            || dcfg.slots[3].wings != WingStyle::None
            || dcfg.slots[3].outline_style != OutlineStyle::Black
            || (dcfg.slots[3].scale - 1.20).abs() > 1e-6
            || !dcfg.sound_enabled
            || (dcfg.sound_volume - 0.25).abs() > 1e-6
            || !dcfg.active_toys.contains(ToyKind::Yarn)
            || !dcfg.active_toys.contains(ToyKind::StarCandy)
            || dcfg.active_toys.mask.count_ones() != 2
            || dcfg.transparent_while_typing
            || !dcfg.fade_on_cursor_hover
            || dcfg.pause_hotkey != PauseHotkey::default()
        {
            return Err(format!("Default AppConfig v2 mismatch: {:?}", dcfg));
        }
        let mig = AppConfig::parse_from_str(
            "config_version=1\ncharacter=doknyang\nwings=1\naccessory=eyeball\noutline_style=theme\nuser_scale=1.35\n",
        );
        if mig.active_slots() != vec![0]
            || mig.slots[0].wings != WingStyle::White
            || mig.slots[0].accessory != Accessory::Eyeball
            || mig.slots[0].outline_style != OutlineStyle::WindowTheme
            || (mig.slots[0].scale - 1.40).abs() > 1e-6
        {
            return Err(format!("v1->v2 config migration mismatch: {:?}", mig));
        }

        // 4s. Multi-Character Confirmation Sequence (C1-C7):
        //     Verify canonical ordering, moving single-file spacing, stopped equilateral triangle
        //     spacing in center + all 4 screen corners without boundary escape, wings-only Fly,
        //     leader-only click/wheel, synchronized Shake broadcast, and independent Idle RNG!
        let mon = MonitorRect {
            left: 0.0,
            top: 0.0,
            right: 1920.0,
            bottom: 1080.0,
        };
        let mut mcfg = AppConfig::default();
        for i in 0..CHAR_SLOTS {
            mcfg.slots[i].enabled = true;
            mcfg.slots[i].scale = 1.00;
        }
        mcfg.slots[0].wings = WingStyle::Black; // ONLY Doknyang has wings -> ONLY Doknyang may Fly!
        mcfg.slots[1].wings = WingStyle::None;
        mcfg.slots[2].wings = WingStyle::None;
        mcfg.slots[3].wings = WingStyle::None;
        let active_all = mcfg.active_slots();
        if active_all != vec![0, 1, 2, 3] {
            return Err(format!("Canonical multi-char order mismatch: {:?}", active_all));
        }
        let expected_s = pair_spacing(1.0, 1.0); // 104.0 px
        let test_cursors = [
            (960.0, 540.0),
            (0.0, 0.0),
            (1919.0, 0.0),
            (0.0, 1079.0),
            (1919.0, 1079.0),
        ];
        for &(tcx, tcy) in &test_cursors {
            // Verify 3-char equilateral triangle
            let pts3 = compute_stopped_formation((tcx, tcy), &[mon], &[1.0, 1.0, 1.0], -FRAC_PI_4);
            if pts3.len() != 3 {
                return Err("Stopped 3-char formation did not return 3 points".into());
            }
            for (i, &(px, py)) in pts3.iter().enumerate() {
                let by = py - BODY_CENTER_Y_OFFSET;
                if px < mon.left - 0.5
                    || px > mon.right + 0.5
                    || by < mon.top - 0.5
                    || by > mon.bottom + 0.5
                {
                    return Err(format!(
                        "Corner ({tcx},{tcy}) 3-char {i} body center out of screen: ({px:.1},{by:.1})"
                    ));
                }
            }
            for (a, b) in [(0, 1), (1, 2), (0, 2)] {
                let d = (pts3[a].0 - pts3[b].0).hypot(pts3[a].1 - pts3[b].1);
                if (d - expected_s).abs() > 0.5 {
                    return Err(format!(
                        "Corner ({tcx},{tcy}) triangle side ({a},{b}) distorted: {d:.2} vs {expected_s:.2}"
                    ));
                }
            }
            // Verify 4-char compact stopped kite: front triangle (0,1,2) keeps exact `expected_s`,
            // while rear 4th vertex (`뚱떡이`) sits snugly inward at `1.46 * tri_h` (`~66.5px` from flanks!)
            let pts4 = compute_stopped_formation((tcx, tcy), &[mon], &[1.0, 1.0, 1.0, 1.0], -FRAC_PI_4);
            if pts4.len() != 4 {
                return Err("Stopped 4-char formation did not return 4 points".into());
            }
            for (i, &(px, py)) in pts4.iter().enumerate() {
                let by = py - BODY_CENTER_Y_OFFSET;
                if px < mon.left - 0.5
                    || px > mon.right + 0.5
                    || by < mon.top - 0.5
                    || by > mon.bottom + 0.5
                {
                    return Err(format!(
                        "Corner ({tcx},{tcy}) 4-char {i} body center out of screen: ({px:.1},{by:.1})"
                    ));
                }
            }
            for (a, b) in [(0, 1), (0, 2), (1, 2)] {
                let d = (pts4[a].0 - pts4[b].0).hypot(pts4[a].1 - pts4[b].1);
                if (d - expected_s).abs() > 0.5 {
                    return Err(format!(
                        "Corner ({tcx},{tcy}) 4-char front triangle edge ({a},{b}) distorted: {d:.2} vs {expected_s:.2}"
                    ));
                }
            }
            let expected_rear = expected_s * (0.75 * (1.56_f64 - 1.0).powi(2) + 0.25).sqrt();
            for (a, b) in [(1, 3), (2, 3)] {
                let d = (pts4[a].0 - pts4[b].0).hypot(pts4[a].1 - pts4[b].1);
                if (d - expected_rear).abs() > 0.5 {
                    return Err(format!(
                        "Corner ({tcx},{tcy}) 4-char compact rear edge ({a},{b}) distorted: {d:.2} vs {expected_rear:.2}"
                    ));
                }
            }
        }
        // Verify multi-monitor shared seam straddling: two side-by-side 1920x1080 monitors allow
        // the stopped triangle to straddle `x = 1920` seamlessly without bouncing back onto Mon 0!
        let dual_mons = [
            MonitorRect {
                left: 0.0,
                top: 0.0,
                right: 1920.0,
                bottom: 1080.0,
            },
            MonitorRect {
                left: 1920.0,
                top: 0.0,
                right: 3840.0,
                bottom: 1080.0,
            },
        ];
        let seam_pts =
            compute_stopped_formation((1885.0, 540.0), &dual_mons, &[1.0, 1.0, 1.0], -FRAC_PI_4);
        let has_left = seam_pts.iter().any(|&(px, _)| px < 1920.0);
        let has_right = seam_pts.iter().any(|&(px, _)| px > 1920.0);
        if !has_left || !has_right {
            return Err(format!(
                "Dual-monitor triangle failed to straddle shared seam x=1920: {:?}",
                seam_pts
            ));
        }

        // Verify kinematic leash chain moving sweep + 98%->95% speed ramp over 0.5s +
        // smooth upper-right triangle walk + 3rd character reliably entering Idle + Shake Gently ButtWiggle!
        let mut mbuddies: [BuddyController; CHAR_SLOTS] = std::array::from_fn(|i| {
            let mut b = BuddyController::new(1920.0, 1080.0, 1.0);
            b.seed_rng(0xCA0E_0001 + (i as u64) * 0x1047_2911);
            b.set_wings(mcfg.slots[i].wings.is_enabled());
            let mut p = CustomAnimPack::embedded_default();
            p.branch_rules.idle_sit_after = 1.2; // verify all 3 chars (incl. 3rd!) reliably enter Idle variety
            b.apply_custom_pack(&p);
            b.snap_to_pos(400.0 - i as f64 * expected_s, 540.0, 440.0, 540.0);
            b
        });
        let mut fm = FormationManager::new();
        let mut t_ms = 100.0;
        let mut saw_doknyang_fly = false;
        let mut saw_gaetteok_fly = false;
        let mut max_follower_step = 0.0_f64;
        let mut prev_pos: [(f64, f64); CHAR_SLOTS] = std::array::from_fn(|i| mbuddies[i].pos_screen());
        // Brisk curved sweep across screen (verifying smooth tractor-trailer follow without jumps!)
        for step in 0..90 {
            t_ms += 16.0;
            let cx = 440.0 + step as f64 * 12.0;
            let cy = 540.0 + (step as f64 * 0.08).sin() * 90.0;
            for b in &mut mbuddies {
                b.on_pointer(cx, cy, t_ms);
            }
            let frames = fm.step_all(0.016, t_ms, &active_all, &mcfg, &mut mbuddies, &[mon], (cx, cy));
            for i in 0..CHAR_SLOTS {
                let fr = frames[i].unwrap();
                let step_d = (fr.x - prev_pos[i].0).hypot(fr.y - prev_pos[i].1);
                if i > 0 {
                    max_follower_step = max_follower_step.max(step_d);
                }
                prev_pos[i] = (fr.x, fr.y);
                if fr.state == "fly" {
                    if i == 0 {
                        saw_doknyang_fly = true;
                    } else {
                        saw_gaetteok_fly = true;
                    }
                }
                let by = fr.y - BODY_CENTER_Y_OFFSET;
                if fr.x < mon.left - 2.0
                    || fr.x > mon.right + 2.0
                    || by < mon.top - 2.0
                    || by > mon.bottom + 2.0
                {
                    return Err(format!("Moving multi-char {i} body center escaped monitor at ({:.1},{:.1})", fr.x, by));
                }
            }
        }
        let sweep_peak_1s = fm.leader_peak_1s();
        if sweep_peak_1s < 700.0
            || (FormationManager::follower_speed_ratio(1, CharacterId::GaetteokBlueBell) - 0.98).abs() > 1e-6
            || (FormationManager::follower_speed_ratio(2, CharacterId::Gaetteok) - 0.96).abs() > 1e-6
            || (FormationManager::follower_speed_ratio(3, CharacterId::GaetteokChubby) - 0.94).abs() > 1e-6
            || (FormationManager::follower_speed_ratio(1, CharacterId::GaetteokChubby) - 0.94).abs() > 1e-6
        {
            return Err(format!(
                "1s Leader peak / follower ratio check failed (peak_1s={sweep_peak_1s:.1})"
            ));
        }
        if !saw_doknyang_fly || saw_gaetteok_fly {
            return Err(format!(
                "Wings-only Fly rule violated (doknyang_fly={saw_doknyang_fly}, gaetteok_fly={saw_gaetteok_fly})"
            ));
        }
        if max_follower_step > 28.0 {
            return Err(format!(
                "Follower jumped unexpectedly during sweep (step={max_follower_step:.2}px)"
            ));
        }
        // Hold cursor still -> verify 1s peak holds for <1s, expires after >1s, walk settle, upper-right triangle, AND 3rd char Idle entry!
        let stop_x = 440.0 + 89.0 * 12.0;
        let stop_y = 540.0 + (89.0_f64 * 0.08).sin() * 90.0;
        let mut saw_walk_settling = false;
        let mut peak_held_at_0_5s = false;
        let mut peak_expired_at_1_4s = false;
        let mut char3_entered_idle_variety = false;
        let mut char4_entered_idle_variety = false;
        for step in 0..420 {
            t_ms += 16.0;
            for b in &mut mbuddies {
                b.on_pointer(stop_x, stop_y, t_ms);
            }
            let frames = fm.step_all(0.016, t_ms, &active_all, &mcfg, &mut mbuddies, &[mon], (stop_x, stop_y));
            if step == 12 {
                // ~0.19s after stop -> Post-stop chase regime caps followers at `320 * ratio` (`313.6` / `307.2` / `300.8`)!
                if mbuddies[1].raw_speed() > 316.0
                    || mbuddies[2].raw_speed() > 310.0
                    || mbuddies[3].raw_speed() > 304.0
                {
                    return Err(format!(
                        "Post-stop chase speed exceeded 320*ratio (313.6/307.2/300.8): r1={:.1}, r2={:.1}, r3={:.1}",
                        mbuddies[1].raw_speed(),
                        mbuddies[2].raw_speed(),
                        mbuddies[3].raw_speed()
                    ));
                }
            }
            if step == 30 {
                // ~0.48s after stop -> 1.0s sliding window still holds the recent sweep peak!
                if fm.leader_peak_1s() >= sweep_peak_1s * 0.85 {
                    peak_held_at_0_5s = true;
                }
            }
            if step == 90 {
                // ~1.44s after stop -> old sweep peak cleanly exited the 1.0s window!
                if fm.leader_peak_1s() < 250.0 {
                    peak_expired_at_1_4s = true;
                }
            }
            for i in 0..CHAR_SLOTS {
                let fr = frames[i].unwrap();
                if fm.in_triangle && fr.state == "walk" {
                    saw_walk_settling = true;
                }
                if (i == 2 || i == 3)
                    && matches!(
                        fr.state,
                        "idleSitTilt"
                            | "idleSitNod"
                            | "idleHugKnees"
                            | "lieSide"
                            | "snowAngel"
                            | "idleProneKick"
                    )
                {
                    if i == 2 {
                        char3_entered_idle_variety = true;
                    } else {
                        char4_entered_idle_variety = true;
                    }
                }
                prev_pos[i] = (fr.x, fr.y);
            }
        }
        if !fm.in_triangle || !saw_walk_settling || !peak_held_at_0_5s || !peak_expired_at_1_4s {
            return Err(format!(
                "Stopped 1s-peak/walk check failed (in_tri={}, walked={saw_walk_settling}, held={peak_held_at_0_5s}, expired={peak_expired_at_1_4s}, peak={:.1})",
                fm.in_triangle,
                fm.leader_peak_1s()
            ));
        }
        if !char3_entered_idle_variety || !char4_entered_idle_variety {
            return Err(format!(
                "Rear characters failed to enter Idle variety after settling (char3={char3_entered_idle_variety}, char4={char4_entered_idle_variety})"
            ));
        }
        // High-speed 2800 px/s flick check: proves NO 600 px/s cap and NO sluggish low-pass lag!
        {
            let mut fbuddies: [BuddyController; CHAR_SLOTS] = std::array::from_fn(|i| {
                let mut b = BuddyController::new(1920.0, 1080.0, 1.0);
                b.set_wings(mcfg.slots[i].wings.is_enabled());
                b.snap_to_pos(460.0 - i as f64 * expected_s, 540.0, 500.0, 540.0);
                b
            });
            let mut ffm = FormationManager::new();
            let mut ft = 100.0;
            let mut peak_v = [0.0_f64; CHAR_SLOTS];
            for step in 1..=26 {
                ft += 16.0;
                let cx = 500.0 + step as f64 * 45.0; // 2812.5 px/s!
                for b in &mut fbuddies {
                    b.on_pointer(cx, 540.0, ft);
                }
                let _ = ffm.step_all(0.016, ft, &active_all, &mcfg, &mut fbuddies, &[mon], (cx, 540.0));
                for i in 0..CHAR_SLOTS {
                    peak_v[i] = peak_v[i].max(fbuddies[i].raw_speed());
                }
            }
            if peak_v[1] < 2100.0 || peak_v[2] < 1900.0 || peak_v[3] < 1650.0 {
                return Err(format!(
                    "Followers too slow on 2812 px/s flick: peak speeds = {:?}",
                    peak_v
                ));
            }
            let gap01 = (fbuddies[0].pos_screen().0 - fbuddies[1].pos_screen().0).hypot(fbuddies[0].pos_screen().1 - fbuddies[1].pos_screen().1);
            let gap12 = (fbuddies[1].pos_screen().0 - fbuddies[2].pos_screen().0).hypot(fbuddies[1].pos_screen().1 - fbuddies[2].pos_screen().1);
            let gap23 = (fbuddies[2].pos_screen().0 - fbuddies[3].pos_screen().0).hypot(fbuddies[2].pos_screen().1 - fbuddies[3].pos_screen().1);
            if gap01 > expected_s + 260.0 || gap12 > expected_s + 320.0 || gap23 > expected_s + 420.0 {
                return Err(format!(
                    "Followers stretched excessively on 2812 px/s flick: gap01={gap01:.1}, gap12={gap12:.1}, gap23={gap23:.1}"
                ));
            }
            if !(gap23 > gap12 && gap12 > gap01 && gap01 > expected_s + 25.0) {
                return Err(format!(
                    "Expected clear progressive elastic stretch (gap23 > gap12 > gap01 > S+25): gap01={gap01:.1}, gap12={gap12:.1}, gap23={gap23:.1}"
                ));
            }
        }
        // Mixed-scale flick test (`1.00, 0.80, 0.60, 1.00`): proves 60%-scale followers do NOT suffer
        // a scale-multiplier slowdown and 뚱떡이 (94%) cleanly trails behind Rank 2 (96%)!
        {
            let mixed_scales = [1.00_f64, 0.80, 0.60, 1.00];
            let mut mix_cfg = mcfg;
            for i in 0..CHAR_SLOTS {
                mix_cfg.slots[i].scale = mixed_scales[i];
            }
            let mut mb: [BuddyController; CHAR_SLOTS] = std::array::from_fn(|i| {
                let mut b = BuddyController::new(1920.0, 1080.0, mixed_scales[i]);
                b.set_wings(mix_cfg.slots[i].wings.is_enabled());
                b
            });
            let mut x_cur = 500.0;
            mb[0].snap_to_pos(x_cur - 40.0, 540.0, x_cur, 540.0);
            let mut prev_x = x_cur - 40.0;
            for i in 1..CHAR_SLOTS {
                prev_x -= pair_spacing(mixed_scales[i - 1], mixed_scales[i]);
                mb[i].snap_to_pos(prev_x, 540.0, x_cur, 540.0);
            }
            let mut mfm = FormationManager::new();
            let mut mt = 100.0;
            let mut peak_px = [0.0_f64; CHAR_SLOTS];
            for step in 1..=26 {
                mt += 16.0;
                x_cur = 500.0 + step as f64 * 45.0; // 2812.5 px/s
                for b in &mut mb {
                    b.on_pointer(x_cur, 540.0, mt);
                }
                let _ = mfm.step_all(0.016, mt, &active_all, &mix_cfg, &mut mb, &[mon], (x_cur, 540.0));
                for i in 0..CHAR_SLOTS {
                    peak_px[i] = peak_px[i].max(mb[i].raw_speed() * mixed_scales[i]);
                }
            }
            if peak_px[1] < 2100.0 || peak_px[2] < 1900.0 || peak_px[3] < 1650.0 {
                return Err(format!(
                    "Mixed-scale desktop speeds regressed (scales={:?}): peak_px={:?}",
                    mixed_scales, peak_px
                ));
            }
            if !(peak_px[1] > peak_px[2] && peak_px[2] > peak_px[3]) {
                return Err(format!(
                    "Mixed-scale follower speed order violated (expected 98% > 96% > 94%): peak_px={:?}",
                    peak_px
                ));
            }
        }
        if OutlineStyle::Black.resolve_hex() != Some(0x191919)
            || OutlineStyle::from_key("black") != OutlineStyle::Black
        {
            return Err("OutlineStyle::Black (#191919) check failed".into());
        }
        // Verify wheel scroll (vertical & horizontal) rotates & rolls STRICTLY IN-PLACE (zero translation)!
        {
            let mut wb = BuddyController::new(1920.0, 1080.0, 1.0);
            wb.snap_to(920.0, 540.0);
            let p0 = wb.pos_screen();
            let mut wt = 100.0;
            // Vertical wheel: must turn in-place to yaw ~0.0, roll, and turn back without moving!
            wb.on_wheel(0.0, 120.0, wt);
            let mut saw_v_roll = false;
            for _ in 0..80 {
                wt += 16.0;
                let fr = wb.step(0.016, wt);
                if fr.state == "roll" {
                    saw_v_roll = true;
                }
                let drift = (fr.x - p0.0).hypot(fr.y - p0.1);
                if drift > 0.5 {
                    return Err(format!("Vertical wheel moved character by {drift:.2}px (expected strictly in-place!)"));
                }
            }
            if !saw_v_roll {
                return Err("Vertical wheel failed to enter roll state".into());
            }
            // Horizontal wheel: must turn in-place to yaw ~+PI/2, roll, and turn back without moving!
            wb.on_wheel(120.0, 0.0, wt);
            let mut saw_h_roll = false;
            for _ in 0..80 {
                wt += 16.0;
                let fr = wb.step(0.016, wt);
                if fr.state == "roll" {
                    saw_h_roll = true;
                }
                let drift = (fr.x - p0.0).hypot(fr.y - p0.1);
                if drift > 0.5 {
                    return Err(format!("Horizontal wheel moved character by {drift:.2}px (expected strictly in-place!)"));
                }
            }
            if !saw_h_roll {
                return Err("Horizontal wheel failed to enter roll state".into());
            }
        }
        let settled_pos: [(f64, f64); CHAR_SLOTS] = std::array::from_fn(|i| mbuddies[i].pos_screen());
        // Verify Leader settled in the upper-right quadrant relative to the stopped cursor!
        if settled_pos[0].0 <= stop_x + 5.0 || settled_pos[0].1 >= stop_y - 5.0 {
            return Err(format!(
                "Leader did not settle upper-right of cursor ({stop_x:.1},{stop_y:.1}): got ({:.1},{:.1})",
                settled_pos[0].0, settled_pos[0].1
            ));
        }
        // Verify compact 4-char kite spacing among rear followers (two flank-rear edges ~expected_rear,
        // one flank-flank edge ~expected_s, order invariant across minimum-travel permutation!)
        let expected_rear = expected_s * (0.75 * (1.56_f64 - 1.0).powi(2) + 0.25).sqrt();
        let rear_dists = [
            (settled_pos[1].0 - settled_pos[2].0).hypot(settled_pos[1].1 - settled_pos[2].1),
            (settled_pos[1].0 - settled_pos[3].0).hypot(settled_pos[1].1 - settled_pos[3].1),
            (settled_pos[2].0 - settled_pos[3].0).hypot(settled_pos[2].1 - settled_pos[3].1),
        ];
        let min_rear_d = rear_dists.iter().copied().fold(f64::INFINITY, f64::min);
        let max_rear_d = rear_dists.iter().copied().fold(0.0_f64, f64::max);
        if min_rear_d < expected_rear - 6.0 || max_rear_d < expected_s - 6.0 {
            return Err(format!(
                "Settled 4-char kite spacing violated bounds: rear_dists={:?} (expected min>={:.1}, max>={:.1})",
                rear_dists,
                expected_rear - 6.0,
                expected_s - 6.0
            ));
        }
        // Verify multi-char Leader walks out to its cleared lying spot for LieSide & IdleProneKick (same as 1-char!)
        {
            let mut lb = BuddyController::new(1920.0, 1080.0, 1.0);
            lb.set_multi_mode(true);
            lb.set_is_leader(true);
            lb.set_monitors(&[mon]);
            let base = compute_stopped_formation((960.0, 540.0), &[mon], &[1.0, 1.0, 1.0], -FRAC_PI_4)[0];
            lb.snap_to_pos(base.0, base.1, 960.0, 540.0);
            lb.set_formation_drive(Some(FormationDrive {
                x_px: base.0,
                y_px: base.1,
                max_speed: 175.0,
                accel: 520.0,
                accel_tau: 0.0,
                follow_tau: 0.0,
                slow_radius: 28.0,
                walk_only: true,
            }));
            let mut lp = CustomAnimPack::embedded_default();
            lp.branch_rules.idle_sit_after = 0.4;
            lp.branch_rules.idle_weights = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]; // force LieSide!
            lb.apply_custom_pack(&lp);
            let mut lt = 100.0;
            let mut saw_walk = false;
            let mut saw_lie = false;
            for _ in 0..180 {
                lt += 16.0;
                let fr = lb.step(0.016, lt);
                if fr.state == "walk" {
                    saw_walk = true;
                }
                if fr.state == "lieSide" {
                    saw_lie = true;
                }
            }
            let end_p = lb.pos_screen();
            let walked_d = (end_p.0 - base.0).hypot(end_p.1 - base.1);
            if !saw_walk || !saw_lie || walked_d < 20.0 {
                return Err(format!(
                    "Multi-char Leader LieSide walk-to-spot failed (walk={saw_walk}, lie={saw_lie}, moved={walked_d:.1}px)"
                ));
            }
        }
        if SettingsTab::Character.label() != "Characters"
            || SettingsTab::Toy.label() != "Toys"
            || SettingsTab::Settings.label() != "Settings"
            || SettingsTab::Info.label() != "Credit"
        {
            return Err("SettingsTab English labels mismatch".into());
        }
        // Verify clicking OR wheel-scrolling with a stationary mouse punches/rolls Leader STRICTLY
        // IN-PLACE when seated at `triangle_targets[0]`, while rear followers stay completely
        // undisturbed in their Idle animations!
        {
            let is_idle_state = |s: &str| {
                matches!(
                    s,
                    "idle"
                        | "idleSitTilt"
                        | "idleSitNod"
                        | "idleHugKnees"
                        | "lieSide"
                        | "snowAngel"
                        | "idleProneKick"
                        | "idleStretch"
                        | "idleScratch"
                )
            };
            // Ensure Leader is seated at its triangle vertex (not mid-walk to a LieSide spot) before seated-click check
            let mut sit_pack = CustomAnimPack::embedded_default();
            sit_pack.branch_rules.idle_sit_after = 0.5;
            sit_pack.branch_rules.idle_weights = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
            mbuddies[0].apply_custom_pack(&sit_pack);
            mbuddies[0].snap_to_pos(fm.triangle_targets[0].0, fm.triangle_targets[0].1, stop_x, stop_y);
            for _ in 0..45 {
                t_ms += 16.0;
                let _ = fm.step_all(0.016, t_ms, &active_all, &mcfg, &mut mbuddies, &[mon], (stop_x, stop_y));
            }
            let before_click: [(f64, f64); CHAR_SLOTS] = std::array::from_fn(|i| mbuddies[i].pos_screen());
            mbuddies[0].on_click(ActionSide::Left);
            let mut saw_punch = false;
            for _ in 0..36 {
                t_ms += 16.0;
                let frames = fm.step_all(0.016, t_ms, &active_all, &mcfg, &mut mbuddies, &[mon], (stop_x, stop_y));
                if frames[0].unwrap().state == "punchLeft" {
                    saw_punch = true;
                }
                for i in 0..CHAR_SLOTS {
                    let fr = frames[i].unwrap();
                    let drift = (fr.x - before_click[i].0).hypot(fr.y - before_click[i].1);
                    if drift > 1.0 {
                        return Err(format!(
                            "Multi-char click from Idle moved char {i} by {drift:.2}px (expected strictly in-place!)"
                        ));
                    }
                    if i > 0 && !is_idle_state(fr.state) {
                        return Err(format!(
                            "Follower {i} broke out of Idle during stationary click: {}",
                            fr.state
                        ));
                    }
                }
            }
            mbuddies[0].on_wheel(0.0, 120.0, t_ms);
            let mut saw_roll = false;
            for _ in 0..60 {
                t_ms += 16.0;
                let frames = fm.step_all(0.016, t_ms, &active_all, &mcfg, &mut mbuddies, &[mon], (stop_x, stop_y));
                if frames[0].unwrap().state == "roll" {
                    saw_roll = true;
                }
                for i in 0..CHAR_SLOTS {
                    let fr = frames[i].unwrap();
                    let drift = (fr.x - before_click[i].0).hypot(fr.y - before_click[i].1);
                    if drift > 1.0 {
                        return Err(format!(
                            "Multi-char wheel from Idle moved char {i} by {drift:.2}px (expected strictly in-place!)"
                        ));
                    }
                    if i > 0 && !is_idle_state(fr.state) {
                        return Err(format!(
                            "Follower {i} broke out of Idle during stationary wheel: {}",
                            fr.state
                        ));
                    }
                }
            }
            if !saw_punch || !saw_roll || !fm.in_triangle {
                return Err(format!(
                    "Multi-char stationary click/wheel check failed (punch={saw_punch}, roll={saw_roll}, in_tri={})",
                    fm.in_triangle
                ));
            }
        }
        // Verify 6th Idle branch (`SnowAngel`): face-up skyward pose from LieSide + wide circular arm/leg sweep!
        {
            let sa_lo = ctrl.clips.pose(ClipId::SnowAngel, 0.0, 0.0);
            let sa_mid = ctrl.clips.pose(ClipId::SnowAngel, 0.60 / 7.2, 0.0);
            let sa_hi = ctrl.clips.pose(ClipId::SnowAngel, 1.20 / 7.2, 0.0);
            if sa_hi.root.pitch > -60.0 * PI / 180.0
                || sa_hi.arm_l.y - sa_lo.arm_l.y < 16.0
                || sa_mid.arm_l.x <= sa_lo.arm_l.x + 4.0
                || sa_hi.leg_l.x - sa_lo.leg_l.x < 5.0
            {
                return Err(format!(
                    "SnowAngel pose/sweep check failed (pitch={:.1}°, arm_y={:.1}->{:.1}, mid_x={:.1}, leg_x={:.1}->{:.1})",
                    sa_hi.root.pitch * 180.0 / PI,
                    sa_lo.arm_l.y,
                    sa_hi.arm_l.y,
                    sa_mid.arm_l.x,
                    sa_lo.leg_l.x,
                    sa_hi.leg_l.x
                ));
            }
            let mut spack = CustomAnimPack::embedded_default();
            spack.branch_rules.idle_sit_after = 0.4;
            spack.branch_rules.idle_weights = [0.0, 0.0, 0.0, 0.0, 0.0, 1.0];
            let mut sctrl = BuddyController::new(1920.0, 1080.0, 1.0);
            sctrl.apply_custom_pack(&spack);
            sctrl.snap_to(960.0, 540.0);
            let mut st = 100.0;
            let mut saw_sa = false;
            for _ in 0..180 {
                st += 16.0;
                if sctrl.step(0.016, st).state == "snowAngel" {
                    saw_sa = true;
                }
            }
            if !saw_sa {
                return Err("SnowAngel Idle branch was not entered when weight[5]=1.0".into());
            }
        }
        // Verify ToyKick and idle_walk remain rock-steady (zero Euler yaw oscillation!) even at low 25 FPS (dt = 0.04s)!
        {
            let mut jb = BuddyController::new(1920.0, 1080.0, 1.0);
            jb.snap_to(960.0, 540.0);
            let mut jp = CustomAnimPack::embedded_default();
            jp.branch_rules.idle_sit_after = 0.4;
            jp.branch_rules.idle_weights = [0.0, 0.0, 1.0, 0.0, 0.0, 0.0];
            jb.apply_custom_pack(&jp);
            let mut jt = 100.0;
            let mut prev_yaw = jb.yaw();
            let mut prev_dyaw = 0.0_f64;
            let mut sign_flips = 0usize;
            let mut saw_lie = false;
            for _ in 0..80 {
                jt += 40.0; // 25 FPS worst-case dt = 0.040s!
                let fr = jb.step(0.040, jt);
                let dy = ((jb.yaw() - prev_yaw) + PI).rem_euclid(TAU) - PI;
                if dy.abs() > 0.08 && prev_dyaw.abs() > 0.08 && dy * prev_dyaw < 0.0 {
                    sign_flips += 1;
                }
                prev_yaw = jb.yaw();
                prev_dyaw = dy;
                if fr.state == "lieSide" {
                    saw_lie = true;
                }
            }
            if !saw_lie || sign_flips > 1 {
                return Err(format!(
                    "idle_walk yaw jittered at 25 FPS (saw_lie={saw_lie}, sign_flips={sign_flips})"
                ));
            }
            // Now test ToyKick at 25 FPS with a ball placed behind the character (large turn!)
            let mut kb = BuddyController::new(1920.0, 1080.0, 1.0);
            kb.snap_to(960.0, 540.0);
            let pos = kb.pos_screen();
            kb.set_nearby_toy(Some((0, pos.0 - 28.0, pos.1 - 12.0)));
            let mut kt = 100.0;
            let mut k_prev_yaw = kb.yaw();
            let mut k_prev_dy = 0.0_f64;
            let mut k_flips = 0usize;
            let mut saw_kick = false;
            for _ in 0..60 {
                kt += 40.0;
                let fr = kb.step(0.040, kt);
                let dy = ((kb.yaw() - k_prev_yaw) + PI).rem_euclid(TAU) - PI;
                if dy.abs() > 0.08 && k_prev_dy.abs() > 0.08 && dy * k_prev_dy < 0.0 {
                    k_flips += 1;
                }
                k_prev_yaw = kb.yaw();
                k_prev_dy = dy;
                if fr.state == "toyKick" {
                    saw_kick = true;
                }
            }
            if !saw_kick || k_flips > 1 {
                return Err(format!(
                    "ToyKick yaw jittered at 25 FPS (saw_kick={saw_kick}, sign_flips={k_flips})"
                ));
            }
        }
        // Verify Shake Gently -> Leader plays GentleSpin while followers are FIXED to ButtWiggle
        // with synced shake_len & anchor!
        mbuddies[0].trigger_sync_shake(ClipId::GentleSpin, 220.0, (960.0, 540.0));
        t_ms += 16.0;
        let lf = mbuddies[0].step(0.016, t_ms);
        let started = mbuddies[0].poll_started_shake();
        let (f_clip, s_len, s_anc) = match started {
            Some((ClipId::GentleSpin | ClipId::ButtWiggle | ClipId::BellyFlutter, l, a)) => {
                (ClipId::ButtWiggle, l, a)
            }
            Some((other, l, a)) => (other, l, a),
            None => return Err("Leader failed to report started Shake Gently clip".into()),
        };
        if lf.state != "gentleSpin" || f_clip != ClipId::ButtWiggle {
            return Err(format!(
                "Shake Gently follower clip mismatch: leader={}, follower={:?}",
                lf.state, f_clip
            ));
        }
        for i in 1..CHAR_SLOTS {
            mbuddies[i].trigger_sync_shake(f_clip, s_len, s_anc);
            let ff = mbuddies[i].step(0.016, t_ms);
            if ff.state != "buttWiggle" {
                return Err(format!(
                    "Follower {i} must play buttWiggle on Shake Gently, got {}",
                    ff.state
                ));
            }
        }
        // Verify Leader-only desktop drag in multi-char mode: Leader enters `dragPush` while rear
        // followers do NOT receive `grab()` and stay in normal movement/idle!
        {
            let mut l_drag = BuddyController::new(1920.0, 1080.0, 1.0);
            l_drag.snap_to_pos(920.0, 540.0, 960.0, 540.0);
            l_drag.grab(2.0, 0.0, f64::INFINITY);
            let mut saw_drag = false;
            for k in 0..25 {
                let fr = l_drag.step(0.016, 100.0 + k as f64 * 16.0);
                if fr.state == "dragPush" {
                    saw_drag = true;
                    break;
                }
            }
            if !saw_drag {
                return Err("Leader failed to enter dragPush during desktop drag".into());
            }
        }
        // Verify Multi-Char Pre-Idle ToyKick matches single-character behavior:
        // when stopping beside a ball (NOT yet at the upper-right triangle vertex), Leader stands,
        // faces the ball, kicks it away FIRST, and ONLY THEN moves to the triangle Idle spot!
        {
            let mut tk_buddies: [BuddyController; CHAR_SLOTS] =
                std::array::from_fn(|_| BuddyController::new(1920.0, 1080.0, 1.0));
            let mut tk_fm = FormationManager::new();
            let tk_active = [0usize, 1, 2, 3];
            let cur = (900.0, 540.0);
            // Place Leader to the bottom-left of cursor (NOT at upper-right diamond vertex!), right beside a ball
            tk_buddies[0].snap_to_pos(868.0, 552.0, cur.0, cur.1);
            tk_buddies[1].snap_to_pos(764.0, 552.0, cur.0, cur.1);
            tk_buddies[2].snap_to_pos(660.0, 552.0, cur.0, cur.1);
            tk_buddies[3].snap_to_pos(556.0, 552.0, cur.0, cur.1);
            let mut ball_pos = Some((842.0, 556.0));
            let mut saw_kick_before_tri = false;
            let mut moved_to_tri_after_kick = false;
            let mut t_tk = 100.0;
            for _ in 0..240 {
                t_tk += 16.0;
                for &s in &tk_active {
                    tk_buddies[s].on_pointer(cur.0, cur.1, t_tk);
                    let (bx, by) = tk_buddies[s].pos_screen();
                    let near = ball_pos.and_then(|(tx, ty)| {
                        if (tx - bx).hypot(ty - by) <= 63.0 {
                            Some((0usize, tx, ty))
                        } else {
                            None
                        }
                    });
                    tk_buddies[s].set_nearby_toy(near);
                }
                let frs = tk_fm.step_all(0.016, t_tk, &tk_active, &mcfg, &mut tk_buddies, &[mon], cur);
                let lfr = frs[0].unwrap();
                if lfr.state == "toyKick" && !tk_fm.in_triangle {
                    saw_kick_before_tri = true;
                }
                for ev in tk_buddies[0].events.drain(..) {
                    if matches!(ev, BuddyEvent::ToyKick { .. }) {
                        // Ball was kicked away out of trigger range!
                        ball_pos = None;
                    }
                }
                if ball_pos.is_none() && tk_fm.in_triangle && (lfr.x - 929.6).hypot(lfr.y - 528.9) < 12.0 {
                    moved_to_tri_after_kick = true;
                }
            }
            if !saw_kick_before_tri || !moved_to_tri_after_kick {
                return Err(format!(
                    "Multi-char pre-Idle ToyKick ordering failed (kick_first={saw_kick_before_tri}, tri_after={moved_to_tri_after_kick})"
                ));
            }
        }
        // Verify Bug #2 fix: wheel scrolling during SpinFall does NOT trigger a delayed ghost Roll!
        {
            let mut sp = BuddyController::new(1920.0, 1080.0, 1.0);
            sp.snap_to_pos(900.0, 540.0, 960.0, 540.0);
            sp.trigger_sync_shake(ClipId::SpinFall, 120.0, (960.0, 540.0));
            let _ = sp.step(0.016, 100.0);
            sp.on_wheel(0.0, 240.0, 200.0);
            let mut t_sp = 200.0;
            for _ in 0..320 {
                t_sp += 16.0;
                let fr = sp.step(0.016, t_sp);
                if fr.state == "roll" {
                    return Err("Wheel during SpinFall caused delayed ghost Roll!".into());
                }
            }
        }
        // Verify sharp 180° U-turn damping: followers must decelerate & curve smoothly instead of
        // reversing velocity instantaneously on the first frame, then cleanly catch up in reverse!
        {
            let mut u_buddies: [BuddyController; CHAR_SLOTS] =
                std::array::from_fn(|_| BuddyController::new(1920.0, 1080.0, 1.0));
            let mut u_fm = FormationManager::new();
            let u_active = [0usize, 1, 2, 3];
            u_buddies[0].snap_to_pos(460.0, 540.0, 500.0, 540.0);
            u_buddies[1].snap_to_pos(356.0, 540.0, 500.0, 540.0);
            u_buddies[2].snap_to_pos(252.0, 540.0, 500.0, 540.0);
            u_buddies[3].snap_to_pos(148.0, 540.0, 500.0, 540.0);
            let mut cx = 500.0;
            let mut t_u = 100.0;
            // Fast sweep RIGHT (+12 px/frame = 750 px/s)
            for _ in 0..45 {
                t_u += 16.0;
                cx += 12.0;
                for &s in &u_active {
                    u_buddies[s].on_pointer(cx, 540.0, t_u);
                }
                let _ = u_fm.step_all(0.016, t_u, &u_active, &mcfg, &mut u_buddies, &[mon], (cx, 540.0));
            }
            let pre_x1 = u_buddies[1].pos_screen().0;
            // Instant 180° U-turn LEFT (-12 px/frame)
            let mut max_frame_reversal = 0.0_f64;
            let mut prev_dx = 12.0_f64;
            for step_i in 0..55 {
                t_u += 16.0;
                cx -= 12.0;
                for &s in &u_active {
                    u_buddies[s].on_pointer(cx, 540.0, t_u);
                }
                let _ = u_fm.step_all(0.016, t_u, &u_active, &mcfg, &mut u_buddies, &[mon], (cx, 540.0));
                let cur_x1 = u_buddies[1].pos_screen().0;
                let dx1 = if step_i == 0 { cur_x1 - pre_x1 } else { cur_x1 - prev_dx };
                if step_i == 0 {
                    // Must still carry soft forward momentum on the first U-turn tick (not instantly jump backwards!)
                    if dx1 < -2.0 {
                        return Err(format!("U-turn damping snapped backwards on tick 0 (dx1={dx1:.2})"));
                    }
                }
                if step_i > 0 {
                    let prev_step = prev_dx;
                    let _ = prev_step;
                }
                max_frame_reversal = max_frame_reversal.min(dx1);
                prev_dx = cur_x1;
            }
            let post_p0 = u_buddies[0].pos_screen();
            let post_p1 = u_buddies[1].pos_screen();
            let post_d01 = (post_p0.0 - post_p1.0).hypot(post_p0.1 - post_p1.1);
            if post_d01 > 220.0 || post_p1.0 >= pre_x1 {
                return Err(format!(
                    "U-turn follower failed to smoothly reverse and re-trail (d01={post_d01:.1}, pre={pre_x1:.1}, post={:.1})",
                    post_p1.0
                ));
            }
        }

        // Verify BellStyle, WingStyle, Chubby slot, and Doknyang Teeth/Sprout sanitization persistence
        {
            let test_ini = "\
config_version=2\n\
char0_enabled=1\nchar0_accessory=teeth\nchar0_bell=necktie\nchar0_wings=black\n\
char1_enabled=1\nchar1_accessory=teeth\nchar1_bell=necktie\nchar1_wings=white\n\
char2_enabled=1\nchar2_accessory=sprout\nchar2_bell=gold\nchar2_wings=none\n\
char3_enabled=1\nchar3_accessory=teeth\nchar3_bell=necktie\nchar3_wings=white\nchar3_scale=1.20\n";
            let parsed = AppConfig::parse_from_str(test_ini);
            if parsed.slots[0].accessory != Accessory::Teeth
                || parsed.slots[0].bell_style != BellStyle::Necktie
                || parsed.slots[0].wings != WingStyle::Black
            {
                return Err(format!("Expected Doknyang Teeth/Necktie/Black, got {:?}", parsed.slots[0]));
            }
            if parsed.slots[1].accessory != Accessory::None
                || parsed.slots[1].bell_style != BellStyle::None
                || parsed.slots[1].wings != WingStyle::White
            {
                return Err(format!("Expected GaetteokBlueBell Teeth/Necktie sanitized, got {:?}", parsed.slots[1]));
            }
            if parsed.slots[2].accessory != Accessory::LeafSprout
                || parsed.slots[2].bell_style != BellStyle::Gold
                || parsed.slots[2].wings != WingStyle::None
            {
                return Err(format!("Expected Gaetteok Sprout/Gold/None, got {:?}", parsed.slots[2]));
            }
            if parsed.slots[3].accessory != Accessory::None
                || parsed.slots[3].bell_style != BellStyle::None
                || parsed.slots[3].wings != WingStyle::White
                || (parsed.slots[3].scale - 1.20).abs() > 1e-6
            {
                return Err(format!("Expected GaetteokChubby Teeth/Necktie sanitized + scale 1.20, got {:?}", parsed.slots[3]));
            }
            let sprouted_dok = AppConfig::parse_from_str("config_version=2\nchar0_enabled=1\nchar0_accessory=sprout\n");
            if sprouted_dok.slots[0].accessory != Accessory::None {
                return Err(format!("Expected Doknyang Sprout sanitized to None, got {:?}", sprouted_dok.slots[0].accessory));
            }
        }
    }

    // 5. Verify redesigned 4-tab Settings Popup & optional 2x2 visual audit PNG
    settings_window::verify_and_render_all_tabs(info_preview_out)?;

    // 6. Render comprehensive 6x6 showcase preview PNG for visual inspection!
    if let Some(path) = preview_out {
        let cols = 6u32;
        let rows = 6u32;
        let cell_w = 240u32;
        let cell_h = 240u32;
        let mut sheet = Canvas2d::new(cols * cell_w, rows * cell_h);

        for r in 0..rows {
            for c in 0..cols {
                let x = (c * cell_w) as f64;
                let y = (r * cell_h) as f64;
                let bg = if (r + c) % 2 == 0 { 0x262C3B } else { 0x30374A };
                sheet.begin_path();
                sheet.move_to(x, y);
                sheet.line_to(x + cell_w as f64, y);
                sheet.line_to(x + cell_w as f64, y + cell_h as f64);
                sheet.line_to(x, y + cell_h as f64);
                sheet.close_path();
                sheet.set_fill_style(Rgba::from_hex(bg));
                sheet.fill();
            }
        }

        let draw_cell = |sheet: &mut Canvas2d,
                         rig: &mut BipedRig,
                         col: u32,
                         row: u32,
                         ch: CharacterId,
                         wings: bool,
                         acc: Accessory,
                         pose: &pose::Pose,
                         scale: f64,
                         dy: f64| {
            let cx = (col * cell_w) as f64 + cell_w as f64 * 0.5;
            let cy = (row * cell_h) as f64 + cell_h as f64 * 0.66 + dy;
            rig.draw(
                sheet,
                pose,
                DrawOpts {
                    x: cx,
                    y: cy,
                    scale,
                    character: ch,
                    wings: if wings { WingStyle::White } else { WingStyle::None },
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: acc,
                    hat_sway: [0.0; 3],
                    outline_style: OutlineStyle::White,
                    bell_style: ch.profile().collar_bell,
                },
            );
        };

        // Row 0: Gaetteok Light-Gray Collar (Front, -29deg, Side) + Gaetteok Blue Collar & Silver Bell (Front, -29deg, Side)
        let row0_specs: [(CharacterId, f64, bool); 6] = [
            (CharacterId::Gaetteok, 0.0, false),
            (CharacterId::Gaetteok, -0.50, false),
            (CharacterId::Gaetteok, -PI * 0.5, false),
            (CharacterId::GaetteokBlueBell, 0.0, false),
            (CharacterId::GaetteokBlueBell, -0.50, false),
            (CharacterId::GaetteokBlueBell, -PI * 0.5, false),
        ];
        for (c, &(ch, yaw, w)) in row0_specs.iter().enumerate() {
            let mut p = pose::rest();
            p.root.yaw = yaw;
            draw_cell(&mut sheet, &mut rig, c as u32, 0, ch, w, Accessory::None, &p, 1.48, 16.0);
        }

        // Row 1: Doknyang Turnaround + 3D shading + collar & gold bell occlusion check
        let angles = [0.0, -0.50, -PI * 0.5, PI, 0.0, -PI * 0.5];
        for c in 0..6u32 {
            let mut p = pose::rest();
            p.root.yaw = angles[c as usize];
            draw_cell(&mut sheet, &mut rig, c, 1, CharacterId::Doknyang, c >= 4, Accessory::None, &p, 1.48, 16.0);
        }

        // Row 2: Run (translucent dust + :D), Fly (:D), Roll (>_<), PunchBoth (>_< + :D), DragPush (longer back legs + >_<), ToyPush (:D)
        let row2: [(CharacterId, bool, ClipId, f64, f64); 6] = [
            (CharacterId::Gaetteok, false, ClipId::Run, 0.25, -PI * 0.42),
            (CharacterId::Doknyang, true, ClipId::Fly, 0.25, -PI * 0.40),
            (CharacterId::Gaetteok, false, ClipId::Roll, 0.35, -PI * 0.45),
            (CharacterId::Gaetteok, false, ClipId::PunchBoth, 0.34, 0.22),
            (CharacterId::Gaetteok, false, ClipId::DragPush, 0.25, -PI * 0.45),
            (CharacterId::Doknyang, true, ClipId::ToyPush, 0.25, 0.24),
        ];
        for (c, &(ch, w, clip, u, yaw)) in row2.iter().enumerate() {
            let p = ctrl.clips.pose(clip, u, yaw);
            draw_cell(&mut sheet, &mut rig, c as u32, 2, ch, w, Accessory::None, &p, 1.32, 14.0);
        }

        // Row 3: Shake Gently (3 with :D, BellyFlutter horizontal facing user!) & Shake Hardly SpinFall
        let row3: [(CharacterId, bool, ClipId, f64, f64); 6] = [
            (CharacterId::Gaetteok, false, ClipId::GentleSpin, 0.25, 0.28),
            (CharacterId::Doknyang, true, ClipId::ButtWiggle, 0.18, 2.35),
            (CharacterId::Gaetteok, false, ClipId::BellyFlutter, 0.44, 0.0),
            (CharacterId::Doknyang, true, ClipId::BellyFlutter, 0.44, 0.0),
            (CharacterId::Gaetteok, false, ClipId::SpinFall, 0.52, -0.45),
            (CharacterId::Gaetteok, false, ClipId::SpinFall, 0.84, 0.20),
        ];
        for (c, &(ch, w, clip, u, yaw)) in row3.iter().enumerate() {
            let p = ctrl.clips.pose(clip, u, yaw);
            draw_cell(&mut sheet, &mut rig, c as u32, 3, ch, w, Accessory::None, &p, 1.30, 12.0);
        }

        // Row 4: 4 Idle poses (SitTilt, HugKnees, SideScratch, ProneKick :D) + Stretch (>_< + yawn) + Scratch (>_<)
        let row4: [(CharacterId, bool, ClipId, f64, f64); 6] = [
            (CharacterId::Gaetteok, false, ClipId::IdleSitTilt, 0.15, 0.42),
            (CharacterId::Doknyang, true, ClipId::IdleHugKnees, 0.24, 0.48),
            (CharacterId::Gaetteok, false, ClipId::LieSide, 0.30, -0.44),
            (CharacterId::Doknyang, false, ClipId::IdleProneKick, 0.25, 0.42),
            (CharacterId::Gaetteok, false, ClipId::IdleStretch, 0.42, 0.32),
            (CharacterId::Doknyang, true, ClipId::IdleScratch, 0.32, 0.32),
        ];
        for (c, &(ch, w, clip, u, yaw)) in row4.iter().enumerate() {
            let p = ctrl.clips.pose(clip, u, yaw);
            draw_cell(&mut sheet, &mut rig, c as u32, 4, ch, w, Accessory::None, &p, 1.30, 14.0);
        }

        // Row 5: Side-lying Sleep+ZZZ (Gaetteok + Doknyang) + Bent-Cone Santa Hat stress test (ToyPush, Run facing away, Side/Back Doknyang)
        let row5: [(CharacterId, bool, Accessory, ClipId, f64, f64); 6] = [
            (CharacterId::Gaetteok, false, Accessory::None, ClipId::Sleep, 0.35, -0.46),
            (CharacterId::Doknyang, true, Accessory::SantaHat, ClipId::Sleep, 0.50, -0.46),
            (CharacterId::Gaetteok, false, Accessory::SantaHat, ClipId::ToyPush, 0.25, -0.35),
            (CharacterId::Gaetteok, false, Accessory::SantaHat, ClipId::Run, 0.25, PI * 0.92),
            (CharacterId::Doknyang, true, Accessory::SantaHat, ClipId::Idle, 0.20, -PI * 0.48),
            (CharacterId::Doknyang, true, Accessory::SantaHat, ClipId::Idle, 0.20, PI * 0.92),
        ];
        for (c, &(ch, w, acc, clip, u, yaw)) in row5.iter().enumerate() {
            let p = ctrl.clips.pose(clip, u, yaw);
            draw_cell(&mut sheet, &mut rig, c as u32, 5, ch, w, acc, &p, 1.32, 14.0);
        }

        // Draw 3D Soccer Ball showcase in top corners of Row 5 Col 0 (2 rotations!) for visual verification
        let mut soccer_demo = YarnBall::new_with_kind(ToyKind::SoccerBall);
        soccer_demo.set_bounds(0.0, 1920.0, 0.0, 1080.0, 1.50, true);
        soccer_demo.set_sticker_color(Some(Rgba::from_hex(0xF6F6F3)));
        soccer_demo.summon_to(56.0, 56.0);
        soccer_demo.y = 0.0;
        soccer_demo.draw(&mut sheet, 0.0, -(cell_h as f64 * 5.0));
        soccer_demo.push(280.0, 180.0, 0.0);
        let mut dummy_layout = MonitorLayout::default();
        let _ = soccer_demo.step_with_layout(0.18, false, &mut dummy_layout);
        soccer_demo.summon_to(184.0, 56.0);
        soccer_demo.y = 0.0;
        soccer_demo.draw(&mut sheet, 0.0, -(cell_h as f64 * 5.0));

        sheet
            .pixmap
            .save_png(path)
            .map_err(|e| format!("Failed to save showcase PNG: {e}"))?;
    }

    Ok(())
}

/// Renders a 2×3 multi-character formation & boundary audit sheet:
/// Panel 0: Moving single-file train (독냥이 wings+eyeball -> 개떡이 파란줄 santa -> 개떡이 회색줄 sprout)
/// Panel 1: Stopped equilateral triangle in center with dashed side-length verification lines
/// Panels 2..5: All 4 screen corners (Top-Left, Top-Right, Bottom-Left, Bottom-Right) proving
/// ZERO screen-edge clipping and EXACT spacing preservation!
#[cfg(feature = "dev-audit")]
fn run_multi_audit_sheet(out_path: &str) -> Result<(), String> {
    let pw = 480u32;
    let ph = 320u32;
    let cols = 3u32;
    let rows = 2u32;
    let mut sheet = Canvas2d::new(pw * cols, ph * rows);
    let mut rig = BipedRig::new();
    let pack = CustomAnimPack::embedded_default();

    let mon = MonitorRect {
        left: 0.0,
        top: 0.0,
        right: 480.0,
        bottom: 320.0,
    };
    let mut mcfg = AppConfig::default();
    mcfg.slots[0] = CharacterSlotConfig {
        enabled: true,
        accessory: Accessory::Eyeball,
        bell_style: BellStyle::Gold,
        wings: WingStyle::White,
        outline_style: OutlineStyle::White,
        scale: 1.00,
    };
    mcfg.slots[1] = CharacterSlotConfig {
        enabled: true,
        accessory: Accessory::SantaHat,
        bell_style: BellStyle::Silver,
        wings: WingStyle::None,
        outline_style: OutlineStyle::White,
        scale: 1.00,
    };
    mcfg.slots[2] = CharacterSlotConfig {
        enabled: true,
        accessory: Accessory::LeafSprout,
        bell_style: BellStyle::None,
        wings: WingStyle::None,
        outline_style: OutlineStyle::White,
        scale: 1.00,
    };
    mcfg.slots[3] = CharacterSlotConfig {
        enabled: true,
        accessory: Accessory::None,
        bell_style: BellStyle::None,
        wings: WingStyle::None,
        outline_style: OutlineStyle::White,
        scale: 1.00,
    };
    let active = [0usize, 1, 2, 3];

    let scenarios: [(&str, bool, (f64, f64)); 6] = [
        ("moving", true, (380.0, 170.0)),
        ("center_tri", false, (240.0, 165.0)),
        ("corner_tl", false, (4.0, 4.0)),
        ("corner_tr", false, (476.0, 4.0)),
        ("corner_bl", false, (4.0, 316.0)),
        ("corner_br", false, (476.0, 316.0)),
    ];

    for (idx, &(_, is_moving, cursor)) in scenarios.iter().enumerate() {
        let ox = (idx as u32 % cols * pw) as f64;
        let oy = (idx as u32 / cols * ph) as f64;
        let bg = if idx % 2 == 0 { 0x242A38 } else { 0x2C3344 };
        sheet.begin_path();
        sheet.move_to(ox, oy);
        sheet.line_to(ox + pw as f64, oy);
        sheet.line_to(ox + pw as f64, oy + ph as f64);
        sheet.line_to(ox, oy + ph as f64);
        sheet.close_path();
        sheet.set_fill_style(Rgba::from_hex(bg));
        sheet.fill();

        // Clip panel so half-body peeking cleanly shows exact monitor edge clipping!
        sheet.save();
        sheet.begin_path();
        sheet.move_to(ox, oy);
        sheet.line_to(ox + pw as f64, oy);
        sheet.line_to(ox + pw as f64, oy + ph as f64);
        sheet.line_to(ox, oy + ph as f64);
        sheet.close_path();
        sheet.clip();

        let mut buddies: [BuddyController; CHAR_SLOTS] = std::array::from_fn(|i| {
            let mut b = BuddyController::new(480.0, 320.0, 1.0);
            b.seed_rng(0x5000 + i as u64 * 997);
            b.set_wings(mcfg.slots[i].wings.is_enabled());
            b.apply_custom_pack(&pack);
            b
        });
        let mut fm = FormationManager::new();
        let mut frames = [None; CHAR_SLOTS];
        let mut cur_pt = cursor;

        if is_moving {
            for i in 0..CHAR_SLOTS {
                buddies[i].snap_to_pos(220.0 - i as f64 * 104.0, 180.0, 260.0, 180.0);
            }
            let mut t_ms = 100.0;
            for step in 0..24 {
                t_ms += 16.0;
                cur_pt = (260.0 + step as f64 * 7.5, 190.0 - (step as f64 * 0.14).sin() * 42.0);
                for b in &mut buddies {
                    b.on_pointer(cur_pt.0, cur_pt.1, t_ms);
                }
                frames = fm.step_all(0.016, t_ms, &active, &mcfg, &mut buddies, &[mon], cur_pt);
            }
        } else {
            let spots = compute_stopped_formation(cursor, &[mon], &[1.0; CHAR_SLOTS], -FRAC_PI_4);
            for i in 0..CHAR_SLOTS {
                buddies[i].snap_to_pos(spots[i].0, spots[i].1, cursor.0, cursor.1);
                buddies[i].set_multi_mode(true);
                buddies[i].set_monitors(&[mon]);
                buddies[i].set_formation_drive(Some(FormationDrive {
                    x_px: spots[i].0,
                    y_px: spots[i].1,
                    max_speed: 100.0,
                    accel: 300.0,
                    accel_tau: 0.0,
                    follow_tau: 0.0,
                    slow_radius: 44.0,
                    walk_only: true,
                }));
                frames[i] = Some(buddies[i].step(0.016, 100.0));
            }
        }

        // Draw formation edges & cursor crosshair
        let pts: Vec<(f64, f64)> = frames.iter().map(|f| {
            let fr = f.unwrap();
            (ox + fr.x, oy + fr.y)
        }).collect();
        sheet.set_stroke_style(Rgba::rgba(255, 224, 130, 0.55));
        sheet.set_line_width(1.6);
        sheet.begin_path();
        if is_moving {
            sheet.move_to(pts[0].0, pts[0].1);
            for p in &pts[1..] {
                sheet.line_to(p.0, p.1);
            }
        } else {
            sheet.move_to(pts[0].0, pts[0].1);
            sheet.line_to(pts[1].0, pts[1].1);
            sheet.line_to(pts[3].0, pts[3].1);
            sheet.line_to(pts[2].0, pts[2].1);
            sheet.close_path();
            sheet.move_to(pts[1].0, pts[1].1);
            sheet.line_to(pts[2].0, pts[2].1);
        }
        sheet.stroke();

        // Cursor marker (warm red dot)
        sheet.begin_path();
        sheet.arc(ox + cur_pt.0, oy + cur_pt.1, 4.5, 0.0, TAU);
        sheet.set_fill_style(Rgba::from_hex(0xFF5A5F));
        sheet.fill();

        // Sort characters back-to-front by ground Y so closer characters cleanly overlap farther ones!
        let mut draw_order = [0usize, 1, 2, 3];
        draw_order.sort_by(|&a, &b| {
            frames[a]
                .unwrap()
                .y
                .partial_cmp(&frames[b].unwrap().y)
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for slot in draw_order {
            let fr = frames[slot].unwrap();
            let scfg = mcfg.slots[slot];
            rig.draw(
                &mut sheet,
                &fr.pose,
                DrawOpts {
                    x: ox + fr.x,
                    y: oy + fr.y,
                    scale: fr.scale,
                    character: CharacterId::ALL[slot],
                    wings: scfg.wings,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: scfg.accessory,
                    hat_sway: fr.hat_sway,
                    outline_style: scfg.outline_style,
                    bell_style: scfg.bell_style,
                },
            );
        }
        sheet.restore();
        sheet.begin_path();
        sheet.move_to(ox, oy);
        sheet.line_to(ox + pw as f64, oy);
        sheet.line_to(ox + pw as f64, oy + ph as f64);
        sheet.line_to(ox, oy + ph as f64);
        sheet.close_path();
        sheet.set_stroke_style(Rgba::from_hex(0x49536A));
        sheet.set_line_width(1.5);
        sheet.stroke();
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Multi audit PNG: {e}"))
}

#[cfg(feature = "dev-audit")]
fn render_snow_angel_audit_sheet(out_path: &str) -> Result<(), String> {
    let clips = clips::BuddyClips::new();
    let mut rig = BipedRig::new();
    let cw = 260u32;
    let ch = 220u32;
    let cols = 5u32;
    let rows = 2u32;
    let mut sheet = Canvas2d::new(cw * cols, ch * rows);
    sheet.begin_path();
    sheet.move_to(0.0, 0.0);
    sheet.line_to((cw * cols) as f64, 0.0);
    sheet.line_to((cw * cols) as f64, (ch * rows) as f64);
    sheet.line_to(0.0, (ch * rows) as f64);
    sheet.close_path();
    sheet.set_fill_style(Rgba::from_hex(0x232A38));
    sheet.fill();

    let samples: [(ClipId, f64); 5] = [
        (ClipId::LieSide, 0.15),
        (ClipId::SnowAngel, 0.00 / 7.2),
        (ClipId::SnowAngel, 0.60 / 7.2),
        (ClipId::SnowAngel, 1.20 / 7.2),
        (ClipId::SnowAngel, 1.80 / 7.2),
    ];
    let row_cfgs: [(CharacterId, WingStyle, Accessory, OutlineStyle); 2] = [
        (CharacterId::GaetteokBlueBell, WingStyle::None, Accessory::SantaHat, OutlineStyle::White),
        (CharacterId::Doknyang, WingStyle::White, Accessory::Eyeball, OutlineStyle::White),
    ];

    for (r_idx, &(ch_id, wings, acc, ostyle)) in row_cfgs.iter().enumerate() {
        for (c_idx, &(clip, t)) in samples.iter().enumerate() {
            let ox = (c_idx as u32 * cw) as f64;
            let oy = (r_idx as u32 * ch) as f64;
            let pose = clips.pose(clip, t, -0.46);
            rig.draw(
                &mut sheet,
                &pose,
                DrawOpts {
                    x: ox + cw as f64 * 0.50,
                    y: oy + ch as f64 * 0.64,
                    scale: 1.55,
                    character: ch_id,
                    wings,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: false,
                    view: None,
                    accessory: acc,
                    hat_sway: [0.0; 3],
                    outline_style: ostyle,
                    bell_style: ch_id.profile().collar_bell,
                },
            );
            sheet.begin_path();
            sheet.move_to(ox, oy);
            sheet.line_to(ox + cw as f64, oy);
            sheet.line_to(ox + cw as f64, oy + ch as f64);
            sheet.line_to(ox, oy + ch as f64);
            sheet.close_path();
            sheet.set_stroke_style(Rgba::from_hex(0x455066));
            sheet.set_line_width(1.2);
            sheet.stroke();
        }
    }
    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save SnowAngel audit PNG: {e}"))
}

#[cfg(feature = "dev-audit")]
fn render_bell_necktie_audit_sheet(out_path: &str) -> Result<(), String> {
    let mut rig = BipedRig::new();
    let mut clips = clips::BuddyClips::new();
    clips.apply_custom_pack(&CustomAnimPack::embedded_default());

    let cols = 4u32;
    let rows = 3u32;
    let cw = 260u32;
    let ch = 260u32;
    let mut sheet = Canvas2d::new(cols * cw, rows * ch);
    sheet.begin_path();
    sheet.move_to(0.0, 0.0);
    sheet.line_to((cols * cw) as f64, 0.0);
    sheet.line_to((cols * cw) as f64, (rows * ch) as f64);
    sheet.line_to(0.0, (rows * ch) as f64);
    sheet.close_path();
    sheet.set_fill_style(Rgba::from_hex(0x283040));
    sheet.fill();

    // Row 0: GaetteokChubby (`개떡이 (뚱뚱)`) 360° turnaround (Front, 3/4, Side, Back)
    let r0_yaws = [0.0, -0.52, -1.55, std::f64::consts::PI];
    for (c_idx, &yaw) in r0_yaws.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        let ox = (c_idx as u32 * cw) as f64;
        rig.draw(
            &mut sheet,
            &p,
            DrawOpts {
                x: ox + cw as f64 * 0.50,
                y: ch as f64 * 0.78,
                scale: 2.00,
                character: CharacterId::GaetteokChubby,
                wings: WingStyle::None,
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::None,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
                bell_style: BellStyle::None,
            },
        );
    }

    // Row 1: GaetteokChubby dynamic animations & expressions (Walk 3/4, Happy ProneKick, Dizzy SpinFall, Fly + Black Wings)
    let r1_specs: [(ClipId, f64, f64, WingStyle, Accessory, BellStyle); 4] = [
        (ClipId::Walk, 0.25, -0.46, WingStyle::None, Accessory::None, BellStyle::None),
        (ClipId::IdleProneKick, 0.25, 0.35, WingStyle::None, Accessory::None, BellStyle::None),
        (ClipId::SpinFall, 0.52, -0.25, WingStyle::None, Accessory::None, BellStyle::None),
        (ClipId::Fly, 0.25, -0.46, WingStyle::Black, Accessory::None, BellStyle::None),
    ];
    for (c_idx, &(cid, u, yaw, ws, acc, bell)) in r1_specs.iter().enumerate() {
        let p = clips.pose(cid, u, yaw);
        let ox = (c_idx as u32 * cw) as f64;
        let oy = ch as f64;
        rig.draw(
            &mut sheet,
            &p,
            DrawOpts {
                x: ox + cw as f64 * 0.50,
                y: oy + ch as f64 * 0.76,
                scale: 1.82,
                character: CharacterId::GaetteokChubby,
                wings: ws,
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: acc,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
                bell_style: bell,
            },
        );
    }

    // Row 2: Side-by-side comparison (`개떡이 (회색줄)` vs `개떡이 (뚱뚱)`) + accessories + real 1.00x desktop scale
    let r2_specs: [(CharacterId, f64, Accessory, WingStyle, BellStyle, f64); 4] = [
        (CharacterId::Gaetteok, 0.0, Accessory::None, WingStyle::None, BellStyle::None, 2.00),
        (CharacterId::GaetteokChubby, 0.0, Accessory::SantaHat, WingStyle::None, BellStyle::Silver, 1.95),
        (CharacterId::GaetteokChubby, -0.42, Accessory::LeafSprout, WingStyle::White, BellStyle::Gold, 1.88),
        (CharacterId::GaetteokChubby, -0.32, Accessory::None, WingStyle::None, BellStyle::None, 1.00),
    ];
    for (c_idx, &(ch_id, yaw, acc, ws, bell, sc_v)) in r2_specs.iter().enumerate() {
        let mut p = pose::rest();
        p.root.yaw = yaw;
        let ox = (c_idx as u32 * cw) as f64;
        let oy = (2 * ch) as f64;
        rig.draw(
            &mut sheet,
            &p,
            DrawOpts {
                x: ox + cw as f64 * 0.50,
                y: oy + ch as f64 * 0.78,
                scale: sc_v,
                character: ch_id,
                wings: ws,
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: acc,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
                bell_style: bell,
            },
        );
    }

    // Showcase new `#DCCA93` 3D Star Candy (`별사탕`) in the bottom-right cell at 2 angles (close-up + real scale)
    {
        let ox = (3 * cw) as f64;
        let oy = (2 * ch) as f64;
        let se_v = rig::se();
        let mut sc1 = YarnBall::new_with_kind(ToyKind::StarCandy);
        sc1.r = 34.0;
        sc1.x = ox + 78.0;
        sc1.y = 0.0;
        sc1.z = (oy + 92.0) / se_v;
        sc1.set_sticker_color(Some(Rgba::from_hex(0xFFFFFF)));
        sc1.set_rot_y(0.45);
        sc1.draw(&mut sheet, 0.0, 0.0);

        let mut sc2 = YarnBall::new_with_kind(ToyKind::StarCandy);
        sc2.r = 21.0;
        sc2.x = ox + 190.0;
        sc2.y = 0.0;
        sc2.z = (oy + 88.0) / se_v;
        sc2.set_sticker_color(Some(Rgba::from_hex(0xFFFFFF)));
        sc2.set_rot_y(1.35);
        sc2.draw(&mut sheet, 0.0, 0.0);
    }

    for r in 0..rows {
        for c in 0..cols {
            let ox = (c * cw) as f64;
            let oy = (r * ch) as f64;
            sheet.begin_path();
            sheet.move_to(ox, oy);
            sheet.line_to(ox + cw as f64, oy);
            sheet.line_to(ox + cw as f64, oy + ch as f64);
            sheet.line_to(ox, oy + ch as f64);
            sheet.close_path();
            sheet.set_stroke_style(Rgba::from_hex(0x455066));
            sheet.set_line_width(1.2);
            sheet.stroke();
        }
    }
    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Bell/Necktie audit PNG: {e}"))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    #[cfg(feature = "dev-audit")]
    if let Some(idx) = args.iter().position(|a| a == "--bell-audit") {
        let out_path = args
            .get(idx + 1)
            .map(|s| s.as_str())
            .unwrap_or("bell_audit.png");
        match render_bell_necktie_audit_sheet(out_path) {
            Ok(()) => {
                eprintln!("BELL_AUDIT_OK {out_path}");
                return;
            }
            Err(e) => {
                eprintln!("BELL_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
    }

    #[cfg(feature = "dev-audit")]
    if let Some(idx) = args.iter().position(|a| a == "--snow-angel-audit") {
        let out_path = args
            .get(idx + 1)
            .map(|s| s.as_str())
            .unwrap_or("snow_angel_audit.png");
        match render_snow_angel_audit_sheet(out_path) {
            Ok(()) => {
                eprintln!("SNOW_ANGEL_AUDIT_OK {out_path}");
                return;
            }
            Err(e) => {
                eprintln!("SNOW_ANGEL_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
    }

    #[cfg(feature = "dev-audit")]
    if let Some(idx) = args.iter().position(|a| a == "--export-ico") {
        let out_path = args
            .get(idx + 1)
            .map(|s| s.as_str())
            .unwrap_or("assets/cake_cursor.ico");
        let ch = if args.iter().any(|a| a == "--doknyang") {
            CharacterId::Doknyang
        } else {
            CharacterId::Gaetteok
        };
        match rig::build_character_ico(ch) {
            Ok(bytes) => {
                if let Some(parent) = PathBuf::from(out_path).parent() {
                    let _ = fs::create_dir_all(parent);
                }
                if let Err(e) = fs::write(out_path, bytes) {
                    eprintln!("export-ico write failed: {e}");
                    std::process::exit(1);
                }
                eprintln!("EXPORT_ICO_OK {out_path}");
                return;
            }
            Err(e) => {
                eprintln!("export-ico failed: {e}");
                std::process::exit(1);
            }
        }
    }

    if args.iter().any(|a| a == "--quit") {
        let cls = wide_null("CakeCursorMsgWnd");
        // SAFETY: Finds running CakeCursor message window and posts clean WM_CLOSE.
        unsafe {
            let hwnd = FindWindowW(cls.as_ptr(), null());
            if !hwnd.is_null() {
                let _ = PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
        return;
    }

    #[cfg(feature = "dev-audit")]
    if args.iter().any(|a| a == "--smoke-test") {
        let preview = args
            .iter()
            .position(|a| a == "--preview")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        let info_preview = args
            .iter()
            .position(|a| a == "--info-preview")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        let doknyang_audit = args
            .iter()
            .position(|a| a == "--audit-doknyang")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(ap) = doknyang_audit {
            if let Err(e) = run_doknyang_audit_sheet(ap) {
                eprintln!("DOKNYANG_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        let idle_audit = args
            .iter()
            .position(|a| a == "--audit-idle")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(ip) = idle_audit {
            if let Err(e) = run_idle_audit_sheet(ip) {
                eprintln!("IDLE_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        let toydrag_audit = args
            .iter()
            .position(|a| a == "--audit-toydrag")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(tp) = toydrag_audit {
            if let Err(e) = run_toydrag_audit_sheet(tp) {
                eprintln!("TOYDRAG_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        let hat_audit = args
            .iter()
            .position(|a| a == "--audit-hat")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(hp) = hat_audit {
            if let Err(e) = run_hat_audit_sheet(hp) {
                eprintln!("HAT_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        let acc_audit = args
            .iter()
            .position(|a| a == "--audit-acc")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(ap) = acc_audit {
            if let Err(e) = run_acc_audit_sheet(ap) {
                eprintln!("ACC_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        let wings_audit = args
            .iter()
            .position(|a| a == "--audit-wings")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(wp) = wings_audit {
            if let Err(e) = run_wings_audit_sheet(wp) {
                eprintln!("WINGS_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        let cursor_audit = args
            .iter()
            .position(|a| a == "--audit-cursor")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(cp) = cursor_audit {
            if let Err(e) = run_cursor_audit_sheet(cp) {
                eprintln!("CURSOR_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        let multi_audit = args
            .iter()
            .position(|a| a == "--audit-multi")
            .and_then(|i| args.get(i + 1))
            .map(|s| s.as_str());
        if let Some(mp) = multi_audit {
            if let Err(e) = run_multi_audit_sheet(mp) {
                eprintln!("MULTI_AUDIT_FAILED: {e}");
                std::process::exit(1);
            }
        }
        match run_smoke_test(preview, info_preview) {
            Ok(()) => {
                eprintln!("SMOKE_TEST_OK");
                return;
            }
            Err(e) => {
                eprintln!("SMOKE_TEST_FAILED: {e}");
                std::process::exit(1);
            }
        }
    }

    // SAFETY: Enable Per-Monitor DPI Awareness v2 before creating any windows.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    // Single-instance mutex (distinct from CatCursor!)
    let mutex_name = wide_null("Local\\CakeCursorNativeTrayMutex_v1");
    // SAFETY: Creates named per-session mutex to prevent duplicate instances.
    let mutex_handle = unsafe { CreateMutexW(null(), 1, mutex_name.as_ptr()) };
    let last_err = unsafe { GetLastError() };
    if mutex_handle.is_null() || last_err == ERROR_ALREADY_EXISTS || last_err == ERROR_ACCESS_DENIED
    {
        let cls = wide_null("CakeCursorMsgWnd");
        // SAFETY: Signals already-running CakeCursor instance to open Settings & chirp.
        unsafe {
            let hwnd = FindWindowW(cls.as_ptr(), null());
            if !hwnd.is_null() {
                let _ = PostMessageW(hwnd, WM_APP_SECOND_INSTANCE, 0, 0);
            }
            if !mutex_handle.is_null() {
                let _ = CloseHandle(mutex_handle);
            }
        }
        return;
    }

    let cfg = AppConfig::load_and_sync();
    let msg_cls = wide_null("CakeCursorMsgWnd");
    let overlay_cls = wide_null("CakeCursorOverlayWnd");
    let toy_cls = wide_null("CakeCursorToyWnd");

    // SAFETY: Registers window classes and creates message + layered overlay + interactive toy windows on UI thread.
    let (msg_hwnd, buddy_hwnds, toy_hwnds, hole_hwnds) = unsafe {
        let hinst = GetModuleHandleW(null());
        let wc_msg = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: msg_cls.as_ptr(),
        };
        RegisterClassW(&wc_msg);

        let wc_ov = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(DefWindowProcW),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: overlay_cls.as_ptr(),
        };
        RegisterClassW(&wc_ov);

        let wc_toy = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(toy_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: null_mut(),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            hbrBackground: null_mut(),
            lpszMenuName: null(),
            lpszClassName: toy_cls.as_ptr(),
        };
        RegisterClassW(&wc_toy);

        let msg_hwnd = CreateWindowExW(
            0,
            msg_cls.as_ptr(),
            wide_null("CakeCursor").as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            hinst,
            null(),
        );
        let buddy_hwnds: [HWND; CHAR_SLOTS] =
            std::array::from_fn(|_| create_overlay_window(overlay_cls.as_ptr(), hinst));
        let toy_hwnds: [HWND; TOY_SLOTS] =
            std::array::from_fn(|_| create_toy_window(toy_cls.as_ptr(), hinst));
        let hole_hwnds: [HWND; HOLE_SLOTS] =
            std::array::from_fn(|_| create_overlay_window(overlay_cls.as_ptr(), hinst));
        (msg_hwnd, buddy_hwnds, toy_hwnds, hole_hwnds)
    };

    if msg_hwnd.is_null() || buddy_hwnds.iter().any(|h| h.is_null()) {
        // SAFETY: Releases mutex before aborting on window creation failure.
        unsafe {
            let _ = CloseHandle(mutex_handle);
        }
        return;
    }

    register_raw_input(msg_hwnd);

    let sound = SoundEngine::new(cfg.sound_enabled, cfg.sound_volume);
    let vol_watcher = SystemVolumeWatcher::new();
    let anim_watcher = AnimStoreWatcher::new();
    let pack = CustomAnimPack::load_default_location();

    let time_salt = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let buddies: [BuddyController; CHAR_SLOTS] = std::array::from_fn(|i| {
        let scfg = cfg.slots[i];
        let mut b = BuddyController::new(1920.0, 1080.0, scfg.scale);
        b.seed_rng(time_salt ^ (0xCA0E_1001_u64.wrapping_add((i as u64).wrapping_mul(0x517C_C1B7))));
        b.set_wings(scfg.wings.is_enabled());
        b.apply_custom_pack(&pack);
        b
    });

    let now = Instant::now();
    let mut init_pt = POINT { x: 0, y: 0 };
    // SAFETY: Reads initial cursor coordinates for typing-vs-mouse baseline.
    unsafe {
        let _ = GetCursorPos(&mut init_pt);
    }
    let init_tick = get_tick_count();
    let init_lii = query_last_input_time();
    let mut app = AppState {
        msg_hwnd,
        buddy_surfaces: buddy_hwnds.map(LayeredSurface::new_lazy),
        toy_surfaces: toy_hwnds.map(LayeredSurface::new_lazy),
        hole_surfaces: hole_hwnds.map(LayeredSurface::new_lazy),
        tray_icon: null_mut(),
        tray_guid: compute_exe_tray_guid(),
        tray_uses_guid: false,
        tray_added: false,
        hotkey_registered: false,
        cfg,
        paused: false,
        in_tray_menu: false,
        virt_x: 0,
        virt_y: 0,
        virt_w: 1920,
        virt_h: 1080,
        monitor_layout: MonitorLayout::default(),
        rig: BipedRig::new(),
        buddies,
        formation: FormationManager::new(),
        toys: Vec::new(),
        sound,
        vol_watcher,
        anim_watcher,
        start_instant: now,
        last_tick: now,
        last_aux_poll: now,
        last_theme_poll: now,
        last_theme_hex: character::refresh_window_theme_bg_hex(),
        last_topmost_refresh: now,
        last_input_dw_time: init_lii,
        last_mouse_tick: init_tick,
        last_mouse_pt: (init_pt.x, init_pt.y),
        last_typing_at: None,
        typing_alpha: 1.0,
        hover_alpha: [1.0; CHAR_SLOTS],
        drag: None,
        mid_drag: None,
        last_toy_click_ms: -1000.0,
        last_z_order: Vec::new(),
        staggered_meows: Vec::new(),
        buddy_render_accum: [0.0; CHAR_SLOTS],
        buddy_vis_hash: [0; CHAR_SLOTS],
        buddy_cfg_hash: [0; CHAR_SLOTS],
        toy_vis_hash: [0; TOY_SLOTS],
    };

    app.refresh_virtual_bounds(true);
    let cx0 = (init_pt.x - app.virt_x) as f64;
    let cy0 = (init_pt.y - app.virt_y) as f64;
    let active = app.cfg.active_slots();
    let scales: Vec<f64> = active.iter().map(|&i| app.cfg.slots[i].scale).collect();
    let spots = compute_stopped_formation((cx0, cy0), &app.monitor_layout.monitors, &scales, -FRAC_PI_4);
    for (rank, &slot) in active.iter().enumerate() {
        let (sx, sy) = spots.get(rank).copied().unwrap_or((cx0, cy0));
        app.buddies[slot].snap_to_pos(sx, sy, cx0, cy0);
    }
    app.sync_toys_from_config();
    app.init_tray_icon();
    app.register_pause_hotkey();

    APP.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });

    // Open the redesigned Settings Popup automatically on program launch!
    // SAFETY: Posts message to our own `msg_hwnd` queued right before entering message loop.
    unsafe {
        let _ = PostMessageW(msg_hwnd, WM_APP_OPEN_SETTINGS, 0, 0);
        let _ = SetTimer(msg_hwnd, TIMER_FRAME_ID, FRAME_INTERVAL_MS, None);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
        let _ = CloseHandle(mutex_handle);
    }
}
