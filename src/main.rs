#![cfg_attr(not(test), windows_subsystem = "windows")]

mod audio;
mod cursor_guard;
mod info_window;

use cake_cursor::{anim_store, canvas, character, clips, controller, pose, rig, yarn};

use std::cell::RefCell;
use std::f64::consts::PI;
use std::fs;
use std::mem::{size_of, zeroed};
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::time::Instant;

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
    GetCursorPos, GetMessageW, GetSystemMetrics, HICON, HMENU, HWND_TOPMOST, ICONINFO, IDC_ARROW,
    KillTimer, LoadCursorW, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, RI_MOUSE_HWHEEL, RI_MOUSE_LEFT_BUTTON_DOWN,
    RI_MOUSE_LEFT_BUTTON_UP, RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP,
    RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_WHEEL, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
    SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SW_HIDE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetForegroundWindow, SetTimer, SetWindowPos,
    ShowWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu,
    TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_DPICHANGED, WM_INPUT, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL,
    WM_QUERYENDSESSION, WM_RBUTTONUP, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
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
use character::{Accessory, CharacterId, OutlineStyle, ToyKind, ToySet};
use clips::{ALL_CLIPS, ClipId};
use controller::{ActionSide, BuddyController, BuddyEvent};
use cursor_guard::is_system_busy_cursor;
use rig::{BipedRig, BallOccluder, DrawOpts};
use yarn::{
    MonitorLayout, MonitorRect, ToyHitZone, ToyStepEvent, YarnBall,
    resolve_toy_collisions,
};

const WM_TRAYICON: u32 = 0x8000 + 42;
const WM_APP_OPEN_MENU: u32 = 0x8000 + 43;
const WM_APP_SECOND_INSTANCE: u32 = 0x8000 + 44;
const WM_APP_LIVE_TRIGGER: u32 = 0x8000 + 45;
const WM_APP_OPEN_INFO: u32 = 0x8000 + 46;
const TIMER_FRAME_ID: usize = 1;
const FRAME_INTERVAL_MS: u32 = 16; // ~60 FPS
const TOY_SLOTS: usize = 6;
const HOLE_SLOTS: usize = 2;

const TYPING_FADE_HOLD_SEC: f64 = 1.25;
const TYPING_TRANSLUCENT_ALPHA: f64 = 0.34;

// Tray command IDs
const CMD_CHAR_BASE: usize = 1200;
const CMD_CHAR_END: usize = CMD_CHAR_BASE + CharacterId::ALL.len();
const CMD_WINGS_TOGGLE: usize = 1215;
const CMD_TYPING_FADE_TOGGLE: usize = 1216;
const CMD_OUTLINE_BASE: usize = 1230;
const CMD_OUTLINE_END: usize = CMD_OUTLINE_BASE + OutlineStyle::ALL.len();
const CMD_SCALE_080: usize = 1010;
const CMD_SCALE_100: usize = 1011;
const CMD_SCALE_116: usize = 1012;
const CMD_SCALE_135: usize = 1013;
const CMD_SCALE_160: usize = 1014;
const CMD_VOL_0: usize = 1030;
const CMD_VOL_25: usize = 1031;
const CMD_VOL_50: usize = 1032;
const CMD_VOL_75: usize = 1033;
const CMD_VOL_100: usize = 1034;
const CMD_TOY_BASE: usize = 1090;
const CMD_TOY_END: usize = CMD_TOY_BASE + TOY_SLOTS;
const CMD_TOY_SUMMON_ALL: usize = 1051;
const CMD_TOY_CLEAR_ALL: usize = 1052;
const CMD_OPEN_INFO: usize = 1059;
const CMD_PAUSE_TOGGLE: usize = 1060;
const CMD_OPEN_CONFIG_DIR: usize = 1071;
const CMD_OPEN_EDITOR: usize = 1072;
const CMD_ACC_NONE: usize = 1081;
const CMD_ACC_SANTA: usize = 1082;
const CMD_ACC_SPROUT: usize = 1083;
const CMD_EXIT: usize = 1999;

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
    character: CharacterId,
    wings: bool,
    transparent_while_typing: bool,
    user_scale: f64,
    sound_enabled: bool,
    sound_volume: f32,
    active_toys: ToySet,
    accessory: Accessory,
    outline_style: OutlineStyle,
}

impl Default for AppConfig {
    fn default() -> Self {
        let mut active_toys = ToySet::empty();
        active_toys.set(ToyKind::Yarn, true);
        Self {
            character: CharacterId::Gaetteok,
            wings: false,
            transparent_while_typing: true,
            user_scale: 1.00,
            sound_enabled: true,
            sound_volume: 0.50,
            active_toys,
            accessory: Accessory::None,
            outline_style: OutlineStyle::White,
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

    fn load_and_sync() -> Self {
        let mut cfg = Self::default();
        if let Some(p) = Self::path() {
            if let Ok(text) = fs::read_to_string(&p) {
                for line in text.lines() {
                    let Some((k, v)) = line.split_once('=') else {
                        continue;
                    };
                    let k = k.trim();
                    let v = v.trim();
                    match k {
                        "character" => {
                            if let Some(c) = CharacterId::from_key(v) {
                                cfg.character = c;
                            }
                        }
                        "wings" => cfg.wings = v == "1" || v == "true",
                        "transparent_while_typing" => {
                            cfg.transparent_while_typing = v != "0" && v != "false"
                        }
                        "user_scale" => {
                            if let Ok(s) = v.parse::<f64>() {
                                cfg.user_scale = s.clamp(0.5, 2.5);
                            }
                        }
                        "sound_enabled" => cfg.sound_enabled = v != "0" && v != "false",
                        "sound_volume" => {
                            if let Ok(vol) = v.parse::<f32>() {
                                cfg.sound_volume = vol.clamp(0.0, 1.5);
                            }
                        }
                        "active_toys" => cfg.active_toys = ToySet::from_config_str(v),
                        "accessory" => cfg.accessory = Accessory::from_key(v),
                        "outline_style" => cfg.outline_style = OutlineStyle::from_key(v),
                        _ => {}
                    }
                }
            }
        }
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
        let body = format!(
            "config_version=1\ncharacter={}\nwings={}\ntransparent_while_typing={}\nuser_scale={:.2}\nsound_enabled={}\nsound_volume={:.2}\nactive_toys={}\naccessory={}\noutline_style={}\n",
            self.character.as_key(),
            if self.wings { 1 } else { 0 },
            if self.transparent_while_typing { 1 } else { 0 },
            self.user_scale,
            if self.sound_enabled { 1 } else { 0 },
            self.sound_volume,
            self.active_toys.to_config_str(),
            self.accessory.as_key(),
            self.outline_style.as_key(),
        );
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

struct LayeredSurface {
    hwnd: HWND,
    mem_dc: HDC,
    dib: HBITMAP,
    old_bmp: *mut std::ffi::c_void,
    bits: *mut u8,
    w: u32,
    h: u32,
    visible: bool,
    canvas: Canvas2d,
}

impl LayeredSurface {
    fn new(hwnd: HWND, w: u32, h: u32) -> Self {
        let mut s = Self {
            hwnd,
            mem_dc: null_mut(),
            dib: null_mut(),
            old_bmp: null_mut(),
            bits: null_mut(),
            w: 0,
            h: 0,
            visible: false,
            canvas: Canvas2d::new(w, h),
        };
        s.resize_dib(w, h);
        s
    }

    fn resize_dib(&mut self, w: u32, h: u32) {
        let w = w.max(16);
        let h = h.max(16);
        if self.w == w && self.h == h && !self.dib.is_null() {
            return;
        }
        self.free_dib();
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
    }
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
    buddy_surface: LayeredSurface,
    toy_surfaces: [LayeredSurface; TOY_SLOTS],
    hole_surfaces: [LayeredSurface; HOLE_SLOTS],
    tray_icon: HICON,
    tray_guid: GUID,
    tray_uses_guid: bool,
    tray_added: bool,
    cfg: AppConfig,
    paused: bool,
    in_menu: bool,

    virt_x: i32,
    virt_y: i32,
    virt_w: i32,
    virt_h: i32,
    monitor_layout: MonitorLayout,

    rig: BipedRig,
    buddy: BuddyController,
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
    drag: Option<DragTrack>,
    mid_drag: Option<MidDragTrack>,
    last_toy_click_ms: f64,
    last_z_order: Vec<isize>,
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
    fn refresh_windows_theme_outline(&mut self) {
        let new_hex = character::refresh_window_theme_bg_hex();
        if new_hex != self.last_theme_hex {
            self.last_theme_hex = new_hex;
            if self.cfg.outline_style == OutlineStyle::WindowTheme {
                let sc = Some(Rgba::from_hex(new_hex));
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
        let mons = enumerate_monitor_rects(self.virt_x, self.virt_y, self.virt_w, self.virt_h);
        self.monitor_layout = MonitorLayout::from_monitors(mons, 17.0 * self.cfg.user_scale);
        self.buddy
            .set_bounds(self.virt_w as f64, self.virt_h as f64);
        for toy in &mut self.toys {
            toy.set_bounds(
                0.0,
                self.virt_w as f64,
                0.0,
                self.virt_h as f64,
                self.cfg.user_scale,
                reset_toys,
            );
        }
    }

    fn sync_toys_from_config(&mut self) {
        let sc = self.cfg.outline_style.resolve_hex().map(Rgba::from_hex);
        let mut new_toys = Vec::new();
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
                    self.cfg.user_scale,
                    true,
                );
                let mut pt = POINT { x: 0, y: 0 };
                // SAFETY: Reads current cursor position to spawn newly checked toy nearby.
                unsafe {
                    let _ = GetCursorPos(&mut pt);
                }
                let rx = (pt.x - self.virt_x) as f64 + (new_toys.len() as f64 * 46.0 - 46.0);
                let ry = (pt.y - self.virt_y) as f64 + 62.0;
                b.summon_to(rx, ry);
                new_toys.push(b);
            }
        }
        self.toys = new_toys;
        for i in self.toys.len()..TOY_SLOTS {
            self.toy_surfaces[i].hide();
        }
    }

    fn summon_all_toys(&mut self) {
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Reads current cursor position.
        unsafe {
            let _ = GetCursorPos(&mut pt);
        }
        let cx = (pt.x - self.virt_x) as f64;
        let cy = (pt.y - self.virt_y) as f64;
        let n = self.toys.len().max(1);
        for (i, toy) in self.toys.iter_mut().enumerate() {
            let ang = (i as f64 / n as f64) * std::f64::consts::TAU;
            toy.summon_to(cx + ang.cos() * 75.0, cy + ang.sin() * 55.0);
        }
    }

    fn clear_all_toys(&mut self) {
        self.cfg.active_toys.clear();
        self.cfg.save();
        self.toys.clear();
        if self.drag.as_ref().and_then(|d| d.toy_slot).is_some() {
            self.drag = None;
        }
        self.buddy.drop_grip();
        self.buddy.set_nearby_toy(None);
        for s in &mut self.toy_surfaces {
            s.hide();
        }
        for s in &mut self.hole_surfaces {
            s.hide();
        }
    }

    fn init_tray_icon(&mut self) {
        let new_icon = build_tray_hicon(&mut self.rig, self.cfg.character, self.cfg.outline_style);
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
        let tip = format!("CakeCursor - {}", self.cfg.character.display_name());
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
        let new_icon = build_tray_hicon(&mut self.rig, self.cfg.character, self.cfg.outline_style);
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
            let tip = format!(
                "CakeCursor - {}{}",
                self.cfg.character.display_name(),
                if self.cfg.wings { " (Wings)" } else { "" }
            );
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

    fn show_tray_menu(&mut self) {
        if self.in_menu {
            return;
        }
        self.in_menu = true;

        let append_item = |menu: HMENU, id: usize, text: &str, checked: bool| {
            let w = wide_null(text);
            let flags = MF_STRING | if checked { MF_CHECKED } else { MF_UNCHECKED };
            // SAFETY: Appends UTF-16 item to valid Win32 `HMENU`.
            unsafe {
                let _ = AppendMenuW(menu, flags, id, w.as_ptr());
            }
        };
        let append_sub = |parent: HMENU, sub: HMENU, text: &str| {
            let w = wide_null(text);
            // SAFETY: Attaches child submenu owned by `parent`.
            unsafe {
                let _ = AppendMenuW(parent, MF_POPUP, sub as usize, w.as_ptr());
            }
        };
        let append_sep = |menu: HMENU| {
            // SAFETY: Adds visual separator to valid Win32 `HMENU`.
            unsafe {
                let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());
            }
        };

        // SAFETY: Builds popup menus, tracks user selection, and destroys root menu on completion.
        let cmd = unsafe {
            let root = CreatePopupMenu();
            if root.is_null() {
                self.in_menu = false;
                return;
            }

            // 1. Character submenu (개떡이 / 독냥이 ONLY!)
            let char_sub = CreatePopupMenu();
            for (i, ch) in CharacterId::ALL.iter().enumerate() {
                append_item(
                    char_sub,
                    CMD_CHAR_BASE + i,
                    ch.display_name(),
                    self.cfg.character == *ch,
                );
            }
            append_sub(root, char_sub, "Character");

            // 2. Accessory submenu (Head accessories + independent Wings toggle)
            let acc_sub = CreatePopupMenu();
            append_item(acc_sub, CMD_ACC_NONE, "None", self.cfg.accessory == Accessory::None);
            append_item(
                acc_sub,
                CMD_ACC_SANTA,
                "Santa Hat",
                self.cfg.accessory == Accessory::SantaHat,
            );
            append_item(
                acc_sub,
                CMD_ACC_SPROUT,
                "Sprout",
                self.cfg.accessory == Accessory::LeafSprout,
            );
            append_sep(acc_sub);
            append_item(acc_sub, CMD_WINGS_TOGGLE, "Wings", self.cfg.wings);
            append_sub(root, acc_sub, "Accessory");

            // 4. Outline submenu
            let out_sub = CreatePopupMenu();
            for (i, st) in OutlineStyle::ALL.iter().enumerate() {
                append_item(
                    out_sub,
                    CMD_OUTLINE_BASE + i,
                    st.label(),
                    self.cfg.outline_style == *st,
                );
            }
            append_sub(root, out_sub, "Outline");

            // 5. Size submenu
            let sz_sub = CreatePopupMenu();
            let s = self.cfg.user_scale;
            append_item(sz_sub, CMD_SCALE_080, "80%", (s - 0.80).abs() < 0.05);
            append_item(sz_sub, CMD_SCALE_100, "100% (Default)", (s - 1.00).abs() < 0.05);
            append_item(sz_sub, CMD_SCALE_116, "116%", (s - 1.16).abs() < 0.05);
            append_item(sz_sub, CMD_SCALE_135, "135%", (s - 1.35).abs() < 0.05);
            append_item(sz_sub, CMD_SCALE_160, "160%", (s - 1.60).abs() < 0.05);
            append_sub(root, sz_sub, "Size");

            // 6. Volume submenu (0% Off, 25%, 50%, 75%, 100%)
            let vol_sub = CreatePopupMenu();
            let on = self.cfg.sound_enabled && self.cfg.sound_volume > 0.01;
            let v = self.cfg.sound_volume;
            append_item(vol_sub, CMD_VOL_0, "0% (Off)", !on);
            append_item(vol_sub, CMD_VOL_25, "25%", on && (v - 0.25).abs() < 0.12);
            append_item(vol_sub, CMD_VOL_50, "50%", on && (v - 0.50).abs() < 0.12);
            append_item(vol_sub, CMD_VOL_75, "75%", on && (v - 0.75).abs() < 0.12);
            append_item(vol_sub, CMD_VOL_100, "100%", on && v >= 0.88);
            append_sub(root, vol_sub, "Volume");

            // 7. Toys submenu (checkboxes + Summon + Remove All)
            let toy_sub = CreatePopupMenu();
            for (i, kind) in ToyKind::ALL.iter().enumerate() {
                append_item(
                    toy_sub,
                    CMD_TOY_BASE + i,
                    kind.label(),
                    self.cfg.active_toys.contains(*kind),
                );
            }
            append_sep(toy_sub);
            append_item(toy_sub, CMD_TOY_SUMMON_ALL, "Summon All Toys", false);
            append_item(toy_sub, CMD_TOY_CLEAR_ALL, "Remove All Toys", false);
            append_sub(root, toy_sub, "Toys");

            // 8. Typing semi-transparency toggle (default ON, can be turned OFF here!)
            append_item(
                root,
                CMD_TYPING_FADE_TOGGLE,
                "Transparent While Typing",
                self.cfg.transparent_while_typing,
            );

            append_sep(root);

            // 9. Animation Editor + Local Folder
            append_item(root, CMD_OPEN_EDITOR, "Animation Editor", false);
            append_item(root, CMD_OPEN_CONFIG_DIR, "Local Folder", false);

            append_sep(root);
            append_item(root, CMD_OPEN_INFO, "Info", false);
            append_item(root, CMD_PAUSE_TOGGLE, "Pause", self.paused);
            append_item(root, CMD_EXIT, "Exit Program", false);

            let mut pt = POINT { x: 0, y: 0 };
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.msg_hwnd);
            let selected = TrackPopupMenu(
                root,
                TPM_LEFTALIGN | TPM_BOTTOMALIGN | TPM_RIGHTBUTTON | TPM_RETURNCMD,
                pt.x,
                pt.y,
                0,
                self.msg_hwnd,
                null(),
            );
            let _ = PostMessageW(self.msg_hwnd, WM_NULL, 0, 0);
            let _ = DestroyMenu(root);
            selected as usize
        };

        self.in_menu = false;
        if cmd != 0 {
            self.handle_command(cmd);
        }
    }

    fn handle_command(&mut self, cmd: usize) {
        if (CMD_CHAR_BASE..CMD_CHAR_END).contains(&cmd) {
            let idx = cmd - CMD_CHAR_BASE;
            if let Some(&ch) = CharacterId::ALL.get(idx) {
                self.cfg.character = ch;
                self.cfg.save();
                self.update_tray_icon();
            }
            return;
        }
        if (CMD_OUTLINE_BASE..CMD_OUTLINE_END).contains(&cmd) {
            let idx = cmd - CMD_OUTLINE_BASE;
            if let Some(&st) = OutlineStyle::ALL.get(idx) {
                self.cfg.outline_style = st;
                self.cfg.save();
                let sc = st.resolve_hex().map(Rgba::from_hex);
                for toy in &mut self.toys {
                    toy.set_sticker_color(sc);
                }
                self.update_tray_icon();
            }
            return;
        }
        if (CMD_TOY_BASE..CMD_TOY_END).contains(&cmd) {
            let idx = cmd - CMD_TOY_BASE;
            if let Some(&kind) = ToyKind::ALL.get(idx) {
                self.cfg.active_toys.toggle(kind);
                self.cfg.save();
                self.sync_toys_from_config();
            }
            return;
        }

        match cmd {
            CMD_WINGS_TOGGLE => {
                self.cfg.wings = !self.cfg.wings;
                self.cfg.save();
                self.buddy.set_wings(self.cfg.wings);
                self.update_tray_icon();
            }
            CMD_TYPING_FADE_TOGGLE => {
                self.cfg.transparent_while_typing = !self.cfg.transparent_while_typing;
                self.cfg.save();
                if !self.cfg.transparent_while_typing {
                    self.typing_alpha = 1.0;
                }
            }
            CMD_ACC_NONE => {
                self.cfg.accessory = Accessory::None;
                self.cfg.save();
            }
            CMD_ACC_SANTA => {
                self.cfg.accessory = Accessory::SantaHat;
                self.cfg.save();
            }
            CMD_ACC_SPROUT => {
                self.cfg.accessory = Accessory::LeafSprout;
                self.cfg.save();
            }
            CMD_SCALE_080 | CMD_SCALE_100 | CMD_SCALE_116 | CMD_SCALE_135 | CMD_SCALE_160 => {
                self.cfg.user_scale = match cmd {
                    CMD_SCALE_080 => 0.80,
                    CMD_SCALE_100 => 1.00,
                    CMD_SCALE_116 => 1.16,
                    CMD_SCALE_135 => 1.35,
                    _ => 1.60,
                };
                self.cfg.save();
                self.buddy.set_scale(self.cfg.user_scale);
                self.monitor_layout.update_radii(17.0 * self.cfg.user_scale);
                for toy in &mut self.toys {
                    toy.set_bounds(
                        0.0,
                        self.virt_w as f64,
                        0.0,
                        self.virt_h as f64,
                        self.cfg.user_scale,
                        false,
                    );
                }
            }
            CMD_VOL_0 => {
                self.cfg.sound_enabled = false;
                self.cfg.sound_volume = 0.0;
                self.cfg.save();
                self.sound.set_enabled(false);
                self.sound.set_volume(0.0);
            }
            CMD_VOL_25 | CMD_VOL_50 | CMD_VOL_75 | CMD_VOL_100 => {
                self.cfg.sound_volume = match cmd {
                    CMD_VOL_25 => 0.25,
                    CMD_VOL_50 => 0.50,
                    CMD_VOL_75 => 0.75,
                    _ => 1.00,
                };
                self.cfg.sound_enabled = true;
                self.cfg.save();
                self.sound.set_enabled(true);
                self.sound.set_volume(self.cfg.sound_volume);
                self.buddy.trigger_meow(1.0);
            }
            CMD_TOY_SUMMON_ALL => self.summon_all_toys(),
            CMD_TOY_CLEAR_ALL => self.clear_all_toys(),
            CMD_OPEN_EDITOR => {
                if let Ok(exe) = std::env::current_exe() {
                    let editor = exe.with_file_name("CakeEditor.exe");
                    if editor.exists() {
                        if let Some(s) = editor.to_str() {
                            shell_open_path(s);
                        }
                    }
                }
            }
            CMD_OPEN_CONFIG_DIR => {
                if let Some(dir) = AppConfig::dir() {
                    let _ = fs::create_dir_all(&dir);
                    if let Some(s) = dir.to_str() {
                        shell_open_path(s);
                    }
                }
            }
            CMD_OPEN_INFO => {
                // SAFETY: Defers Info popup opening out of menu callback cleanly.
                unsafe {
                    let _ = PostMessageW(self.msg_hwnd, WM_APP_OPEN_INFO, 0, 0);
                }
            }
            CMD_PAUSE_TOGGLE => {
                self.paused = !self.paused;
                if self.paused {
                    if let Some(md) = self.mid_drag.take() {
                        if md.rolling {
                            self.buddy.on_middle_up();
                        }
                    }
                    self.sound.hush();
                    self.buddy_surface.hide();
                    for s in &mut self.toy_surfaces {
                        s.hide();
                    }
                    for s in &mut self.hole_surfaces {
                        s.hide();
                    }
                }
            }
            CMD_EXIT => {
                // SAFETY: Posts clean close message to message loop.
                unsafe {
                    let _ = PostMessageW(self.msg_hwnd, WM_CLOSE, 0, 0);
                }
            }
            _ => {}
        }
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
        self.buddy.on_pointer(lx, ly, now_ms);

        // Exact CatCursor 50ms debounce prevents double kicks between WM_LBUTTONDOWN and Raw Input!
        if msg == WM_LBUTTONDOWN && (now_ms - self.last_toy_click_ms) > 50.0 {
            if let Some((slot, zone)) = self.hit_test_toys(lx, ly) {
                self.last_toy_click_ms = now_ms;
                match zone {
                    ToyHitZone::Rim => {
                        let _ = self.toys[slot].kick_from_rim_click(
                            lx,
                            ly,
                            self.buddy.yaw(),
                            self.cfg.user_scale,
                        );
                        self.buddy.on_rim_kick();
                        self.sound.on_toy_bump(0.82);
                        self.drag = None;
                    }
                    ToyHitZone::Center => {
                        let r = self.toys[slot].r;
                        let ok = self.buddy.grab(
                            r * 1.80 / self.cfg.user_scale,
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
                    self.buddy.drop_grip();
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

        self.buddy.on_pointer(lx, ly, now_ms);

        // Exact CatCursor Left button DOWN: Rim = Kick, Center = immediate ToyPush `grab`, else immediate Left Punch + drag track!
        if (btn_flags & RI_MOUSE_LEFT_BUTTON_DOWN) != 0 {
            if let Some((ti, zone)) = self.hit_test_toys(lx, ly) {
                if (now_ms - self.last_toy_click_ms) > 50.0 {
                    self.last_toy_click_ms = now_ms;
                    match zone {
                        ToyHitZone::Rim => {
                            let _ = self.toys[ti].kick_from_rim_click(
                                lx,
                                ly,
                                self.buddy.yaw(),
                                self.cfg.user_scale,
                            );
                            self.buddy.on_rim_kick();
                            self.sound.on_toy_bump(0.82);
                            self.drag = None;
                        }
                        ToyHitZone::Center => {
                            let r = self.toys[ti].r;
                            let ok = self.buddy.grab(
                                r * 1.80 / self.cfg.user_scale,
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
                // Fire Left Punch immediately on button press (exact CatCursor parity!)
                self.buddy.on_click(ActionSide::Left);
            }
        }

        // Exact CatCursor Drag start threshold: held >= 220ms AND moved > 16.0px!
        if let Some(d) = self.drag.as_mut() {
            if !d.active_grip && d.toy_slot.is_none() {
                let dist = (lx - d.down_x).hypot(ly - d.down_y);
                if d.down_at.elapsed().as_millis() >= 220 && dist > 16.0 {
                    if self.buddy.grab(2.0, 0.0, f64::INFINITY) {
                        d.active_grip = true;
                    }
                }
            }
        }

        if (btn_flags & RI_MOUSE_LEFT_BUTTON_UP) != 0 {
            if let Some(d) = self.drag.take() {
                if d.active_grip {
                    self.buddy.drop_grip();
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

        if (btn_flags & RI_MOUSE_RIGHT_BUTTON_DOWN) != 0 {
            self.buddy.on_click(ActionSide::Right);
        }

        // SAFETY: While Middle Button is held (`self.mid_drag.is_some()`), skip shake feeding in `on_pointer`
        // only after updating cursor position — handled cleanly inside controller when `wheel.drag` is active.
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
                self.buddy.on_middle_drag(lx - md.down_x, ly - md.down_y, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            } else if md.rolling && (step_dx.abs() > 1e-4 || step_dy.abs() > 1e-4) {
                self.buddy.on_middle_drag(step_dx, step_dy, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            }
        }
        if (btn_flags & RI_MOUSE_MIDDLE_BUTTON_UP) != 0 {
            if let Some(md) = self.mid_drag.take() {
                if md.rolling {
                    self.buddy.on_middle_up();
                } else {
                    // Middle click without drag -> Both-hand Punch!
                    self.buddy.on_click(ActionSide::Both);
                }
            }
        }
        if self.mid_drag.is_none() && (btn_flags & RI_MOUSE_WHEEL) != 0 && btn_data != 0 {
            // Exact CatCursor wheel scaling: +120 UP -> dy = -100, -120 DOWN -> dy = +100
            let dy = -(btn_data as f64) * (100.0 / 120.0);
            self.buddy.on_wheel(0.0, dy, now_ms);
        }
        if self.mid_drag.is_none() && (btn_flags & RI_MOUSE_HWHEEL) != 0 && btn_data != 0 {
            let dx = (btn_data as f64) * (100.0 / 120.0);
            self.buddy.on_wheel(dx, 0.0, now_ms);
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
        // when OS last-input time advances with no recent mouse event (>25ms), the user is typing!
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
        self.buddy.on_pointer(lx, ly, now_ms);

        // Promote held left-button into DragPush (exact CatCursor: held >= 220ms AND moved > 16.0px) or ToyPush
        let mut held_toy_idx: Option<usize> = None;
        if let Some(d) = self.drag.as_mut() {
            let dist = (lx - d.down_x).hypot(ly - d.down_y);
            if let Some(ti) = d.toy_slot {
                if ti < self.toys.len() {
                    held_toy_idx = Some(ti);
                    let se_v = rig::se();
                    let ce_v = rig::ce();
                    // Align the ball's VISUAL center `(x, z*se - r*ce)` directly under the cursor `(lx, ly)`!
                    let ground_y = ly + self.toys[ti].r * ce_v;
                    self.toys[ti].carry(lx, ground_y / se_v, dt);
                    self.buddy.set_toy_push_target(Some((self.toys[ti].x, ground_y)));
                }
            } else if !d.active_grip && d.down_at.elapsed().as_millis() >= 220 && dist > 16.0 {
                if self.buddy.grab(2.0, 0.0, f64::INFINITY) {
                    d.active_grip = true;
                }
            }
        }
        if held_toy_idx.is_none() {
            self.buddy.set_toy_push_target(None);
        }

        // Poll held middle button drag -> directional Roll (exact CatCursor: dragged > 8.0px!)
        if let Some(md) = self.mid_drag.as_mut() {
            let moved_from_down = (lx - md.down_x).hypot(ly - md.down_y);
            let step_dx = lx - md.last_x;
            let step_dy = ly - md.last_y;
            if !md.rolling && moved_from_down > 8.0 {
                md.rolling = true;
                self.buddy.on_middle_drag(lx - md.down_x, ly - md.down_y, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            } else if md.rolling && (step_dx.abs() > 1e-4 || step_dy.abs() > 1e-4) {
                self.buddy.on_middle_drag(step_dx, step_dy, now_ms);
                md.last_x = lx;
                md.last_y = ly;
            }
        }

        // Smooth typing semi-transparency fade!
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
        let alpha_u8 = (self.typing_alpha * 255.0).round().clamp(48.0, 255.0) as u8;

        // Exact CatCursor auxiliary poll intervals: 90ms (busy cursor, WASAPI volume, JSON hot-reload) & 2000ms (theme)!
        if now.duration_since(self.last_aux_poll).as_millis() >= 90 {
            self.last_aux_poll = now;
            self.buddy.set_loading(is_system_busy_cursor());
            if let Some(loud) = self.vol_watcher.poll_change() {
                self.buddy.trigger_meow(loud);
            }
            if let Some(pack) = self.anim_watcher.poll() {
                self.buddy.apply_custom_pack(&pack);
            }
        }
        if self.cfg.outline_style == OutlineStyle::WindowTheme
            && now.duration_since(self.last_theme_poll).as_millis() >= 2000
        {
            self.last_theme_poll = now;
            self.refresh_windows_theme_outline();
        }

        // Detect nearest resting toy within 20px outside outline BEFORE stepping controller (matching CatCursor!)
        let (bx, by) = self.buddy.pos_screen();
        let bscale = self.buddy.scale();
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
        self.buddy.set_nearby_toy(nearest_idle_toy);

        // Step controller & process emitted events
        let frame = self.buddy.step(dt, now_ms);
        let events: Vec<BuddyEvent> = self.buddy.events.drain(..).collect();
        for ev in events {
            match ev {
                BuddyEvent::StateChanged { state, prev } => self.sound.on_state_change(state, prev),
                BuddyEvent::Hit { side, x, y } => {
                    self.sound.on_punch_hit(side);
                    for toy in &mut self.toys {
                        toy.on_punch_hit(side, x, y, frame.scale, frame.pose.root.yaw);
                    }
                }
                BuddyEvent::Meow { loud } => self.sound.on_meow(loud, self.cfg.character),
                BuddyEvent::StretchYawn => self.sound.on_stretch_yawn(self.cfg.character),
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
        self.sound.on_frame(frame.state, self.cfg.character);

        // Step toys + pairwise collisions + multi-monitor corner holes
        for (i, toy) in self.toys.iter_mut().enumerate() {
            let held = held_toy_idx == Some(i);
            if !held {
                toy.bump(&frame, dt);
            } else {
                toy.clear_buddy_vel();
            }
            // Exact CatCursor `under_cat` rule: keep dragged ball cleanly beneath buddy window so both hands rest ON TOP!
            toy.under_buddy = held
                || (toy.under_buddy && frame.grip.is_some())
                || (toy.under_buddy
                    && (toy.x - frame.x).hypot(toy.z - frame.y / rig::se())
                        < 30.0 * frame.scale + toy.r);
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

        // Present desktop toys
        for (i, toy) in self.toys.iter().enumerate().take(TOY_SLOTS) {
            let bb = toy.bounding_box();
            let x0 = bb[0].floor() as i32;
            let y0 = bb[1].floor() as i32;
            let w = ((bb[2] - bb[0]).ceil() as u32).clamp(32, 420);
            let h = ((bb[3] - bb[1]).ceil() as u32).clamp(32, 420);
            let surf = &mut self.toy_surfaces[i];
            surf.resize_dib(w, h);
            surf.canvas.clear();
            toy.draw(&mut surf.canvas, x0 as f64, y0 as f64);
            surf.present(self.virt_x + x0, self.virt_y + y0);
        }

        // Present main bipedal character + ripples (generous canvas box for darkness bubble, pull cord, & stretch punch!)
        let pad = (145.0 * frame.scale).ceil() as i32;
        let box_w = (pad * 2).clamp(160, 560) as u32;
        let box_h = ((pad as f64 * 2.25).ceil() as i32).clamp(180, 640) as u32;
        let anchor_x = (box_w as f64) * 0.5;
        let anchor_y = (box_h as f64) * 0.62;
        let off_x = (frame.x - anchor_x).round();
        let off_y = (frame.y - anchor_y).round();
        let win_x = self.virt_x + off_x as i32;
        let win_y = self.virt_y + off_y as i32;
        let draw_x = frame.x - off_x;
        let draw_y = frame.y - off_y;

        let draw_opts = DrawOpts {
            x: draw_x,
            y: draw_y,
            scale: frame.scale,
            character: self.cfg.character,
            wings: self.cfg.wings,
            shadow: true,
            outline: true,
            rim: true,
            fx: true,
            view: None,
            accessory: self.cfg.accessory,
            hat_sway: frame.hat_sway,
            outline_style: self.cfg.outline_style,
        };

        self.buddy_surface.resize_dib(box_w, box_h);
        self.buddy_surface.canvas.clear();
        let sk = self.rig.draw(&mut self.buddy_surface.canvas, &frame.pose, draw_opts);

        // True per-pixel 3D Z-buffer occlusion against held/under-buddy ball(s):
        // hides body/legs/torso behind the ball while keeping hands resting ON TOP of the ball!
        let se_v = rig::se();
        let outline_pad = if self.cfg.outline_style.resolve_hex().is_some() {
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
                    .occlude_by_ball(&mut self.buddy_surface.canvas, &sk, draw_opts, occ);
            }
        }
        self.buddy_surface.present_with_alpha(win_x, win_y, alpha_u8);

        // Dynamic 3D ground-depth Z-ordering between buddy, toys, and corner holes!
        // Larger ground Y (`z * se`) = closer to camera = rendered ON TOP so buddy never steps on top of a ball in front!
        let se_v = rig::se();
        let mut depth_layers: Vec<(f64, HWND)> = Vec::with_capacity(1 + TOY_SLOTS + HOLE_SLOTS);
        depth_layers.push((frame.y, self.buddy_surface.hwnd));
        for (i, toy) in self.toys.iter().enumerate().take(TOY_SLOTS) {
            if self.toy_surfaces[i].visible {
                let z_key = if toy.under_buddy {
                    frame.y - 1000.0 + toy.z * se_v * 0.001
                } else {
                    toy.z * se_v
                };
                depth_layers.push((z_key, self.toy_surfaces[i].hwnd));
            }
        }
        // Sort front-to-back (descending ground Y)
        depth_layers.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        let mut desired_order: Vec<HWND> = Vec::with_capacity(depth_layers.len() + HOLE_SLOTS);
        for &(_, hw) in &depth_layers {
            desired_order.push(hw);
        }
        for i in 0..hole_slot {
            if self.hole_surfaces[i].visible {
                desired_order.push(self.hole_surfaces[i].hwnd);
            }
        }

        let order_keys: Vec<isize> = desired_order.iter().map(|&h| h as isize).collect();
        let periodic_refresh = now.duration_since(self.last_topmost_refresh).as_secs_f64() >= 1.5;
        if order_keys != self.last_z_order || periodic_refresh {
            self.last_z_order = order_keys;
            self.last_topmost_refresh = now;
            // SAFETY: Chains valid layered overlay windows back-to-front under `HWND_TOPMOST` without activating them.
            unsafe {
                let mut prev_hwnd = HWND_TOPMOST;
                for hw in desired_order {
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
            if ev == WM_RBUTTONUP || ev == WM_LBUTTONUP {
                let _ = PostMessageW(hwnd, WM_APP_OPEN_MENU, 0, 0);
            }
            0
        }
        WM_APP_OPEN_MENU => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.show_tray_menu();
                    }
                }
            });
            0
        }
        WM_APP_SECOND_INSTANCE => {
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.buddy.trigger_meow(1.0);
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
                        app.buddy.apply_custom_pack(&pack);
                        if let Some(&clip) = ALL_CLIPS.get(wparam) {
                            app.paused = false;
                            app.buddy.trigger_demo(clip);
                        }
                    }
                }
            });
            0
        }
        WM_APP_OPEN_INFO => {
            info_window::open_info_window();
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(app) = g.as_mut() {
                        app.handle_command(id);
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
            info_window::destroy_info_window();
            APP.with(|cell| {
                if let Ok(mut g) = cell.try_borrow_mut() {
                    if let Some(mut app) = g.take() {
                        app.sound.hush();
                        app.remove_tray_icon();
                        let _ = DestroyWindow(app.buddy_surface.hwnd);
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
                wings,
                shadow: true,
                outline: true,
                rim: true,
                fx: true,
                view: None,
                accessory: acc,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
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
                wings,
                shadow: true,
                outline: true,
                rim: true,
                fx: true,
                view: None,
                accessory: Accessory::None,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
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
                wings,
                shadow: true,
                outline: true,
                rim: true,
                fx: true,
                view: None,
                accessory: Accessory::None,
                hat_sway: frame.hat_sway,
                outline_style: OutlineStyle::White,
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
                wings,
                shadow: false,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: sway,
                outline_style,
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
                wings: w,
                shadow: false,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: [0.0; 3],
                outline_style: ostyle,
            },
        );
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Santa Hat audit PNG: {e}"))
}

/// High-zoom 6x4 Wing 3D Thickness & `&*%$♡!` Speech-Bubble audit across Gaetteok & Doknyang!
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
                wings: true,
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: [0.0; 3],
                outline_style: OutlineStyle::White,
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
                wings: w,
                shadow: true,
                outline: true,
                rim: true,
                fx: is_bubble,
                view: None,
                accessory: Accessory::None,
                hat_sway: [0.0; 3],
                outline_style: ostyle,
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
                    wings: false,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: acc,
                    hat_sway: [0.0; 3],
                    outline_style: OutlineStyle::White,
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
                wings: c_idx == 2 || c_idx == 3,
                shadow: true,
                outline: true,
                rim: true,
                fx: false,
                view: None,
                accessory: Accessory::SantaHat,
                hat_sway: [0.0; 3],
                outline_style: ostyle,
            },
        );
    }

    sheet
        .pixmap
        .save_png(out_path)
        .map_err(|e| format!("Failed to save Cursor audit PNG: {e}"))
}

/// Comprehensive self-test & 6x6 high-resolution visual showcase renderer!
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
                    wings: clip == ClipId::Fly,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: Accessory::SantaHat,
                    hat_sway: [0.0; 3],
                    outline_style: OutlineStyle::White,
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

    // 4c. Verify exact CatCursor WheelState Roll (DOWN -> forward spin +1, UP -> reverse spin -1, 65° side stroll & upright landing!)
    let mut wheel_ctrl = BuddyController::new(1920.0, 1080.0, 1.16);
    wheel_ctrl.snap_to(960.0, 540.0);
    let _ = wheel_ctrl.step(0.016, 100.0);
    // Scroll DOWN (dy = +100 -> dir = +1.0 forward roll)
    wheel_ctrl.on_wheel(0.0, 100.0, 116.0);
    let mut saw_down_fwd = false;
    let mut landed_down = false;
    for i in 1..=90 {
        let f = wheel_ctrl.step(0.016, 116.0 + i as f64 * 16.0);
        if i <= 14 && f.state == "roll" && f.pose.root.pitch > 0.12 && f.pose.root.pitch < PI {
            saw_down_fwd = true;
        }
        if i > 16 && f.state == "idle" {
            landed_down = true;
            break;
        }
    }
    if !saw_down_fwd || !landed_down {
        return Err(format!(
            "CatCursor Wheel DOWN failed forward roll/landing (fwd={}, landed={})",
            saw_down_fwd, landed_down
        ));
    }
    // Scroll UP (dy = -100 -> dir = -1.0 reverse roll)
    wheel_ctrl.on_wheel(0.0, -100.0, 2500.0);
    let mut saw_up_rev = false;
    let mut landed_up = false;
    for i in 1..=90 {
        let f = wheel_ctrl.step(0.016, 2500.0 + i as f64 * 16.0);
        if i <= 14 && f.state == "roll" && (f.pose.root.pitch < -0.12 || f.pose.root.pitch > PI) {
            saw_up_rev = true;
        }
        if i > 16 && f.state == "idle" {
            landed_up = true;
            break;
        }
    }
    if !saw_up_rev || !landed_up {
        return Err(format!(
            "CatCursor Wheel UP failed reverse roll/landing (rev={}, landed={})",
            saw_up_rev, landed_up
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
        wings: false,
        shadow: true,
        outline: true,
        rim: true,
        fx: false,
        view: None,
        accessory: Accessory::None,
        hat_sway: [0.0; 3],
        outline_style: OutlineStyle::White,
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
        let mut returned_sit_tilt = false;
        let mut spinner_faded_out = false;
        for _ in 0..40 {
            lt += 16.0;
            let fr = lctrl.step(0.016, lt);
            if fr.state == "idleSitTilt" {
                returned_sit_tilt = true;
            }
            if fr.pose.spinner.alpha < 0.02 {
                spinner_faded_out = true;
            }
        }
        if !returned_sit_tilt || !spinner_faded_out {
            return Err(format!(
                "Loading end return failed (sit_tilt={returned_sit_tilt}, fade_out={spinner_faded_out})"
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
        wpack.branch_rules.idle_weights = [0.0, 0.0, 1.0, 0.0, 0.0];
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
        wpack.branch_rules.idle_weights = [1.0, 0.0, 0.0, 0.0, 0.0];
        wctrl.apply_custom_pack(&wpack);
        let mut saw_walk_back = false;
        let mut entered_sit = false;
        let mut sit_frame = lie_frame;
        for _ in 0..320 {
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
        npack.branch_rules.idle_weights = [0.0, 0.0, 0.0, 0.0, 1.0];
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
        rpack.branch_rules.idle_weights = [1.0, 0.0, 0.0, 0.0, 0.0];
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

        // 4r. Verify first-run Default Settings (`AppConfig::default()`):
        //     Gaetteok, Outline White, Accessory None (wings=false), Size 100%, Volume 50%, Toys Yarn Ball, Typing Fade ON!
        let dcfg = AppConfig::default();
        if dcfg.character != CharacterId::Gaetteok
            || dcfg.outline_style != OutlineStyle::White
            || dcfg.accessory != Accessory::None
            || dcfg.wings
            || (dcfg.user_scale - 1.00).abs() > 1e-6
            || !dcfg.sound_enabled
            || (dcfg.sound_volume - 0.50).abs() > 1e-6
            || dcfg.active_toys.mask != ToyKind::Yarn.bit()
            || !dcfg.transparent_while_typing
        {
            return Err(format!("Default AppConfig mismatch: {:?}", dcfg));
        }
    }

    // 5. Verify Info popup & optional preview
    info_window::verify_and_render_preview(info_preview_out)?;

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
                    wings,
                    shadow: true,
                    outline: true,
                    rim: true,
                    fx: true,
                    view: None,
                    accessory: acc,
                    hat_sway: [0.0; 3],
                    outline_style: OutlineStyle::White,
                },
            );
        };

        // Row 0: Brighter Gaetteok Turnaround (Front, Oblique -29deg, Side, Back, Front+Wings, Side+Wings)
        let angles = [0.0, -0.50, -PI * 0.5, PI, 0.0, -PI * 0.5];
        for c in 0..6u32 {
            let mut p = pose::rest();
            p.root.yaw = angles[c as usize];
            draw_cell(&mut sheet, &mut rig, c, 0, CharacterId::Gaetteok, c >= 4, Accessory::None, &p, 1.48, 16.0);
        }

        // Row 1: Doknyang Turnaround + 3D shading + collar occlusion check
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

fn main() {
    let args: Vec<String> = std::env::args().collect();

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
        // SAFETY: Signals already-running CakeCursor instance to chirp happily.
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
    let (msg_hwnd, buddy_hwnd, toy_hwnds, hole_hwnds) = unsafe {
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
        let buddy_hwnd = create_overlay_window(overlay_cls.as_ptr(), hinst);
        let toy_hwnds: [HWND; TOY_SLOTS] =
            std::array::from_fn(|_| create_toy_window(toy_cls.as_ptr(), hinst));
        let hole_hwnds: [HWND; HOLE_SLOTS] =
            std::array::from_fn(|_| create_overlay_window(overlay_cls.as_ptr(), hinst));
        (msg_hwnd, buddy_hwnd, toy_hwnds, hole_hwnds)
    };

    if msg_hwnd.is_null() || buddy_hwnd.is_null() {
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

    let mut buddy = BuddyController::new(1920.0, 1080.0, cfg.user_scale);
    buddy.set_wings(cfg.wings);
    buddy.apply_custom_pack(&pack);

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
        buddy_surface: LayeredSurface::new(buddy_hwnd, 260, 280),
        toy_surfaces: toy_hwnds.map(|h| LayeredSurface::new(h, 96, 96)),
        hole_surfaces: hole_hwnds.map(|h| LayeredSurface::new(h, 140, 140)),
        tray_icon: null_mut(),
        tray_guid: compute_exe_tray_guid(),
        tray_uses_guid: false,
        tray_added: false,
        cfg,
        paused: false,
        in_menu: false,
        virt_x: 0,
        virt_y: 0,
        virt_w: 1920,
        virt_h: 1080,
        monitor_layout: MonitorLayout::default(),
        rig: BipedRig::new(),
        buddy,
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
        drag: None,
        mid_drag: None,
        last_toy_click_ms: -1000.0,
        last_z_order: Vec::new(),
    };

    app.refresh_virtual_bounds(true);
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Snaps buddy to current cursor location on startup.
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    app.buddy
        .snap_to((pt.x - app.virt_x) as f64, (pt.y - app.virt_y) as f64);
    app.sync_toys_from_config();
    app.init_tray_icon();

    APP.with(|cell| {
        *cell.borrow_mut() = Some(app);
    });

    // SAFETY: Starts 60 FPS frame timer and enters standard Win32 message loop.
    unsafe {
        let _ = SetTimer(msg_hwnd, TIMER_FRAME_ID, FRAME_INTERVAL_MS, None);
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
        let _ = CloseHandle(mutex_handle);
    }
}
