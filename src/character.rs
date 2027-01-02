use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};

const SPI_GETHIGHCONTRAST: u32 = 0x0042;
const HCF_HIGHCONTRASTON: u32 = 0x0000_0001;
const COLOR_WINDOW: i32 = 5;
const TMT_FILLCOLOR: i32 = 3802;
const KEY_QUERY_VALUE: u32 = 0x0001;
const REG_DWORD: u32 = 4;
const ERROR_SUCCESS: u32 = 0;

#[repr(C)]
struct HighContrastW {
    cb_size: u32,
    dw_flags: u32,
    lpsz_default_scheme: *mut u16,
}

#[link(name = "user32")]
extern "system" {
    fn GetSysColor(n_index: i32) -> u32;
    fn SystemParametersInfoW(
        ui_action: u32,
        ui_param: u32,
        pv_param: *mut c_void,
        f_win_ini: u32,
    ) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn RegOpenKeyExW(
        h_key: *mut c_void,
        lp_sub_key: *const u16,
        ul_options: u32,
        sam_desired: u32,
        phk_result: *mut *mut c_void,
    ) -> u32;
    fn RegQueryValueExW(
        h_key: *mut c_void,
        lp_value_name: *const u16,
        lp_reserved: *const u32,
        lp_type: *mut u32,
        lp_data: *mut u8,
        lpcb_data: *mut u32,
    ) -> u32;
    fn RegCloseKey(h_key: *mut c_void) -> u32;
}

#[link(name = "uxtheme")]
extern "system" {
    fn OpenThemeData(hwnd: *mut c_void, psz_class_list: *const u16) -> *mut c_void;
    fn CloseThemeData(h_theme: *mut c_void) -> i32;
    fn GetThemeColor(
        h_theme: *mut c_void,
        i_part_id: i32,
        i_state_id: i32,
        i_prop_id: i32,
        p_color: *mut u32,
    ) -> i32;
}

static CACHED_THEME_BG_HEX: AtomicU32 = AtomicU32::new(u32::MAX);

#[inline]
fn colorref_to_rgb_hex(bgr: u32) -> u32 {
    let r = bgr & 0xFF;
    let g = (bgr >> 8) & 0xFF;
    let b = (bgr >> 16) & 0xFF;
    (r << 16) | (g << 8) | b
}

fn wide_null_u16(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_high_contrast_enabled() -> bool {
    let mut hc = HighContrastW {
        cb_size: std::mem::size_of::<HighContrastW>() as u32,
        dw_flags: 0,
        lpsz_default_scheme: null_mut(),
    };
    // SAFETY: Valid `HighContrastW` struct with `cb_size` initialized passed to `SystemParametersInfoW`.
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cb_size,
            &mut hc as *mut HighContrastW as *mut c_void,
            0,
        )
    };
    ok != 0 && (hc.dw_flags & HCF_HIGHCONTRASTON) != 0
}

fn apps_use_light_theme() -> bool {
    let hkey_cu = -0x7FFF_FFFF_isize as usize as *mut c_void;
    let subkey = wide_null_u16("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let val_name = wide_null_u16("AppsUseLightTheme");
    let mut hkey: *mut c_void = null_mut();
    // SAFETY: Read-only query of user theme registry key; closes key handle before returning.
    unsafe {
        if RegOpenKeyExW(hkey_cu, subkey.as_ptr(), 0, KEY_QUERY_VALUE, &mut hkey) != ERROR_SUCCESS
            || hkey.is_null()
        {
            return true;
        }
        let mut reg_type = 0u32;
        let mut data = 1u32;
        let mut data_len = std::mem::size_of::<u32>() as u32;
        let rc = RegQueryValueExW(
            hkey,
            val_name.as_ptr(),
            null(),
            &mut reg_type,
            &mut data as *mut u32 as *mut u8,
            &mut data_len,
        );
        let _ = RegCloseKey(hkey);
        if rc == ERROR_SUCCESS && reg_type == REG_DWORD {
            data != 0
        } else {
            true
        }
    }
}

fn query_uxtheme_fill_rgb(class_name: &str) -> Option<u32> {
    let w = wide_null_u16(class_name);
    // SAFETY: Standard documented `uxtheme.dll` theme data query; handle closed before returning.
    unsafe {
        let htheme = OpenThemeData(null_mut(), w.as_ptr());
        if htheme.is_null() {
            return None;
        }
        let mut colorref = 0u32;
        let hr = GetThemeColor(htheme, 0, 0, TMT_FILLCOLOR, &mut colorref);
        let _ = CloseThemeData(htheme);
        if hr == 0 {
            Some(colorref_to_rgb_hex(colorref))
        } else {
            None
        }
    }
}

/// Queries the active Windows File Explorer background color from the current Windows theme.
pub fn refresh_window_theme_bg_hex() -> u32 {
    let rgb = if is_high_contrast_enabled() {
        // SAFETY: `GetSysColor(COLOR_WINDOW)` is a pure read-only Win32 query.
        colorref_to_rgb_hex(unsafe { GetSysColor(COLOR_WINDOW) })
    } else if !apps_use_light_theme() {
        query_uxtheme_fill_rgb("DarkMode::ItemsView").unwrap_or(0x202020)
    } else {
        query_uxtheme_fill_rgb("ItemsView")
            .unwrap_or_else(|| colorref_to_rgb_hex(unsafe { GetSysColor(COLOR_WINDOW) }))
    };
    CACHED_THEME_BG_HEX.store(rgb, Ordering::Relaxed);
    rgb
}

pub fn window_theme_bg_hex() -> u32 {
    let v = CACHED_THEME_BG_HEX.load(Ordering::Relaxed);
    if v == u32::MAX {
        refresh_window_theme_bg_hex()
    } else {
        v
    }
}

/// The bipedal chibi character skins in CakeCursor (zero legacy quadruped characters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharacterId {
    /// 1번 강아지 '개떡이' (옅은 회색 목줄) — soft mochi-cream puppy, drooping floppy ears, light-gray collar, flat `—` mouth, short curling tail.
    Gaetteok,
    /// 1-2번 강아지 '개떡이' (파란 목줄 + 은색 방울) — soft mochi-cream puppy, blue collar with small silver bell.
    GaetteokBlueBell,
    /// 1-3번 강아지 '개떡이 (뚱뚱)' — extra-chubby mochi-cream puppy with plump torso, overhanging double-chin sphere hiding the collar, and crooked hand-drawn wire glasses!
    GaetteokChubby,
    /// 2번 고양이 '독냥이' — sleek black cat, tall rounded ears with character-right bent tip, red collar with gold bell, `:3` mouth, S-curved tail.
    Doknyang,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BellStyle {
    None,
    Silver,
    Gold,
    Necktie,
}

impl BellStyle {
    pub const ALL: [BellStyle; 4] = [
        BellStyle::None,
        BellStyle::Silver,
        BellStyle::Gold,
        BellStyle::Necktie,
    ];

    pub fn as_key(self) -> &'static str {
        match self {
            BellStyle::None => "none",
            BellStyle::Silver => "silver",
            BellStyle::Gold => "gold",
            BellStyle::Necktie => "necktie",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "none" | "off" | "0" => Some(BellStyle::None),
            "silver" | "1" => Some(BellStyle::Silver),
            "gold" | "2" => Some(BellStyle::Gold),
            "necktie" | "tie" | "3" => Some(BellStyle::Necktie),
            _ => None,
        }
    }

    pub const fn default_for(ch: CharacterId) -> Self {
        match ch {
            CharacterId::Gaetteok | CharacterId::GaetteokChubby => BellStyle::None,
            CharacterId::GaetteokBlueBell => BellStyle::Silver,
            CharacterId::Doknyang => BellStyle::Gold,
        }
    }

    /// `Necktie` is exclusive to `Doknyang`; any other character falls back cleanly to `None`.
    pub const fn sanitize_for(self, ch: CharacterId) -> Self {
        match (self, ch) {
            (BellStyle::Necktie, CharacterId::Doknyang) => BellStyle::Necktie,
            (BellStyle::Necktie, _) => BellStyle::None,
            (other, _) => other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouthStyle {
    FlatBar,
    CatW,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarKind {
    /// Soft drooping puppy ears on upper-left & upper-right sides of head.
    FloppyDog,
    /// Tall rounded upright ears where character's right ear (viewer's left in front view) folds outward at the tip.
    TallFoldedCat,
}

#[derive(Clone, Copy, Debug)]
pub struct TailSpec {
    pub len: f64,
    pub r0: f64,
    pub r_mid: f64,
    pub r1: f64,
    pub s_curve: bool,
}

impl TailSpec {
    #[inline]
    pub fn radius_at(self, u: f64) -> f64 {
        let u = u.clamp(0.0, 1.0);
        if u < 0.5 {
            let k = u * 2.0;
            self.r0 + (self.r_mid - self.r0) * k
        } else {
            let k = (u - 0.5) * 2.0;
            self.r_mid + (self.r1 - self.r_mid) * k
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct CharacterProfile {
    pub fur_hex: u32,
    pub rim_hex: u32,
    pub is_light: bool,
    pub is_chubby: bool,
    pub collar_hex: u32,
    pub collar_bell: BellStyle,
    pub eye_fill_hex: u32,
    pub eye_ring_hex: Option<u32>,
    pub eye_shine: bool,
    pub lid_hex: u32,
    pub mouth_line_hex: u32,
    pub mouth_open_hex: u32,
    pub mouth_style: MouthStyle,
    pub ear_kind: EarKind,
    pub tail: TailSpec,
    pub skull_dim: [f64; 3],
    pub spin: [[u8; 3]; 2],
}

impl CharacterId {
    /// Canonical multi-character priority & UI table order:
    /// Cursor -> 독냥이 -> 개떡이 (파란줄) -> 개떡이 (회색줄) -> 개떡이 (뚱뚱)
    pub const ALL: [CharacterId; 4] = [
        CharacterId::Doknyang,
        CharacterId::GaetteokBlueBell,
        CharacterId::Gaetteok,
        CharacterId::GaetteokChubby,
    ];

    pub const fn slot_index(self) -> usize {
        match self {
            CharacterId::Doknyang => 0,
            CharacterId::GaetteokBlueBell => 1,
            CharacterId::Gaetteok => 2,
            CharacterId::GaetteokChubby => 3,
        }
    }

    pub fn as_key(self) -> &'static str {
        match self {
            CharacterId::Gaetteok => "gaetteok",
            CharacterId::GaetteokBlueBell => "gaetteok_blue",
            CharacterId::GaetteokChubby => "gaetteok_chubby",
            CharacterId::Doknyang => "doknyang",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "gaetteok" | "gaetteok_gray" | "dog" | "1" => Some(CharacterId::Gaetteok),
            "gaetteok_blue" | "gaetteok_bell" | "gaetteok_blue_bell" | "dog_blue" => {
                Some(CharacterId::GaetteokBlueBell)
            }
            "gaetteok_chubby" | "chubby" | "fat" | "ddungtteok" | "4" => {
                Some(CharacterId::GaetteokChubby)
            }
            "doknyang" | "cat" | "2" => Some(CharacterId::Doknyang),
            _ => None,
        }
    }

    pub fn korean_name(self) -> &'static str {
        match self {
            CharacterId::Doknyang => "독냥이",
            CharacterId::GaetteokBlueBell => "개떡이 (파란줄)",
            CharacterId::Gaetteok => "개떡이 (회색줄)",
            CharacterId::GaetteokChubby => "뚱떡이",
        }
    }

    pub fn tray_label(self) -> &'static str {
        self.korean_name()
    }

    pub fn display_name(self) -> &'static str {
        self.korean_name()
    }

    pub fn short_name(self) -> &'static str {
        match self {
            CharacterId::Gaetteok | CharacterId::GaetteokBlueBell => "개떡이",
            CharacterId::GaetteokChubby => "뚱떡이",
            CharacterId::Doknyang => "독냥이",
        }
    }

    pub fn voice_rate(self) -> f64 {
        match self {
            CharacterId::Gaetteok | CharacterId::GaetteokBlueBell => 0.94,
            CharacterId::GaetteokChubby => 0.86,
            CharacterId::Doknyang => 1.12,
        }
    }

    pub fn bubble_words(self) -> (&'static str, &'static str) {
        match self {
            CharacterId::Gaetteok
            | CharacterId::GaetteokBlueBell
            | CharacterId::GaetteokChubby
            | CharacterId::Doknyang => ("&*%$♡!", "&*%$♡!"),
        }
    }

    pub fn tray_bg_hex(self) -> u32 {
        match self {
            CharacterId::Gaetteok
            | CharacterId::GaetteokBlueBell
            | CharacterId::GaetteokChubby => 0x262C38,
            CharacterId::Doknyang => 0xEFE8D6,
        }
    }

    pub fn profile(self) -> CharacterProfile {
        match self {
            CharacterId::Gaetteok => CharacterProfile {
                // Soft ivory-cream mochi tone (`#FDF7F4`) with soft light-gray collar (no bell)
                fur_hex: 0xFDF7F4,
                rim_hex: 0xD5C4BB,
                is_light: true,
                is_chubby: false,
                collar_hex: 0xB4B8C0,
                collar_bell: BellStyle::None,
                eye_fill_hex: 0x1D1816,
                eye_ring_hex: None,
                eye_shine: false,
                lid_hex: 0x2D2522,
                mouth_line_hex: 0x1E1816,
                mouth_open_hex: 0x3D2322,
                mouth_style: MouthStyle::FlatBar,
                ear_kind: EarKind::FloppyDog,
                tail: TailSpec {
                    len: 21.0,
                    r0: 3.6,
                    r_mid: 3.3,
                    r1: 1.8,
                    s_curve: false,
                },
                skull_dim: [22.8, 17.8, 18.6],
                spin: [[74, 82, 98], [210, 215, 224]],
            },
            CharacterId::GaetteokBlueBell => CharacterProfile {
                // Soft ivory-cream mochi tone (`#FDF7F4`) with vibrant blue collar + small silver bell
                fur_hex: 0xFDF7F4,
                rim_hex: 0xD5C4BB,
                is_light: true,
                is_chubby: false,
                collar_hex: 0x4D96E6,
                collar_bell: BellStyle::Silver,
                eye_fill_hex: 0x1D1816,
                eye_ring_hex: None,
                eye_shine: false,
                lid_hex: 0x2D2522,
                mouth_line_hex: 0x1E1816,
                mouth_open_hex: 0x3D2322,
                mouth_style: MouthStyle::FlatBar,
                ear_kind: EarKind::FloppyDog,
                tail: TailSpec {
                    len: 21.0,
                    r0: 3.6,
                    r_mid: 3.3,
                    r1: 1.8,
                    s_curve: false,
                },
                skull_dim: [22.8, 17.8, 18.6],
                spin: [[74, 82, 98], [210, 215, 224]],
            },
            CharacterId::GaetteokChubby => CharacterProfile {
                // Extra-chubby ivory-cream mochi Gaetteok with wide torso, overhanging double-chin
                // sphere covering the collar, and crooked hand-drawn wire glasses!
                fur_hex: 0xFDF7F4,
                rim_hex: 0xD5C4BB,
                is_light: true,
                is_chubby: true,
                collar_hex: 0xB4B8C0,
                collar_bell: BellStyle::None,
                eye_fill_hex: 0x1D1816,
                eye_ring_hex: None,
                eye_shine: false,
                lid_hex: 0x2D2522,
                mouth_line_hex: 0x1E1816,
                mouth_open_hex: 0x3D2322,
                mouth_style: MouthStyle::FlatBar,
                ear_kind: EarKind::FloppyDog,
                tail: TailSpec {
                    len: 21.5,
                    r0: 4.1,
                    r_mid: 3.6,
                    r1: 2.0,
                    s_curve: false,
                },
                skull_dim: [22.8, 17.8, 18.6],
                spin: [[74, 82, 98], [210, 215, 224]],
            },
            CharacterId::Doknyang => CharacterProfile {
                fur_hex: 0x212329,
                rim_hex: 0x6C748A,
                is_light: false,
                is_chubby: false,
                collar_hex: 0xC62626,
                collar_bell: BellStyle::Gold,
                eye_fill_hex: 0x0B0C10,
                eye_ring_hex: Some(0x5E6578),
                eye_shine: true,
                lid_hex: 0x9098AB,
                mouth_line_hex: 0x8A92A6,
                mouth_open_hex: 0x471B20,
                mouth_style: MouthStyle::CatW,
                ear_kind: EarKind::TallFoldedCat,
                tail: TailSpec {
                    len: 33.0,
                    r0: 3.6,
                    r_mid: 3.0,
                    r1: 2.3,
                    s_curve: true,
                },
                skull_dim: [23.0, 18.4, 18.8],
                spin: [[255, 255, 255], [100, 108, 122]],
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WingStyle {
    None,
    White,
    Black,
}

impl WingStyle {
    pub const ALL: [WingStyle; 3] = [WingStyle::None, WingStyle::White, WingStyle::Black];

    #[inline]
    pub const fn is_enabled(self) -> bool {
        !matches!(self, WingStyle::None)
    }

    pub fn as_key(self) -> &'static str {
        match self {
            WingStyle::None => "none",
            WingStyle::White => "white",
            WingStyle::Black => "black",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "white" | "angel" => WingStyle::White,
            "2" | "black" | "devil" | "bat" => WingStyle::Black,
            _ => WingStyle::None,
        }
    }

    pub const fn default_for(ch: CharacterId) -> Self {
        match ch {
            CharacterId::Doknyang => WingStyle::White,
            CharacterId::Gaetteok
            | CharacterId::GaetteokBlueBell
            | CharacterId::GaetteokChubby => WingStyle::None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Accessory {
    None,
    SantaHat,
    LeafSprout,
    Eyeball,
    Teeth,
}

impl Accessory {
    pub const ALL: [Accessory; 5] = [
        Accessory::None,
        Accessory::SantaHat,
        Accessory::LeafSprout,
        Accessory::Eyeball,
        Accessory::Teeth,
    ];

    pub fn as_key(self) -> &'static str {
        match self {
            Accessory::None => "none",
            Accessory::SantaHat => "santa_hat",
            Accessory::LeafSprout => "leaf_sprout",
            Accessory::Teeth => "teeth",
            Accessory::Eyeball => "eyeball",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "santa_hat" | "santa" | "1" | "true" => Accessory::SantaHat,
            "leaf_sprout" | "sprout" => Accessory::LeafSprout,
            "teeth" | "tooth" => Accessory::Teeth,
            "eyeball" | "eye" | "red_eye" => Accessory::Eyeball,
            _ => Accessory::None,
        }
    }

    /// Doknyang swaps `Sprout` out for `Teeth`; Gaetteok skins keep `Sprout` and disallow `Teeth`.
    pub const fn sanitize_for(self, ch: CharacterId) -> Self {
        match (self, ch) {
            (Accessory::LeafSprout, CharacterId::Doknyang) => Accessory::None,
            (Accessory::Teeth, CharacterId::Doknyang) => Accessory::Teeth,
            (Accessory::Teeth, _) => Accessory::None,
            (other, _) => other,
        }
    }

    pub fn extra_top_margin(self) -> f64 {
        match self {
            Accessory::None => 0.0,
            Accessory::SantaHat => 40.0,
            Accessory::LeafSprout => 30.0,
            Accessory::Eyeball | Accessory::Teeth => 34.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineStyle {
    White,
    Black,
    WindowTheme,
    Hidden,
}

impl OutlineStyle {
    pub const ALL: [OutlineStyle; 4] = [
        OutlineStyle::White,
        OutlineStyle::Black,
        OutlineStyle::WindowTheme,
        OutlineStyle::Hidden,
    ];

    pub fn as_key(self) -> &'static str {
        match self {
            OutlineStyle::White => "white",
            OutlineStyle::Black => "black",
            OutlineStyle::WindowTheme => "window_theme",
            OutlineStyle::Hidden => "hidden",
        }
    }

    pub fn from_key(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "black" | "dark" => OutlineStyle::Black,
            "window_theme" | "theme" | "windows_theme" => OutlineStyle::WindowTheme,
            "hidden" | "none" | "off" => OutlineStyle::Hidden,
            _ => OutlineStyle::White,
        }
    }

    pub fn tray_label(self) -> &'static str {
        match self {
            OutlineStyle::White => "White",
            OutlineStyle::Black => "Black",
            OutlineStyle::WindowTheme => "Window Theme",
            OutlineStyle::Hidden => "None",
        }
    }

    pub fn label(self) -> &'static str {
        self.tray_label()
    }

    pub fn resolve_hex(self) -> Option<u32> {
        match self {
            OutlineStyle::White => Some(0xF6F6F3),
            OutlineStyle::Black => Some(0x191919),
            OutlineStyle::WindowTheme => Some(window_theme_bg_hex()),
            OutlineStyle::Hidden => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToyKind {
    Yarn = 0,
    TennisBall = 1,
    Apple = 2,
    Acorn = 3,
    SoccerBall = 4,
    StarCandy = 5,
}

impl ToyKind {
    pub const ALL: [ToyKind; 6] = [
        ToyKind::Yarn,
        ToyKind::TennisBall,
        ToyKind::Apple,
        ToyKind::Acorn,
        ToyKind::SoccerBall,
        ToyKind::StarCandy,
    ];

    pub fn as_key(self) -> &'static str {
        match self {
            ToyKind::Yarn => "yarn",
            ToyKind::TennisBall => "tennis",
            ToyKind::Apple => "apple",
            ToyKind::Acorn => "acorn",
            ToyKind::SoccerBall => "soccer",
            ToyKind::StarCandy => "star_candy",
        }
    }

    pub fn from_key(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "yarn" => Some(ToyKind::Yarn),
            "tennis" | "tennis_ball" => Some(ToyKind::TennisBall),
            "apple" => Some(ToyKind::Apple),
            "acorn" => Some(ToyKind::Acorn),
            "soccer" | "soccer_ball" | "carrot" => Some(ToyKind::SoccerBall),
            "star_candy" | "starcandy" | "konpeito" => Some(ToyKind::StarCandy),
            _ => None,
        }
    }

    pub fn tray_label(self) -> &'static str {
        match self {
            ToyKind::Yarn => "Yarn Ball",
            ToyKind::TennisBall => "Tennis Ball",
            ToyKind::Apple => "Red Apple",
            ToyKind::Acorn => "Acorn",
            ToyKind::SoccerBall => "Soccer Ball",
            ToyKind::StarCandy => "Star Candy",
        }
    }

    pub fn korean_label(self) -> &'static str {
        match self {
            ToyKind::Yarn => "털실공",
            ToyKind::TennisBall => "테니스공",
            ToyKind::Apple => "사과",
            ToyKind::Acorn => "도토리",
            ToyKind::SoccerBall => "축구공",
            ToyKind::StarCandy => "별사탕",
        }
    }

    pub fn label(self) -> &'static str {
        self.tray_label()
    }

    pub fn bit(self) -> u8 {
        1u8 << (self as u8)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ToySet {
    pub mask: u8,
}

impl ToySet {
    pub const fn empty() -> Self {
        Self { mask: 0 }
    }

    pub fn is_empty(self) -> bool {
        self.mask == 0
    }

    pub fn contains(self, kind: ToyKind) -> bool {
        (self.mask & kind.bit()) != 0
    }

    pub fn set(&mut self, kind: ToyKind, on: bool) {
        if on {
            self.mask |= kind.bit();
        } else {
            self.mask &= !kind.bit();
        }
    }

    pub fn toggle(&mut self, kind: ToyKind) -> bool {
        self.mask ^= kind.bit();
        self.contains(kind)
    }

    pub fn clear(&mut self) {
        self.mask = 0;
    }

    pub fn to_config_str(self) -> String {
        let mut parts = Vec::new();
        for kind in ToyKind::ALL {
            if self.contains(kind) {
                parts.push(kind.as_key());
            }
        }
        parts.join(",")
    }

    pub fn from_config_str(s: &str) -> Self {
        let mut set = Self::empty();
        for tok in s.split(',') {
            if let Some(k) = ToyKind::from_key(tok) {
                set.set(k, true);
            }
        }
        set
    }
}

/// Per-character persistent appearance & activation settings (stored per slot in `config.ini` v2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CharacterSlotConfig {
    pub enabled: bool,
    pub accessory: Accessory,
    pub bell_style: BellStyle,
    pub wings: WingStyle,
    pub outline_style: OutlineStyle,
    pub scale: f64,
}

impl CharacterSlotConfig {
    pub fn default_for(ch: CharacterId) -> Self {
        match ch {
            CharacterId::Doknyang => Self {
                enabled: true,
                accessory: Accessory::None,
                bell_style: BellStyle::Silver,
                wings: WingStyle::White,
                outline_style: OutlineStyle::White,
                scale: 1.60,
            },
            CharacterId::GaetteokBlueBell => Self {
                enabled: true,
                accessory: Accessory::SantaHat,
                bell_style: BellStyle::Silver,
                wings: WingStyle::None,
                outline_style: OutlineStyle::Black,
                scale: 1.20,
            },
            CharacterId::Gaetteok => Self {
                enabled: true,
                accessory: Accessory::LeafSprout,
                bell_style: BellStyle::Silver,
                wings: WingStyle::None,
                outline_style: OutlineStyle::Black,
                scale: 1.00,
            },
            CharacterId::GaetteokChubby => Self {
                enabled: true,
                accessory: Accessory::None,
                bell_style: BellStyle::None,
                wings: WingStyle::None,
                outline_style: OutlineStyle::Black,
                scale: 1.20,
            },
        }
    }

    /// Snaps size cleanly to 20% steps in `[0.60, 1.60]` (`60%, 80%, 100%, 120%, 140%, 160%`).
    pub fn snap_scale(s: f64) -> f64 {
        let steps = ((s.clamp(0.60, 1.60) / 0.20).round() as i32).clamp(3, 8);
        steps as f64 * 0.20
    }
}

/// Global Win32 `RegisterHotKey` pause shortcut (zero keyboard hooks!).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PauseHotkey {
    /// Win32 modifier mask: `MOD_ALT (0x1) | MOD_CONTROL (0x2) | MOD_SHIFT (0x4) | MOD_WIN (0x8)`
    pub modifiers: u32,
    /// Win32 virtual-key code (`VK_*`)
    pub vk: u32,
}

pub const HK_MOD_ALT: u32 = 0x0001;
pub const HK_MOD_CONTROL: u32 = 0x0002;
pub const HK_MOD_SHIFT: u32 = 0x0004;
pub const HK_MOD_WIN: u32 = 0x0008;

impl Default for PauseHotkey {
    fn default() -> Self {
        // Default: Ctrl + Alt + P
        Self {
            modifiers: HK_MOD_CONTROL | HK_MOD_ALT,
            vk: 0x50, // 'P'
        }
    }
}

impl PauseHotkey {
    pub fn vk_label(vk: u32) -> String {
        match vk {
            0x30..=0x39 => ((vk as u8) as char).to_string(),
            0x41..=0x5A => ((vk as u8) as char).to_string(),
            0x70..=0x7B => format!("F{}", vk - 0x70 + 1),
            0x20 => "Space".to_string(),
            0x09 => "Tab".to_string(),
            0x0D => "Enter".to_string(),
            0x08 => "Backspace".to_string(),
            0x13 => "Pause".to_string(),
            0x2D => "Insert".to_string(),
            0x2E => "Delete".to_string(),
            0x24 => "Home".to_string(),
            0x23 => "End".to_string(),
            0x21 => "PgUp".to_string(),
            0x22 => "PgDn".to_string(),
            0x25 => "Left".to_string(),
            0x26 => "Up".to_string(),
            0x27 => "Right".to_string(),
            0x28 => "Down".to_string(),
            0xBA => ";".to_string(),
            0xBB => "=".to_string(),
            0xBC => ",".to_string(),
            0xBD => "-".to_string(),
            0xBE => ".".to_string(),
            0xBF => "/".to_string(),
            0xC0 => "`".to_string(),
            0xDB => "[".to_string(),
            0xDC => "\\".to_string(),
            0xDD => "]".to_string(),
            0xDE => "'".to_string(),
            0x60..=0x69 => format!("Num{}", vk - 0x60),
            _ => format!("VK_{vk:02X}"),
        }
    }

    pub fn display_label(self) -> String {
        let mut parts: Vec<String> = Vec::with_capacity(4);
        if (self.modifiers & HK_MOD_CONTROL) != 0 {
            parts.push("Ctrl".to_string());
        }
        if (self.modifiers & HK_MOD_ALT) != 0 {
            parts.push("Alt".to_string());
        }
        if (self.modifiers & HK_MOD_SHIFT) != 0 {
            parts.push("Shift".to_string());
        }
        if (self.modifiers & HK_MOD_WIN) != 0 {
            parts.push("Win".to_string());
        }
        parts.push(Self::vk_label(self.vk));
        parts.join(" + ")
    }

    pub fn to_config_str(self) -> String {
        format!("{}:{}", self.modifiers, self.vk)
    }

    pub fn from_config_str(s: &str) -> Option<Self> {
        let (m, v) = s.trim().split_once(':')?;
        let modifiers = m.trim().parse::<u32>().ok()? & 0x0F;
        let vk = v.trim().parse::<u32>().ok()?;
        if vk == 0 || vk > 0xFE {
            return None;
        }
        Some(Self { modifiers, vk })
    }
}
