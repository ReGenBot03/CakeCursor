use std::f64::consts::{PI, TAU};

use crate::anim_store::{CustomAnimPack, CustomClip, CustomKeyframe};
use crate::pose::{
    lerp, rest, ALL_ANGULAR, ALL_CHANNELS, ALL_GROUPS, ChannelGroup, DEG, Pose,
};

pub const HERO: f64 = -45.0 * DEG;
pub const WALK_STRIDE: f64 = 36.0;
pub const RUN_STRIDE: f64 = 88.0;
pub const FLY_STRIDE: f64 = 115.0;
pub const HIT_TIME: f64 = 0.40;
pub const TOY_KICK_HIT: f64 = 0.44;
pub const REACH_X: f64 = 12.0;
pub const REACH_Z: f64 = 48.0;

pub const MEOW_UP: f64 = 0.17;
pub const MEOW_DOWN: f64 = 0.72;
pub const MEOW_END: f64 = 0.95;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipId {
    Idle = 0,
    Walk = 1,
    Run = 2,
    Fly = 3,
    Sit = 4,
    Loading = 5,
    Sleep = 6,
    PunchLeft = 7,
    PunchRight = 8,
    PunchBoth = 9,
    DragPush = 10,
    ToyPush = 11,
    ToyKick = 12,
    Roll = 13,
    GentleSpin = 14,
    ButtWiggle = 15,
    BellyFlutter = 16,
    SpinFall = 17,
    IdleSitTilt = 18,
    IdleHugKnees = 19,
    LieSide = 20,
    IdleProneKick = 21,
    IdleStretch = 22,
    IdleScratch = 23,
    Meow = 24,
    RimKick = 25,
    IdleSitNod = 26,
    SnowAngel = 27,
}

pub const ALL_CLIPS: [ClipId; 28] = [
    ClipId::Idle,
    ClipId::Walk,
    ClipId::Run,
    ClipId::Fly,
    ClipId::Sit,
    ClipId::Loading,
    ClipId::Sleep,
    ClipId::PunchLeft,
    ClipId::PunchRight,
    ClipId::PunchBoth,
    ClipId::DragPush,
    ClipId::ToyPush,
    ClipId::ToyKick,
    ClipId::Roll,
    ClipId::GentleSpin,
    ClipId::ButtWiggle,
    ClipId::BellyFlutter,
    ClipId::SpinFall,
    ClipId::IdleSitTilt,
    ClipId::IdleHugKnees,
    ClipId::LieSide,
    ClipId::IdleProneKick,
    ClipId::IdleStretch,
    ClipId::IdleScratch,
    ClipId::Meow,
    ClipId::RimKick,
    ClipId::IdleSitNod,
    ClipId::SnowAngel,
];

#[derive(Clone, Copy, Debug)]
pub struct ClipMeta {
    pub id: ClipId,
    pub duration: f64,
    pub looped: bool,
    pub stride_length: Option<f64>,
}

impl ClipId {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "idle" => Some(Self::Idle),
            "walk" => Some(Self::Walk),
            "run" => Some(Self::Run),
            "fly" => Some(Self::Fly),
            "sit" => Some(Self::Sit),
            "loading" => Some(Self::Loading),
            "sleep" => Some(Self::Sleep),
            "punchLeft" | "pawLeft" => Some(Self::PunchLeft),
            "punchRight" | "pawRight" => Some(Self::PunchRight),
            "punchBoth" | "pawBoth" => Some(Self::PunchBoth),
            "dragPush" | "stretch" => Some(Self::DragPush),
            "toyPush" => Some(Self::ToyPush),
            "toyKick" | "toyPunch" => Some(Self::ToyKick),
            "roll" => Some(Self::Roll),
            "gentleSpin" | "purr360" => Some(Self::GentleSpin),
            "buttWiggle" | "purrBow" => Some(Self::ButtWiggle),
            "bellyFlutter" | "purrLie" => Some(Self::BellyFlutter),
            "spinFall" => Some(Self::SpinFall),
            "idleSitTilt" => Some(Self::IdleSitTilt),
            "idleHugKnees" => Some(Self::IdleHugKnees),
            "lieSide" | "idleSideScratch" => Some(Self::LieSide),
            "idleProneKick" => Some(Self::IdleProneKick),
            "idleStretch" => Some(Self::IdleStretch),
            "idleScratch" => Some(Self::IdleScratch),
            "meow" => Some(Self::Meow),
            "rimKick" => Some(Self::RimKick),
            "idleSitNod" => Some(Self::IdleSitNod),
            "snowAngel" | "SnowAngel" => Some(Self::SnowAngel),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Walk => "walk",
            Self::Run => "run",
            Self::Fly => "fly",
            Self::Sit => "sit",
            Self::Loading => "loading",
            Self::Sleep => "sleep",
            Self::PunchLeft => "punchLeft",
            Self::PunchRight => "punchRight",
            Self::PunchBoth => "punchBoth",
            Self::DragPush => "dragPush",
            Self::ToyPush => "toyPush",
            Self::ToyKick => "toyKick",
            Self::Roll => "roll",
            Self::GentleSpin => "gentleSpin",
            Self::ButtWiggle => "buttWiggle",
            Self::BellyFlutter => "bellyFlutter",
            Self::SpinFall => "spinFall",
            Self::IdleSitTilt => "idleSitTilt",
            Self::IdleHugKnees => "idleHugKnees",
            Self::LieSide => "lieSide",
            Self::IdleProneKick => "idleProneKick",
            Self::IdleStretch => "idleStretch",
            Self::IdleScratch => "idleScratch",
            Self::Meow => "meow",
            Self::RimKick => "rimKick",
            Self::IdleSitNod => "idleSitNod",
            Self::SnowAngel => "snowAngel",
        }
    }

    pub fn display_label(self) -> &'static str {
        match self {
            Self::Idle => "Idle (Default)",
            Self::Walk => "Walk",
            Self::Run => "Run (Dust)",
            Self::Fly => "Fly (Wings)",
            Self::Sit => "Sit",
            Self::Loading => "Loading",
            Self::Sleep => "Rest: Sleep (LieSide)",
            Self::PunchLeft => "Punch (Left)",
            Self::PunchRight => "Punch (Right)",
            Self::PunchBoth => "Punch (Both)",
            Self::DragPush => "Drag (Crouch Push)",
            Self::ToyPush => "Toy Push (2 Hands)",
            Self::ToyKick => "Toy Kick (Idle Foot)",
            Self::Roll => "Roll (Somersault)",
            Self::GentleSpin => "Gentle: Tight Spin",
            Self::ButtWiggle => "Gentle: Butt Wiggle",
            Self::BellyFlutter => "Gentle: Belly Flutter",
            Self::SpinFall => "Hard: Dizzy + Fall + Doridori",
            Self::IdleSitTilt => "Idle: Sit Tilt",
            Self::IdleHugKnees => "Idle: Hug Knees Rock",
            Self::LieSide => "Idle: LieSide",
            Self::IdleProneKick => "Idle: Prone Leg Kick",
            Self::IdleStretch => "Stretch + Yawn",
            Self::IdleScratch => "Scratch Head",
            Self::Meow => "Speak Reaction",
            Self::RimKick => "Rim Kick (Fast)",
            Self::IdleSitNod => "Idle: Sit Nod",
            Self::SnowAngel => "Idle: SnowAngel",
        }
    }

    pub fn meta(self) -> ClipMeta {
        match self {
            Self::Idle => ClipMeta { id: self, duration: 6.4, looped: true, stride_length: None },
            Self::Walk => ClipMeta { id: self, duration: 0.68, looped: true, stride_length: Some(WALK_STRIDE) },
            Self::Run => ClipMeta { id: self, duration: 0.42, looped: true, stride_length: Some(RUN_STRIDE) },
            Self::Fly => ClipMeta { id: self, duration: 0.40, looped: true, stride_length: Some(FLY_STRIDE) },
            Self::Sit => ClipMeta { id: self, duration: 4.0, looped: true, stride_length: None },
            Self::Loading => ClipMeta { id: self, duration: 3.2, looped: true, stride_length: None },
            Self::Sleep => ClipMeta { id: self, duration: 4.4, looped: true, stride_length: None },
            Self::PunchLeft => ClipMeta { id: self, duration: 0.44, looped: false, stride_length: None },
            Self::PunchRight => ClipMeta { id: self, duration: 0.44, looped: false, stride_length: None },
            Self::PunchBoth => ClipMeta { id: self, duration: 0.52, looped: false, stride_length: None },
            Self::DragPush => ClipMeta { id: self, duration: 0.64, looped: true, stride_length: None },
            Self::ToyPush => ClipMeta { id: self, duration: 0.56, looped: true, stride_length: None },
            Self::ToyKick => ClipMeta { id: self, duration: 1.35, looped: true, stride_length: None },
            Self::Roll => ClipMeta { id: self, duration: 0.62, looped: true, stride_length: None },
            Self::GentleSpin => ClipMeta { id: self, duration: 2.6, looped: false, stride_length: None },
            Self::ButtWiggle => ClipMeta { id: self, duration: 2.6, looped: false, stride_length: None },
            Self::BellyFlutter => ClipMeta { id: self, duration: 3.1, looped: false, stride_length: None },
            Self::SpinFall => ClipMeta { id: self, duration: 4.4, looped: false, stride_length: None },
            Self::IdleSitTilt => ClipMeta { id: self, duration: 7.6, looped: true, stride_length: None },
            Self::IdleHugKnees => ClipMeta { id: self, duration: 7.2, looped: true, stride_length: None },
            Self::LieSide => ClipMeta { id: self, duration: 10.9, looped: true, stride_length: None },
            Self::IdleProneKick => ClipMeta { id: self, duration: 7.2, looped: true, stride_length: None },
            Self::IdleStretch => ClipMeta { id: self, duration: 4.6, looped: false, stride_length: None },
            Self::IdleScratch => ClipMeta { id: self, duration: 4.2, looped: false, stride_length: None },
            Self::Meow => ClipMeta { id: self, duration: 1.1, looped: false, stride_length: None },
            Self::RimKick => ClipMeta { id: self, duration: 0.46, looped: false, stride_length: None },
            Self::IdleSitNod => ClipMeta { id: self, duration: 7.2, looped: true, stride_length: None },
            Self::SnowAngel => ClipMeta { id: self, duration: 7.2, looped: true, stride_length: None },
        }
    }
}

#[inline]
fn sin_cyc(x: f64) -> f64 {
    (x * TAU).sin()
}

#[inline]
fn cos_cyc(x: f64) -> f64 {
    (x * TAU).cos()
}

#[inline]
fn clamp01(x: f64) -> f64 {
    x.clamp(0.0, 1.0)
}

#[inline]
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = clamp01((x - a) / (b - a));
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn blink_curve(t: f64, at: f64) -> f64 {
    let d = (t - at).abs();
    if d >= 0.032 {
        1.0
    } else {
        0.08 + 0.92 * ss(0.0, 0.032, d)
    }
}

#[derive(Clone, Debug)]
struct Seq {
    times: Vec<f64>,
    hits: Vec<bool>,
    vals: Vec<[f64; ALL_CHANNELS]>,
    slopes: Vec<[f64; ALL_CHANNELS]>,
    looped: bool,
    lags: Vec<(ChannelGroup, f64)>,
}

impl Seq {
    fn new(
        keys: &[(f64, bool, Pose)],
        looped: bool,
        lags: &[(ChannelGroup, f64)],
    ) -> Self {
        let n = keys.len();
        let mut times = Vec::with_capacity(n);
        let mut hits = Vec::with_capacity(n);
        let mut vals = Vec::with_capacity(n);
        for (t, h, p) in keys {
            times.push(*t);
            hits.push(*h);
            let mut arr = [0.0; ALL_CHANNELS];
            p.read_all(&mut arr);
            vals.push(arr);
        }
        for ch in 0..ALL_CHANNELS {
            if !ALL_ANGULAR[ch] {
                continue;
            }
            for i in 1..n {
                let prev = vals[i - 1][ch];
                let cur = vals[i][ch];
                let d = cur - prev;
                if d.abs() > PI && d.abs() < 1.99 * PI {
                    let wrapped = d.sin().atan2(d.cos());
                    if (cur - prev).abs() < 1.6 * PI {
                        vals[i][ch] = prev + wrapped;
                    }
                }
            }
        }

        let mut slopes = vec![[0.0; ALL_CHANNELS]; n];
        if n >= 2 {
            for ch in 0..ALL_CHANNELS {
                for i in 0..n {
                    let m = if i == 0 {
                        if looped && n >= 3 {
                            let dt0 = times[1] - times[0];
                            let dt1 = (times[n - 1] - times[n - 2]).max(1e-4);
                            let s0 = (vals[1][ch] - vals[0][ch]) / dt0.max(1e-4);
                            let s1 = (vals[n - 1][ch] - vals[n - 2][ch]) / dt1;
                            if s0 * s1 > 0.0 {
                                0.5 * (s0 + s1)
                            } else {
                                0.0
                            }
                        } else {
                            (vals[1][ch] - vals[0][ch]) / (times[1] - times[0]).max(1e-4)
                        }
                    } else if i == n - 1 {
                        if looped && n >= 3 {
                            slopes[0][ch]
                        } else {
                            (vals[n - 1][ch] - vals[n - 2][ch])
                                / (times[n - 1] - times[n - 2]).max(1e-4)
                        }
                    } else if hits[i] {
                        0.0
                    } else {
                        let s0 = (vals[i][ch] - vals[i - 1][ch])
                            / (times[i] - times[i - 1]).max(1e-4);
                        let s1 = (vals[i + 1][ch] - vals[i][ch])
                            / (times[i + 1] - times[i]).max(1e-4);
                        if s0 * s1 <= 0.0 {
                            0.0
                        } else {
                            (2.0 * s0 * s1) / (s0 + s1)
                        }
                    };
                    slopes[i][ch] = m;
                }
            }
        }

        Self {
            times,
            hits,
            vals,
            slopes,
            looped,
            lags: lags.to_vec(),
        }
    }

    fn sample_channel(&self, ch: usize, t_in: f64) -> f64 {
        let n = self.times.len();
        if n == 0 {
            return 0.0;
        }
        if n == 1 {
            return self.vals[0][ch];
        }
        let t = if self.looped {
            t_in.rem_euclid(1.0)
        } else {
            t_in.clamp(0.0, 1.0)
        };
        let mut i = 0;
        while i + 2 < n && t > self.times[i + 1] {
            i += 1;
        }
        let t0 = self.times[i];
        let t1 = self.times[i + 1];
        let h = (t1 - t0).max(1e-5);
        let u = ((t - t0) / h).clamp(0.0, 1.0);
        let u2 = u * u;
        let u3 = u2 * u;
        let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
        let h10 = u3 - 2.0 * u2 + u;
        let h01 = -2.0 * u3 + 3.0 * u2;
        let h11 = u3 - u2;
        h00 * self.vals[i][ch]
            + h10 * h * self.slopes[i][ch]
            + h01 * self.vals[i + 1][ch]
            + h11 * h * self.slopes[i + 1][ch]
    }

    fn eval(&self, t: f64) -> Pose {
        let mut out = [0.0; ALL_CHANNELS];
        for ch in 0..ALL_CHANNELS {
            let mut lag = 0.0;
            if !self.lags.is_empty() {
                let g = ALL_GROUPS[ch];
                for &(lg, lv) in &self.lags {
                    if lg == g {
                        lag = lv;
                        break;
                    }
                }
            }
            out[ch] = self.sample_channel(ch, t - lag);
        }
        let mut p = rest();
        p.write_all(&out);
        p
    }

    fn to_custom_clip(&self, id: ClipId, duration: f64) -> CustomClip {
        let mut kfs = Vec::with_capacity(self.times.len());
        for i in 0..self.times.len() {
            let mut p = rest();
            p.write_all(&self.vals[i]);
            kfs.push(CustomKeyframe {
                t: self.times[i],
                hit: self.hits[i],
                pose: p,
            });
        }
        CustomClip {
            id,
            duration,
            looped: self.looped,
            keyframes: kfs,
            lags: self.lags.clone(),
        }
    }
}

fn seat_base() -> Pose {
    let mut p = rest();
    p.pelvis.y = 8.8;
    p.pelvis.z = -1.5;
    p.chest.y = 24.5;
    p.chest.z = 0.0;
    p.head.y = 43.8;
    p.head.z = 1.0;
    p.arm_l.x = 16.5;
    p.arm_l.y = 14.5;
    p.arm_l.z = 6.0;
    p.arm_r.x = -16.5;
    p.arm_r.y = 14.5;
    p.arm_r.z = 6.0;
    p.leg_l.x = 7.4;
    p.leg_l.y = 1.0;
    p.leg_l.z = 11.5;
    p.leg_r.x = -7.4;
    p.leg_r.y = 1.0;
    p.leg_r.z = 11.5;
    p.tail.lift = 14.0 * DEG;
    p.tail.curl_up = 26.0 * DEG;
    p
}

fn supine_base() -> Pose {
    let mut p = rest();
    p.root.pivot_y = 22.0;
    p.root.pitch = -85.0 * DEG;
    p.root.y = -11.0;
    p.head.pitch = 6.0 * DEG;
    p.arm_l.x = 19.5;
    p.arm_l.y = 20.5;
    p.arm_l.z = 2.0;
    p.arm_r.x = -19.5;
    p.arm_r.y = 20.5;
    p.arm_r.z = 2.0;
    p.leg_l.x = 6.8;
    p.leg_l.y = 0.5;
    p.leg_l.z = 1.0;
    p.leg_r.x = -6.8;
    p.leg_r.y = 0.5;
    p.leg_r.z = 1.0;
    p.shadow.scale = 1.18;
    p
}

fn mirror_pose_x(mut p: Pose) -> Pose {
    p.root.x = -p.root.x;
    p.root.roll = -p.root.roll;
    p.pelvis.x = -p.pelvis.x;
    p.pelvis.roll = -p.pelvis.roll;
    p.chest.x = -p.chest.x;
    p.chest.roll = -p.chest.roll;
    p.head.x = -p.head.x;
    p.head.yaw = -p.head.yaw;
    p.head.roll = -p.head.roll;
    std::mem::swap(&mut p.ear_l, &mut p.ear_r);
    let al = p.arm_l;
    let ar = p.arm_r;
    p.arm_l = ar;
    p.arm_l.x = -p.arm_l.x;
    p.arm_r = al;
    p.arm_r.x = -p.arm_r.x;
    let ll = p.leg_l;
    let lr = p.leg_r;
    p.leg_l = lr;
    p.leg_l.x = -p.leg_l.x;
    p.leg_r = ll;
    p.leg_r.x = -p.leg_r.x;
    p.tail.side = -p.tail.side;
    p.tail.curl_side = -p.tail.curl_side;
    p.eyes.look_x = -p.eyes.look_x;
    std::mem::swap(&mut p.fx.impact_l, &mut p.fx.impact_r);
    p
}

pub fn mirror_pose(p: Pose) -> Pose {
    mirror_pose_x(p)
}

// ============================================================================
// Procedural Bipedal Clips
// ============================================================================

fn eval_idle(t: f64) -> Pose {
    let mut p = rest();
    // Relaxed 6.4s standing cycle: 2 gentle breaths, subtle head glance, occasional ear flick, 2 natural blinks!
    let breath = sin_cyc(t * 2.0);
    let sway = sin_cyc(t);
    let ear_flick = (-((t - 0.44) / 0.035).powi(2)).exp();
    p.pelvis.y += breath * 0.55;
    p.chest.y += breath * 1.15;
    p.head.y += breath * 1.3;
    p.head.roll = sway * 3.8 * DEG;
    p.head.yaw = sway * 5.0 * DEG;
    p.head.pitch = breath * 1.8 * DEG;
    p.ear_l.pitch = -ear_flick * 0.14;
    p.ear_l.splay = ear_flick * 0.18;
    p.ear_r.pitch = -ear_flick * 0.05;
    p.arm_l.y += breath * 0.85;
    p.arm_r.y += breath * 0.85;
    p.arm_l.x += breath * 0.35;
    p.arm_r.x -= breath * 0.35;
    p.tail.side = sway * 24.0 * DEG;
    p.tail.wave = 0.30;
    p.tail.phase = t * TAU * 2.0;
    p.wings.flap = breath * 0.08;
    p.eyes.open = blink_curve(t, 0.26).min(blink_curve(t, 0.78));
    p
}

fn eval_walk(t: f64) -> Pose {
    let mut p = rest();
    let s1 = sin_cyc(t);
    let c1 = cos_cyc(t);
    let bounce = (t * 2.0 * TAU).cos().abs();

    p.root.y = (1.0 - bounce) * 2.6;
    p.root.roll = s1 * 4.2 * DEG;
    p.root.pitch = 6.5 * DEG;
    p.pelvis.x = s1 * 1.4;
    p.pelvis.y = 15.2 + (1.0 - bounce) * 1.0;
    p.chest.x = s1 * 1.8;
    p.chest.y = 31.2 + (1.0 - bounce) * 1.1;
    p.chest.z = 1.6;
    p.chest.roll = -s1 * 3.0 * DEG;
    p.head.y = 50.6 + (1.0 - bounce) * 1.2;
    p.head.z = 2.2;
    p.head.roll = -s1 * 3.2 * DEG;
    p.head.pitch = -3.0 * DEG;

    let step_leg = |phase: f64, side: f64| -> (f64, f64, f64) {
        let u = phase.rem_euclid(1.0);
        let swing_z = (u * TAU).sin() * 9.5;
        let lift_y = ((u * TAU).cos()).max(0.0) * 6.8;
        (side * 6.6, lift_y, swing_z)
    };
    let (lx, ly, lz) = step_leg(t, 1.0);
    let (rx, ry, rz) = step_leg(t + 0.5, -1.0);
    p.leg_l.x = lx;
    p.leg_l.y = ly;
    p.leg_l.z = lz;
    p.leg_r.x = rx;
    p.leg_r.y = ry;
    p.leg_r.z = rz;

    p.arm_l.x = 20.0;
    p.arm_l.y = 20.5 + (-s1).max(0.0) * 3.2;
    p.arm_l.z = -s1 * 9.5 + 1.5;
    p.arm_r.x = -20.0;
    p.arm_r.y = 20.5 + s1.max(0.0) * 3.2;
    p.arm_r.z = s1 * 9.5 + 1.5;

    p.ear_l.pitch = -0.04 + bounce * 0.10;
    p.ear_r.pitch = -0.04 + bounce * 0.10;
    p.tail.side = -s1 * 24.0 * DEG;
    p.tail.wave = 0.22;
    p.tail.lift = 30.0 * DEG + c1 * 5.0 * DEG;
    p.wings.flap = s1 * 0.22;
    p.wings.spread = 1.02;
    p.fx.phase = t;
    p
}

fn eval_run(t: f64) -> Pose {
    let mut p = rest();
    let s1 = sin_cyc(t);
    let bounce = ((t * 2.0) * TAU).sin();

    p.root.y = 2.0 + (bounce.max(0.0)) * 6.2;
    p.root.pitch = 20.0 * DEG + bounce * 3.0 * DEG;
    p.root.roll = s1 * 5.5 * DEG;
    p.root.squash = 1.0 + bounce * 0.05;
    p.pelvis.y = 14.8;
    p.chest.y = 30.8;
    p.chest.z = 3.8;
    p.head.y = 50.0;
    p.head.z = 5.0;
    p.head.pitch = -14.0 * DEG;

    let stride = |ph: f64, side: f64| -> (f64, f64, f64) {
        let u = ph.rem_euclid(1.0);
        let z = (u * TAU).sin() * 14.8;
        let y = (u * TAU).cos().max(0.0) * 10.5;
        (side * 6.8, y, z)
    };
    let (lx, ly, lz) = stride(t, 1.0);
    let (rx, ry, rz) = stride(t + 0.5, -1.0);
    p.leg_l.x = lx;
    p.leg_l.y = ly;
    p.leg_l.z = lz;
    p.leg_r.x = rx;
    p.leg_r.y = ry;
    p.leg_r.z = rz;

    p.arm_l.x = 20.0;
    p.arm_l.y = 22.5 + (-s1).max(0.0) * 5.5;
    p.arm_l.z = -s1 * 14.5 + 3.0;
    p.arm_r.x = -20.0;
    p.arm_r.y = 22.5 + s1.max(0.0) * 5.5;
    p.arm_r.z = s1 * 14.5 + 3.0;

    // Ears & tail sweep back naturally in the sprint wind (augmented by live velocity inertia in controller!)
    p.ear_l.pitch = 0.36 + bounce * 0.10;
    p.ear_r.pitch = 0.36 + bounce * 0.10;
    p.ear_l.splay = 0.24;
    p.ear_r.splay = 0.24;
    p.tail.lift = 10.0 * DEG;
    p.tail.curl_up = -12.0 * DEG;
    p.tail.side = -s1 * 26.0 * DEG;
    p.tail.wave = 0.24;
    p.wings.flap = s1 * 0.35;
    p.wings.spread = 1.1;
    // Neutral default expression while running
    p.fx.dust = 1.0;
    p.fx.phase = t;
    p.shadow.scale = 0.92 - (bounce.max(0.0)) * 0.12;
    p
}

fn eval_fly(t: f64) -> Pose {
    let mut p = rest();
    let flap = sin_cyc(t);
    let bob = cos_cyc(t);

    p.root.y = 24.0 + bob * 4.5;
    p.root.pitch = 30.0 * DEG + bob * 3.5 * DEG;
    p.root.roll = flap * 3.0 * DEG;
    p.pelvis.y = 15.0;
    p.chest.y = 31.2;
    p.chest.z = 3.5;
    p.head.y = 50.2;
    p.head.z = 4.8;
    p.head.pitch = -22.0 * DEG;

    p.arm_l.x = 21.5;
    p.arm_l.y = 27.0 + bob * 2.5;
    p.arm_l.z = 8.5;
    p.arm_r.x = -21.5;
    p.arm_r.y = 27.0 + bob * 2.5;
    p.arm_r.z = 8.5;

    p.leg_l.x = 6.2;
    p.leg_l.y = 4.5 + bob * 1.2;
    p.leg_l.z = -9.5;
    p.leg_r.x = -6.2;
    p.leg_r.y = 5.5 - bob * 1.2;
    p.leg_r.z = -7.5;

    p.wings.flap = flap * 1.15;
    p.wings.spread = 1.28;
    p.wings.pitch = 12.0 * DEG;

    // Ears & tail stream back in flight wind (plus live velocity inertia in controller!)
    p.ear_l.pitch = 0.42 + bob * 0.08;
    p.ear_r.pitch = 0.42 + bob * 0.08;
    p.ear_l.splay = 0.26;
    p.ear_r.splay = 0.26;
    p.tail.lift = 4.0 * DEG;
    p.tail.curl_up = -16.0 * DEG;
    p.tail.side = flap * 20.0 * DEG;
    p.tail.wave = 0.26;
    // Neutral default expression while flying
    p.fx.dust = 0.0;
    p.fx.phase = t;
    p.shadow.scale = 0.62 - bob * 0.05;
    p.shadow.alpha = 0.72;
    p
}

fn eval_roll(t: f64) -> Pose {
    let mut p = rest();
    p.root.pivot_y = 25.0;
    p.root.pitch = t * TAU;
    p.root.y = 4.0 + (0.5 - 0.5 * (t * 2.0 * TAU).cos()) * 6.5;
    p.root.squash = 0.92;
    p.pelvis.y = 16.0;
    p.chest.y = 28.5;
    p.chest.z = 4.5;
    p.head.y = 43.0;
    p.head.z = 8.0;
    p.head.pitch = 26.0 * DEG;
    p.arm_l.x = 12.0;
    p.arm_l.y = 19.0;
    p.arm_l.z = 11.5;
    p.arm_r.x = -12.0;
    p.arm_r.y = 19.0;
    p.arm_r.z = 11.5;
    p.leg_l.x = 6.5;
    p.leg_l.y = 7.0;
    p.leg_l.z = 9.0;
    p.leg_r.x = -6.5;
    p.leg_r.y = 7.0;
    p.leg_r.z = 9.0;
    p.eyes.squint = 0.85;
    p.wings.spread = 0.65;
    p.shadow.scale = 0.88;
    p
}

fn eval_drag_push(t: f64) -> Pose {
    // High-hip athletic two-hand push: butt popped noticeably higher than low pushing chest + braced trailing legs + `>_<` effort!
    let mut p = rest();
    let step = sin_cyc(t);
    let heave = cos_cyc(t * 2.0);
    p.root.y = 0.0;
    p.root.pitch = 16.0 * DEG;
    p.pelvis.y = 27.5 + heave * 0.8;
    p.pelvis.z = -9.5;
    p.chest.y = 19.5 + heave * 0.7;
    p.chest.z = 7.0;
    p.head.y = 33.8 + heave * 0.7;
    p.head.z = 13.5;
    p.head.pitch = -24.0 * DEG;

    // Both hands pressed firmly forward pushing!
    p.arm_l.x = 10.5;
    p.arm_l.y = 19.5 + heave * 0.7;
    p.arm_l.z = 27.5;
    p.arm_r.x = -10.5;
    p.arm_r.y = 19.5 + heave * 0.7;
    p.arm_r.z = 27.5;

    // Long trailing back legs braced diagonally down from the high lifted butt (uses 1.90x IK extension!)
    p.leg_l.x = 7.4;
    p.leg_l.y = step.max(0.0) * 4.8 + 0.5;
    p.leg_l.z = -18.5 + step * 7.0;
    p.leg_r.x = -7.4;
    p.leg_r.y = (-step).max(0.0) * 4.8 + 0.5;
    p.leg_r.z = -18.5 - step * 7.0;

    p.eyes.squint = 0.85;
    p.ear_l.pitch = 0.25;
    p.ear_r.pitch = 0.25;
    p.tail.lift = 46.0 * DEG;
    p.tail.side = step * 14.0 * DEG;
    p.wings.flap = heave * 0.15;
    p.fx.phase = t;
    p
}

fn eval_toy_push(t: f64) -> Pose {
    // Pushing/rolling toy ball with BOTH hands resting squarely on TOP of the ball
    // using compact chibi arm proportions matching DragPush & clear smiling `:D` face!
    let mut p = rest();
    let s1 = sin_cyc(t);
    let bounce = (t * 2.0 * TAU).cos().abs();
    p.root.y = (1.0 - bounce) * 2.0;
    p.root.pitch = 8.5 * DEG;
    p.pelvis.y = 14.8 + (1.0 - bounce) * 0.7;
    p.pelvis.z = -3.0;
    p.chest.y = 30.8 + (1.0 - bounce) * 0.8;
    p.chest.z = 4.4;
    p.head.y = 50.6 + (1.0 - bounce) * 0.9;
    p.head.z = 2.4;
    p.head.pitch = 4.0 * DEG;

    // Both hands raised cleanly onto the upper dome of the ball with compact chibi reach (~DragPush)!
    p.arm_l.x = 8.4;
    p.arm_l.y = 32.5 + s1 * 1.5;
    p.arm_l.z = 26.5 + s1 * 1.5;
    p.arm_l.curl = 0.25;
    p.arm_r.x = -8.4;
    p.arm_r.y = 32.5 - s1 * 1.5;
    p.arm_r.z = 26.5 - s1 * 1.5;
    p.arm_r.curl = 0.25;

    p.leg_l.x = 6.8;
    p.leg_l.y = s1.max(0.0) * 6.0;
    p.leg_l.z = -6.0 + s1 * 9.0;
    p.leg_r.x = -6.8;
    p.leg_r.y = (-s1).max(0.0) * 6.0;
    p.leg_r.z = -6.0 - s1 * 9.0;

    p.eyes.happy = 0.7;
    p.mouth.grin = 0.9;
    p.tail.side = s1 * 18.0 * DEG;
    p.wings.flap = s1 * 0.25;
    p.fx.phase = t;
    p
}

fn eval_sit(t: f64) -> Pose {
    let mut p = seat_base();
    let b = sin_cyc(t);
    p.chest.y += b * 0.8;
    p.head.y += b * 1.0;
    p.tail.side = b * 22.0 * DEG;
    p.tail.wave = 0.22;
    p.eyes.open = blink_curve(t, 0.68);
    p
}

fn eval_loading(t: f64) -> Pose {
    let mut p = seat_base();
    p.head.pitch = -10.0 * DEG + sin_cyc(t) * 2.5 * DEG;
    p.head.roll = sin_cyc(t) * 4.0 * DEG;
    p.tail.side = sin_cyc(t) * 20.0 * DEG;
    p.spinner.alpha = 1.0;
    p.spinner.phase = t * 2.0;
    p.eyes.look_y = -0.35;
    p
}

fn eval_sleep(t: f64) -> Pose {
    // Cozy side-lying sleep based directly on `LieSide` with eyes peacefully closed + slow breathing & ZZZ!
    let b = 0.5 - 0.5 * cos_cyc(t);
    let sway = sin_cyc(t);
    let mut p = rest();
    p.root.pivot_y = 22.65;
    p.root.roll = 70.0 * DEG;
    p.root.pitch = -45.0 * DEG;
    p.root.x = 0.0;
    p.root.y = -11.281;
    p.root.z = 0.0;
    p.root.squash = 1.0 + sway * 0.025;
    p.pelvis.y = 14.5 + b * 0.45;
    p.chest.y = 30.8 + b * 0.95;
    p.head.y = 50.0 + b * 0.65;
    p.head.z = 2.0;
    p.head.roll = -8.0 * DEG - b * 1.5 * DEG;
    p.head.pitch = 4.0 * DEG + b * 2.5 * DEG;
    p.arm_l.x = 18.5;
    p.arm_l.y = 17.5;
    p.arm_l.z = 6.5;
    p.arm_r.x = -17.5;
    p.arm_r.y = 23.0 + b * 0.65;
    p.arm_r.z = 6.0;
    p.leg_l.x = 7.4;
    p.leg_l.y = 2.0;
    p.leg_l.z = -6.5;
    p.leg_r.x = -7.0;
    p.leg_r.y = 1.5;
    p.leg_r.z = -2.0;
    p.ear_r.pitch = 0.04;
    p.tail.lift = 18.0 * DEG;
    p.tail.side = sway * 10.0 * DEG;
    p.tail.wave = 0.14;
    p.wings.spread = 0.54;
    p.wings.flap = -0.36 + b * 0.06;
    p.wings.pitch = 0.35;
    p.eyes.open = 0.0;
    p.shadow.scale = 1.30;
    p.fx.zzz = 1.0;
    p.fx.phase = t;
    p
}

pub fn meow_at(t: f64, loud: f64) -> Pose {
    let mut p = rest();
    let up = ss(0.0, MEOW_UP, t);
    let down = 1.0 - ss(MEOW_DOWN, MEOW_END, t);
    let env = up * down;
    p.root.y = env * (if loud > 0.5 { 6.5 } else { 2.8 });
    p.head.pitch = -env * (if loud > 0.5 { 14.0 } else { 7.0 }) * DEG;
    p.arm_l.y += env * 7.5;
    p.arm_r.y += env * 7.5;
    p.arm_l.x += env * 3.0;
    p.arm_r.x -= env * 3.0;
    p.mouth.grin = env * (if loud > 0.5 { 1.0 } else { 0.85 });
    p.fx.meow = env;
    p.fx.loud = loud;
    p.fx.phase = t;
    p
}

// ============================================================================
// Keyframed Editorial Clips
// ============================================================================

fn build_punch_left_seq() -> Seq {
    let p0 = rest();

    let mut p_coil = rest();
    p_coil.root.squash = 0.94;
    p_coil.pelvis.y = 14.2;
    p_coil.chest.y = 29.8;
    p_coil.chest.z = -3.0;
    p_coil.head.y = 49.0;
    p_coil.head.yaw = 10.0 * DEG;
    p_coil.arm_l.x = 21.0;
    p_coil.arm_l.y = 24.0;
    p_coil.arm_l.z = -9.5;
    p_coil.arm_r.x = -18.0;
    p_coil.arm_r.y = 21.0;
    p_coil.arm_r.z = 5.5;

    let mut p_hit = rest();
    p_hit.root.squash = 1.06;
    p_hit.root.pitch = 10.0 * DEG;
    p_hit.chest.z = 5.5;
    p_hit.head.z = 6.5;
    p_hit.head.yaw = -8.0 * DEG;
    p_hit.arm_l.x = REACH_X;
    p_hit.arm_l.y = 27.5;
    p_hit.arm_l.z = REACH_Z;
    p_hit.arm_r.x = -21.0;
    p_hit.arm_r.y = 20.5;
    p_hit.arm_r.z = -6.0;
    p_hit.leg_l.z = 6.5;
    p_hit.leg_r.z = -5.5;
    p_hit.tail.side = -24.0 * DEG;

    let mut p_rec = rest();
    p_rec.arm_l.x = 16.0;
    p_rec.arm_l.y = 22.5;
    p_rec.arm_l.z = 16.0;
    p_rec.tail.side = 12.0 * DEG;

    Seq::new(
        &[
            (0.0, false, p0),
            (0.18, false, p_coil),
            (HIT_TIME, true, p_hit),
            (0.66, false, p_rec),
            (1.0, false, p0),
        ],
        false,
        &[(ChannelGroup::Head, 0.03), (ChannelGroup::Tail, 0.06)],
    )
}

fn build_punch_both_seq() -> Seq {
    let p0 = rest();

    let mut p_coil = rest();
    p_coil.root.squash = 0.90;
    p_coil.pelvis.y = 13.5;
    p_coil.chest.y = 28.5;
    p_coil.chest.z = -4.0;
    p_coil.head.y = 47.5;
    p_coil.arm_l.x = 22.0;
    p_coil.arm_l.y = 24.5;
    p_coil.arm_l.z = -9.5;
    p_coil.arm_r.x = -22.0;
    p_coil.arm_r.y = 24.5;
    p_coil.arm_r.z = -9.5;
    p_coil.tail.side = 20.0 * DEG;

    let mut p_hit = rest();
    p_hit.root.y = 3.5;
    p_hit.root.pitch = 14.0 * DEG;
    p_hit.root.squash = 1.08;
    p_hit.chest.z = 6.5;
    p_hit.head.z = 7.5;
    p_hit.arm_l.x = 10.5;
    p_hit.arm_l.y = 27.5;
    p_hit.arm_l.z = REACH_Z - 2.0;
    p_hit.arm_r.x = -10.5;
    p_hit.arm_r.y = 27.5;
    p_hit.arm_r.z = REACH_Z - 2.0;
    p_hit.tail.side = -24.0 * DEG;

    let mut p_rec = rest();
    p_rec.arm_l.x = 17.0;
    p_rec.arm_l.y = 22.5;
    p_rec.arm_l.z = 14.0;
    p_rec.arm_r.x = -17.0;
    p_rec.arm_r.y = 22.5;
    p_rec.arm_r.z = 14.0;
    p_rec.tail.side = 12.0 * DEG;

    Seq::new(
        &[
            (0.0, false, p0),
            (0.20, false, p_coil),
            (HIT_TIME, true, p_hit),
            (0.68, false, p_rec),
            (1.0, false, p0),
        ],
        false,
        &[(ChannelGroup::Tail, 0.05)],
    )
}

fn build_rim_kick_seq() -> Seq {
    // Fast athletic rim-click kick (`0.46s`, ~3x faster than Idle ToyKick!)
    let p0 = rest();

    let mut p_wind = rest();
    p_wind.root.roll = 10.0 * DEG;
    p_wind.root.pitch = -5.0 * DEG;
    p_wind.pelvis.x = 3.5;
    p_wind.chest.x = 4.0;
    p_wind.arm_l.x = 23.0;
    p_wind.arm_l.y = 27.0;
    p_wind.arm_r.x = -21.0;
    p_wind.arm_r.y = 26.0;
    p_wind.leg_r.x = -6.8;
    p_wind.leg_r.y = 8.0;
    p_wind.leg_r.z = -14.0;
    p_wind.tail.side = 28.0 * DEG;

    let mut p_kick = rest();
    p_kick.root.roll = 12.0 * DEG;
    p_kick.root.pitch = -9.0 * DEG;
    p_kick.root.y = 2.0;
    p_kick.pelvis.x = 3.5;
    p_kick.chest.x = 2.5;
    p_kick.head.pitch = 8.0 * DEG;
    p_kick.arm_l.x = 24.5;
    p_kick.arm_l.y = 30.0;
    p_kick.arm_l.z = -5.0;
    p_kick.arm_r.x = -21.0;
    p_kick.arm_r.y = 27.0;
    p_kick.arm_r.z = 7.0;
    p_kick.leg_r.x = -4.2;
    p_kick.leg_r.y = 11.5;
    p_kick.leg_r.z = 26.0;
    p_kick.tail.side = -36.0 * DEG;

    let mut p_rec = rest();
    p_rec.leg_r.x = -5.8;
    p_rec.leg_r.y = 4.0;
    p_rec.leg_r.z = 11.0;
    p_rec.tail.side = 16.0 * DEG;

    Seq::new(
        &[
            (0.00, false, p0),
            (0.16, false, p_wind),
            (0.36, true, p_kick),
            (0.68, false, p_rec),
            (1.00, false, p0),
        ],
        false,
        &[(ChannelGroup::Tail, 0.04)],
    )
}

fn build_toy_kick_seq() -> Seq {
    let p0 = rest();

    let mut p_wind = rest();
    p_wind.root.roll = 8.0 * DEG;
    p_wind.pelvis.x = 3.5;
    p_wind.chest.x = 4.0;
    p_wind.head.x = 3.5;
    p_wind.head.pitch = 12.0 * DEG;
    p_wind.arm_l.x = 22.5;
    p_wind.arm_l.y = 26.5;
    p_wind.arm_r.x = -21.5;
    p_wind.arm_r.y = 25.5;
    p_wind.leg_r.x = -6.8;
    p_wind.leg_r.y = 6.5;
    p_wind.leg_r.z = -11.5;

    let mut p_kick = rest();
    p_kick.root.roll = 10.0 * DEG;
    p_kick.root.pitch = -6.0 * DEG;
    p_kick.pelvis.x = 3.2;
    p_kick.chest.x = 2.5;
    p_kick.head.pitch = 10.0 * DEG;
    p_kick.arm_l.x = 23.0;
    p_kick.arm_l.y = 28.5;
    p_kick.arm_l.z = -3.0;
    p_kick.arm_r.x = -20.5;
    p_kick.arm_r.y = 26.0;
    p_kick.arm_r.z = 6.0;
    p_kick.leg_r.x = -4.5;
    p_kick.leg_r.y = 9.5;
    p_kick.leg_r.z = 21.5;
    p_kick.eyes.happy = 0.7;
    p_kick.mouth.grin = 0.75;

    let mut p_settle = rest();
    p_settle.head.pitch = 6.0 * DEG;
    p_settle.eyes.happy = 0.4;

    Seq::new(
        &[
            (0.0, false, p0),
            (0.24, false, p_wind),
            (TOY_KICK_HIT, true, p_kick),
            (0.72, false, p_settle),
            (1.0, false, p0),
        ],
        true,
        &[(ChannelGroup::Tail, 0.05)],
    )
}

fn build_gentle_spin_seq() -> Seq {
    // 2.6s joyful tight spin with NO Motion Lines & rapid side-to-side tail wagging!
    let spin_kf = |yaw_deg: f64, x: f64, z: f64, y: f64, wag: f64, hearts: f64, flap: f64, step_l: bool| -> Pose {
        let mut p = rest();
        p.root.yaw = yaw_deg * DEG;
        p.root.x = x;
        p.root.z = z;
        p.root.y = y;
        p.arm_l.x = 23.0;
        p.arm_l.y = 32.0 + wag.abs() * 1.5;
        p.arm_r.x = -23.0;
        p.arm_r.y = 32.0 + wag.abs() * 1.5;
        if step_l {
            p.leg_l.y = 5.0;
            p.leg_l.z = 5.8;
            p.leg_r.z = -4.5;
        } else {
            p.leg_r.y = 5.2;
            p.leg_r.z = 5.8;
            p.leg_l.z = -4.5;
        }
        p.tail.lift = 38.0 * DEG;
        p.tail.side = wag * 52.0 * DEG;
        p.tail.curl_side = wag * 32.0 * DEG;
        p.tail.wave = 0.40;
        p.eyes.happy = 1.0;
        p.mouth.grin = 1.0;
        p.fx.hearts = hearts;
        p.fx.purr = 0.0;
        p.wings.flap = flap;
        p
    };

    let mut p0 = rest();
    p0.eyes.happy = 0.9;
    p0.mouth.grin = 0.85;
    p0.fx.hearts = 0.2;
    p0.fx.purr = 0.0;
    p0.tail.side = -24.0 * DEG;

    let mut p_end = rest();
    p_end.root.yaw = TAU;
    p_end.eyes.happy = 0.6;
    p_end.mouth.grin = 0.5;
    p_end.fx.hearts = 0.35;
    p_end.fx.purr = 0.0;
    p_end.tail.side = 24.0 * DEG;

    Seq::new(
        &[
            (0.000, false, p0),
            (0.125, false, spin_kf(45.0, 5.5, 3.0, 4.0, 1.0, 0.75, 0.5, true)),
            (0.250, false, spin_kf(90.0, 8.0, 6.0, 5.5, -1.0, 1.0, 0.7, false)),
            (0.375, false, spin_kf(135.0, 5.5, 9.5, 3.5, 1.0, 1.0, -0.2, true)),
            (0.500, false, spin_kf(180.0, 0.0, 11.0, 2.0, -1.0, 1.0, -0.5, false)),
            (0.625, false, spin_kf(225.0, -5.5, 9.0, 4.0, 1.0, 1.0, 0.3, true)),
            (0.750, false, spin_kf(270.0, -8.0, 5.0, 6.0, -1.0, 1.0, 0.75, false)),
            (0.875, false, spin_kf(315.0, -5.0, 2.5, 3.5, 1.0, 0.7, 0.2, true)),
            (1.000, false, p_end),
        ],
        false,
        &[(ChannelGroup::Tail, 0.03)],
    )
}

fn build_butt_wiggle_seq() -> Seq {
    let p0 = rest();

    let wiggle = |dir: f64| -> Pose {
        let mut p = rest();
        p.root.pitch = 16.0 * DEG;
        p.pelvis.x = dir * 6.5;
        p.pelvis.y = 17.5;
        p.pelvis.z = -11.5;
        p.pelvis.roll = dir * 16.0 * DEG;
        p.chest.x = -dir * 2.0;
        p.chest.y = 26.2;
        p.chest.z = 6.5;
        p.chest.roll = -dir * 8.0 * DEG;
        p.head.y = 44.5;
        p.head.z = 9.5;
        p.head.pitch = -18.0 * DEG;
        p.head.roll = -dir * 9.0 * DEG;
        p.head.yaw = dir * 12.0 * DEG;
        p.arm_l.x = 19.5;
        p.arm_l.y = 19.5;
        p.arm_l.z = 10.5;
        p.arm_r.x = -19.5;
        p.arm_r.y = 19.5;
        p.arm_r.z = 10.5;
        p.leg_l.x = 8.0;
        p.leg_l.z = -2.5;
        p.leg_r.x = -8.0;
        p.leg_r.z = -2.5;
        p.tail.lift = 48.0 * DEG;
        p.tail.side = dir * 56.0 * DEG;
        p.tail.curl_side = dir * 36.0 * DEG;
        p.tail.wave = 0.44;
        p.eyes.happy = 1.0;
        p.mouth.grin = 0.85;
        p.fx.hearts = 1.0;
        p.fx.purr = 0.0;
        p.wings.flap = dir * 0.45;
        p
    };

    Seq::new(
        &[
            (0.00, false, p0),
            (0.14, false, wiggle(1.0)),
            (0.26, false, wiggle(-1.0)),
            (0.38, false, wiggle(1.0)),
            (0.50, false, wiggle(-1.0)),
            (0.62, false, wiggle(1.0)),
            (0.74, false, wiggle(-1.0)),
            (0.86, false, wiggle(0.8)),
            (1.00, false, p0),
        ],
        false,
        &[(ChannelGroup::Tail, 0.03)],
    )
}

fn build_belly_flutter_seq() -> Seq {
    // 3.1s horizontal user-facing belly flutter with NO Motion Lines & rapid lively tail wag!
    let p0 = rest();

    let flutter = |dir: f64| -> Pose {
        let mut p = rest();
        p.root.pivot_y = 22.0;
        p.root.roll = (82.0 + dir * 3.5) * DEG;
        p.root.pitch = -24.0 * DEG;
        p.root.y = -10.5;
        p.pelvis.y = 14.5;
        p.chest.y = 30.8;
        p.head.y = 50.0;
        p.head.z = 2.0;
        p.head.roll = (-8.0 + dir * 7.0) * DEG;
        p.head.pitch = 4.0 * DEG;
        p.arm_l.x = 22.0 + dir * 2.2;
        p.arm_l.y = 27.5 + dir * 5.0;
        p.arm_l.z = 13.5 + dir * 4.5;
        p.arm_r.x = -21.0 + dir * 2.2;
        p.arm_r.y = 28.5 - dir * 5.0;
        p.arm_r.z = 14.5 - dir * 4.5;
        p.leg_l.x = 9.0;
        p.leg_l.y = 3.5 + dir * 3.5;
        p.leg_l.z = 10.5 + dir * 5.2;
        p.leg_r.x = -9.0;
        p.leg_r.y = 3.5 - dir * 3.5;
        p.leg_r.z = 10.5 - dir * 5.2;
        p.ear_l.splay = 0.20 + dir * 0.08;
        p.ear_r.splay = 0.20 - dir * 0.08;
        p.tail.lift = 24.0 * DEG;
        p.tail.side = dir * 58.0 * DEG;
        p.tail.curl_side = dir * 36.0 * DEG;
        p.tail.wave = 0.45;
        p.eyes.happy = 1.0;
        p.mouth.grin = 1.0;
        p.fx.hearts = 1.0;
        p.fx.purr = 0.0;
        p.wings.spread = 0.88;
        p.wings.flap = dir * 0.55;
        p.shadow.scale = 1.32;
        p
    };

    Seq::new(
        &[
            (0.00, false, p0),
            (0.15, false, flutter(1.0)),
            (0.25, false, flutter(-1.0)),
            (0.35, false, flutter(1.0)),
            (0.45, false, flutter(-1.0)),
            (0.55, false, flutter(1.0)),
            (0.65, false, flutter(-1.0)),
            (0.75, false, flutter(1.0)),
            (0.85, false, flutter(-0.8)),
            (1.00, false, p0),
        ],
        false,
        &[(ChannelGroup::Tail, 0.02)],
    )
}

fn build_spin_fall_seq() -> Seq {
    // 4.4s SpinFall: 2 brisk one-foot dizzy spins (`2 * TAU`), then LONGER collapsed dizzy lie-down (`0.35..0.63`)
    // before rolling prone, standing up, and shaking head with both hands (도리도리)!
    let p0 = rest();

    let one_foot_spin = |yaw: f64, wobble: f64| -> Pose {
        let mut p = rest();
        p.root.yaw = yaw;
        p.root.roll = wobble * 12.0 * DEG;
        p.root.y = 2.0;
        p.pelvis.x = 2.5;
        p.chest.x = 2.0;
        p.head.roll = -wobble * 14.0 * DEG;
        p.arm_l.x = 23.0;
        p.arm_l.y = 34.0 + wobble * 4.0;
        p.arm_l.z = 3.0;
        p.arm_r.x = -23.0;
        p.arm_r.y = 34.0 - wobble * 4.0;
        p.arm_r.z = -3.0;
        p.leg_l.x = 3.2;
        p.leg_l.y = 0.0;
        p.leg_l.z = 0.0;
        p.leg_r.x = -9.5;
        p.leg_r.y = 9.5;
        p.leg_r.z = 6.0;
        p.tail.side = wobble * 36.0 * DEG;
        p.eyes.dizzy = 1.0;
        p.fx.stars = 0.7;
        p.wings.flap = wobble * 0.9;
        p
    };

    let fall_pose = |shiver: f64| -> Pose {
        let mut p = supine_base();
        p.root.yaw = 2.0 * TAU;
        p.root.roll = shiver * 3.5 * DEG;
        p.head.roll = -shiver * 5.0 * DEG;
        p.arm_l.x = 21.5;
        p.arm_l.y = 27.0 + shiver * 1.5;
        p.arm_l.z = 7.0;
        p.arm_r.x = -21.5;
        p.arm_r.y = 27.0 - shiver * 1.5;
        p.arm_r.z = 7.0;
        p.leg_l.y = 4.5 + shiver * 1.2;
        p.leg_l.z = -1.5;
        p.leg_r.y = 5.5 - shiver * 1.2;
        p.leg_r.z = -3.5;
        p.tail.side = shiver * 18.0 * DEG;
        p.eyes.dizzy = 1.0;
        p.fx.stars = 1.0;
        p
    };

    let mut p_prone_up = rest();
    p_prone_up.root.yaw = 2.0 * TAU;
    p_prone_up.root.pivot_y = 20.0;
    p_prone_up.root.pitch = 62.0 * DEG;
    p_prone_up.root.y = -7.0;
    p_prone_up.head.pitch = -38.0 * DEG;
    p_prone_up.arm_l.x = 13.5;
    p_prone_up.arm_l.y = 14.0;
    p_prone_up.arm_l.z = 16.0;
    p_prone_up.arm_r.x = -13.5;
    p_prone_up.arm_r.y = 14.0;
    p_prone_up.arm_r.z = 16.0;
    p_prone_up.eyes.squint = 1.0;
    p_prone_up.fx.stars = 0.85;

    let doridori = |head_yaw: f64, stars: f64| -> Pose {
        let mut p = rest();
        p.root.yaw = 2.0 * TAU;
        p.head.yaw = head_yaw;
        p.head.roll = -head_yaw * 0.35;
        p.arm_l.x = 24.5;
        p.arm_l.y = 52.0;
        p.arm_l.z = 7.5;
        p.arm_r.x = -24.5;
        p.arm_r.y = 52.0;
        p.arm_r.z = 7.5;
        p.tail.side = -head_yaw * 0.5;
        p.eyes.squint = 1.0;
        p.fx.stars = stars;
        p
    };

    let mut p_end = rest();
    p_end.root.yaw = 2.0 * TAU;

    Seq::new(
        &[
            (0.00, false, p0),
            (0.12, false, one_foot_spin(1.0 * TAU, 1.0)),
            (0.24, false, one_foot_spin(2.0 * TAU, -1.1)),
            (0.35, true, fall_pose(0.0)),
            (0.45, false, fall_pose(1.0)),
            (0.54, false, fall_pose(-1.0)),
            (0.63, false, fall_pose(0.3)),
            (0.72, false, p_prone_up),
            (0.80, false, doridori(-32.0 * DEG, 0.6)),
            (0.85, false, doridori(32.0 * DEG, 0.45)),
            (0.90, false, doridori(-28.0 * DEG, 0.28)),
            (0.94, false, doridori(22.0 * DEG, 0.12)),
            (1.00, false, p_end),
        ],
        false,
        &[(ChannelGroup::Tail, 0.04)],
    )
}

fn build_idle_sit_tilt_seq() -> Seq {
    // 7.6s seamless sitting head-tilt loop: gentler head tilt angle (±8.5°~9.5°) + crisp fast eye blinks + tail wag!
    let make = |roll_deg: f64,
                yaw_deg: f64,
                pitch_deg: f64,
                breath: f64,
                open: f64,
                happy: f64,
                ear_l: (f64, f64),
                ear_r: (f64, f64),
                tail_deg: f64|
     -> Pose {
        let mut p = seat_base();
        p.pelvis.y += breath * 0.35;
        p.chest.y += breath * 0.95;
        p.head.y += breath * 1.1;
        p.head.x = roll_deg * -0.05;
        p.head.roll = roll_deg * DEG;
        p.head.yaw = yaw_deg * DEG;
        p.head.pitch = pitch_deg * DEG;
        p.arm_l.y += breath * 0.6;
        p.arm_r.y += breath * 0.6;
        p.ear_l.pitch = ear_l.0;
        p.ear_l.splay = ear_l.1;
        p.ear_r.pitch = ear_r.0;
        p.ear_r.splay = ear_r.1;
        p.tail.side = tail_deg * DEG;
        p.tail.wave = 0.25;
        p.wings.flap = breath * 0.07;
        p.eyes.open = open;
        p.eyes.happy = happy;
        p
    };

    let p_start = make(0.0, 0.0, 0.0, 0.0, 1.0, 0.0, (0.0, 0.0), (0.0, 0.0), 0.0);
    let p_l1 = make(-8.5, -4.0, 1.0, 0.5, 1.0, 0.0, (-0.06, 0.06), (0.08, 0.0), -22.0);
    let p_l2 = make(-9.5, -4.8, 0.8, 1.0, 1.0, 0.0, (-0.10, 0.14), (0.06, 0.0), 20.0);
    // Crisp ~0.22s fast blink #1
    let p_lb0 = make(-8.2, -4.0, 0.8, 0.6, 1.0, 0.0, (-0.06, 0.05), (0.06, 0.0), -14.0);
    let p_lb1 = make(-8.0, -3.8, 0.8, 0.5, 0.04, 0.0, (-0.06, 0.05), (0.06, 0.0), -12.0);
    let p_lb2 = make(-7.8, -3.6, 0.8, 0.4, 1.0, 0.0, (-0.05, 0.04), (0.05, 0.0), -10.0);
    let p_mid = make(0.0, 0.0, -1.2, 0.0, 1.0, 0.0, (0.0, 0.0), (0.0, 0.0), 16.0);
    let p_r1 = make(8.5, 4.0, 1.0, 0.6, 1.0, 0.0, (0.08, 0.0), (-0.06, 0.06), -20.0);
    let p_r2 = make(9.5, 4.8, 0.5, 1.0, 1.0, 0.0, (0.06, 0.0), (-0.10, 0.14), 24.0);
    let p_up = make(3.0, 1.8, -5.0, 0.5, 1.0, 0.0, (-0.05, 0.05), (-0.05, 0.05), -16.0);
    // Crisp ~0.22s fast blink #2
    let p_eb0 = make(0.5, 0.3, -1.5, 0.25, 1.0, 0.0, (0.0, 0.0), (0.0, 0.0), 10.0);
    let p_eb1 = make(0.0, 0.0, -1.5, 0.20, 0.04, 0.0, (0.0, 0.0), (0.0, 0.0), 8.0);
    let p_eb2 = make(-0.5, -0.3, -1.0, 0.25, 1.0, 0.0, (0.0, 0.0), (0.0, 0.0), 6.0);
    let p_settle = make(-1.0, -0.6, 0.3, 0.35, 1.0, 0.0, (0.0, 0.0), (0.0, 0.0), -8.0);

    Seq::new(
        &[
            (0.000, false, p_start),
            (0.110, false, p_l1),
            (0.230, false, p_l2),
            (0.306, false, p_lb0),
            (0.320, false, p_lb1),
            (0.336, false, p_lb2),
            (0.420, false, p_mid),
            (0.540, false, p_r1),
            (0.660, false, p_r2),
            (0.760, false, p_up),
            (0.846, false, p_eb0),
            (0.860, false, p_eb1),
            (0.876, false, p_eb2),
            (0.935, false, p_settle),
            (1.000, false, p_start),
        ],
        true,
        &[(ChannelGroup::Tail, 0.05)],
    )
}

fn build_idle_sit_nod_seq() -> Seq {
    // 7.2s seamless sitting double-nod loop: sits quietly with gentle breathing, fast natural blinks,
    // gentle tail wag, and two crisp cute head nods (`끄덕, 끄덕!`)!
    let make = |pitch_deg: f64,
                head_dy: f64,
                head_dz: f64,
                chest_dy: f64,
                chest_dz: f64,
                breath: f64,
                open: f64,
                ear_pitch: f64,
                ear_splay: f64,
                tail_deg: f64|
     -> Pose {
        let mut p = seat_base();
        p.pelvis.y += breath * 0.35;
        p.chest.y += breath * 0.90 + chest_dy;
        p.chest.z += chest_dz;
        p.head.y += breath * 1.05 + head_dy;
        p.head.z += head_dz;
        p.head.pitch = pitch_deg * DEG;
        p.arm_l.y += breath * 0.55 + chest_dy * 0.4;
        p.arm_r.y += breath * 0.55 + chest_dy * 0.4;
        p.ear_l.pitch = ear_pitch;
        p.ear_l.splay = ear_splay;
        p.ear_r.pitch = ear_pitch;
        p.ear_r.splay = ear_splay;
        p.tail.side = tail_deg * DEG;
        p.tail.wave = 0.24;
        p.wings.flap = breath * 0.07;
        p.eyes.open = open;
        p
    };

    let p_start = make(0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0);
    let p_calm1 = make(-0.6, 0.0, 0.0, 0.0, 0.0, 0.85, 1.0, 0.0, 0.0, -14.0);
    // Crisp ~0.22s fast blink #1 while sitting quietly
    let p_b1a = make(0.0, 0.0, 0.0, 0.0, 0.0, 0.45, 1.0, 0.0, 0.0, 12.0);
    let p_b1b = make(0.2, 0.0, 0.0, 0.0, 0.0, 0.40, 0.04, 0.0, 0.0, 13.0);
    let p_b1c = make(0.0, 0.0, 0.0, 0.0, 0.0, 0.38, 1.0, 0.0, 0.0, 11.0);
    // Quiet anticipation right before the double nod
    let p_pre = make(-2.8, 0.35, -0.2, 0.15, 0.0, 0.20, 1.0, 0.06, 0.0, -10.0);
    // Nod #1 down -> up
    let p_nod1_dn = make(20.0, -1.0, 1.45, -0.45, 0.55, 0.10, 1.0, -0.15, 0.06, 14.0);
    let p_nod1_up = make(-3.2, 0.35, -0.2, 0.15, 0.0, 0.25, 1.0, 0.10, 0.0, -8.0);
    // Nod #2 down -> upright settle
    let p_nod2_dn = make(22.5, -1.15, 1.65, -0.50, 0.65, 0.10, 1.0, -0.18, 0.08, 18.0);
    let p_nod2_up = make(-1.8, 0.20, -0.1, 0.10, 0.0, 0.30, 1.0, 0.08, 0.0, -10.0);
    // Quiet sitting calm exhale
    let p_calm2 = make(0.4, 0.0, 0.0, 0.0, 0.0, 0.80, 1.0, 0.0, 0.0, 14.0);
    // Crisp ~0.22s fast blink #2
    let p_b2a = make(0.0, 0.0, 0.0, 0.0, 0.0, 0.40, 1.0, 0.0, 0.0, -12.0);
    let p_b2b = make(0.2, 0.0, 0.0, 0.0, 0.0, 0.35, 0.04, 0.0, 0.0, -13.0);
    let p_b2c = make(0.0, 0.0, 0.0, 0.0, 0.0, 0.32, 1.0, 0.0, 0.0, -11.0);
    let p_settle = make(0.2, 0.0, 0.0, 0.0, 0.0, 0.35, 1.0, 0.0, 0.0, 8.0);

    Seq::new(
        &[
            (0.000, false, p_start),
            (0.150, false, p_calm1),
            (0.246, false, p_b1a),
            (0.260, false, p_b1b),
            (0.276, false, p_b1c),
            (0.375, false, p_pre),
            (0.422, false, p_nod1_dn),
            (0.468, false, p_nod1_up),
            (0.515, false, p_nod2_dn),
            (0.570, false, p_nod2_up),
            (0.680, false, p_calm2),
            (0.786, false, p_b2a),
            (0.800, false, p_b2b),
            (0.816, false, p_b2c),
            (0.910, false, p_settle),
            (1.000, false, p_start),
        ],
        true,
        &[(ChannelGroup::Tail, 0.05)],
    )
}

fn build_idle_hug_knees_seq() -> Seq {
    // 7.2s cozy knee-hug rocking loop: FIXED smiling `:D` expression + crisp fast blinks + lively tail wag!
    let rock = |pitch_deg: f64, head_roll: f64, open: f64, breath: f64, tail_deg: f64| -> Pose {
        let back = (-pitch_deg).max(0.0) / 22.0;
        let mut p = seat_base();
        p.root.pivot_y = 9.0;
        p.root.pitch = pitch_deg * DEG;
        p.pelvis.y = 8.4 + breath * 0.3;
        p.chest.y = 22.8 + breath * 0.8;
        p.chest.z = 2.2;
        p.head.y = 41.2 + breath * 0.9;
        p.head.z = 3.8;
        p.head.pitch = 7.5 * DEG - pitch_deg * 0.34 * DEG;
        p.head.roll = head_roll * DEG;
        p.leg_l.x = 5.4;
        p.leg_l.y = 5.2 + back * 2.4;
        p.leg_l.z = 11.2 + back * 1.4;
        p.leg_r.x = -5.4;
        p.leg_r.y = 5.2 + back * 2.4;
        p.leg_r.z = 11.2 + back * 1.4;
        p.arm_l.x = 9.6;
        p.arm_l.y = 14.0 + back * 1.2;
        p.arm_l.z = 14.5;
        p.arm_r.x = -9.6;
        p.arm_r.y = 14.0 + back * 1.2;
        p.arm_r.z = 14.5;
        p.ear_l.pitch = -0.05 + back * 0.14;
        p.ear_r.pitch = -0.05 + back * 0.14;
        p.tail.lift = (20.0 + back * 18.0) * DEG;
        p.tail.side = tail_deg * DEG;
        p.tail.wave = 0.25;
        p.wings.spread = 0.72;
        p.wings.flap = -0.22 + back * 0.18;
        p.eyes.open = open;
        p.eyes.happy = 0.0;
        p.mouth.grin = 0.92;
        p
    };

    let p_base = rock(4.0, 0.0, 1.0, 0.0, 0.0);
    let p_sm_back = rock(-14.0, -3.5, 1.0, 0.5, -22.0);
    // Crisp ~0.21s fast blink #1
    let p_b1a = rock(4.5, -2.0, 1.0, 0.2, 16.0);
    let p_b1b = rock(4.8, -2.0, 0.04, 0.2, 18.0);
    let p_b1c = rock(4.6, -2.0, 1.0, 0.2, 16.0);
    let p_pause = rock(3.5, -6.5, 1.0, 0.8, -20.0);
    let p_wind = rock(7.0, 2.0, 1.0, 0.3, 18.0);
    let p_big_back = rock(-22.0, 4.5, 1.0, 1.0, -26.0);
    let p_rebound = rock(6.0, 2.5, 1.0, 0.4, 22.0);
    // Crisp ~0.21s fast blink #2
    let p_b2a = rock(-9.5, -2.2, 1.0, 0.5, -16.0);
    let p_b2b = rock(-10.5, -2.5, 0.04, 0.5, -18.0);
    let p_b2c = rock(-9.5, -2.2, 1.0, 0.5, -15.0);
    let p_settle = rock(4.5, -1.0, 1.0, 0.2, 14.0);

    Seq::new(
        &[
            (0.000, false, p_base),
            (0.120, false, p_sm_back),
            (0.226, false, p_b1a),
            (0.240, false, p_b1b),
            (0.256, false, p_b1c),
            (0.360, false, p_pause),
            (0.470, false, p_wind),
            (0.590, false, p_big_back),
            (0.710, false, p_rebound),
            (0.806, false, p_b2a),
            (0.820, false, p_b2b),
            (0.836, false, p_b2c),
            (0.920, false, p_settle),
            (1.000, false, p_base),
        ],
        true,
        &[(ChannelGroup::Head, 0.04), (ChannelGroup::Tail, 0.05)],
    )
}

fn build_lie_side_seq() -> Seq {
    // 10.9s cozy centered in-place `LieSide` loop (controller walks on foot to the upper-right lie-spot
    // and pivots feet to `yaw = -0.46` BEFORE gently lowering straight down in-place — zero sliding!):
    // Includes a ~3.5s side-glance inserted right at 6.17s (6.17s -> 9.67s) with a relaxed blink before looking back!
    let lounge_look = |breath: f64,
                       open: f64,
                       ear_flick: f64,
                       tail_deg: f64,
                       head_yaw_deg: f64,
                       head_pitch_deg: f64,
                       look_x: f64|
     -> Pose {
        let mut p = rest();
        p.root.pivot_y = 22.65;
        p.root.roll = 70.0 * DEG;
        p.root.pitch = -45.0 * DEG;
        p.root.x = 0.0;
        p.root.y = -11.281;
        p.root.z = 0.0;
        p.pelvis.y = 14.5 + breath * 0.35;
        p.chest.y = 30.8 + breath * 0.75;
        p.head.y = 50.0 + breath * 0.5;
        p.head.z = 2.0;
        p.head.yaw = head_yaw_deg * DEG;
        p.head.roll = -8.0 * DEG;
        p.head.pitch = head_pitch_deg * DEG;
        // Relaxed resting arms & legs (preserving user-tuned lieSide proportions!)
        p.arm_l.x = 18.5;
        p.arm_l.y = 17.5;
        p.arm_l.z = 6.5;
        p.arm_r.x = -17.5;
        p.arm_r.y = 23.0 + breath * 0.5;
        p.arm_r.z = 6.0;
        p.leg_l.x = 7.4;
        p.leg_l.y = 2.0;
        p.leg_l.z = -6.5;
        p.leg_r.x = -7.0;
        p.leg_r.y = 1.5;
        p.leg_r.z = -2.0;
        let glance_k = (head_yaw_deg / 25.0).clamp(0.0, 1.0);
        p.ear_l.pitch = ear_flick * 0.14 + glance_k * 0.04;
        p.ear_l.splay = ear_flick * 0.22 + glance_k * 0.05;
        p.ear_r.pitch = 0.04 + glance_k * 0.04;
        p.tail.lift = 18.0 * DEG;
        p.tail.side = tail_deg * DEG;
        p.tail.wave = 0.22;
        p.wings.spread = 0.54;
        p.wings.flap = -0.36 + breath * 0.05;
        p.wings.pitch = 0.35;
        p.eyes.open = open;
        p.eyes.look_x = look_x;
        p.shadow.scale = 1.30;
        p
    };
    let lounge = |breath: f64, open: f64, ear_flick: f64, tail_deg: f64| -> Pose {
        lounge_look(breath, open, ear_flick, tail_deg, 0.0, 4.0, 0.0)
    };

    const DUR: f64 = 10.9;
    let p0 = lounge(0.0, 1.0, 0.0, 0.0);
    let p_in1 = lounge(0.9, 1.0, 0.0, 20.0);
    let p_b1a = lounge(0.5, 1.0, 0.0, -14.0);
    let p_b1b = lounge(0.45, 0.04, 0.0, -16.0);
    let p_b1c = lounge(0.4, 1.0, 0.0, -14.0);
    let p_ear = lounge(0.8, 1.0, 1.0, 22.0);
    let p_mid = lounge(0.15, 1.0, 0.0, -18.0);
    let p_in2 = lounge(0.95, 1.0, 0.0, 18.0);
    let p_b2a = lounge(0.55, 1.0, 0.0, -12.0);
    let p_b2b = lounge(0.50, 0.04, 0.0, -14.0);
    let p_b2c = lounge(0.45, 1.0, 0.0, -12.0);
    // Inserted 3.50s side-glance segment right at 6.17s -> 9.67s!
    let p_g_start = lounge(0.35, 1.0, 0.0, 0.0);
    let p_g_in = lounge_look(0.65, 1.0, 0.0, 16.0, 24.0, 30.0, 0.45);
    let p_g_hold = lounge_look(0.90, 1.0, 0.0, -14.0, 26.0, 31.0, 0.48);
    let p_g_ba = lounge_look(0.65, 1.0, 0.0, 10.0, 25.0, 30.0, 0.45);
    let p_g_bb = lounge_look(0.60, 0.04, 0.0, 12.0, 25.0, 30.0, 0.45);
    let p_g_bc = lounge_look(0.55, 1.0, 0.0, 10.0, 25.0, 30.0, 0.45);
    let p_g_out = lounge_look(0.45, 1.0, 0.0, -12.0, 24.0, 29.0, 0.42);
    let p_g_end = lounge(0.30, 1.0, 0.0, 6.0);
    // Original final blink shifted by +3.50s
    let p_b3a = lounge(0.25, 1.0, 0.0, 12.0);
    let p_b3b = lounge(0.22, 0.04, 0.0, 10.0);
    let p_b3c = lounge(0.20, 1.0, 0.0, 8.0);

    Seq::new(
        &[
            (0.00 / DUR, false, p0),
            (1.036 / DUR, false, p_in1),
            (1.9684 / DUR, false, p_b1a),
            (2.072 / DUR, false, p_b1b),
            (2.1882 / DUR, false, p_b1c),
            (3.108 / DUR, false, p_ear),
            (3.996 / DUR, false, p_mid),
            (4.884 / DUR, false, p_in2),
            (5.5204 / DUR, false, p_b2a),
            (5.624 / DUR, false, p_b2b),
            (5.7424 / DUR, false, p_b2c),
            (6.17 / DUR, false, p_g_start),
            (6.72 / DUR, false, p_g_in),
            (7.60 / DUR, false, p_g_hold),
            (8.12 / DUR, false, p_g_ba),
            (8.22 / DUR, false, p_g_bb),
            (8.34 / DUR, false, p_g_bc),
            (9.07 / DUR, false, p_g_out),
            (9.67 / DUR, false, p_g_end),
            (10.0564 / DUR, false, p_b3a),
            (10.160 / DUR, false, p_b3b),
            (10.2784 / DUR, false, p_b3c),
            (1.000, false, p0),
        ],
        true,
        &[(ChannelGroup::Tail, 0.05)],
    )
}

fn build_snow_angel_seq() -> Seq {
    // 7.2s dreamy sky-facing `SnowAngel` loop starting from the exact `LieSide` ground/pivot setup,
    // rolling face & belly skyward (`roll ~79°`, `pitch ~-65°`), and slowly sweeping/flapping arms
    // and legs through wide snow-angel fan arcs with gentle skyward `+Z` lift so every sweep reads
    // unmistakably at the 22° desktop camera angle!
    let angel = |s: f64, open: f64, head_sway: f64, breath: f64| -> Pose {
        let mut p = rest();
        p.root.pivot_y = 22.65;
        p.root.roll = (78.0 + s * 2.5) * DEG;
        p.root.pitch = (-64.0 - s * 3.0) * DEG;
        p.root.x = 0.0;
        p.root.y = -11.3;
        p.root.z = 0.0;

        p.pelvis.y = 14.5 + breath * 0.35;
        p.chest.y = 30.8 + breath * 0.65;
        p.head.y = 50.0 + breath * 0.50;
        p.head.z = 1.8;
        p.head.yaw = (head_sway * 7.5) * DEG;
        p.head.roll = (-4.0 + head_sway * 6.0) * DEG;
        p.head.pitch = 6.0 * DEG;

        // Wide circular snow-angel arm fan sweep around shoulders `(±10.5, 30.5)` at plush radius `15.2`
        // + airy mid-stroke skyward `+Z` flutter so both near & far paws clearly flap on screen!
        let a_ang = (-68.0 + s * 134.0) * DEG;
        let ax = 10.5 + 15.2 * a_ang.cos();
        let ay = 30.5 + 15.2 * a_ang.sin();
        let az = 3.0 + (s * PI).sin() * 7.0 + s * 3.0;
        p.arm_l.x = ax;
        p.arm_l.y = ay;
        p.arm_l.z = az;
        p.arm_r.x = -ax;
        p.arm_r.y = ay;
        p.arm_r.z = az;

        // Wide synchronized snow-angel V-sweep around hips `(±6.4, 12.3)` at natural radius `13.4`
        // (`<= LEG_THIGH + LEG_SHIN = 15.6` -> zero leg overstretch!) + gentle skyward `+Z` lift!
        let l_ang = (-2.0 + s * 62.0) * DEG;
        let lx = 6.4 + 13.4 * l_ang.sin();
        let ly = 12.3 - 13.4 * l_ang.cos();
        let lz = 1.5 + (s * PI).sin() * 6.5 + s * 3.0;
        p.leg_l.x = lx;
        p.leg_l.y = ly;
        p.leg_l.z = lz;
        p.leg_r.x = -lx;
        p.leg_r.y = ly;
        p.leg_r.z = lz;

        p.ear_l.splay = 0.06 + s * 0.16;
        p.ear_r.splay = 0.06 + s * 0.16;
        p.ear_l.pitch = -0.04 + s * 0.10;
        p.ear_r.pitch = -0.04 + s * 0.10;
        p.tail.lift = (16.0 + s * 12.0) * DEG;
        p.tail.side = head_sway * 28.0 * DEG;
        p.tail.wave = 0.26;
        p.wings.spread = 0.56 + s * 0.36;
        p.wings.flap = -0.28 + s * 0.48;
        p.wings.pitch = 0.25;
        p.eyes.open = open;
        p.eyes.look_y = -0.15;
        p.shadow.scale = 1.32 + s * 0.08;
        p
    };

    const DUR: f64 = 7.2;
    let p0 = angel(0.0, 1.0, 0.0, 0.0);
    // Cycle 1 (0.0s -> 2.4s)
    let c1_up = angel(0.5, 1.0, 0.45, 0.5);
    let c1_hi = angel(1.0, 1.0, 0.85, 1.0);
    let c1_dn = angel(0.5, 1.0, 0.25, 0.5);
    let c1_lo = angel(0.0, 1.0, -0.35, 0.05);
    // Cycle 2 (2.4s -> 4.8s) with relaxed blink near 2.9s
    let c2_ba = angel(0.42, 1.0, -0.55, 0.42);
    let c2_bb = angel(0.50, 0.04, -0.60, 0.50);
    let c2_bc = angel(0.58, 1.0, -0.65, 0.58);
    let c2_hi = angel(1.0, 1.0, -0.85, 1.0);
    let c2_dn = angel(0.5, 1.0, -0.25, 0.5);
    let c2_lo = angel(0.0, 1.0, 0.35, 0.05);
    // Cycle 3 (4.8s -> 7.2s) with relaxed blink near 6.3s
    let c3_up = angel(0.5, 1.0, 0.60, 0.5);
    let c3_hi = angel(1.0, 1.0, 0.75, 1.0);
    let c3_ba = angel(0.58, 1.0, 0.35, 0.58);
    let c3_bb = angel(0.50, 0.04, 0.25, 0.50);
    let c3_bc = angel(0.42, 1.0, 0.15, 0.42);

    Seq::new(
        &[
            (0.00 / DUR, false, p0),
            (0.60 / DUR, false, c1_up),
            (1.20 / DUR, false, c1_hi),
            (1.80 / DUR, false, c1_dn),
            (2.40 / DUR, false, c1_lo),
            (2.88 / DUR, false, c2_ba),
            (2.98 / DUR, false, c2_bb),
            (3.10 / DUR, false, c2_bc),
            (3.60 / DUR, false, c2_hi),
            (4.20 / DUR, false, c2_dn),
            (4.80 / DUR, false, c2_lo),
            (5.40 / DUR, false, c3_up),
            (6.00 / DUR, false, c3_hi),
            (6.48 / DUR, false, c3_ba),
            (6.58 / DUR, false, c3_bb),
            (6.70 / DUR, false, c3_bc),
            (1.000, false, p0),
        ],
        true,
        &[(ChannelGroup::Tail, 0.05)],
    )
}

fn build_idle_prone_kick_seq() -> Seq {
    // 7.2s centered in-place playful prone leg-kick loop (controller walks on foot to the upper-right prone-spot
    // BEFORE gently lying flat in-place on the belly — zero sliding!):
    let kick = |kl: f64, kr: f64, roll_deg: f64, open: f64, breath: f64| -> Pose {
        let mut p = rest();
        p.root.pivot_y = 22.1;
        p.root.pitch = 86.0 * DEG;
        p.root.y = -13.59;
        p.pelvis.y = 14.0 + breath * 0.3;
        p.pelvis.z = 0.0;
        p.chest.y = 30.0 + breath * 0.5;
        p.chest.z = 0.0;
        p.head.y = 46.8 + breath * 0.6;
        p.head.z = -9.0;
        p.head.pitch = -78.0 * DEG;
        p.head.roll = roll_deg * DEG;
        // Both arms emerge cleanly forward underneath the head/chin onto the floor!
        p.arm_l.x = 10.5;
        p.arm_l.y = 65.5 + breath * 0.5;
        p.arm_l.z = 8.6;
        p.arm_r.x = -10.5;
        p.arm_r.y = 65.5 + breath * 0.5;
        p.arm_r.z = 8.6;
        // Wide playful leg swing behind!
        p.leg_l.x = 7.4;
        p.leg_l.y = 0.0;
        p.leg_l.z = 1.0 - kl * 17.5;
        p.leg_r.x = -7.4;
        p.leg_r.y = 0.0;
        p.leg_r.z = 1.0 - kr * 17.5;
        p.ear_l.pitch = -0.04 + kl * 0.12;
        p.ear_r.pitch = -0.04 + kr * 0.12;
        p.tail.lift = (32.0 + (kl + kr) * 8.0) * DEG;
        p.tail.side = (kl - kr) * 32.0 * DEG;
        p.tail.wave = 0.25;
        p.wings.spread = 0.50;
        p.wings.flap = -0.38 + (kl + kr) * 0.14;
        p.wings.pitch = 0.58;
        // Fixed default neutral expression (only eyes blink cleanly!)
        p.eyes.open = open;
        p.eyes.happy = 0.0;
        p.mouth.grin = 0.0;
        p.shadow.scale = 1.24;
        p
    };

    let p0 = kick(0.85, 0.10, 5.0, 1.0, 0.2);
    let p1 = kick(0.10, 0.85, -5.0, 1.0, 0.6);
    let p2 = kick(0.90, 0.10, 5.5, 1.0, 0.9);
    let p3a = kick(0.32, 0.70, -4.0, 1.0, 0.55);
    let p3b = kick(0.25, 0.75, -4.5, 0.04, 0.50);
    let p3c = kick(0.30, 0.70, -4.0, 1.0, 0.52);
    let p4 = kick(0.85, 0.15, 4.8, 1.0, 0.7);
    let p_both = kick(0.95, 0.95, 0.0, 1.0, 1.0);
    let p_drop = kick(0.15, 0.20, -2.5, 1.0, 0.3);
    let p5 = kick(0.10, 0.88, -5.5, 1.0, 0.6);
    let p6a = kick(0.65, 0.30, 3.5, 1.0, 0.45);
    let p6b = kick(0.70, 0.25, 4.0, 0.04, 0.40);
    let p6c = kick(0.62, 0.32, 3.2, 1.0, 0.42);
    let p7 = kick(0.20, 0.75, -3.8, 1.0, 0.5);

    Seq::new(
        &[
            (0.000, false, p0),
            (0.110, false, p1),
            (0.220, false, p2),
            (0.326, false, p3a),
            (0.340, false, p3b),
            (0.356, false, p3c),
            (0.450, false, p4),
            (0.560, false, p_both),
            (0.660, false, p_drop),
            (0.750, false, p5),
            (0.826, false, p6a),
            (0.840, false, p6b),
            (0.856, false, p6c),
            (0.925, false, p7),
            (1.000, false, p0),
        ],
        true,
        &[(ChannelGroup::Tail, 0.04)],
    )
}

fn build_idle_stretch_seq() -> Seq {
    // 4.6s stretch + yawn cycle with arms spread noticeably WIDER to both sides!
    let p0 = rest();

    let mut p_dip = rest();
    p_dip.root.squash = 0.92;
    p_dip.pelvis.y = 13.8;
    p_dip.chest.y = 28.8;
    p_dip.head.y = 47.8;
    p_dip.head.pitch = 6.0 * DEG;
    p_dip.arm_l.y = 23.0;
    p_dip.arm_r.y = 23.0;
    p_dip.tail.side = -18.0 * DEG;

    let mut p_high = rest();
    p_high.root.squash = 1.11;
    p_high.root.pitch = -8.5 * DEG;
    p_high.pelvis.y = 16.5;
    p_high.chest.y = 33.8;
    p_high.head.y = 53.0;
    p_high.head.pitch = -16.0 * DEG;
    // Wide open Y-stretch arms spread generously out to both sides AND clear above/in front of ears!
    p_high.arm_l.x = 34.0;
    p_high.arm_l.y = 60.0;
    p_high.arm_l.z = 15.5;
    p_high.arm_r.x = -34.0;
    p_high.arm_r.y = 60.0;
    p_high.arm_r.z = 15.5;
    p_high.ear_l.pitch = 0.16;
    p_high.ear_r.pitch = 0.16;
    p_high.ear_l.splay = -0.18;
    p_high.ear_r.splay = -0.18;
    p_high.tail.side = 24.0 * DEG;
    p_high.wings.spread = 1.28;
    p_high.wings.flap = 0.58;
    p_high.eyes.squint = 0.95;
    p_high.mouth.open = 1.0;
    p_high.fx.yawn = 1.0;

    let mut p_yawn_l = p_high;
    p_yawn_l.head.roll = -6.5 * DEG;
    p_yawn_l.arm_l.x = 37.5;
    p_yawn_l.arm_l.y = 62.0;
    p_yawn_l.arm_r.x = -36.5;
    p_yawn_l.arm_r.y = 60.5;
    p_yawn_l.tail.side = -22.0 * DEG;
    p_yawn_l.fx.yawn = 0.95;

    let mut p_yawn_r = p_high;
    p_yawn_r.head.roll = 6.5 * DEG;
    p_yawn_r.arm_l.x = 36.5;
    p_yawn_r.arm_l.y = 60.5;
    p_yawn_r.arm_r.x = -37.5;
    p_yawn_r.arm_r.y = 62.0;
    p_yawn_r.tail.side = 22.0 * DEG;
    p_yawn_r.fx.yawn = 0.75;

    let mut p_exhale = rest();
    p_exhale.root.squash = 0.95;
    p_exhale.head.pitch = 6.0 * DEG;
    p_exhale.arm_l.y = 21.5;
    p_exhale.arm_r.y = 21.5;
    p_exhale.tail.side = -14.0 * DEG;
    p_exhale.eyes.happy = 0.75;
    p_exhale.mouth.grin = 0.65;

    let mut p_blink = rest();
    p_blink.eyes.open = 0.05;

    Seq::new(
        &[
            (0.00, false, p0),
            (0.11, false, p_dip),
            (0.26, false, p_high),
            (0.45, false, p_yawn_l),
            (0.62, false, p_yawn_r),
            (0.79, false, p_exhale),
            (0.90, false, p_blink),
            (1.00, false, p0),
        ],
        false,
        &[(ChannelGroup::Tail, 0.05)],
    )
}

fn build_idle_scratch_seq() -> Seq {
    // 4.2s head-scratch cycle with lively FLAPPING of the scratched right ear (`ear_r`) on every stroke!
    let p0 = rest();

    let scratch = |up: f64| -> Pose {
        let mut p = rest();
        p.head.roll = 14.5 * DEG;
        p.head.yaw = -8.0 * DEG;
        // Scratched right ear dynamically flaps & flares unmistakably on every scratch stroke!
        p.ear_r.pitch = 0.15 - up * 0.65;
        p.ear_r.splay = 0.30 + up * 0.65;
        p.ear_l.splay = 0.06 + up * 0.08;
        p.arm_r.x = -19.5 + up * 2.5;
        p.arm_r.y = 48.0 + up * 5.0;
        p.arm_r.z = 9.2;
        p.arm_l.x = 20.5;
        p.arm_l.y = 20.0;
        p.eyes.squint = 0.85;
        p.tail.side = up * 22.0 * DEG;
        p.tail.wave = 0.24;
        p
    };

    let mut p_shake = rest();
    p_shake.head.roll = -9.0 * DEG;
    p_shake.ear_l.splay = 0.24;
    p_shake.ear_r.splay = 0.34;
    p_shake.ear_r.pitch = -0.20;
    p_shake.tail.side = -20.0 * DEG;
    p_shake.eyes.open = 0.08;

    Seq::new(
        &[
            (0.00, false, p0),
            (0.15, false, scratch(-1.0)),
            (0.27, false, scratch(1.0)),
            (0.39, false, scratch(-1.0)),
            (0.51, false, scratch(1.0)),
            (0.63, false, scratch(-1.0)),
            (0.75, false, scratch(0.8)),
            (0.88, false, p_shake),
            (1.00, false, p0),
        ],
        false,
        &[(ChannelGroup::Tail, 0.04)],
    )
}

pub struct BuddyClips {
    punch_left: Seq,
    punch_right: Seq,
    punch_both: Seq,
    toy_kick: Seq,
    rim_kick: Seq,
    gentle_spin: Seq,
    butt_wiggle: Seq,
    belly_flutter: Seq,
    spin_fall: Seq,
    idle_sit_tilt: Seq,
    idle_sit_nod: Seq,
    idle_hug_knees: Seq,
    lie_side: Seq,
    snow_angel: Seq,
    idle_prone_kick: Seq,
    idle_stretch: Seq,
    idle_scratch: Seq,
    custom_seqs: [Option<(Seq, f64, bool)>; 28],
    pub idle0: Pose,
}

impl BuddyClips {
    pub fn new() -> Self {
        let punch_left = build_punch_left_seq();
        let pl_custom =
            punch_left.to_custom_clip(ClipId::PunchLeft, ClipId::PunchLeft.meta().duration);
        let pr_keys: Vec<(f64, bool, Pose)> = pl_custom
            .keyframes
            .iter()
            .map(|k| (k.t, k.hit, mirror_pose_x(k.pose)))
            .collect();
        let punch_right = Seq::new(&pr_keys, false, &pl_custom.lags);

        let mut clips = Self {
            punch_left,
            punch_right,
            punch_both: build_punch_both_seq(),
            toy_kick: build_toy_kick_seq(),
            rim_kick: build_rim_kick_seq(),
            gentle_spin: build_gentle_spin_seq(),
            butt_wiggle: build_butt_wiggle_seq(),
            belly_flutter: build_belly_flutter_seq(),
            spin_fall: build_spin_fall_seq(),
            idle_sit_tilt: build_idle_sit_tilt_seq(),
            idle_sit_nod: build_idle_sit_nod_seq(),
            idle_hug_knees: build_idle_hug_knees_seq(),
            lie_side: build_lie_side_seq(),
            snow_angel: build_snow_angel_seq(),
            idle_prone_kick: build_idle_prone_kick_seq(),
            idle_stretch: build_idle_stretch_seq(),
            idle_scratch: build_idle_scratch_seq(),
            custom_seqs: std::array::from_fn(|_| None),
            idle0: rest(),
        };
        clips.idle0 = clips.pose(ClipId::Idle, 0.0, 0.0);
        clips
    }

    pub fn apply_custom_pack(&mut self, pack: &CustomAnimPack) {
        self.custom_seqs = std::array::from_fn(|_| None);
        for c in &pack.clips {
            let keys: Vec<(f64, bool, Pose)> =
                c.keyframes.iter().map(|k| (k.t, k.hit, k.pose)).collect();
            let seq = Seq::new(&keys, c.looped, &c.lags);
            self.custom_seqs[c.id as usize] = Some((seq, c.duration, c.looped));
        }
        self.idle0 = self.pose(ClipId::Idle, 0.0, 0.0);
    }

    pub fn clip_duration(&self, id: ClipId) -> f64 {
        if let Some((_, dur, _)) = &self.custom_seqs[id as usize] {
            *dur
        } else {
            id.meta().duration
        }
    }

    pub fn clip_looped(&self, id: ClipId) -> bool {
        if let Some((_, _, lp)) = &self.custom_seqs[id as usize] {
            *lp
        } else {
            id.meta().looped
        }
    }

    pub fn has_override(&self, id: ClipId) -> bool {
        self.custom_seqs[id as usize].is_some()
    }

    pub fn eval_custom_clip(clip: &CustomClip, t: f64) -> Pose {
        let keys: Vec<(f64, bool, Pose)> =
            clip.keyframes.iter().map(|k| (k.t, k.hit, k.pose)).collect();
        let seq = Seq::new(&keys, clip.looped, &clip.lags);
        let mut p = seq.eval(t);
        if p.eyes.dizzy > 0.01 && p.eyes.phase == 0.0 {
            p.eyes.phase = t * 6.0 * TAU;
        }
        p
    }

    pub fn export_builtin_clip(&self, id: ClipId) -> CustomClip {
        let meta = id.meta();
        let seq_opt: Option<&Seq> = match id {
            ClipId::PunchLeft => Some(&self.punch_left),
            ClipId::PunchRight => Some(&self.punch_right),
            ClipId::PunchBoth => Some(&self.punch_both),
            ClipId::ToyKick => Some(&self.toy_kick),
            ClipId::RimKick => Some(&self.rim_kick),
            ClipId::GentleSpin => Some(&self.gentle_spin),
            ClipId::ButtWiggle => Some(&self.butt_wiggle),
            ClipId::BellyFlutter => Some(&self.belly_flutter),
            ClipId::SpinFall => Some(&self.spin_fall),
            ClipId::IdleSitTilt => Some(&self.idle_sit_tilt),
            ClipId::IdleSitNod => Some(&self.idle_sit_nod),
            ClipId::IdleHugKnees => Some(&self.idle_hug_knees),
            ClipId::LieSide => Some(&self.lie_side),
            ClipId::SnowAngel => Some(&self.snow_angel),
            ClipId::IdleProneKick => Some(&self.idle_prone_kick),
            ClipId::IdleStretch => Some(&self.idle_stretch),
            ClipId::IdleScratch => Some(&self.idle_scratch),
            _ => None,
        };
        if let Some(s) = seq_opt {
            return s.to_custom_clip(id, meta.duration);
        }
        let steps = 8usize;
        let mut kfs = Vec::with_capacity(steps + 1);
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            // For Roll, evaluate `t = 1.0` directly at the final keyframe so `root.pitch` completes
            // a full 360° (`TAU`) forward rotation instead of snapping backwards to 0°!
            let eval_t = if meta.looped && i == steps && id != ClipId::Roll {
                0.0
            } else {
                t
            };
            let p = self.builtin_pose(id, eval_t);
            kfs.push(CustomKeyframe { t, hit: false, pose: p });
        }
        CustomClip {
            id,
            duration: meta.duration,
            looped: meta.looped,
            keyframes: kfs,
            lags: Vec::new(),
        }
    }

    pub fn builtin_pose(&self, id: ClipId, t: f64) -> Pose {
        match id {
            ClipId::Idle => eval_idle(t),
            ClipId::Walk => eval_walk(t),
            ClipId::Run => eval_run(t),
            ClipId::Fly => eval_fly(t),
            ClipId::Sit => eval_sit(t),
            ClipId::Loading => eval_loading(t),
            ClipId::Sleep => eval_sleep(t),
            ClipId::PunchLeft => self.punch_left.eval(t),
            ClipId::PunchRight => self.punch_right.eval(t),
            ClipId::PunchBoth => self.punch_both.eval(t),
            ClipId::DragPush => eval_drag_push(t),
            ClipId::ToyPush => eval_toy_push(t),
            ClipId::ToyKick => self.toy_kick.eval(t),
            ClipId::RimKick => self.rim_kick.eval(t),
            ClipId::Roll => eval_roll(t),
            ClipId::GentleSpin => self.gentle_spin.eval(t),
            ClipId::ButtWiggle => self.butt_wiggle.eval(t),
            ClipId::BellyFlutter => self.belly_flutter.eval(t),
            ClipId::SpinFall => self.spin_fall.eval(t),
            ClipId::IdleSitTilt => self.idle_sit_tilt.eval(t),
            ClipId::IdleSitNod => self.idle_sit_nod.eval(t),
            ClipId::IdleHugKnees => self.idle_hug_knees.eval(t),
            ClipId::LieSide => self.lie_side.eval(t),
            ClipId::SnowAngel => self.snow_angel.eval(t),
            ClipId::IdleProneKick => self.idle_prone_kick.eval(t),
            ClipId::IdleStretch => self.idle_stretch.eval(t),
            ClipId::IdleScratch => self.idle_scratch.eval(t),
            ClipId::Meow => meow_at(t, 1.0),
        }
    }

    pub fn pose(&self, id: ClipId, t: f64, yaw_base: f64) -> Pose {
        let mut p = if let Some((seq, _, _)) = &self.custom_seqs[id as usize] {
            seq.eval(t)
        } else {
            self.builtin_pose(id, t)
        };
        p.root.yaw += yaw_base;
        p.fx.phase = t;
        if p.eyes.dizzy > 0.01 && p.eyes.phase == 0.0 {
            p.eyes.phase = t * 6.0 * TAU;
        }
        p
    }
}

impl Default for BuddyClips {
    fn default() -> Self {
        Self::new()
    }
}

pub fn blend_pose(a: &Pose, b: &Pose, t: f64) -> Pose {
    lerp(a, b, clamp01(t))
}
