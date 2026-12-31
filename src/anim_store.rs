use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

use crate::clips::ClipId;
use crate::json_lite::{JsonVal, parse_json};
use crate::pose::{
    ChannelGroup, EarPose, EyesPose, FxPose, HeadPose, LimbPose, MouthPose, Pose, RootPose,
    ShadowPose, SpinnerPose, TailPose, TorsoPose, WingPose, rest,
};

pub const EMBEDDED_DEFAULT_ANIM_LZ: &[u8] =
    include_bytes!(concat!(env!("OUT_DIR"), "/default_custom_anim.json.lz"));

#[repr(C)]
#[derive(Default)]
struct WinSystemTime {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    milliseconds: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLocalTime(lp_system_time: *mut WinSystemTime);
}

pub fn local_hour_f64() -> f64 {
    let mut st = WinSystemTime::default();
    // SAFETY: `GetLocalTime` writes into a valid stack `WinSystemTime`.
    unsafe {
        GetLocalTime(&mut st);
    }
    (st.hour as f64) + (st.minute as f64) / 60.0
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BranchRules {
    /// Wait duration (seconds) after stopping before entering Idle variety (exact CatCursor default `1.6s`).
    pub idle_sit_after: f64,
    pub rest_after: f64,
    pub rest_chance: f64,
    pub rest_chance_min: f64,
    pub rest_chance_max: f64,
    pub stretch_chance: f64,
    pub scratch_chance: f64,
    pub idle_switch_min: f64,
    pub idle_switch_max: f64,
    /// Relative random weights for the 6 Idle poses:
    /// `[IdleSitTilt, IdleHugKnees, LieSide, IdleProneKick, IdleSitNod, SnowAngel]`
    pub idle_weights: [f64; 6],
    pub shake_gently_wiggle_chance: f64,
    pub shake_gently_flutter_chance: f64,
    pub soft_len_max: f64,
    pub soft_speed_min: f64,
    pub soft_speed_max: f64,
    pub soft_even: f64,
}

impl Default for BranchRules {
    fn default() -> Self {
        Self {
            idle_sit_after: 1.6,
            rest_after: 300.0,
            rest_chance: 0.5,
            rest_chance_min: 0.40,
            rest_chance_max: 0.70,
            stretch_chance: 0.08,
            scratch_chance: 0.08,
            idle_switch_min: 16.0,
            idle_switch_max: 30.0,
            idle_weights: [1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
            shake_gently_wiggle_chance: 0.33,
            shake_gently_flutter_chance: 0.33,
            soft_len_max: 520.0,
            soft_speed_min: 65.0,
            soft_speed_max: 1600.0,
            soft_even: 0.10,
        }
    }
}

impl BranchRules {
    pub fn rest_chance_at_hour(&self, hour_in: f64) -> f64 {
        let h = hour_in.rem_euclid(24.0);
        let lo = self.rest_chance_min;
        let hi = self.rest_chance_max.max(lo);
        let sleep_factor = if !(6.0..23.0).contains(&h) {
            1.0
        } else if h < 9.0 {
            let u = (h - 6.0) / 3.0;
            0.5 * (1.0 + (u * std::f64::consts::PI).cos())
        } else if h < 20.0 {
            0.0
        } else {
            let u = (h - 20.0) / 3.0;
            0.5 * (1.0 - (u * std::f64::consts::PI).cos())
        };
        (lo + (hi - lo) * sleep_factor).clamp(0.0, 0.90)
    }

    pub fn current_rest_chance(&self) -> f64 {
        self.rest_chance_at_hour(local_hour_f64())
    }

    pub fn sanitized(mut self) -> Self {
        self.idle_sit_after = self.idle_sit_after.clamp(0.2, 30.0);
        self.rest_after = self.rest_after.clamp(5.0, 3600.0);
        self.rest_chance = self.rest_chance.clamp(0.0, 1.0);
        self.rest_chance_min = self.rest_chance_min.clamp(0.0, 0.90);
        self.rest_chance_max = self.rest_chance_max.clamp(self.rest_chance_min, 0.90);
        self.stretch_chance = self.stretch_chance.clamp(0.0, 0.50);
        self.scratch_chance = self.scratch_chance.clamp(0.0, 0.50);
        let sum_sp = self.stretch_chance + self.scratch_chance;
        if sum_sp > 0.90 && sum_sp > 1e-6 {
            let k = 0.90 / sum_sp;
            self.stretch_chance *= k;
            self.scratch_chance *= k;
        }
        self.idle_switch_min = self.idle_switch_min.clamp(2.0, 120.0);
        self.idle_switch_max = self.idle_switch_max.clamp(self.idle_switch_min, 180.0);
        for w in &mut self.idle_weights {
            *w = w.clamp(0.0, 10.0);
        }
        if self.idle_weights.iter().all(|&w| w <= 0.0) {
            self.idle_weights[0] = 1.0;
        }
        self.shake_gently_wiggle_chance = self.shake_gently_wiggle_chance.clamp(0.0, 1.0);
        self.shake_gently_flutter_chance = self.shake_gently_flutter_chance.clamp(0.0, 1.0);
        let sum_sg = self.shake_gently_wiggle_chance + self.shake_gently_flutter_chance;
        if sum_sg > 1.0 && sum_sg > 1e-6 {
            let k = 1.0 / sum_sg;
            self.shake_gently_wiggle_chance *= k;
            self.shake_gently_flutter_chance *= k;
        }
        self.soft_len_max = self.soft_len_max.clamp(60.0, 900.0);
        self.soft_speed_min = self.soft_speed_min.clamp(3.0, 500.0);
        self.soft_speed_max = self.soft_speed_max.clamp(300.0, 2500.0);
        self.soft_even = self.soft_even.clamp(0.05, 0.8);
        self
    }

    pub fn to_json(&self) -> JsonVal {
        JsonVal::obj(vec![
            ("idle_sit_after", JsonVal::Num(self.idle_sit_after)),
            ("rest_after", JsonVal::Num(self.rest_after)),
            ("rest_chance", JsonVal::Num(self.rest_chance)),
            ("rest_chance_min", JsonVal::Num(self.rest_chance_min)),
            ("rest_chance_max", JsonVal::Num(self.rest_chance_max)),
            ("stretch_chance", JsonVal::Num(self.stretch_chance)),
            ("scratch_chance", JsonVal::Num(self.scratch_chance)),
            ("idle_switch_min", JsonVal::Num(self.idle_switch_min)),
            ("idle_switch_max", JsonVal::Num(self.idle_switch_max)),
            (
                "idle_weights",
                JsonVal::Arr(self.idle_weights.iter().map(|&w| JsonVal::Num(w)).collect()),
            ),
            (
                "shake_gently_wiggle_chance",
                JsonVal::Num(self.shake_gently_wiggle_chance),
            ),
            (
                "shake_gently_flutter_chance",
                JsonVal::Num(self.shake_gently_flutter_chance),
            ),
            ("soft_len_max", JsonVal::Num(self.soft_len_max)),
            ("soft_speed_min", JsonVal::Num(self.soft_speed_min)),
            ("soft_speed_max", JsonVal::Num(self.soft_speed_max)),
            ("soft_even", JsonVal::Num(self.soft_even)),
        ])
    }

    pub fn from_json(v: &JsonVal) -> Self {
        let mut r = Self::default();
        if let Some(n) = v.get("idle_sit_after").and_then(|x| x.as_f64()) {
            r.idle_sit_after = n;
        }
        if let Some(n) = v.get("rest_after").and_then(|x| x.as_f64()) {
            r.rest_after = n;
        }
        if let Some(n) = v.get("rest_chance").and_then(|x| x.as_f64()) {
            r.rest_chance = n;
        }
        if let Some(n) = v.get("rest_chance_min").and_then(|x| x.as_f64()) {
            r.rest_chance_min = n;
        }
        if let Some(n) = v.get("rest_chance_max").and_then(|x| x.as_f64()) {
            r.rest_chance_max = n;
        }
        if let Some(n) = v.get("stretch_chance").and_then(|x| x.as_f64()) {
            r.stretch_chance = n;
        }
        if let Some(n) = v.get("scratch_chance").and_then(|x| x.as_f64()) {
            r.scratch_chance = n;
        }
        if let Some(n) = v.get("idle_switch_min").and_then(|x| x.as_f64()) {
            r.idle_switch_min = n;
        }
        if let Some(n) = v.get("idle_switch_max").and_then(|x| x.as_f64()) {
            r.idle_switch_max = n;
        }
        if let Some(arr) = v.get("idle_weights").and_then(|x| x.as_arr()) {
            for (i, slot) in r.idle_weights.iter_mut().enumerate() {
                if let Some(n) = arr.get(i).and_then(|x| x.as_f64()) {
                    *slot = n;
                }
            }
        }
        if let Some(n) = v
            .get("shake_gently_wiggle_chance")
            .and_then(|x| x.as_f64())
        {
            r.shake_gently_wiggle_chance = n;
        }
        if let Some(n) = v
            .get("shake_gently_flutter_chance")
            .and_then(|x| x.as_f64())
        {
            r.shake_gently_flutter_chance = n;
        }
        if let Some(n) = v.get("soft_len_max").and_then(|x| x.as_f64()) {
            r.soft_len_max = n;
        }
        if let Some(n) = v.get("soft_speed_min").and_then(|x| x.as_f64()) {
            r.soft_speed_min = n;
        }
        if let Some(n) = v.get("soft_speed_max").and_then(|x| x.as_f64()) {
            r.soft_speed_max = n;
        }
        if let Some(n) = v.get("soft_even").and_then(|x| x.as_f64()) {
            r.soft_even = n;
        }
        r.sanitized()
    }
}

#[derive(Clone, Debug)]
pub struct CustomKeyframe {
    pub t: f64,
    pub hit: bool,
    pub pose: Pose,
}

#[derive(Clone, Debug)]
pub struct CustomClip {
    pub id: ClipId,
    pub duration: f64,
    pub looped: bool,
    pub keyframes: Vec<CustomKeyframe>,
    pub lags: Vec<(ChannelGroup, f64)>,
}

pub fn is_idle_loop_clip(id: ClipId) -> bool {
    matches!(
        id,
        ClipId::Idle
            | ClipId::IdleSitTilt
            | ClipId::IdleSitNod
            | ClipId::IdleHugKnees
            | ClipId::LieSide
            | ClipId::SnowAngel
            | ClipId::IdleProneKick
    )
}

impl CustomClip {
    pub fn normalized(mut self) -> Self {
        self.duration = self.duration.clamp(0.15, 20.0);
        for k in &mut self.keyframes {
            k.t = k.t.clamp(0.0, 1.0);
        }
        self.keyframes
            .sort_by(|a, b| a.t.partial_cmp(&b.t).unwrap_or(std::cmp::Ordering::Equal));
        if self.keyframes.is_empty() {
            self.keyframes.push(CustomKeyframe {
                t: 0.0,
                hit: false,
                pose: rest(),
            });
        }
        if self.keyframes.len() == 1 {
            let p = self.keyframes[0].pose;
            self.keyframes[0].t = 0.0;
            self.keyframes.push(CustomKeyframe {
                t: 1.0,
                hit: false,
                pose: p,
            });
        } else {
            if self.keyframes.first().unwrap().t > 1e-4 {
                let first_pose = self.keyframes[0].pose;
                self.keyframes.insert(
                    0,
                    CustomKeyframe {
                        t: 0.0,
                        hit: false,
                        pose: first_pose,
                    },
                );
            } else {
                self.keyframes[0].t = 0.0;
            }
            if self.keyframes.last().unwrap().t < 1.0 - 1e-4 {
                let end_pose = if self.looped {
                    self.keyframes[0].pose
                } else {
                    self.keyframes.last().unwrap().pose
                };
                self.keyframes.push(CustomKeyframe {
                    t: 1.0,
                    hit: false,
                    pose: end_pose,
                });
            } else {
                let last = self.keyframes.len() - 1;
                self.keyframes[last].t = 1.0;
            }
            for i in 1..self.keyframes.len() {
                if self.keyframes[i].t <= self.keyframes[i - 1].t + 1e-4 {
                    self.keyframes[i].t = (self.keyframes[i - 1].t + 1e-3).min(1.0);
                }
            }
        }
        if is_idle_loop_clip(self.id) && self.keyframes.len() >= 2 {
            let first_pose = self.keyframes[0].pose;
            let last = self.keyframes.len() - 1;
            self.keyframes[last].pose = first_pose;
        }
        self
    }

    pub fn to_json(&self) -> JsonVal {
        let kfs = self
            .keyframes
            .iter()
            .map(|k| {
                JsonVal::obj(vec![
                    ("t", JsonVal::Num(k.t)),
                    ("hit", JsonVal::Bool(k.hit)),
                    ("pose", pose_to_json(&k.pose)),
                ])
            })
            .collect();
        let lags = self
            .lags
            .iter()
            .map(|&(g, v)| {
                JsonVal::obj(vec![
                    ("group", JsonVal::Str(group_to_name(g).to_string())),
                    ("lag", JsonVal::Num(v)),
                ])
            })
            .collect();
        JsonVal::obj(vec![
            ("clip", JsonVal::Str(self.id.name().to_string())),
            ("duration", JsonVal::Num(self.duration)),
            ("looped", JsonVal::Bool(self.looped)),
            ("keyframes", JsonVal::Arr(kfs)),
            ("lags", JsonVal::Arr(lags)),
        ])
    }

    pub fn from_json(v: &JsonVal) -> Option<Self> {
        let clip_name = v.get("clip")?.as_str()?;
        let id = ClipId::from_name(clip_name)?;
        let meta = id.meta();
        let duration = v
            .get("duration")
            .and_then(|x| x.as_f64())
            .unwrap_or(meta.duration);
        let looped = v
            .get("looped")
            .and_then(|x| x.as_bool())
            .unwrap_or(meta.looped);
        let mut keyframes = Vec::new();
        if let Some(arr) = v.get("keyframes").and_then(|x| x.as_arr()) {
            for item in arr {
                let t = item.get("t").and_then(|x| x.as_f64()).unwrap_or(0.0);
                let hit = item.get("hit").and_then(|x| x.as_bool()).unwrap_or(false);
                let pose = item.get("pose").map(pose_from_json).unwrap_or_else(rest);
                keyframes.push(CustomKeyframe { t, hit, pose });
            }
        }
        if keyframes.is_empty() {
            return None;
        }
        let mut lags = Vec::new();
        if let Some(arr) = v.get("lags").and_then(|x| x.as_arr()) {
            for item in arr {
                if let (Some(g_name), Some(lv)) = (
                    item.get("group").and_then(|x| x.as_str()),
                    item.get("lag").and_then(|x| x.as_f64()),
                ) {
                    if let Some(g) = group_from_name(g_name) {
                        lags.push((g, lv.clamp(0.0, 0.25)));
                    }
                }
            }
        }
        Some(
            Self {
                id,
                duration,
                looped,
                keyframes,
                lags,
            }
            .normalized(),
        )
    }
}

#[derive(Clone, Debug)]
pub struct CustomAnimPack {
    pub version: u32,
    pub branch_rules: BranchRules,
    pub clips: Vec<CustomClip>,
}

impl Default for CustomAnimPack {
    fn default() -> Self {
        Self {
            version: 5,
            branch_rules: BranchRules::default(),
            clips: Vec::new(),
        }
    }
}

impl CustomAnimPack {
    pub fn store_path() -> Option<PathBuf> {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return Some(PathBuf::from(local).join("CakeCursor").join("custom_anim.json"));
        }
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            return Some(PathBuf::from(profile).join("CakeCursor").join("custom_anim.json"));
        }
        None
    }

    pub fn upsert_clip(&mut self, clip: CustomClip) {
        let clip = clip.normalized();
        if let Some(slot) = self.clips.iter_mut().find(|c| c.id == clip.id) {
            *slot = clip;
        } else {
            self.clips.push(clip);
        }
    }

    pub fn remove_clip(&mut self, id: ClipId) {
        self.clips.retain(|c| c.id != id);
    }

    pub fn to_json(&self) -> JsonVal {
        JsonVal::obj(vec![
            ("version", JsonVal::Num(self.version as f64)),
            ("branch_rules", self.branch_rules.to_json()),
            (
                "clips",
                JsonVal::Arr(self.clips.iter().map(|c| c.to_json()).collect()),
            ),
        ])
    }

    pub fn from_json(v: &JsonVal) -> Self {
        let version = v
            .get("version")
            .and_then(|x| x.as_f64())
            .map(|n| n.max(1.0) as u32)
            .unwrap_or(2);
        let mut branch_rules = v
            .get("branch_rules")
            .map(BranchRules::from_json)
            .unwrap_or_default();
        if version < 3 && (branch_rules.soft_speed_min - 8.0).abs() < 1e-3 {
            branch_rules.soft_speed_min = BranchRules::default().soft_speed_min;
        }
        if version < 4 {
            let d = BranchRules::default();
            if (branch_rules.idle_switch_min - 12.0).abs() < 1e-3
                && (branch_rules.idle_switch_max - 26.0).abs() < 1e-3
            {
                branch_rules.idle_switch_min = d.idle_switch_min;
                branch_rules.idle_switch_max = d.idle_switch_max;
            }
            if (branch_rules.stretch_chance - 0.10).abs() < 1e-3
                && (branch_rules.scratch_chance - 0.10).abs() < 1e-3
            {
                branch_rules.stretch_chance = d.stretch_chance;
                branch_rules.scratch_chance = d.scratch_chance;
            }
        }
        let mut clips = Vec::new();
        if let Some(arr) = v.get("clips").and_then(|x| x.as_arr()) {
            for item in arr {
                if let Some(mut c) = CustomClip::from_json(item) {
                    // Non-destructive v4 -> v5 migration: re-center legacy offset-pivot `lieSide` / `idleProneKick`
                    // clips in-place around torso center so 방안 2 (Walk-to-LieSpot -> in-place lie down) never double-offsets!
                    if version < 5 && matches!(c.id, ClipId::LieSide | ClipId::IdleProneKick) {
                        let pv_new = if c.id == ClipId::LieSide { 22.65 } else { 22.1 };
                        for kf in &mut c.keyframes {
                            if kf.pose.root.pivot_y > 40.0 {
                                let mid_y = (kf.pose.pelvis.y + kf.pose.chest.y) * 0.5;
                                let dy = mid_y - kf.pose.root.pivot_y;
                                let y1 = dy * kf.pose.root.roll.cos();
                                let y2 = y1 * kf.pose.root.pitch.cos();
                                let world_mid_y = y2 + kf.pose.root.y + kf.pose.root.pivot_y;
                                kf.pose.root.x = 0.0;
                                kf.pose.root.z = 0.0;
                                kf.pose.root.pivot_y = pv_new;
                                kf.pose.root.y = world_mid_y - pv_new;
                            }
                        }
                    }
                    clips.push(c);
                }
            }
        }
        Self {
            version: version.max(5),
            branch_rules,
            clips,
        }
    }

    /// Parses the custom animation pack baked into the binary at compile time (LZSS-compressed),
    /// so distributing `CakeCursor.exe` as a single standalone file requires no external JSON.
    pub fn embedded_default() -> Self {
        crate::lzss::decompress(EMBEDDED_DEFAULT_ANIM_LZ)
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .and_then(|text| parse_json(&text).ok())
            .map(|v| Self::from_json(&v))
            .unwrap_or_default()
    }

    pub fn load_from_path(path: &PathBuf) -> Result<Self, String> {
        let text = fs::read_to_string(path).map_err(|e| format!("read failed: {e}"))?;
        let val = parse_json(&text)?;
        Ok(Self::from_json(&val))
    }

    pub fn load_default_location() -> Self {
        let Some(p) = Self::store_path() else {
            return Self::embedded_default();
        };
        Self::load_from_path(&p).unwrap_or_else(|_| Self::embedded_default())
    }

    pub fn save_to_path(&self, path: &PathBuf) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        let body = self.to_json().to_json_string();
        let tmp = path.with_extension("json.tmp");
        if fs::write(&tmp, &body).is_ok() {
            if fs::rename(&tmp, path).is_err() {
                fs::write(path, &body).map_err(|e| format!("write failed: {e}"))?;
                let _ = fs::remove_file(&tmp);
            }
            Ok(())
        } else {
            fs::write(path, &body).map_err(|e| format!("write failed: {e}"))
        }
    }

    pub fn save_default_location(&self) -> Result<PathBuf, String> {
        let p = Self::store_path().ok_or_else(|| "Cannot resolve LOCALAPPDATA".to_string())?;
        self.save_to_path(&p)?;
        Ok(p)
    }
}

pub struct AnimStoreWatcher {
    path: Option<PathBuf>,
    last_stamp: Option<(SystemTime, u64)>,
    had_file: bool,
}

impl AnimStoreWatcher {
    pub fn new() -> Self {
        Self {
            path: CustomAnimPack::store_path(),
            last_stamp: None,
            had_file: false,
        }
    }

    pub fn poll(&mut self) -> Option<CustomAnimPack> {
        let path = self.path.as_ref()?;
        match fs::metadata(path) {
            Ok(meta) => {
                let stamp = (meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), meta.len());
                if !self.had_file || self.last_stamp != Some(stamp) {
                    if let Ok(pack) = CustomAnimPack::load_from_path(path) {
                        self.had_file = true;
                        self.last_stamp = Some(stamp);
                        return Some(pack);
                    }
                }
                None
            }
            Err(_) => {
                if self.had_file {
                    self.had_file = false;
                    self.last_stamp = None;
                    return Some(CustomAnimPack::embedded_default());
                }
                None
            }
        }
    }
}

fn group_to_name(g: ChannelGroup) -> &'static str {
    match g {
        ChannelGroup::Root => "root",
        ChannelGroup::Pelvis => "pelvis",
        ChannelGroup::Chest => "chest",
        ChannelGroup::Head => "head",
        ChannelGroup::EarL => "ear_l",
        ChannelGroup::EarR => "ear_r",
        ChannelGroup::ArmL => "arm_l",
        ChannelGroup::ArmR => "arm_r",
        ChannelGroup::LegL => "leg_l",
        ChannelGroup::LegR => "leg_r",
        ChannelGroup::Tail => "tail",
        ChannelGroup::Wings => "wings",
        ChannelGroup::Eyes => "eyes",
        ChannelGroup::Mouth => "mouth",
        ChannelGroup::Spinner => "spinner",
        ChannelGroup::Shadow => "shadow",
        ChannelGroup::Fx => "fx",
    }
}

fn group_from_name(s: &str) -> Option<ChannelGroup> {
    match s {
        "root" => Some(ChannelGroup::Root),
        "pelvis" => Some(ChannelGroup::Pelvis),
        "chest" => Some(ChannelGroup::Chest),
        "head" => Some(ChannelGroup::Head),
        "ear_l" => Some(ChannelGroup::EarL),
        "ear_r" => Some(ChannelGroup::EarR),
        "arm_l" => Some(ChannelGroup::ArmL),
        "arm_r" => Some(ChannelGroup::ArmR),
        "leg_l" => Some(ChannelGroup::LegL),
        "leg_r" => Some(ChannelGroup::LegR),
        "tail" => Some(ChannelGroup::Tail),
        "wings" => Some(ChannelGroup::Wings),
        "eyes" => Some(ChannelGroup::Eyes),
        "mouth" => Some(ChannelGroup::Mouth),
        "spinner" => Some(ChannelGroup::Spinner),
        "shadow" => Some(ChannelGroup::Shadow),
        "fx" => Some(ChannelGroup::Fx),
        _ => None,
    }
}

pub fn pose_to_json(p: &Pose) -> JsonVal {
    let torso = |t: TorsoPose| {
        JsonVal::obj(vec![
            ("x", JsonVal::Num(t.x)),
            ("y", JsonVal::Num(t.y)),
            ("z", JsonVal::Num(t.z)),
            ("roll", JsonVal::Num(t.roll)),
        ])
    };
    let limb = |l: LimbPose| {
        JsonVal::obj(vec![
            ("x", JsonVal::Num(l.x)),
            ("y", JsonVal::Num(l.y)),
            ("z", JsonVal::Num(l.z)),
            ("curl", JsonVal::Num(l.curl)),
        ])
    };
    let ear = |e: EarPose| {
        JsonVal::obj(vec![
            ("pitch", JsonVal::Num(e.pitch)),
            ("splay", JsonVal::Num(e.splay)),
        ])
    };
    JsonVal::obj(vec![
        (
            "root",
            JsonVal::obj(vec![
                ("x", JsonVal::Num(p.root.x)),
                ("y", JsonVal::Num(p.root.y)),
                ("z", JsonVal::Num(p.root.z)),
                ("yaw", JsonVal::Num(p.root.yaw)),
                ("pitch", JsonVal::Num(p.root.pitch)),
                ("roll", JsonVal::Num(p.root.roll)),
                ("pivot_y", JsonVal::Num(p.root.pivot_y)),
                ("squash", JsonVal::Num(p.root.squash)),
            ]),
        ),
        ("pelvis", torso(p.pelvis)),
        ("chest", torso(p.chest)),
        (
            "head",
            JsonVal::obj(vec![
                ("x", JsonVal::Num(p.head.x)),
                ("y", JsonVal::Num(p.head.y)),
                ("z", JsonVal::Num(p.head.z)),
                ("yaw", JsonVal::Num(p.head.yaw)),
                ("pitch", JsonVal::Num(p.head.pitch)),
                ("roll", JsonVal::Num(p.head.roll)),
            ]),
        ),
        ("ear_l", ear(p.ear_l)),
        ("ear_r", ear(p.ear_r)),
        ("arm_l", limb(p.arm_l)),
        ("arm_r", limb(p.arm_r)),
        ("leg_l", limb(p.leg_l)),
        ("leg_r", limb(p.leg_r)),
        (
            "tail",
            JsonVal::obj(vec![
                ("lift", JsonVal::Num(p.tail.lift)),
                ("side", JsonVal::Num(p.tail.side)),
                ("curl_up", JsonVal::Num(p.tail.curl_up)),
                ("curl_side", JsonVal::Num(p.tail.curl_side)),
                ("wave", JsonVal::Num(p.tail.wave)),
                ("phase", JsonVal::Num(p.tail.phase)),
                ("ground", JsonVal::Num(p.tail.ground)),
            ]),
        ),
        (
            "wings",
            JsonVal::obj(vec![
                ("flap", JsonVal::Num(p.wings.flap)),
                ("spread", JsonVal::Num(p.wings.spread)),
                ("pitch", JsonVal::Num(p.wings.pitch)),
            ]),
        ),
        (
            "eyes",
            JsonVal::obj(vec![
                ("open", JsonVal::Num(p.eyes.open)),
                ("look_x", JsonVal::Num(p.eyes.look_x)),
                ("look_y", JsonVal::Num(p.eyes.look_y)),
                ("happy", JsonVal::Num(p.eyes.happy)),
                ("dizzy", JsonVal::Num(p.eyes.dizzy)),
                ("squint", JsonVal::Num(p.eyes.squint)),
                ("phase", JsonVal::Num(p.eyes.phase)),
            ]),
        ),
        (
            "mouth",
            JsonVal::obj(vec![
                ("open", JsonVal::Num(p.mouth.open)),
                ("grin", JsonVal::Num(p.mouth.grin)),
            ]),
        ),
        (
            "spinner",
            JsonVal::obj(vec![
                ("alpha", JsonVal::Num(p.spinner.alpha)),
                ("phase", JsonVal::Num(p.spinner.phase)),
            ]),
        ),
        (
            "shadow",
            JsonVal::obj(vec![
                ("alpha", JsonVal::Num(p.shadow.alpha)),
                ("scale", JsonVal::Num(p.shadow.scale)),
            ]),
        ),
        (
            "fx",
            JsonVal::obj(vec![
                ("zzz", JsonVal::Num(p.fx.zzz)),
                ("hearts", JsonVal::Num(p.fx.hearts)),
                ("stars", JsonVal::Num(p.fx.stars)),
                ("impact_l", JsonVal::Num(p.fx.impact_l)),
                ("impact_r", JsonVal::Num(p.fx.impact_r)),
                ("purr", JsonVal::Num(p.fx.purr)),
                ("meow", JsonVal::Num(p.fx.meow)),
                ("loud", JsonVal::Num(p.fx.loud)),
                ("boil", JsonVal::Num(p.fx.boil)),
                ("dust", JsonVal::Num(p.fx.dust)),
                ("yawn", JsonVal::Num(p.fx.yawn)),
                ("phase", JsonVal::Num(p.fx.phase)),
            ]),
        ),
    ])
}

pub fn pose_from_json(v: &JsonVal) -> Pose {
    let mut p = rest();
    let num = |obj: Option<&JsonVal>, k: &str, d: f64| -> f64 {
        obj.and_then(|o| o.get(k)).and_then(|x| x.as_f64()).unwrap_or(d)
    };
    if let Some(o) = v.get("root") {
        p.root = RootPose {
            x: num(Some(o), "x", p.root.x),
            y: num(Some(o), "y", p.root.y),
            z: num(Some(o), "z", p.root.z),
            yaw: num(Some(o), "yaw", p.root.yaw),
            pitch: num(Some(o), "pitch", p.root.pitch),
            roll: num(Some(o), "roll", p.root.roll),
            pivot_y: num(Some(o), "pivot_y", p.root.pivot_y),
            squash: num(Some(o), "squash", p.root.squash).clamp(0.5, 1.6),
        };
    }
    let read_torso = |o: Option<&JsonVal>, d: TorsoPose| TorsoPose {
        x: num(o, "x", d.x),
        y: num(o, "y", d.y),
        z: num(o, "z", d.z),
        roll: num(o, "roll", d.roll),
    };
    p.pelvis = read_torso(v.get("pelvis"), p.pelvis);
    p.chest = read_torso(v.get("chest"), p.chest);
    if let Some(o) = v.get("head") {
        p.head = HeadPose {
            x: num(Some(o), "x", p.head.x),
            y: num(Some(o), "y", p.head.y),
            z: num(Some(o), "z", p.head.z),
            yaw: num(Some(o), "yaw", p.head.yaw),
            pitch: num(Some(o), "pitch", p.head.pitch),
            roll: num(Some(o), "roll", p.head.roll),
        };
    }
    let read_ear = |o: Option<&JsonVal>, d: EarPose| EarPose {
        pitch: num(o, "pitch", d.pitch),
        splay: num(o, "splay", d.splay),
    };
    p.ear_l = read_ear(v.get("ear_l"), p.ear_l);
    p.ear_r = read_ear(v.get("ear_r"), p.ear_r);
    let read_limb = |o: Option<&JsonVal>, d: LimbPose| LimbPose {
        x: num(o, "x", d.x),
        y: num(o, "y", d.y),
        z: num(o, "z", d.z),
        curl: num(o, "curl", d.curl),
    };
    p.arm_l = read_limb(v.get("arm_l"), p.arm_l);
    p.arm_r = read_limb(v.get("arm_r"), p.arm_r);
    p.leg_l = read_limb(v.get("leg_l"), p.leg_l);
    p.leg_r = read_limb(v.get("leg_r"), p.leg_r);
    if let Some(o) = v.get("tail") {
        p.tail = TailPose {
            lift: num(Some(o), "lift", p.tail.lift),
            side: num(Some(o), "side", p.tail.side),
            curl_up: num(Some(o), "curl_up", p.tail.curl_up),
            curl_side: num(Some(o), "curl_side", p.tail.curl_side),
            wave: num(Some(o), "wave", p.tail.wave),
            phase: num(Some(o), "phase", p.tail.phase),
            ground: num(Some(o), "ground", p.tail.ground),
        };
    }
    if let Some(o) = v.get("wings") {
        p.wings = WingPose {
            flap: num(Some(o), "flap", p.wings.flap),
            spread: num(Some(o), "spread", p.wings.spread),
            pitch: num(Some(o), "pitch", p.wings.pitch),
        };
    }
    if let Some(o) = v.get("eyes") {
        p.eyes = EyesPose {
            open: num(Some(o), "open", p.eyes.open),
            look_x: num(Some(o), "look_x", p.eyes.look_x),
            look_y: num(Some(o), "look_y", p.eyes.look_y),
            happy: num(Some(o), "happy", p.eyes.happy),
            dizzy: num(Some(o), "dizzy", p.eyes.dizzy),
            squint: num(Some(o), "squint", p.eyes.squint),
            phase: num(Some(o), "phase", p.eyes.phase),
        };
    }
    if let Some(o) = v.get("mouth") {
        p.mouth = MouthPose {
            open: num(Some(o), "open", p.mouth.open),
            grin: num(Some(o), "grin", p.mouth.grin),
        };
    }
    if let Some(o) = v.get("spinner") {
        p.spinner = SpinnerPose {
            alpha: num(Some(o), "alpha", p.spinner.alpha),
            phase: num(Some(o), "phase", p.spinner.phase),
        };
    }
    if let Some(o) = v.get("shadow") {
        p.shadow = ShadowPose {
            alpha: num(Some(o), "alpha", p.shadow.alpha),
            scale: num(Some(o), "scale", p.shadow.scale),
        };
    }
    if let Some(o) = v.get("fx") {
        p.fx = FxPose {
            zzz: num(Some(o), "zzz", p.fx.zzz),
            hearts: num(Some(o), "hearts", p.fx.hearts),
            stars: num(Some(o), "stars", p.fx.stars),
            impact_l: num(Some(o), "impact_l", p.fx.impact_l),
            impact_r: num(Some(o), "impact_r", p.fx.impact_r),
            purr: num(Some(o), "purr", p.fx.purr),
            meow: num(Some(o), "meow", p.fx.meow),
            loud: num(Some(o), "loud", p.fx.loud),
            boil: num(Some(o), "boil", p.fx.boil),
            dust: num(Some(o), "dust", p.fx.dust),
            yawn: num(Some(o), "yawn", p.fx.yawn),
            phase: num(Some(o), "phase", p.fx.phase),
        };
    }
    p
}
