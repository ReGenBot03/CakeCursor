use std::f64::consts::PI;

pub const DEG: f64 = PI / 180.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RootPose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
    pub pivot_y: f64,
    pub squash: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TorsoPose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub roll: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeadPose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub yaw: f64,
    pub pitch: f64,
    pub roll: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EarPose {
    pub pitch: f64,
    pub splay: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LimbPose {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub curl: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TailPose {
    pub lift: f64,
    pub side: f64,
    pub curl_up: f64,
    pub curl_side: f64,
    pub wave: f64,
    pub phase: f64,
    pub ground: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WingPose {
    pub flap: f64,
    pub spread: f64,
    pub pitch: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EyesPose {
    pub open: f64,
    pub look_x: f64,
    pub look_y: f64,
    pub happy: f64,
    pub dizzy: f64,
    /// Scrunched / wincing chevron eyes (`>_<`) in `[0, 1]`.
    pub squint: f64,
    pub phase: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MouthPose {
    /// Round open mouth (yawn / shout) in `[0, 1]`.
    pub open: f64,
    /// Wide smiling open `:D` mouth in `[0, 1]`.
    pub grin: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpinnerPose {
    pub alpha: f64,
    pub phase: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowPose {
    pub alpha: f64,
    pub scale: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FxPose {
    pub zzz: f64,
    pub hearts: f64,
    pub stars: f64,
    pub impact_l: f64,
    pub impact_r: f64,
    pub purr: f64,
    pub meow: f64,
    pub loud: f64,
    pub boil: f64,
    pub dust: f64,
    pub yawn: f64,
    pub phase: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub root: RootPose,
    pub pelvis: TorsoPose,
    pub chest: TorsoPose,
    pub head: HeadPose,
    pub ear_l: EarPose,
    pub ear_r: EarPose,
    pub arm_l: LimbPose,
    pub arm_r: LimbPose,
    pub leg_l: LimbPose,
    pub leg_r: LimbPose,
    pub tail: TailPose,
    pub wings: WingPose,
    pub eyes: EyesPose,
    pub mouth: MouthPose,
    pub spinner: SpinnerPose,
    pub shadow: ShadowPose,
    pub fx: FxPose,
}

impl Default for Pose {
    fn default() -> Self {
        rest()
    }
}

/// Neutral upright bipedal standing pose matching Gaetteok & Doknyang turnaround sheets.
pub fn rest() -> Pose {
    Pose {
        root: RootPose {
            x: 0.0,
            y: 0.0,
            z: 0.0,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            pivot_y: 0.0,
            squash: 1.0,
        },
        pelvis: TorsoPose {
            x: 0.0,
            y: 15.5,
            z: 0.0,
            roll: 0.0,
        },
        chest: TorsoPose {
            x: 0.0,
            y: 31.5,
            z: 0.0,
            roll: 0.0,
        },
        head: HeadPose {
            x: 0.0,
            y: 51.0,
            z: 0.5,
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
        },
        ear_l: EarPose {
            pitch: 0.0,
            splay: 0.0,
        },
        ear_r: EarPose {
            pitch: 0.0,
            splay: 0.0,
        },
        arm_l: LimbPose {
            x: 21.5,
            y: 19.2,
            z: 1.5,
            curl: 0.0,
        },
        arm_r: LimbPose {
            x: -21.5,
            y: 19.2,
            z: 1.5,
            curl: 0.0,
        },
        leg_l: LimbPose {
            x: 6.6,
            y: 0.0,
            z: 0.0,
            curl: 0.0,
        },
        leg_r: LimbPose {
            x: -6.6,
            y: 0.0,
            z: 0.0,
            curl: 0.0,
        },
        tail: TailPose {
            lift: 28.0 * DEG,
            side: 0.0,
            curl_up: 42.0 * DEG,
            curl_side: 0.0,
            wave: 0.0,
            phase: 0.0,
            ground: 0.5,
        },
        wings: WingPose {
            flap: 0.0,
            spread: 1.0,
            pitch: 0.0,
        },
        eyes: EyesPose {
            open: 1.0,
            look_x: 0.0,
            look_y: 0.0,
            happy: 0.0,
            dizzy: 0.0,
            squint: 0.0,
            phase: 0.0,
        },
        mouth: MouthPose {
            open: 0.0,
            grin: 0.0,
        },
        spinner: SpinnerPose {
            alpha: 0.0,
            phase: 0.0,
        },
        shadow: ShadowPose {
            alpha: 1.0,
            scale: 1.0,
        },
        fx: FxPose {
            zzz: 0.0,
            hearts: 0.0,
            stars: 0.0,
            impact_l: 0.0,
            impact_r: 0.0,
            purr: 0.0,
            meow: 0.0,
            loud: 1.0,
            boil: 0.0,
            dust: 0.0,
            yawn: 0.0,
            phase: 0.0,
        },
    }
}

#[inline]
pub fn wrap(a: f64) -> f64 {
    a.sin().atan2(a.cos())
}

#[inline]
fn lerp_lin(u: f64, v: f64, t: f64) -> f64 {
    u + (v - u) * t
}

#[inline]
fn lerp_ang(u: f64, v: f64, t: f64) -> f64 {
    u + wrap(v - u) * t
}

pub fn lerp(a: &Pose, b: &Pose, t: f64) -> Pose {
    Pose {
        root: RootPose {
            x: lerp_lin(a.root.x, b.root.x, t),
            y: lerp_lin(a.root.y, b.root.y, t),
            z: lerp_lin(a.root.z, b.root.z, t),
            yaw: lerp_ang(a.root.yaw, b.root.yaw, t),
            pitch: lerp_ang(a.root.pitch, b.root.pitch, t),
            roll: lerp_ang(a.root.roll, b.root.roll, t),
            pivot_y: lerp_lin(a.root.pivot_y, b.root.pivot_y, t),
            squash: lerp_lin(a.root.squash, b.root.squash, t),
        },
        pelvis: TorsoPose {
            x: lerp_lin(a.pelvis.x, b.pelvis.x, t),
            y: lerp_lin(a.pelvis.y, b.pelvis.y, t),
            z: lerp_lin(a.pelvis.z, b.pelvis.z, t),
            roll: lerp_lin(a.pelvis.roll, b.pelvis.roll, t),
        },
        chest: TorsoPose {
            x: lerp_lin(a.chest.x, b.chest.x, t),
            y: lerp_lin(a.chest.y, b.chest.y, t),
            z: lerp_lin(a.chest.z, b.chest.z, t),
            roll: lerp_lin(a.chest.roll, b.chest.roll, t),
        },
        head: HeadPose {
            x: lerp_lin(a.head.x, b.head.x, t),
            y: lerp_lin(a.head.y, b.head.y, t),
            z: lerp_lin(a.head.z, b.head.z, t),
            yaw: lerp_ang(a.head.yaw, b.head.yaw, t),
            pitch: lerp_lin(a.head.pitch, b.head.pitch, t),
            roll: lerp_lin(a.head.roll, b.head.roll, t),
        },
        ear_l: EarPose {
            pitch: lerp_lin(a.ear_l.pitch, b.ear_l.pitch, t),
            splay: lerp_lin(a.ear_l.splay, b.ear_l.splay, t),
        },
        ear_r: EarPose {
            pitch: lerp_lin(a.ear_r.pitch, b.ear_r.pitch, t),
            splay: lerp_lin(a.ear_r.splay, b.ear_r.splay, t),
        },
        arm_l: LimbPose {
            x: lerp_lin(a.arm_l.x, b.arm_l.x, t),
            y: lerp_lin(a.arm_l.y, b.arm_l.y, t),
            z: lerp_lin(a.arm_l.z, b.arm_l.z, t),
            curl: lerp_lin(a.arm_l.curl, b.arm_l.curl, t),
        },
        arm_r: LimbPose {
            x: lerp_lin(a.arm_r.x, b.arm_r.x, t),
            y: lerp_lin(a.arm_r.y, b.arm_r.y, t),
            z: lerp_lin(a.arm_r.z, b.arm_r.z, t),
            curl: lerp_lin(a.arm_r.curl, b.arm_r.curl, t),
        },
        leg_l: LimbPose {
            x: lerp_lin(a.leg_l.x, b.leg_l.x, t),
            y: lerp_lin(a.leg_l.y, b.leg_l.y, t),
            z: lerp_lin(a.leg_l.z, b.leg_l.z, t),
            curl: lerp_lin(a.leg_l.curl, b.leg_l.curl, t),
        },
        leg_r: LimbPose {
            x: lerp_lin(a.leg_r.x, b.leg_r.x, t),
            y: lerp_lin(a.leg_r.y, b.leg_r.y, t),
            z: lerp_lin(a.leg_r.z, b.leg_r.z, t),
            curl: lerp_lin(a.leg_r.curl, b.leg_r.curl, t),
        },
        tail: TailPose {
            lift: lerp_lin(a.tail.lift, b.tail.lift, t),
            side: lerp_lin(a.tail.side, b.tail.side, t),
            curl_up: lerp_lin(a.tail.curl_up, b.tail.curl_up, t),
            curl_side: lerp_lin(a.tail.curl_side, b.tail.curl_side, t),
            wave: lerp_lin(a.tail.wave, b.tail.wave, t),
            phase: lerp_ang(a.tail.phase, b.tail.phase, t),
            ground: lerp_lin(a.tail.ground, b.tail.ground, t),
        },
        wings: WingPose {
            flap: lerp_lin(a.wings.flap, b.wings.flap, t),
            spread: lerp_lin(a.wings.spread, b.wings.spread, t),
            pitch: lerp_lin(a.wings.pitch, b.wings.pitch, t),
        },
        eyes: EyesPose {
            open: lerp_lin(a.eyes.open, b.eyes.open, t),
            look_x: lerp_lin(a.eyes.look_x, b.eyes.look_x, t),
            look_y: lerp_lin(a.eyes.look_y, b.eyes.look_y, t),
            happy: lerp_lin(a.eyes.happy, b.eyes.happy, t),
            dizzy: lerp_lin(a.eyes.dizzy, b.eyes.dizzy, t),
            squint: lerp_lin(a.eyes.squint, b.eyes.squint, t),
            phase: lerp_lin(a.eyes.phase, b.eyes.phase, t),
        },
        mouth: MouthPose {
            open: lerp_lin(a.mouth.open, b.mouth.open, t),
            grin: lerp_lin(a.mouth.grin, b.mouth.grin, t),
        },
        spinner: SpinnerPose {
            alpha: lerp_lin(a.spinner.alpha, b.spinner.alpha, t),
            phase: lerp_lin(a.spinner.phase, b.spinner.phase, t),
        },
        shadow: ShadowPose {
            alpha: lerp_lin(a.shadow.alpha, b.shadow.alpha, t),
            scale: lerp_lin(a.shadow.scale, b.shadow.scale, t),
        },
        fx: FxPose {
            zzz: lerp_lin(a.fx.zzz, b.fx.zzz, t),
            hearts: lerp_lin(a.fx.hearts, b.fx.hearts, t),
            stars: lerp_lin(a.fx.stars, b.fx.stars, t),
            impact_l: lerp_lin(a.fx.impact_l, b.fx.impact_l, t),
            impact_r: lerp_lin(a.fx.impact_r, b.fx.impact_r, t),
            purr: lerp_lin(a.fx.purr, b.fx.purr, t),
            meow: lerp_lin(a.fx.meow, b.fx.meow, t),
            loud: lerp_lin(a.fx.loud, b.fx.loud, t),
            boil: lerp_lin(a.fx.boil, b.fx.boil, t),
            dust: lerp_lin(a.fx.dust, b.fx.dust, t),
            yawn: lerp_lin(a.fx.yawn, b.fx.yawn, t),
            phase: lerp_lin(a.fx.phase, b.fx.phase, t),
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FootId {
    L = 0,
    R = 1,
}

pub const BOTH_FEET: [FootId; 2] = [FootId::L, FootId::R];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChannelGroup {
    Root,
    Pelvis,
    Chest,
    Head,
    EarL,
    EarR,
    ArmL,
    ArmR,
    LegL,
    LegR,
    Tail,
    Wings,
    Eyes,
    Mouth,
    Spinner,
    Shadow,
    Fx,
}

/// 73 blended channels (excludes the 4 phase channels `tail.phase`, `eyes.phase`, `spinner.phase`, `fx.phase`).
pub const BLEND_CHANNELS: usize = 73;
pub const BLEND_YAW_INDEX: usize = 3;

pub static BLEND_ANGULAR: [bool; BLEND_CHANNELS] = [
    // root (0..8)
    false, false, false, true, true, true, false, false,
    // pelvis (8..12), chest (12..16)
    false, false, false, false, false, false, false, false,
    // head (16..22)
    false, false, false, true, false, false,
    // ear_l (22..24), ear_r (24..26)
    false, false, false, false,
    // arm_l (26..30), arm_r (30..34), leg_l (34..38), leg_r (38..42)
    false, false, false, false, false, false, false, false, false, false, false, false, false,
    false, false, false,
    // tail (42..48)
    false, false, false, false, false, false,
    // wings (48..51)
    false, false, false,
    // eyes (51..57: open, look_x, look_y, happy, dizzy, squint), mouth (57..59: open, grin)
    false, false, false, false, false, false, false, false,
    // spinner (59), shadow (60..62)
    false, false, false,
    // fx (62..73)
    false, false, false, false, false, false, false, false, false, false, false,
];

/// Total channels including 4 phase channels = 77.
pub const ALL_CHANNELS: usize = 77;

pub static ALL_ANGULAR: [bool; ALL_CHANNELS] = [
    false, false, false, true, true, true, false, false, // root 0..8
    false, false, false, false, false, false, false, false, // pelvis 8..12, chest 12..16
    false, false, false, true, false, false, // head 16..22
    false, false, false, false, // ears 22..26
    false, false, false, false, false, false, false, false, // arms 26..34
    false, false, false, false, false, false, false, false, // legs 34..42
    false, false, false, false, false, true, false, // tail 42..49 (47=phase)
    false, false, false, // wings 49..52
    false, false, false, false, false, false, false, // eyes 52..59 (58=phase)
    false, false, // mouth 59..61 (open, grin)
    false, false, // spinner 61..63 (62=phase)
    false, false, // shadow 63..65
    false, false, false, false, false, false, false, false, false, false, false, false, // fx 65..77 (76=phase)
];

pub static ALL_GROUPS: [ChannelGroup; ALL_CHANNELS] = [
    ChannelGroup::Root, ChannelGroup::Root, ChannelGroup::Root, ChannelGroup::Root,
    ChannelGroup::Root, ChannelGroup::Root, ChannelGroup::Root, ChannelGroup::Root,
    ChannelGroup::Pelvis, ChannelGroup::Pelvis, ChannelGroup::Pelvis, ChannelGroup::Pelvis,
    ChannelGroup::Chest, ChannelGroup::Chest, ChannelGroup::Chest, ChannelGroup::Chest,
    ChannelGroup::Head, ChannelGroup::Head, ChannelGroup::Head, ChannelGroup::Head,
    ChannelGroup::Head, ChannelGroup::Head,
    ChannelGroup::EarL, ChannelGroup::EarL,
    ChannelGroup::EarR, ChannelGroup::EarR,
    ChannelGroup::ArmL, ChannelGroup::ArmL, ChannelGroup::ArmL, ChannelGroup::ArmL,
    ChannelGroup::ArmR, ChannelGroup::ArmR, ChannelGroup::ArmR, ChannelGroup::ArmR,
    ChannelGroup::LegL, ChannelGroup::LegL, ChannelGroup::LegL, ChannelGroup::LegL,
    ChannelGroup::LegR, ChannelGroup::LegR, ChannelGroup::LegR, ChannelGroup::LegR,
    ChannelGroup::Tail, ChannelGroup::Tail, ChannelGroup::Tail, ChannelGroup::Tail,
    ChannelGroup::Tail, ChannelGroup::Tail, ChannelGroup::Tail,
    ChannelGroup::Wings, ChannelGroup::Wings, ChannelGroup::Wings,
    ChannelGroup::Eyes, ChannelGroup::Eyes, ChannelGroup::Eyes, ChannelGroup::Eyes,
    ChannelGroup::Eyes, ChannelGroup::Eyes, ChannelGroup::Eyes,
    ChannelGroup::Mouth, ChannelGroup::Mouth,
    ChannelGroup::Spinner, ChannelGroup::Spinner,
    ChannelGroup::Shadow, ChannelGroup::Shadow,
    ChannelGroup::Fx, ChannelGroup::Fx, ChannelGroup::Fx, ChannelGroup::Fx,
    ChannelGroup::Fx, ChannelGroup::Fx, ChannelGroup::Fx, ChannelGroup::Fx,
    ChannelGroup::Fx, ChannelGroup::Fx, ChannelGroup::Fx, ChannelGroup::Fx,
];

impl Pose {
    #[inline]
    pub fn foot(&self, id: FootId) -> LimbPose {
        match id {
            FootId::L => self.leg_l,
            FootId::R => self.leg_r,
        }
    }

    #[inline]
    pub fn foot_mut(&mut self, id: FootId) -> &mut LimbPose {
        match id {
            FootId::L => &mut self.leg_l,
            FootId::R => &mut self.leg_r,
        }
    }

    pub fn read_blend(&self, out: &mut [f64; BLEND_CHANNELS]) {
        out[0] = self.root.x;
        out[1] = self.root.y;
        out[2] = self.root.z;
        out[3] = self.root.yaw;
        out[4] = self.root.pitch;
        out[5] = self.root.roll;
        out[6] = self.root.pivot_y;
        out[7] = self.root.squash;

        out[8] = self.pelvis.x;
        out[9] = self.pelvis.y;
        out[10] = self.pelvis.z;
        out[11] = self.pelvis.roll;

        out[12] = self.chest.x;
        out[13] = self.chest.y;
        out[14] = self.chest.z;
        out[15] = self.chest.roll;

        out[16] = self.head.x;
        out[17] = self.head.y;
        out[18] = self.head.z;
        out[19] = self.head.yaw;
        out[20] = self.head.pitch;
        out[21] = self.head.roll;

        out[22] = self.ear_l.pitch;
        out[23] = self.ear_l.splay;
        out[24] = self.ear_r.pitch;
        out[25] = self.ear_r.splay;

        out[26] = self.arm_l.x;
        out[27] = self.arm_l.y;
        out[28] = self.arm_l.z;
        out[29] = self.arm_l.curl;
        out[30] = self.arm_r.x;
        out[31] = self.arm_r.y;
        out[32] = self.arm_r.z;
        out[33] = self.arm_r.curl;

        out[34] = self.leg_l.x;
        out[35] = self.leg_l.y;
        out[36] = self.leg_l.z;
        out[37] = self.leg_l.curl;
        out[38] = self.leg_r.x;
        out[39] = self.leg_r.y;
        out[40] = self.leg_r.z;
        out[41] = self.leg_r.curl;

        out[42] = self.tail.lift;
        out[43] = self.tail.side;
        out[44] = self.tail.curl_up;
        out[45] = self.tail.curl_side;
        out[46] = self.tail.wave;
        out[47] = self.tail.ground;

        out[48] = self.wings.flap;
        out[49] = self.wings.spread;
        out[50] = self.wings.pitch;

        out[51] = self.eyes.open;
        out[52] = self.eyes.look_x;
        out[53] = self.eyes.look_y;
        out[54] = self.eyes.happy;
        out[55] = self.eyes.dizzy;
        out[56] = self.eyes.squint;

        out[57] = self.mouth.open;
        out[58] = self.mouth.grin;

        out[59] = self.spinner.alpha;
        out[60] = self.shadow.alpha;
        out[61] = self.shadow.scale;

        out[62] = self.fx.zzz;
        out[63] = self.fx.hearts;
        out[64] = self.fx.stars;
        out[65] = self.fx.impact_l;
        out[66] = self.fx.impact_r;
        out[67] = self.fx.purr;
        out[68] = self.fx.meow;
        out[69] = self.fx.loud;
        out[70] = self.fx.boil;
        out[71] = self.fx.dust;
        out[72] = self.fx.yawn;
    }

    pub fn write_blend(&mut self, v: &[f64; BLEND_CHANNELS]) {
        self.root.x = v[0];
        self.root.y = v[1];
        self.root.z = v[2];
        self.root.yaw = v[3];
        self.root.pitch = v[4];
        self.root.roll = v[5];
        self.root.pivot_y = v[6];
        self.root.squash = v[7];

        self.pelvis.x = v[8];
        self.pelvis.y = v[9];
        self.pelvis.z = v[10];
        self.pelvis.roll = v[11];

        self.chest.x = v[12];
        self.chest.y = v[13];
        self.chest.z = v[14];
        self.chest.roll = v[15];

        self.head.x = v[16];
        self.head.y = v[17];
        self.head.z = v[18];
        self.head.yaw = v[19];
        self.head.pitch = v[20];
        self.head.roll = v[21];

        self.ear_l.pitch = v[22];
        self.ear_l.splay = v[23];
        self.ear_r.pitch = v[24];
        self.ear_r.splay = v[25];

        self.arm_l.x = v[26];
        self.arm_l.y = v[27];
        self.arm_l.z = v[28];
        self.arm_l.curl = v[29];
        self.arm_r.x = v[30];
        self.arm_r.y = v[31];
        self.arm_r.z = v[32];
        self.arm_r.curl = v[33];

        self.leg_l.x = v[34];
        self.leg_l.y = v[35];
        self.leg_l.z = v[36];
        self.leg_l.curl = v[37];
        self.leg_r.x = v[38];
        self.leg_r.y = v[39];
        self.leg_r.z = v[40];
        self.leg_r.curl = v[41];

        self.tail.lift = v[42];
        self.tail.side = v[43];
        self.tail.curl_up = v[44];
        self.tail.curl_side = v[45];
        self.tail.wave = v[46];
        self.tail.ground = v[47];

        self.wings.flap = v[48];
        self.wings.spread = v[49];
        self.wings.pitch = v[50];

        self.eyes.open = v[51];
        self.eyes.look_x = v[52];
        self.eyes.look_y = v[53];
        self.eyes.happy = v[54];
        self.eyes.dizzy = v[55];
        self.eyes.squint = v[56];

        self.mouth.open = v[57];
        self.mouth.grin = v[58];

        self.spinner.alpha = v[59];
        self.shadow.alpha = v[60];
        self.shadow.scale = v[61];

        self.fx.zzz = v[62];
        self.fx.hearts = v[63];
        self.fx.stars = v[64];
        self.fx.impact_l = v[65];
        self.fx.impact_r = v[66];
        self.fx.purr = v[67];
        self.fx.meow = v[68];
        self.fx.loud = v[69];
        self.fx.boil = v[70];
        self.fx.dust = v[71];
        self.fx.yawn = v[72];
    }

    pub fn read_all(&self, out: &mut [f64; ALL_CHANNELS]) {
        out[0] = self.root.x;
        out[1] = self.root.y;
        out[2] = self.root.z;
        out[3] = self.root.yaw;
        out[4] = self.root.pitch;
        out[5] = self.root.roll;
        out[6] = self.root.pivot_y;
        out[7] = self.root.squash;

        out[8] = self.pelvis.x;
        out[9] = self.pelvis.y;
        out[10] = self.pelvis.z;
        out[11] = self.pelvis.roll;

        out[12] = self.chest.x;
        out[13] = self.chest.y;
        out[14] = self.chest.z;
        out[15] = self.chest.roll;

        out[16] = self.head.x;
        out[17] = self.head.y;
        out[18] = self.head.z;
        out[19] = self.head.yaw;
        out[20] = self.head.pitch;
        out[21] = self.head.roll;

        out[22] = self.ear_l.pitch;
        out[23] = self.ear_l.splay;
        out[24] = self.ear_r.pitch;
        out[25] = self.ear_r.splay;

        out[26] = self.arm_l.x;
        out[27] = self.arm_l.y;
        out[28] = self.arm_l.z;
        out[29] = self.arm_l.curl;
        out[30] = self.arm_r.x;
        out[31] = self.arm_r.y;
        out[32] = self.arm_r.z;
        out[33] = self.arm_r.curl;

        out[34] = self.leg_l.x;
        out[35] = self.leg_l.y;
        out[36] = self.leg_l.z;
        out[37] = self.leg_l.curl;
        out[38] = self.leg_r.x;
        out[39] = self.leg_r.y;
        out[40] = self.leg_r.z;
        out[41] = self.leg_r.curl;

        out[42] = self.tail.lift;
        out[43] = self.tail.side;
        out[44] = self.tail.curl_up;
        out[45] = self.tail.curl_side;
        out[46] = self.tail.wave;
        out[47] = self.tail.phase;
        out[48] = self.tail.ground;

        out[49] = self.wings.flap;
        out[50] = self.wings.spread;
        out[51] = self.wings.pitch;

        out[52] = self.eyes.open;
        out[53] = self.eyes.look_x;
        out[54] = self.eyes.look_y;
        out[55] = self.eyes.happy;
        out[56] = self.eyes.dizzy;
        out[57] = self.eyes.squint;
        out[58] = self.eyes.phase;

        out[59] = self.mouth.open;
        out[60] = self.mouth.grin;

        out[61] = self.spinner.alpha;
        out[62] = self.spinner.phase;

        out[63] = self.shadow.alpha;
        out[64] = self.shadow.scale;

        out[65] = self.fx.zzz;
        out[66] = self.fx.hearts;
        out[67] = self.fx.stars;
        out[68] = self.fx.impact_l;
        out[69] = self.fx.impact_r;
        out[70] = self.fx.purr;
        out[71] = self.fx.meow;
        out[72] = self.fx.loud;
        out[73] = self.fx.boil;
        out[74] = self.fx.dust;
        out[75] = self.fx.yawn;
        out[76] = self.fx.phase;
    }

    pub fn write_all(&mut self, v: &[f64; ALL_CHANNELS]) {
        self.root.x = v[0];
        self.root.y = v[1];
        self.root.z = v[2];
        self.root.yaw = v[3];
        self.root.pitch = v[4];
        self.root.roll = v[5];
        self.root.pivot_y = v[6];
        self.root.squash = v[7];

        self.pelvis.x = v[8];
        self.pelvis.y = v[9];
        self.pelvis.z = v[10];
        self.pelvis.roll = v[11];

        self.chest.x = v[12];
        self.chest.y = v[13];
        self.chest.z = v[14];
        self.chest.roll = v[15];

        self.head.x = v[16];
        self.head.y = v[17];
        self.head.z = v[18];
        self.head.yaw = v[19];
        self.head.pitch = v[20];
        self.head.roll = v[21];

        self.ear_l.pitch = v[22];
        self.ear_l.splay = v[23];
        self.ear_r.pitch = v[24];
        self.ear_r.splay = v[25];

        self.arm_l.x = v[26];
        self.arm_l.y = v[27];
        self.arm_l.z = v[28];
        self.arm_l.curl = v[29];
        self.arm_r.x = v[30];
        self.arm_r.y = v[31];
        self.arm_r.z = v[32];
        self.arm_r.curl = v[33];

        self.leg_l.x = v[34];
        self.leg_l.y = v[35];
        self.leg_l.z = v[36];
        self.leg_l.curl = v[37];
        self.leg_r.x = v[38];
        self.leg_r.y = v[39];
        self.leg_r.z = v[40];
        self.leg_r.curl = v[41];

        self.tail.lift = v[42];
        self.tail.side = v[43];
        self.tail.curl_up = v[44];
        self.tail.curl_side = v[45];
        self.tail.wave = v[46];
        self.tail.phase = v[47];
        self.tail.ground = v[48];

        self.wings.flap = v[49];
        self.wings.spread = v[50];
        self.wings.pitch = v[51];

        self.eyes.open = v[52];
        self.eyes.look_x = v[53];
        self.eyes.look_y = v[54];
        self.eyes.happy = v[55];
        self.eyes.dizzy = v[56];
        self.eyes.squint = v[57];
        self.eyes.phase = v[58];

        self.mouth.open = v[59];
        self.mouth.grin = v[60];

        self.spinner.alpha = v[61];
        self.spinner.phase = v[62];

        self.shadow.alpha = v[63];
        self.shadow.scale = v[64];

        self.fx.zzz = v[65];
        self.fx.hearts = v[66];
        self.fx.stars = v[67];
        self.fx.impact_l = v[68];
        self.fx.impact_r = v[69];
        self.fx.purr = v[70];
        self.fx.meow = v[71];
        self.fx.loud = v[72];
        self.fx.boil = v[73];
        self.fx.dust = v[74];
        self.fx.yawn = v[75];
        self.fx.phase = v[76];
    }
}
